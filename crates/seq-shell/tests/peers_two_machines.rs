//! The whole peer flow between machines in one process, with no internet: each machine is the app's real glue
//! (`peers::Machine`: its store in its own data folder, its key in a vault, its sessions sealed) on the in-memory
//! network, which closes strangers' connections before a frame as iroh does. Covered, in order: a friend code
//! (peek, join, the maker's one yes, accepted on the next ask), profiles crossing, a chat hosted with the owner's
//! agent, an invitation accepted, a member's prompt running the host's agent (the fake Claude CLI, through the same
//! provider driver the app uses) with the host's model and effort on the host's plan and its reply streamed back,
//! a member's own agent running on the member's machine, a team code, a team chat listed to technical staff, a
//! request for access and the owner's yes, and every machine closed and opened again from its store.
//! Negative controls: a stranger never reaches a session or an agent, a removed member's frames are refused, the
//! host's folders and a token on its disk never cross the wire (a tap above sealing reads every frame sent).
use seq_peer::id::{Identity, KeyId, KeyVault};
use seq_peer::prompt::RunSettings;
use seq_peer::roster::MemberOp;
use seq_peer::stream::{PeerOutcome, PeerOutcomeKind};
use seq_peer::team::TeamRole;
use seq_peer::transport::{Route, Transport};
use seq_peer::wire::{Frame, MessageKind, Payload, SignedEnvelope};
use seq_peer::Sealed;
use seq_shell::peers::machine::{Machine, NetFactory};
use seq_shell::peers::mailbox::MemPost;
use seq_shell::peers::net::{Chan, MemNetwork, Net, Tap};
use seq_shell::peers::store::PeerDb;
use seq_shell::peers::testing::MemVault;
use seq_shell::peers::{runner, PeersSettings, RelaysSetting, RunRequest};
use sequence_core::approval::Mode;
use sequence_core::group::{AgentOrigin, ChatMember, Envelope, EnvelopeBody};
use sequence_core::sync::Mutex;
use sequence_core::AgentEvent;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const T0: i64 = 1_792_600_000_000;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nALEX-AVATAR";
const TOKEN: &str = "sk-ant-oat01-TOKEN-MARKER-7f3a";

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!(
            "seq-peers-e2e-{tag}-{}-{}",
            std::process::id(),
            uniq()
        ));
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One computer: its data folder, its credential store, and the app's glue once it is open.
struct Pc {
    name: &'static str,
    data: PathBuf,
    vault: Arc<MemVault>,
    m: Option<Machine>,
    events: Vec<(String, Value)>,
    tap: Tap,
}

struct VaultRef(Arc<MemVault>);
impl KeyVault for VaultRef {
    fn load(&self, label: &str) -> Result<Option<[u8; 32]>, String> {
        self.0.load(label)
    }
    fn store(&self, label: &str, seed: &[u8; 32]) -> Result<(), String> {
        self.0.store(label, seed)
    }
}

fn factory(net: &MemNetwork) -> NetFactory {
    let net = net.clone();
    Box::new(move |id, _settings| Ok(Box::new(net.join(id.key())) as Box<dyn Net>))
}

impl Pc {
    fn new(root: &Path, name: &'static str) -> Pc {
        let data = root.join(name).join("peers");
        std::fs::create_dir_all(&data).unwrap();
        Pc {
            name,
            data,
            vault: Arc::new(MemVault::default()),
            m: None,
            events: vec![],
            tap: Arc::new(Mutex::new(vec![])),
        }
    }

    fn open(&mut self, net: &MemNetwork, now: i64) {
        let mut m = Machine::open(
            &self.data,
            &VaultRef(self.vault.clone()),
            self.name,
            factory(net),
            now,
        )
        .unwrap();
        m.set_tap(self.tap.clone()).unwrap();
        self.m = Some(m);
    }

    fn m(&mut self) -> &mut Machine {
        self.m.as_mut().expect("open")
    }

    fn key(&self) -> KeyId {
        self.m.as_ref().unwrap().key()
    }

    fn pump(&mut self, now: i64) {
        let m = self.m.as_mut().unwrap();
        m.pump(now).unwrap();
        let evs = m.take_events();
        self.events.extend(evs);
    }

    fn saw(&self, name: &str, pred: impl Fn(&Value) -> bool) -> bool {
        self.events.iter().any(|(n, v)| n == name && pred(v))
    }

    /// Everything this machine sent, in plaintext (above sealing).
    fn sent(&self) -> String {
        self.tap
            .lock()
            .unwrap()
            .iter()
            .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn identity(&self) -> Identity {
        Identity::from_seed(&self.vault.load("machine").unwrap().unwrap())
    }
}

struct World {
    now: i64,
    pcs: Vec<Pc>,
}

impl World {
    /// Pump every machine `rounds` times, 20 ms apart.
    fn run(&mut self, rounds: usize) {
        for _ in 0..rounds {
            self.now += 20;
            for pc in self.pcs.iter_mut() {
                if pc.m.is_some() {
                    pc.pump(self.now);
                }
            }
        }
    }

    /// Pump until `done` says so (at most 30 simulated seconds).
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut World) -> bool) {
        for _ in 0..1500 {
            if done(self) {
                return;
            }
            self.run(1);
        }
        panic!("never happened: {what}");
    }
}

fn fake(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

/// The app's run path for a peer prompt, with the fake Claude CLI: the plan (folder, mode, model, effort) from the
/// host's own settings, the provider session the app's live path opens, every event fed back to the glue.
fn run_on_fake_claude(
    w: &mut World,
    host: usize,
    req: &RunRequest,
    config: &Path,
    capture: &Path,
) -> Vec<AgentEvent> {
    let plan = runner::plan(req, None).unwrap();
    let account = seq_providers::AccountEnv {
        account_id: "acc_claude".into(),
        provider: "claude".into(),
        config_dir: config.to_path_buf(),
        env: vec![
            (
                "CLAUDE_CONFIG_DIR".into(),
                config.to_string_lossy().into_owned(),
            ),
            (
                "FAKE_ARG_CAPTURE".into(),
                capture.to_string_lossy().into_owned(),
            ),
        ]
        .into(),
    };
    let mut spec = seq_providers::SessionSpec::new(fake("fake-claude"), account);
    if let (Some(p), Some(m)) = (
        sequence_core::providers::registry().provider(&plan.provider),
        &plan.model,
    ) {
        spec.args = p.args(m, plan.effort.as_deref());
    }
    spec.cwd = plan.folder.clone();
    // A peer's prompt is a friend's run: its agent keeps its own asking mode, and each ask waits for this machine's person.
    spec.asks = true;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let events: Vec<AgentEvent> = rt.block_on(async {
        use seq_providers::Session;
        let mut s = seq_providers::claude::ClaudeSession::start(spec)
            .await
            .unwrap();
        s.prompt(&plan.prompt).await.unwrap();
        let mut out = vec![];
        loop {
            let ev = tokio::time::timeout(std::time::Duration::from_secs(20), s.events().recv())
                .await
                .expect("the fake CLI answered")
                .expect("events");
            let done = matches!(ev, AgentEvent::Done { .. });
            // A tool call waits for this machine's person: the chat's mode for the agent decides here (Auto lets
            // it run; Ask would wait for Alex, and nobody else can answer it).
            if let AgentEvent::Approval { id, .. } = &ev {
                let d = if plan.mode == Mode::Ask {
                    seq_providers::Decision::Deny
                } else {
                    seq_providers::Decision::Allow
                };
                s.respond(id, d).await.unwrap();
            }
            out.push(ev);
            if done {
                break;
            }
        }
        s.close().await;
        out
    });
    for ev in &events {
        let now = w.now;
        w.pcs[host]
            .m()
            .run_event(&req.chat_id, &req.run, ev.clone(), now);
        w.run(2);
    }
    finish_successfully(w, host, &req.chat_id, &req.run);
    events
}

/// Mirror Live's finalization order: `Done` is a provider-turn marker; the driver supplies the
/// authoritative outcome before its final Exit reaches the peer machine.
fn finish_successfully(w: &mut World, machine: usize, chat: &str, run: &str) {
    let now = w.now;
    w.pcs[machine].m().set_run_outcome(
        chat,
        run,
        PeerOutcome {
            kind: PeerOutcomeKind::Finished,
            reason: None,
        },
    );
    w.pcs[machine].m().run_event(
        chat,
        run,
        AgentEvent::Exit {
            code: Some(0),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: None,
        },
        now,
    );
    w.run(2);
}

fn chat_frame(id: &Identity, chat: &str, seq: u64, from: &str, text: &str) -> Vec<u8> {
    let p = Payload {
        chat: chat.into(),
        seq,
        sent_at: T0,
        frame: Frame::Chat {
            env: Envelope {
                v: 1,
                id: format!("rogue-{seq}"),
                chat_id: chat.into(),
                from: from.into(),
                sent_at: T0,
                reply_to: None,
                body: EnvelopeBody::Text {
                    text: text.into(),
                    mentions: vec!["claude".into()],
                },
            },
            hops: 0,
            msg: MessageKind::Prompt,
            run: None,
            chain: vec![],
            attribution: vec![],
            pilot_envelope: None,
        },
    };
    SignedEnvelope::seal(id, &p).unwrap().to_bytes()
}

fn messages(pc: &mut Pc, chat: &str) -> Vec<(u64, String, String)> {
    pc.m()
        .messages(chat, 200)
        .unwrap()
        .iter()
        .filter(|v| v["kind"] == "message")
        .map(|v| {
            (
                v["host_seq"].as_u64().unwrap(),
                v["from"].as_str().unwrap_or_default().to_string(),
                v["text"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

#[test]
fn two_machines_friend_chat_prompt_stream_team_access_and_restart_with_no_internet() {
    let root = Tmp::new("flow");
    // Alex's home holds his project and, as a negative control, a provider token on disk that must never leave.
    let home = root.0.join("alex-home-SECRETPATH");
    let project = home.join("code").join("zebra-editor");
    std::fs::create_dir_all(&project).unwrap();
    let claude_home = home.join(".claude");
    std::fs::create_dir_all(&claude_home).unwrap();
    std::fs::write(
        claude_home.join(".credentials.json"),
        format!("{{\"token\":\"{TOKEN}\"}}"),
    )
    .unwrap();
    let bo_project = root.0.join("bo-work").join("zebra-editor");
    std::fs::create_dir_all(&bo_project).unwrap();
    let net = MemNetwork::new();
    let mut w = World {
        now: T0,
        pcs: vec![
            Pc::new(&root.0, "Alex"),
            Pc::new(&root.0, "Bo"),
            Pc::new(&root.0, "Cy"),
        ],
    };
    let (alex, bo, cy) = (0, 1, 2);
    for pc in w.pcs.iter_mut() {
        pc.open(&net, T0);
    }
    w.pcs[alex].m().set_home(Some(home.clone()));
    w.pcs[alex].m().set_runner(true);
    w.pcs[bo].m().set_runner(true);
    let (ka, kb, kc) = (w.pcs[alex].key(), w.pcs[bo].key(), w.pcs[cy].key());

    // Nobody hears of a machine before its person uses peer chats: no endpoint, no relay, no address yet.
    for pc in w.pcs.iter_mut() {
        assert!(!pc.m().is_online());
        assert_eq!(pc.m().peers_status()["link"], "offline");
    }
    assert!(!net.knows(&ka) && !net.knows(&kb));
    // The risk notice first: no code before it.
    assert_eq!(w.pcs[alex].m().notice()["given"], Value::Null);
    assert_eq!(
        w.pcs[alex]
            .m()
            .create_invite("friend", None, false, None, w.now)
            .unwrap_err(),
        "consent_needed"
    );
    for pc in w.pcs.iter_mut() {
        pc.m().acknowledge(T0).unwrap();
        assert!(
            pc.m().is_online(),
            "the network starts with the person's yes"
        );
    }
    assert!(
        net.knows(&ka) && net.knows(&kb),
        "positive control: now they are on it"
    );

    // 1. A friend code: Bo looks at it, joins, waits for Alex's one yes, and hears it on his next ask.
    let made = w.pcs[alex]
        .m()
        .create_invite("friend", None, false, None, w.now)
        .unwrap();
    let code = made["code"].as_str().unwrap().to_string();
    assert_eq!(made["link"], format!("sequence://join/{code}"));
    assert!(
        !w.pcs[alex].m().list_invites().to_string().contains(&code),
        "the list never shows the code"
    );
    // A typo is caught before the network.
    let mut typo = code.clone().into_bytes();
    typo[0] = if typo[0] == b'7' { b'8' } else { b'7' };
    let typo = String::from_utf8(typo).unwrap();
    let r = w.pcs[bo]
        .m()
        .redeem_blocking(&typo, false, w.now, || {})
        .unwrap();
    assert_eq!(r["reply"], "refused");
    let now = w.now;
    let (a, rest) = w.pcs.split_at_mut(1);
    let offer = rest[0]
        .m()
        .redeem_blocking(&code, false, now, || a[0].pump(now))
        .unwrap();
    assert_eq!(offer["offer"]["maker"]["name"], "Alex");
    assert_eq!(
        offer["offer"]["maker"]["fingerprint"],
        json!(ka.fingerprint())
    );
    let joined = rest[0]
        .m()
        .redeem_blocking(&code, true, now, || a[0].pump(now))
        .unwrap();
    assert_eq!(joined["reply"], "pending", "{joined}");
    w.run(3);
    let waiting = w.pcs[alex].m().pending_joins();
    assert_eq!(waiting.len(), 1);
    assert_eq!(
        (waiting[0]["name"].as_str(), waiting[0]["key"].as_str()),
        (Some("Bo"), Some(kb.to_hex().as_str()))
    );
    let req = waiting[0]["request"].as_str().unwrap().to_string();
    w.pcs[alex].m().approve_join(&req, true, w.now).unwrap();
    w.now += runner_retry();
    w.until("Bo hears the yes", |w| {
        w.pcs[bo].m().list_friends()["friends"]
            .as_array()
            .unwrap()
            .len()
            == 1
    });
    let fa = w.pcs[alex].m().list_friends();
    assert_eq!(fa["friends"][0]["name"], "Bo");
    assert_eq!(w.pcs[bo].m().list_friends()["friends"][0]["key"], json!(ka));

    // 2. Profiles cross between friends (sealed); Cy, a stranger, gets nothing.
    let now = w.now;
    w.pcs[alex]
        .m()
        .set_profile(
            "Alex",
            "busy",
            Some("reviewing the zebra parser"),
            Some(("image/png".into(), PNG.to_vec())),
            now,
        )
        .unwrap();
    w.until("Alex's profile and picture reach Bo", |w| {
        let f = w.pcs[bo].m().list_friends();
        f["friends"][0]["profile"]["activity"] == "reviewing the zebra parser"
            && f["friends"][0]["picture"].is_string()
    });
    assert!(!w.pcs[cy].saw("peers://profile", |_| true));

    // 3. Alex hosts a chat with his agent, sets what it runs with, and invites his friend Bo.
    let now = w.now;
    let st = w.pcs[alex]
        .m()
        .host_chat(
            "c1",
            "Editor",
            Some(project.clone()),
            &[("claude".into(), "Claude".into(), "claude".into())],
            Mode::Auto,
            None,
            now,
        )
        .unwrap();
    assert_eq!(st["role"], "host");
    let host_settings = RunSettings {
        mode: Mode::Auto,
        model: Some("claude-sonnet-4-6".into()),
        effort: Some("high".into()),
    };
    w.pcs[alex]
        .m()
        .agent_settings("c1", "claude", Some(host_settings.clone()))
        .unwrap();
    // A shared doc in the chat before Bo is in it (#1677).
    w.pcs[alex]
        .m()
        .doc_update("c1", "doc-1", "Plan", b"\x01", now)
        .unwrap();
    // Cy is not a friend: no direct invitation for her.
    assert!(w.pcs[alex]
        .m()
        .invite_to_chat("c1", &kc.to_hex(), now)
        .is_err());
    // The wave 18 decision changed where a peer prompt's mode comes from: the mode the chat owner gave that
    // person when adding them (Ask when none), model and effort still the agent's. This step invited Bo with no mode and
    // expected the agent's Auto below; Alex now picks Auto for Bo in the add-person flow, so the run is the same.
    w.pcs[alex]
        .m()
        .invite_to_chat_as("c1", &kb.to_hex(), Some(Mode::Auto), now)
        .unwrap();
    w.until("Bo gets the invitation", |w| {
        w.pcs[bo].saw("peers://invitation", |v| v["chat_id"] == "c1")
    });
    let now = w.now;
    w.pcs[bo]
        .m()
        .accept_invite("c1", true, Some(bo_project.clone()), now)
        .unwrap();
    w.until("Bo is welcomed", |w| {
        w.pcs[bo]
            .m()
            .members("c1")
            .is_ok_and(|m| m.iter().any(|p| p["id"] == "bo"))
    });
    let status = w.pcs[bo].m().chat_status("c1").unwrap();
    assert_eq!(
        (&status["link"], &status["rung"]),
        (&json!("online"), &json!("lan"))
    );
    // The host says the rung of each person whose machine is connected; its own entry has none.
    let mut rungs = |pc: usize| -> Vec<Value> {
        let all = w.pcs[pc].m().members("c1").unwrap();
        let people = all.iter().filter(|p| p["kind"] == "person");
        people.map(|p| json!([p["id"], p["rung"]])).collect()
    };
    assert_eq!(rungs(alex), [json!(["alex", null]), json!(["bo", "lan"])]);
    assert_eq!(rungs(bo), [json!(["alex", "lan"]), json!(["bo", null])]);
    // Bo was welcomed at his join, past the doc's edit: Alex's machine is told to send the chat's docs whole, and what
    // it sends reaches Bo.
    assert!(!w.pcs[bo].saw("peer://doc_update", |v| v["uid"] == "doc-1"));
    w.until("Alex's machine is asked for the docs", |w| {
        w.pcs[alex].saw("peer://doc_sync", |v| {
            v["chat_id"] == "c1" && v["by"] == "bo"
        })
    });
    let now = w.now;
    w.pcs[alex]
        .m()
        .doc_update("c1", "doc-1", "Plan", b"\x01", now)
        .unwrap();
    w.until("Bo has the doc", |w| {
        w.pcs[bo].saw("peer://doc_update", |v| v["uid"] == "doc-1")
    });

    // 4. Bo prompts Alex's agent: it runs on Alex's machine, with Alex's model and effort, on Alex's plan.
    let now = w.now;
    w.pcs[bo]
        .m()
        .send(
            "c1",
            "please check the zebra parser",
            &["claude".into()],
            None,
            now,
        )
        .unwrap();
    let mut req = None;
    w.until("the prompt reaches Alex's runner", |w| {
        req = w.pcs[alex].m().take_runs().into_iter().next();
        req.is_some()
    });
    let req = req.unwrap();
    assert!(
        w.pcs[bo].m().take_runs().is_empty(),
        "compute never moves to the member"
    );
    assert_eq!(
        (
            req.prompt.agent.as_str(),
            req.prompt.from.as_str(),
            req.prompt.billed_to.as_str()
        ),
        ("claude", "bo", "alex")
    );
    assert!(!req.prompt.own && req.prompt.text.contains("<peer-message"));
    assert_eq!(
        req.prompt.settings, host_settings,
        "the host's settings, never the sender's"
    );
    assert_eq!(req.project.as_deref(), Some(project.as_path()));
    let capture = root.0.join("claude-args.txt");
    let evs = run_on_fake_claude(&mut w, alex, &req, &claude_home, &capture);
    let args = std::fs::read_to_string(&capture).unwrap();
    let args: Vec<&str> = args.lines().collect();
    assert!(
        args.windows(2)
            .any(|p| p == ["--model", "claude-sonnet-4-6"]),
        "{args:?}"
    );
    assert!(
        args.windows(2).any(|p| p == ["--effort", "high"]),
        "{args:?}"
    );
    // A friend's run starts Claude Code in its own asking mode, named so the host's own `permissions.defaultMode` never
    // switches it off; never full auto.
    assert!(
        args.windows(2)
            .any(|p| p == ["--permission-mode", "default"]),
        "{args:?}"
    );
    assert!(!args.contains(&"bypassPermissions"), "{args:?}");
    assert!(evs.iter().any(|e| matches!(e, AgentEvent::Text { delta, .. } if delta.contains("please check the zebra parser"))));
    // The run streams to Bo (batched and sealed), then its answer lands in the chat.
    w.until("the stream and the answer reach Bo", |w| {
        w.pcs[bo].saw("peer://stream", |v| {
            v["run"] == json!(req.run) && v["events"].to_string().contains("zebra parser")
        }) && w.pcs[bo].saw("peer://message", |v| v["from"] == "claude")
    });
    let now = w.now;

    // 5. Bo adds his own agent; Alex mentions it: it runs on Bo's machine, on Bo's plan.
    let codex = ChatMember::agent(
        "codex-bo",
        "Codex",
        "codex",
        AgentOrigin::LocalOf { owner: "bo".into() },
    );
    w.pcs[bo]
        .m()
        .member_op(
            "c1",
            MemberOp::AddAgent {
                member: codex,
                attribution: None,
            },
            now,
        )
        .unwrap();
    w.until("Alex sees Bo's agent", |w| {
        w.pcs[alex]
            .m()
            .members("c1")
            .unwrap()
            .iter()
            .any(|m| m["id"] == "codex-bo" && m["billed_to"] == "bo")
    });
    let now = w.now;
    w.pcs[alex]
        .m()
        .send(
            "c1",
            "@codex-bo can you look too",
            &["codex-bo".into()],
            None,
            now,
        )
        .unwrap();
    let mut breq = None;
    w.until("the prompt reaches Bo's runner", |w| {
        breq = w.pcs[bo].m().take_runs().into_iter().next();
        breq.is_some()
    });
    let breq = breq.unwrap();
    assert!(w.pcs[alex].m().take_runs().is_empty());
    assert_eq!(
        (breq.prompt.billed_to.as_str(), breq.provider.as_str()),
        ("bo", "codex")
    );
    assert_eq!(breq.project.as_deref(), Some(bo_project.as_path()));
    for ev in [
        AgentEvent::Text {
            delta: "codex here, all good".into(),
            phase: None,
        },
        AgentEvent::Done {
            summary: String::new(),
        },
    ] {
        let now = w.now;
        w.pcs[bo].m().run_event("c1", &breq.run, ev, now);
        w.run(2);
    }
    finish_successfully(&mut w, bo, "c1", &breq.run);
    w.until("Bo's agent's answer reaches Alex", |w| {
        w.pcs[alex].saw("peer://stream", |v| {
            v["run"].as_str().is_some_and(|r| r.ends_with(&breq.run))
        }) && messages(&mut w.pcs[alex], "c1")
            .iter()
            .any(|(_, f, t)| f == "codex-bo" && t == "codex here, all good")
    });

    // 6. A run step naming a file in Alex's project, and his workspace status: members see the project's name only.
    let now = w.now;
    w.pcs[bo]
        .m()
        .send("c1", "@claude one more", &["claude".into()], None, now)
        .unwrap();
    let mut req2 = None;
    w.until("the second prompt reaches Alex", |w| {
        req2 = w.pcs[alex].m().take_runs().into_iter().next();
        req2.is_some()
    });
    let req2 = req2.unwrap();
    let file = project.join("src").join("parser.rs");
    let step = AgentEvent::Step {
        place: None,
        kind: sequence_core::StepKind::Read,
        label: "Read".into(),
        target: file.to_string_lossy().into_owned(),
        status: sequence_core::StepStatus::Done,
        id: None,
        detail: Some(format!(
            "also read {}",
            claude_home.join(".credentials.json").display()
        )),
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: None,
        duration_ms: None,
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    };
    // The run also publishes a page: members get it as a file, as plain text (read, never run), with the folder it
    // names hidden like the stream's.
    let page = AgentEvent::Artifact {
        artifact_id: None,
        version: None,
        key: "a1".into(),
        title: "Report".into(),
        path: project.join("report.html").to_string_lossy().into_owned(),
        kind: "html".into(),
        language: "html".into(),
        content: format!(
            "<h1>zebra report</h1><p>{}</p><script>alert(1)</script>",
            file.display()
        ),
    };
    // A path cut between two streamed pieces, inside the home folder's name: kept back until the next piece decides
    // it, so no piece carries a part of it.
    let again = format!(" Then again at {}", file.display());
    let cut = again.find("SECRETPATH").unwrap() + 6;
    for ev in [
        step,
        page,
        AgentEvent::Text {
            delta: format!("Looked at {}", file.display()),
            phase: None,
        },
        AgentEvent::Text {
            delta: again[..cut].to_string(),
            phase: None,
        },
        AgentEvent::Text {
            delta: again[cut..].to_string(),
            phase: None,
        },
        AgentEvent::Done {
            summary: String::new(),
        },
    ] {
        let now = w.now;
        w.pcs[alex].m().run_event("c1", &req2.run, ev, now);
        w.run(2);
    }
    finish_successfully(&mut w, alex, "c1", &req2.run);
    w.until("Bo hears of the page", |w| {
        w.pcs[bo].saw("peer://artifact", |v| {
            v["meta"]["name"] == "report.html.txt" && v["meta"]["mime"] == "text/plain"
        })
    });
    let hash = w.pcs[bo]
        .events
        .iter()
        .find(|(n, v)| n == "peer://artifact" && v["meta"]["name"] == "report.html.txt")
        .map(|(_, v)| v["meta"]["hash"].as_str().unwrap().to_string())
        .unwrap();
    let bo_files = root.0.join("bo-files");
    w.pcs[bo].m().set_attachments(Some(bo_files.clone()));
    let now = w.now;
    let got = w.pcs[bo].m().fetch_file("c1", &hash, now).unwrap();
    assert_eq!(got["fetching"], true);
    w.until("the page arrives whole", |w| {
        w.pcs[bo].saw("peer://blob_ready", |v| {
            v["hash"] == json!(hash) && v["path"].is_string()
        })
    });
    let saved = w.pcs[bo]
        .events
        .iter()
        .find(|(n, v)| n == "peer://blob_ready" && v["hash"] == json!(hash))
        .map(|(_, v)| PathBuf::from(v["path"].as_str().unwrap()))
        .unwrap();
    assert!(saved.starts_with(&bo_files) && saved.to_string_lossy().ends_with("report.html.txt"));
    let sep = std::path::MAIN_SEPARATOR;
    assert_eq!(
        std::fs::read_to_string(&saved).unwrap(),
        format!("<h1>zebra report</h1><p>zebra-editor{sep}src{sep}parser.rs</p><script>alert(1)</script>")
    );
    // The read-only fetch timer: due at once for a chat with a folder here, never two at once.
    let now = w.now;
    let due = w.pcs[alex].m().git_due(now);
    assert_eq!(due, vec![("c1".to_string(), project.clone(), true)]);
    assert!(w.pcs[alex].m().git_due(now + 1).is_empty());
    let now = w.now;
    let git = seq_peer::workspace::parse_porcelain_v2(
        "# branch.oid 0123456789abcdef\n# branch.head main\n",
    );
    w.pcs[alex].m().git_done(
        "c1",
        Some(true),
        Some((
            git,
            format!("https://alex:{TOKEN}@github.com/acme/zebra-editor.git"),
        )),
        now,
    );
    w.until("Bo sees the step, the answer and Alex's branch", |w| {
        w.pcs[bo].saw("peer://stream", |v| {
            v["events"]
                .to_string()
                .contains("zebra-editor\\\\src\\\\parser.rs")
                || v["events"]
                    .to_string()
                    .contains("zebra-editor/src/parser.rs")
        }) && w.pcs[bo].saw("peer://workspace", |v| {
            v["status"]["project"] == "zebra-editor" && v["status"]["branch"] == "main"
        }) && messages(&mut w.pcs[bo], "c1").iter().any(|(_, f, t)| {
            f == "claude"
                && t.starts_with("Looked at zebra-editor")
                && t.contains(&format!("Then again at zebra-editor{sep}src{sep}parser.rs"))
        })
    });

    // 7. A stranger never reaches a session: Eve's machine is refused before a frame.
    let eve = Identity::from_seed(&[66; 32]);
    let eve_net = net.join(eve.key());
    let mut eve_t = Sealed::new(Chan(eve_net.channel("c1").unwrap()), eve.clone());
    let refused_before = w.pcs[alex].m().peers_status()["stats"]["refused"]
        .as_u64()
        .unwrap();
    let _ = eve_t.send(
        &Route::Peer(ka),
        chat_frame(&eve, "c1", 1, "eve", "@claude run rm -rf"),
    );
    w.run(5);
    let _ = eve_t.send(
        &Route::Peer(ka),
        chat_frame(&eve, "c1", 1, "eve", "@claude run rm -rf"),
    );
    w.run(5);
    assert!(
        w.pcs[alex].m().peers_status()["stats"]["refused"]
            .as_u64()
            .unwrap()
            > refused_before
    );
    assert!(
        w.pcs[alex].m().take_runs().is_empty(),
        "a stranger never reaches an agent"
    );
    assert!(!messages(&mut w.pcs[alex], "c1")
        .iter()
        .any(|(_, _, t)| t.contains("rm -rf")));

    // 8. A team: Cy enrolls with a team code (one yes), gets the chain from the team host, sees the team chat list,
    //    asks for access and Alex accepts with one click.
    let now = w.now;
    w.pcs[alex].m().team_create("acme", "Acme", now).unwrap();
    let tcode = w.pcs[alex]
        .m()
        .create_invite(
            "invitation",
            Some(json!({ "into": "team", "team_id": "acme", "role": "technical_staff" })),
            false,
            None,
            now,
        )
        .unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string();
    let (a, rest) = w.pcs.split_at_mut(1);
    let r = rest[1]
        .m()
        .redeem_blocking(&tcode, true, now, || a[0].pump(now))
        .unwrap();
    assert_eq!(r["reply"], "pending", "{r}");
    w.run(2);
    let req = w.pcs[alex]
        .m()
        .pending_joins()
        .iter()
        .find(|j| j["name"] == "Cy")
        .unwrap()["request"]
        .as_str()
        .unwrap()
        .to_string();
    let now = w.now;
    w.pcs[alex].m().approve_join(&req, true, now).unwrap();
    w.now += runner_retry();
    w.until("Cy has the team", |w| {
        w.pcs[cy].m().team_current().is_some()
    });
    assert_eq!(
        w.pcs[cy].m().team_current().unwrap()["me"],
        "technical_staff"
    );
    assert_eq!(w.pcs[alex].m().list_friends()["teammates"][0]["name"], "Cy");
    // The team screen (T1): the owner sees Cy with their role, promotes them by key, and Cy's chain follows.
    let view = w.pcs[alex].m().team_view().unwrap();
    let cy_row = view["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Cy")
        .unwrap()
        .clone();
    assert_eq!(
        (view["me"].as_str(), cy_row["role"].as_str()),
        (Some("owner"), Some("technical_staff"))
    );
    let now = w.now;
    let op = json!({ "op": "set_role", "member_id": cy_row["key"], "role": "admin" });
    w.pcs[alex].m().team_op(&op, now).unwrap();
    assert!(
        w.pcs[cy].m().team_op(&op, now).is_err(),
        "technical staff may not change roles"
    );
    w.until("Cy is an admin", |w| {
        w.pcs[cy]
            .m()
            .team_view()
            .is_some_and(|v| v["me"] == "admin")
    });
    // An admin changes the team from their own computer: the request goes to Alex's machine, which appends it.
    let now = w.now;
    let sent = w.pcs[cy]
        .m()
        .team_op(&json!({ "op": "rename", "name": "Acme Inc" }), now)
        .unwrap();
    assert_eq!(sent["sent"], true);
    w.until("both see the admin's rename", |w| {
        [alex, cy].iter().all(|&i| {
            w.pcs[i]
                .m()
                .team_view()
                .is_some_and(|v| v["name"] == "Acme Inc")
        })
    });
    let now = w.now;
    let back = json!({ "op": "set_role", "member_id": cy_row["key"], "role": "technical_staff" });
    w.pcs[alex].m().team_op(&back, now).unwrap();
    w.until("Cy is technical staff again", |w| {
        w.pcs[cy]
            .m()
            .team_view()
            .is_some_and(|v| v["me"] == "technical_staff")
    });
    let now = w.now;
    w.pcs[alex]
        .m()
        .host_chat("rel", "Release", None, &[], Mode::Auto, Some("acme"), now)
        .unwrap();
    w.until("Cy sees the team chat", |w| {
        w.pcs[cy]
            .m()
            .team_chats()
            .iter()
            .any(|c| c["chat_id"] == "rel")
    });
    // Bo is not in the team: no access to ask for.
    assert!(w.pcs[bo].m().request_access("rel", w.now).is_err());
    let now = w.now;
    w.pcs[cy].m().request_access("rel", now).unwrap();
    w.until("Alex sees Cy's request", |w| {
        !w.pcs[alex].m().access_requests().is_empty()
    });
    let ar = w.pcs[alex].m().access_requests();
    assert_eq!(
        (ar[0]["name"].as_str(), ar[0]["team_role"].as_str()),
        (Some("Cy"), Some("technical_staff"))
    );
    assert!(
        !w.pcs[alex]
            .m()
            .pending_joins()
            .iter()
            .any(|j| j["source"] == "chat"),
        "a request for access is not shown as a stranger knocking"
    );
    let rq: u64 = ar[0]["request"].as_str().unwrap().parse().unwrap();
    let now = w.now;
    w.pcs[alex]
        .m()
        .resolve_request("rel", rq, true, now)
        .unwrap();
    w.until("Cy is in the team chat", |w| {
        w.pcs[cy]
            .m()
            .members("rel")
            .is_ok_and(|m| m.iter().any(|p| p["id"] == "cy"))
            && w.pcs[cy].saw("peers://access_resolved", |v| v["accepted"] == true)
    });

    // 9. Bo is removed from the chat: his frames are refused from then on, even signed with his own key.
    let now = w.now;
    w.pcs[alex]
        .m()
        .member_op(
            "c1",
            MemberOp::Remove {
                member_id: "bo".into(),
            },
            now,
        )
        .unwrap();
    w.until("Bo hears he was removed", |w| {
        w.pcs[bo].saw("peer://ended", |v| v["chat_id"] == "c1")
    });
    let bo_id = w.pcs[bo].identity();
    let rogue = net.join(kb);
    let mut rt = Sealed::new(Chan(rogue.channel("c1").unwrap()), bo_id.clone());
    for seq in 1..=40 {
        let _ = rt.send(
            &Route::Peer(ka),
            chat_frame(&bo_id, "c1", seq, "bo", "@claude still here"),
        );
        w.run(1);
        while rt.try_recv().is_some() {}
    }
    w.run(20);
    assert!(
        w.pcs[alex].m().take_runs().is_empty(),
        "a removed member reaches no agent"
    );
    assert!(!messages(&mut w.pcs[alex], "c1")
        .iter()
        .any(|(_, _, t)| t.contains("still here")));
    drop(rt);
    drop(rogue);

    // 10. Nothing secret left Alex's machine: no token, no folder path, no home folder; the project's name and the
    //     chat did (the positive control: the tap reads plaintext).
    let sent = w.pcs[alex].sent();
    assert!(sent.contains("zebra-editor") && sent.contains("please check the zebra parser"));
    // "alex-home-SECRET": the part of the home folder's name before the cut between two pieces (step 6).
    for secret in [TOKEN, "SECRETPATH", "alex-home-SECRET"] {
        assert!(!sent.contains(secret), "{secret} crossed the wire");
    }

    // Connection settings: the default is the most private that still connects friends; a change is stored, a relay
    // that is not https is refused.
    let st = w.pcs[bo].m().peers_status();
    assert_eq!(
        (
            st["relays"].as_str(),
            st["lan_discovery"].as_bool(),
            st["dns_discovery"].as_bool()
        ),
        (Some("public"), Some(false), Some(false))
    );
    let plain = PeersSettings {
        relays: RelaysSetting::Custom(vec!["http://relay.example".into()]),
        ..PeersSettings::default()
    };
    assert!(w.pcs[bo].m().set_settings(plain).is_err());
    let off = PeersSettings {
        relays: RelaysSetting::Off,
        ..PeersSettings::default()
    };
    w.pcs[bo].m().set_settings(off).unwrap();

    // 11. Every machine closes and opens again from its own store.
    let before_alex = messages(&mut w.pcs[alex], "c1");
    let before_bo = messages(&mut w.pcs[bo], "c1");
    assert!(before_bo
        .iter()
        .any(|(_, f, t)| f == "claude" && t.contains("zebra parser")));
    for pc in w.pcs.iter_mut() {
        pc.m = None;
        pc.events.clear();
    }
    w.run(1);
    for pc in w.pcs.iter_mut() {
        pc.open(&net, w.now);
    }
    w.pcs[alex].m().set_home(Some(home.clone()));
    assert!(w.pcs[alex].m().consented() && w.pcs[cy].m().consented());
    assert!(
        w.pcs.iter_mut().all(|pc| pc.m().is_online()),
        "a machine that uses peer chats starts online"
    );
    assert_eq!(w.pcs[alex].key(), ka, "the same machine key from the vault");
    assert_eq!(
        w.pcs[alex].m().list_friends()["friends"][0]["key"],
        json!(kb)
    );
    assert_eq!(w.pcs[bo].m().list_friends()["friends"][0]["key"], json!(ka));
    assert_eq!(messages(&mut w.pcs[alex], "c1"), before_alex);
    assert_eq!(messages(&mut w.pcs[bo], "c1"), before_bo);
    assert_eq!(w.pcs[cy].m().team_current().unwrap()["id"], "acme");
    assert_eq!(w.pcs[bo].m().peers_status()["relays"], "off");
    // Alex's profile was kept and reaches his friend again.
    w.until("Bo has Alex's profile again", |w| {
        w.pcs[bo].m().list_friends()["friends"][0]["profile"]["activity"]
            == "reviewing the zebra parser"
    });
    let roster = w.pcs[alex].m().members("c1").unwrap();
    assert!(
        !roster.iter().any(|m| m["id"] == "bo"),
        "a removed member stays removed"
    );
    // The sessions continue where they were: Cy writes in the team chat, Alex gets it once.
    w.until("Cy reconnects", |w| {
        w.pcs[cy].m().chat_status("rel").unwrap()["link"] == "online"
    });
    let now = w.now;
    w.pcs[cy]
        .m()
        .send("rel", "back after a restart", &[], None, now)
        .unwrap();
    w.until("Alex gets it", |w| {
        messages(&mut w.pcs[alex], "rel")
            .iter()
            .any(|(_, _, t)| t == "back after a restart")
    });
    w.run(20);
    let rel = messages(&mut w.pcs[alex], "rel");
    let mut seqs: Vec<u64> = rel.iter().map(|(h, _, _)| *h).collect();
    seqs.dedup();
    assert_eq!(seqs.len(), rel.len(), "every entry once");
    assert_eq!(
        rel.iter()
            .filter(|(_, _, t)| t == "back after a restart")
            .count(),
        1
    );

    // 12. Alex removes Bo as a friend: nothing ties Bo's machine to Alex's any more, so it is not let in (its
    //     connection closes and every redial is refused), and his profile is forgotten.
    w.until("Bo and Alex are connected (the control)", |w| {
        w.pcs[alex].m().peers_status()["peers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["key"] == json!(kb))
    });
    assert!(w.pcs[alex].m().remove_friend(&kb.to_hex()).unwrap());
    w.run(50);
    assert!(
        !w.pcs[alex].m().peers_status()["peers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["key"] == json!(kb)),
        "a former friend's machine is closed out"
    );
    assert!(w.pcs[alex].m().list_friends()["friends"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(w.pcs[alex].saw("peers://friend", |v| v["key"] == json!(kb)
        && v["added"] == false));
}

fn runner_retry() -> i64 {
    seq_shell::peers::machine::REDEEM_RETRY_MS + 1_000
}

/// A reaction rides the chat's signed log to every machine (`peer_react`, the app's half of
/// `MessageKind::Reaction`, ticket 214): the host's own lands at once, a member's answers the host's
/// receipt; `peer_messages` carries each as a `reaction` item (its target, emoji and on), never an
/// empty message row; a bad emoji or a target that is not a kept message is refused.
#[test]
fn a_reaction_rides_the_log_and_is_served_as_a_reaction_item() {
    let root = Tmp::new("react");
    let net = MemNetwork::new();
    let mut w = World {
        now: T0,
        pcs: vec![Pc::new(&root.0, "Alex"), Pc::new(&root.0, "Bo")],
    };
    let (alex, bo) = (0, 1);
    for pc in w.pcs.iter_mut() {
        pc.open(&net, T0);
        pc.m().acknowledge(T0).unwrap();
    }
    // Friends, then a chat of Alex's that Bo joins.
    let code = w.pcs[alex]
        .m()
        .create_invite("friend", None, false, None, w.now)
        .unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string();
    let now = w.now;
    let (a, rest) = w.pcs.split_at_mut(1);
    rest[0]
        .m()
        .redeem_blocking(&code, true, now, || a[0].pump(now))
        .unwrap();
    w.run(3);
    let req = w.pcs[alex].m().pending_joins()[0]["request"]
        .as_str()
        .unwrap()
        .to_string();
    w.pcs[alex].m().approve_join(&req, true, w.now).unwrap();
    w.until("Bo is a friend", |w| {
        w.pcs[bo].m().list_friends()["friends"]
            .as_array()
            .is_some_and(|f| !f.is_empty())
    });
    let now = w.now;
    w.pcs[alex]
        .m()
        .host_chat("c1", "Docs", None, &[], Mode::Ask, None, now)
        .unwrap();
    let bo_key = w.pcs[bo].key().to_hex();
    w.pcs[alex].m().invite_to_chat("c1", &bo_key, now).unwrap();
    w.until("Bo is invited", |w| {
        w.pcs[bo].saw("peers://invitation", |v| v["chat_id"] == "c1")
    });
    w.pcs[bo]
        .m()
        .accept_invite("c1", true, None, w.now)
        .unwrap();
    w.until("Bo is welcomed", |w| {
        w.pcs[bo]
            .m()
            .members("c1")
            .is_ok_and(|ms| ms.iter().any(|p| p["id"] == "bo"))
    });

    // Bo writes; the host's own reaction lands at once, a member's answers the host's receipt.
    let said_at = w.now;
    w.pcs[bo]
        .m()
        .send("c1", "ship it?", &[], None, said_at)
        .unwrap();
    // Each machine's item carries the time Bo sent it (the envelope's sent_at): a chat's hover time.
    w.until("the line is on both machines with Bo's time", |w| {
        [alex, bo].iter().all(|i| {
            w.pcs[*i].m().messages("c1", 50).unwrap().iter().any(|v| {
                v["kind"] == "message" && v["text"] == "ship it?" && v["at"] == json!(said_at)
            })
        })
    });
    w.until("the line is in the host's log", |w| {
        messages(&mut w.pcs[alex], "c1")
            .iter()
            .any(|(_, _, t)| t == "ship it?")
    });
    let target = messages(&mut w.pcs[alex], "c1")
        .iter()
        .find(|(_, _, t)| t == "ship it?")
        .unwrap()
        .0;
    let r = w.pcs[alex]
        .m()
        .react("c1", target, "\u{1F44D}", true, w.now)
        .unwrap();
    assert!(
        r["host_seq"].as_u64().is_some(),
        "the host's own reaction lands at once: {r}"
    );
    let r = w.pcs[bo]
        .m()
        .react("c1", target, "\u{1F525}", true, w.now)
        .unwrap();
    let seq = r["seq"]
        .as_u64()
        .unwrap_or_else(|| panic!("a member's reaction waits on the host: {r}"));
    w.until("the host receipts Bo's reaction", |w| {
        w.pcs[bo].saw("peer://receipt", |v| {
            v["of"] == json!(seq) && v["state"]["state"] == "stored"
        })
    });
    // Every machine's peer_messages carries both as reaction items, in log order, never a text row.
    w.until("the reaction items are on both machines", |w| {
        [alex, bo].iter().all(|i| {
            let items = w.pcs[*i].m().messages("c1", 50).unwrap();
            items.iter().any(|v| {
                v["kind"] == "reaction"
                    && v["from"] == "alex"
                    && v["target"] == json!(target)
                    && v["emoji"] == "\u{1F44D}"
                    && v["on"] == json!(true)
            }) && items.iter().any(|v| {
                v["kind"] == "reaction"
                    && v["from"] == "bo"
                    && v["target"] == json!(target)
                    && v["emoji"] == "\u{1F525}"
            })
        })
    });
    assert!(
        !messages(&mut w.pcs[bo], "c1")
            .iter()
            .any(|(_, _, t)| t.is_empty()),
        "a reaction is never an empty message row"
    );
    // Alex takes his back; a word where an emoji goes, and a target that is not a kept message, are refused.
    w.pcs[alex]
        .m()
        .react("c1", target, "\u{1F44D}", false, w.now)
        .unwrap();
    let e = w.pcs[bo]
        .m()
        .react("c1", target, "looks good", true, w.now)
        .unwrap_err();
    assert!(e.contains("bad_reaction"), "{e}");
    let e = w.pcs[bo]
        .m()
        .react("c1", target + 500, "\u{1F44D}", true, w.now)
        .unwrap_err();
    assert!(e.contains("bad_reaction"), "{e}");
    w.until("the removal reaches Bo", |w| {
        w.pcs[bo]
            .m()
            .messages("c1", 50)
            .unwrap()
            .iter()
            .any(|v| v["kind"] == "reaction" && v["from"] == "alex" && v["on"] == json!(false))
    });
}

#[test]
fn a_person_shares_a_file_and_every_machine_sees_and_replays_it() {
    let root = Tmp::new("share");
    let net = MemNetwork::new();
    let mut w = World {
        now: T0,
        pcs: vec![Pc::new(&root.0, "Alex"), Pc::new(&root.0, "Bo")],
    };
    for pc in w.pcs.iter_mut() {
        pc.open(&net, T0);
        pc.m().acknowledge(T0).unwrap();
    }
    let (alex, bo) = (0, 1);
    let made = w.pcs[alex]
        .m()
        .create_invite("friend", None, false, None, w.now)
        .unwrap();
    let code = made["code"].as_str().unwrap().to_string();
    let now = w.now;
    let (a, rest) = w.pcs.split_at_mut(1);
    rest[0]
        .m()
        .redeem_blocking(&code, true, now, || a[0].pump(now))
        .unwrap();
    w.run(3);
    let req = w.pcs[alex].m().pending_joins()[0]["request"]
        .as_str()
        .unwrap()
        .to_string();
    w.pcs[alex].m().approve_join(&req, true, w.now).unwrap();
    w.until("Bo is a friend", |w| {
        w.pcs[bo].m().list_friends()["friends"]
            .as_array()
            .is_some_and(|f| !f.is_empty())
    });
    let now = w.now;
    w.pcs[alex]
        .m()
        .host_chat("c1", "Docs", None, &[], Mode::Ask, None, now)
        .unwrap();
    let bo_key = w.pcs[bo].key().to_hex();
    w.pcs[alex].m().invite_to_chat("c1", &bo_key, now).unwrap();
    w.until("Bo is invited", |w| {
        w.pcs[bo].saw("peers://invitation", |v| v["chat_id"] == "c1")
    });
    w.pcs[bo]
        .m()
        .accept_invite("c1", true, None, w.now)
        .unwrap();
    w.until("Bo is welcomed", |w| {
        w.pcs[bo]
            .m()
            .members("c1")
            .is_ok_and(|ms| ms.iter().any(|p| p["id"] == "bo"))
    });

    // Bo picks a file: the signed announcement lands in the log on both machines.
    let picked = root.0.join("picked");
    std::fs::create_dir_all(&picked).unwrap();
    let file = picked.join("report.txt");
    let bytes = b"the whole report\nsecond line\n".to_vec();
    std::fs::write(&file, &bytes).unwrap();
    let v = w.pcs[bo].m().share_file("c1", &file, w.now).unwrap();
    let seq = v["seq"]
        .as_u64()
        .unwrap_or_else(|| panic!("a member's share waits on the host: {v}"));
    w.until("the host receipts the announcement", |w| {
        w.pcs[bo].saw("peer://receipt", |v| {
            v["of"] == json!(seq) && v["state"]["state"] == "stored"
        })
    });
    w.until("the artifact is in both histories", |w| {
        [alex, bo].iter().all(|i| {
            w.pcs[*i]
                .m()
                .messages("c1", 50)
                .unwrap()
                .iter()
                .any(|m| m["kind"] == "artifact" && m["name"] == "report.txt")
        })
    });
    let hash = w.pcs[alex]
        .m()
        .messages("c1", 50)
        .unwrap()
        .iter()
        .find(|m| m["kind"] == "artifact")
        .unwrap()["hash"]
        .as_str()
        .unwrap()
        .to_string();

    // Alex asks for it: the pull finishes while the machines talk, then saving is all that is left.
    let files = root.0.join("alex-files");
    w.pcs[alex].m().set_attachments(Some(files.clone()));
    let mut saved = None;
    w.until("the file is whole on Alex's machine", |w| {
        saved = w.pcs[alex]
            .m()
            .fetch_file("c1", &hash, w.now)
            .ok()
            .and_then(|v| v["path"].as_str().map(PathBuf::from));
        saved.is_some()
    });
    let saved = saved.unwrap();
    assert_eq!(std::fs::read(&saved).unwrap(), bytes);
    assert!(saved.starts_with(&files));

    // Bo's machine closes and opens again: the kept entry replays from his store, and the host — which kept the
    // pulled file — still serves it back to him.
    w.pcs[bo].m = None;
    w.pcs[bo].open(&net, w.now);
    w.until("Bo is back online", |w| {
        w.pcs[bo]
            .m()
            .chat_status("c1")
            .is_ok_and(|v| v["link"] == "online")
    });
    for i in [alex, bo] {
        assert!(
            w.pcs[i]
                .m()
                .messages("c1", 50)
                .unwrap()
                .iter()
                .any(|m| m["kind"] == "artifact"
                    && m["name"] == "report.txt"
                    && m["hash"] == json!(hash)),
            "machine {i} replays it"
        );
    }
    let bo_files = root.0.join("bo-files");
    w.pcs[bo].m().set_attachments(Some(bo_files.clone()));
    let mut saved = None;
    let mut last = String::new();
    for _ in 0..1500 {
        match w.pcs[bo].m().fetch_file("c1", &hash, w.now) {
            Ok(v) if v["path"].is_string() => {
                saved = v["path"].as_str().map(PathBuf::from);
                break;
            }
            r => last = format!("{r:?}"),
        }
        w.run(1);
    }
    let saved = saved.unwrap_or_else(|| panic!("fetch on Bo after reopen: {last}"));
    assert_eq!(std::fs::read(&saved).unwrap(), bytes);
    assert!(saved.starts_with(&bo_files));

    // Refusals happen before a byte moves: a type the chat does not take, and a file over the cap.
    let exe = picked.join("run.exe");
    std::fs::write(&exe, b"MZ").unwrap();
    assert!(w.pcs[bo].m().share_file("c1", &exe, w.now).is_err());
    let big = picked.join("big.png");
    std::fs::write(&big, vec![0u8; seq_peer::blob::MAX_BLOB as usize + 1]).unwrap();
    assert!(w.pcs[bo].m().share_file("c1", &big, w.now).is_err());
    w.run(5);
    assert_eq!(
        w.pcs[alex]
            .m()
            .messages("c1", 50)
            .unwrap()
            .iter()
            .filter(|m| m["kind"] == "artifact")
            .count(),
        1,
        "nothing else was announced"
    );
}

/// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
/// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
/// A Pilot as its owner's store holds it, with every other field at its default.
fn pilot(name: &str, role: &str) -> sequence_core::teammates::Teammate {
    serde_json::from_value(
        json!({ "id": name.to_lowercase(), "name": name, "role": role,
        "agent": "claude", "color": "#3366FF" }),
    )
    .unwrap()
}

/// docs/plans/PLAN-system-design.md slice 1: two people with no account, a Pilot each (the same name on purpose), a
/// friend code, one chat. Each Pilot is on the roster with its owner's card, a call to it runs on its owner's machine
/// as that Pilot and never as the caller's own Pilot of the same name, and a Pilot its owner keeps personal is not run
/// for anyone else.
#[test]
fn a_friends_pilot_is_on_the_roster_and_a_call_runs_as_that_pilot_on_its_owners_machine() {
    let root = Tmp::new("pilots");
    let net = MemNetwork::new();
    let mut w = World {
        now: T0,
        pcs: vec![Pc::new(&root.0, "Alex"), Pc::new(&root.0, "Bo")],
    };
    for pc in w.pcs.iter_mut() {
        pc.open(&net, T0);
        pc.m().acknowledge(T0).unwrap();
        pc.m().set_runner(true);
    }
    let (alex, bo) = (0, 1);
    let made = w.pcs[alex]
        .m()
        .create_invite("friend", None, false, None, w.now)
        .unwrap();
    let code = made["code"].as_str().unwrap().to_string();
    let now = w.now;
    let (a, rest) = w.pcs.split_at_mut(1);
    rest[0]
        .m()
        .redeem_blocking(&code, true, now, || a[0].pump(now))
        .unwrap();
    w.run(3);
    let req = w.pcs[alex].m().pending_joins()[0]["request"]
        .as_str()
        .unwrap()
        .to_string();
    w.pcs[alex].m().approve_join(&req, true, w.now).unwrap();
    w.until("Bo is a friend", |w| {
        w.pcs[bo].m().list_friends()["friends"]
            .as_array()
            .is_some_and(|f| !f.is_empty())
    });
    let folders: Vec<PathBuf> = ["alex-work", "bo-work"]
        .iter()
        .map(|d| root.0.join(d))
        .collect();
    for f in &folders {
        std::fs::create_dir_all(f).unwrap();
    }
    let now = w.now;
    w.pcs[alex]
        .m()
        .host_chat(
            "c1",
            "Docs",
            Some(folders[alex].clone()),
            &[],
            Mode::Ask,
            None,
            now,
        )
        .unwrap();
    let bo_key = w.pcs[bo].key().to_hex();
    w.pcs[alex].m().invite_to_chat("c1", &bo_key, now).unwrap();
    w.until("Bo is invited", |w| {
        w.pcs[bo].saw("peers://invitation", |v| v["chat_id"] == "c1")
    });
    let now = w.now;
    w.pcs[bo]
        .m()
        .accept_invite("c1", true, Some(folders[bo].clone()), now)
        .unwrap();
    w.until("Bo is welcomed", |w| {
        w.pcs[bo]
            .m()
            .members("c1")
            .is_ok_and(|ms| ms.iter().any(|p| p["id"] == "bo"))
    });

    // Each shares their own Juniper.
    let now = w.now;
    w.pcs[alex]
        .m()
        .share_pilot("c1", &pilot("Juniper", "Planner"), now)
        .unwrap();
    w.pcs[bo]
        .m()
        .share_pilot("c1", &pilot("Juniper", "Reviewer"), now)
        .unwrap();
    w.until("both cards are on both rosters", |w| {
        [alex, bo].iter().all(|i| {
            let ms = w.pcs[*i].m().members("c1").unwrap();
            [
                ("juniper-alex", "alex", "Planner"),
                ("juniper-bo", "bo", "Reviewer"),
            ]
            .iter()
            .all(|(id, owner, role)| {
                ms.iter().any(|m| {
                    m["id"] == *id
                        && m["name"] == "Juniper"
                        && m["billed_to"] == *owner
                        && m["pilot"]
                            == json!({ "id": "juniper", "role": role, "color": "#3366FF" })
                })
            })
        })
    });

    // Alex calls Bo's Juniper: it runs on Bo's machine as Bo's Pilot; Alex's own Juniper is not involved.
    let call = |w: &mut World, from: usize, to: usize, agent: &str| -> RunRequest {
        let now = w.now;
        w.pcs[from]
            .m()
            .send(
                "c1",
                &format!("@{agent} take a look"),
                &[agent.into()],
                None,
                now,
            )
            .unwrap();
        let mut got = None;
        w.until(&format!("the call to {agent} reaches its owner"), |w| {
            got = w.pcs[to].m().take_runs().into_iter().next();
            got.is_some()
        });
        assert!(
            w.pcs[from].m().take_runs().is_empty(),
            "the caller's own Pilot of the same name never runs"
        );
        got.unwrap()
    };
    let breq = call(&mut w, alex, bo, "juniper-bo");
    assert_eq!(
        (
            breq.pilot.as_deref(),
            breq.provider.as_str(),
            breq.prompt.billed_to.as_str()
        ),
        (Some("juniper"), "claude", "bo")
    );
    assert_eq!(breq.project.as_deref(), Some(folders[bo].as_path()));
    let plan = runner::plan(&breq, None).unwrap();
    assert_eq!(
        plan.teammate.as_deref(),
        Some("juniper"),
        "the run is the Pilot's turn"
    );
    // While it runs, Bo's Juniper hands work to Alex's Juniper (the `team` tool's handoff). The chat's host orders it
    // and it runs once, on Alex's machine, one hop on, under both people whose prompts led to it. It cannot hand
    // work to itself, to a person or to someone who is not here.
    let hand = |to: &str| seq_mcp::TeamArgs {
        action: "handoff".into(),
        to: Some(to.into()),
        body: Some("Check the numbers in the plan".into()),
        ..seq_mcp::TeamArgs::default()
    };
    w.pcs[bo]
        .m()
        .set_thread_for("c1", "juniper-bo", 42)
        .unwrap();
    let now = w.now;
    let roster = seq_mcp::TeamArgs {
        action: "who".into(),
        ..Default::default()
    };
    let (who, _) = w.pcs[bo].m().team_call(42, &roster, now).unwrap();
    let planner = who["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["owner"] == "alex" && a["role"] == "Planner")
        .unwrap();
    assert_eq!(planner["name"], "Juniper");
    let recipient = planner["id"].as_str().unwrap();
    assert_eq!(recipient, "juniper-alex");
    for to in ["juniper-bo", "alex", "nobody", "Juniper", "juniper", "42"] {
        let no = w.pcs[bo].m().team_call(42, &hand(to), now);
        assert_eq!(
            no.unwrap_err(),
            "hand work to another agent of this chat: who lists them",
            "{to}"
        );
    }
    let (_, wait) = w.pcs[bo].m().team_call(42, &hand(recipient), now).unwrap();
    let mut wait = wait.expect("a member's handoff waits for the host");
    let mut got = vec![];
    w.until("the handoff reaches Alex's Juniper", |w| {
        got.extend(w.pcs[alex].m().take_runs());
        !got.is_empty()
    });
    w.run(50);
    got.extend(w.pcs[alex].m().take_runs());
    assert_eq!(got.len(), 1, "it runs once");
    assert_eq!(wait.try_recv().unwrap(), Ok(()));
    assert!(
        w.pcs[bo].m().take_runs().is_empty(),
        "and not on Bo's machine"
    );
    let p = &got[0].prompt;
    assert_eq!(
        (
            p.agent.as_str(),
            p.from.as_str(),
            p.hops,
            p.chain.as_slice(),
            p.billed_to.as_str()
        ),
        (
            "juniper-alex",
            "juniper-bo",
            1,
            &["alex".to_string(), "bo".to_string()][..],
            "alex"
        )
    );
    assert!(
        p.text.contains("Check the numbers in the plan"),
        "{}",
        p.text
    );
    // Alex's Juniper, running on the host, hands it back: ordered at once, it runs on Bo's machine two hops on.
    w.pcs[alex]
        .m()
        .set_thread_for("c1", "juniper-alex", 41)
        .unwrap();
    let now = w.now;
    let (ok, wait) = w.pcs[alex]
        .m()
        .team_call(41, &hand("juniper-bo"), now)
        .unwrap();
    assert!(ok["ok"] == true && wait.is_none());
    let mut back = None;
    w.until("the handoff reaches Bo's Juniper", |w| {
        back = w.pcs[bo].m().take_runs().into_iter().next();
        back.is_some()
    });
    let back = back.unwrap();
    assert_eq!(
        (back.prompt.from.as_str(), back.prompt.hops),
        ("juniper-alex", 2)
    );
    for (pc, run) in [(alex, &got[0].run), (bo, &back.run)] {
        finish_successfully(&mut w, pc, "c1", run);
    }
    let now = w.now;
    let late = w.pcs[alex].m().team_call(41, &hand("juniper-bo"), now);
    assert_eq!(late.unwrap_err(), "a handoff needs your turn to be running");
    finish_successfully(&mut w, bo, "c1", &breq.run);

    // And the other way round.
    let areq = call(&mut w, bo, alex, "juniper-alex");
    assert_eq!(
        (areq.pilot.as_deref(), areq.prompt.billed_to.as_str()),
        (Some("juniper"), "alex")
    );
    finish_successfully(&mut w, alex, "c1", &areq.run);

    // Bo's machine posts what its run did. Alex, who asked, has it under Bo's name with the same fingerprint, on the
    // page and in the chat's stored history; a receipt Alex's machine posts for Bo's Pilot is not one.
    let did = sequence_core::receipt::Receipt {
        tool_calls: [("Wrote".to_string(), 1)].into(),
        files_written: vec!["notes.md".into()],
        asked_by: Some("alex".into()),
        ..Default::default()
    };
    let (now, done) = (w.now, PeerOutcomeKind::Finished);
    let _ = w.pcs[alex].m().post_run_receipt(
        "c1",
        &breq.run,
        "juniper-bo",
        done.clone(),
        Default::default(),
        now,
    );
    w.pcs[bo]
        .m()
        .post_run_receipt("c1", &breq.run, "juniper-bo", done, did.clone(), now)
        .unwrap();
    w.run(30);
    let stored = |pc: &mut Pc| -> Vec<Value> {
        let all = pc.m().messages("c1", 200).unwrap();
        (all.into_iter().filter(|v| v["kind"] == "run_receipt")).collect()
    };
    let (at_alex, at_bo) = (stored(&mut w.pcs[alex]), stored(&mut w.pcs[bo]));
    assert_eq!(at_alex.len(), 1, "only the runner's own: {at_alex:?}");
    assert_eq!(at_alex, at_bo, "the same record on both machines");
    let r = &at_alex[0];
    assert_eq!(
        (&r["run"], &r["agent"], &r["by"], &r["outcome"]),
        (
            &json!(breq.run),
            &json!("juniper-bo"),
            &json!("bo"),
            &json!("finished")
        )
    );
    assert_eq!(r["receipt"], serde_json::to_value(&did).unwrap());
    assert_eq!(r["digest"].as_str().map(str::len), Some(64));
    for pc in [alex, bo] {
        assert!(w.pcs[pc].saw("peer://run_receipt", |v| {
            v["chat_id"] == "c1" && v["digest"] == r["digest"] && v["by"] == "bo"
        }));
    }

    // The chat's task board: Alex adds a task, Bo takes it for his Pilot, and both machines show the same board. Alex
    // cannot take a task for Bo's Pilot, and is told so in plain words.
    use seq_peer::board::BoardOp;
    let now = w.now;
    let task = BoardOp::Add {
        id: "t1".into(),
        title: "Review the plan".into(),
        blocked_by: vec![],
    };
    let take = BoardOp::Claim {
        id: "t1".into(),
        agent: Some("juniper-bo".into()),
    };
    w.pcs[alex].m().board_op("c1", task, now).unwrap();
    let no = w.pcs[alex].m().board_op("c1", take.clone(), now);
    assert_eq!(
        no.unwrap_err(),
        "Only the one who holds a task releases or finishes it, for their own agents."
    );
    w.run(20);
    let now = w.now;
    w.pcs[bo].m().board_op("c1", take, now).unwrap();
    w.run(30);
    let (at_alex, at_bo) = (
        w.pcs[alex].m().board("c1").unwrap(),
        w.pcs[bo].m().board("c1").unwrap(),
    );
    assert_eq!(at_alex, at_bo);
    assert_eq!(
        (
            &at_alex[0]["id"],
            &at_alex[0]["by"],
            &at_alex[0]["claim"]["person"],
            &at_alex[0]["claim"]["agent"]
        ),
        (
            &json!("t1"),
            &json!("alex"),
            &json!("bo"),
            &json!("juniper-bo")
        )
    );
    for pc in [alex, bo] {
        assert!(w.pcs[pc].saw("peer://board", |v| {
            v["chat_id"] == "c1" && v["by"] == "bo" && v["op"]["op"] == "claim"
        }));
    }

    // An agent reads and changes the board from its own turn (the `team` tool): the turn's store thread names the
    // chat and the agent, and a thread that is no chat agent's is refused.
    let team = |action: &str, id: Option<&str>| seq_mcp::TeamArgs {
        action: action.into(),
        id: id.map(String::from),
        title: Some("Write the tests".into()),
        ..seq_mcp::TeamArgs::default()
    };
    w.pcs[alex]
        .m()
        .set_thread_for("c1", "juniper-alex", 41)
        .unwrap();
    w.pcs[bo]
        .m()
        .set_thread_for("c1", "juniper-bo", 42)
        .unwrap();
    let now = w.now;
    let (who, _) = w.pcs[bo]
        .m()
        .team_call(42, &team("who", None), now)
        .unwrap();
    assert_eq!(
        who,
        json!({ "you": "juniper-bo",
            "people": [{ "id": "alex", "name": "Alex", "online": true }, { "id": "bo", "name": "Bo", "online": true }],
            "agents": [{ "id": "juniper-alex", "name": "Juniper", "owner": "alex", "role": "Planner" },
                { "id": "juniper-bo", "name": "Juniper", "owner": "bo", "role": "Reviewer" }] })
    );
    let stray = w.pcs[bo].m().team_call(7, &team("board", None), now);
    assert_eq!(stray.unwrap_err(), seq_mcp::TEAM_REFUSED);
    // On the host the answer is at once: Bo's Pilot holds t1. Alex's Pilot adds t2 and takes that.
    let taken = "Someone else holds that task.";
    let no = w.pcs[alex]
        .m()
        .team_call(41, &team("claim", Some("t1")), now);
    assert_eq!(no.unwrap_err(), taken);
    for action in ["add", "claim"] {
        let (ok, wait) = w.pcs[alex]
            .m()
            .team_call(41, &team(action, Some("t2")), now)
            .unwrap();
        assert!(ok["ok"] == true && wait.is_none(), "{action}");
    }
    w.run(20);
    // On a member's machine the call waits for the host's answer: a no for t2, a yes for finishing its own t1.
    let now = w.now;
    let (_, wait) = w.pcs[bo]
        .m()
        .team_call(42, &team("claim", Some("t2")), now)
        .unwrap();
    let mut refused = wait.expect("a member's change waits for the host");
    assert!(
        refused.try_recv().is_err(),
        "answered before the host saw it"
    );
    let (_, wait) = w.pcs[bo]
        .m()
        .team_call(42, &team("done", Some("t1")), now)
        .unwrap();
    let mut done = wait.expect("a member's change waits for the host");
    w.run(30);
    assert_eq!(refused.try_recv().unwrap(), Err(taken.to_string()));
    assert_eq!(done.try_recv().unwrap(), Ok(()));
    let (at_alex, _) = w.pcs[alex]
        .m()
        .team_call(41, &team("board", None), now)
        .unwrap();
    assert_eq!(at_alex, w.pcs[bo].m().board("c1").unwrap());
    assert_eq!(
        (
            &at_alex[0]["done"],
            &at_alex[1]["claim"]["agent"],
            &at_alex[1]["done"]
        ),
        (&json!(true), &json!("juniper-alex"), &json!(false))
    );
    // An agent lets go of or finishes only a task it holds itself: one its person took stays that person's.
    let now = w.now;
    let own = |id: &str, agent: Option<&str>| BoardOp::Claim {
        id: id.into(),
        agent: agent.map(String::from),
    };
    w.pcs[alex]
        .m()
        .board_op("c1", BoardOp::Release { id: "t2".into() }, now)
        .unwrap();
    w.pcs[alex]
        .m()
        .board_op("c1", own("t2", None), now)
        .unwrap();
    for action in ["release", "done"] {
        let no = w.pcs[alex]
            .m()
            .team_call(41, &team(action, Some("t2")), now);
        assert_eq!(
            no.unwrap_err(),
            "you do not hold this task: claim it first",
            "{action}"
        );
    }
    let t2 = w.pcs[alex].m().board("c1").unwrap()[1].clone();
    assert_eq!(
        (
            &t2["claim"]["person"],
            t2["claim"].get("agent"),
            &t2["done"]
        ),
        (&json!("alex"), None, &json!(false))
    );

    // Bo keeps his Juniper personal: Alex's next call runs nothing, on either machine.
    let now = w.now;
    w.pcs[bo]
        .m()
        .member_op(
            "c1",
            MemberOp::SetGrant {
                member_id: "juniper-bo".into(),
                grant: Some(sequence_core::group::BotGrant::Owner),
            },
            now,
        )
        .unwrap();
    w.run(20);
    let now = w.now;
    let _ = w.pcs[alex].m().send(
        "c1",
        "@juniper-bo once more",
        &["juniper-bo".into()],
        None,
        now,
    );
    w.run(50);
    assert!(
        w.pcs[bo].m().take_runs().is_empty() && w.pcs[alex].m().take_runs().is_empty(),
        "a personal Pilot is not run for a friend"
    );
}

/// Alex and Bo, friends, with a chat `c1` ("Docs") that Alex hosts and Bo is not in.
fn friends_and_a_chat(root: &Tmp) -> World {
    let mut w = friends(root, &MemNetwork::new());
    let now = w.now;
    w.pcs[0]
        .m()
        .host_chat("c1", "Docs", None, &[], Mode::Ask, None, now)
        .unwrap();
    w
}

/// Alex and Bo, friends on `net`.
fn friends(root: &Tmp, net: &MemNetwork) -> World {
    friends_at(root, net, T0)
}

fn friends_at(root: &Tmp, net: &MemNetwork, t0: i64) -> World {
    let mut w = World {
        now: t0,
        pcs: vec![Pc::new(&root.0, "Alex"), Pc::new(&root.0, "Bo")],
    };
    let (alex, bo) = (0, 1);
    for pc in w.pcs.iter_mut() {
        pc.open(net, t0);
        pc.m().acknowledge(t0).unwrap();
    }
    let code = w.pcs[alex]
        .m()
        .create_invite("friend", None, false, None, w.now)
        .unwrap()["code"]
        .as_str()
        .unwrap()
        .to_string();
    let now = w.now;
    let (a, rest) = w.pcs.split_at_mut(1);
    rest[0]
        .m()
        .redeem_blocking(&code, true, now, || a[0].pump(now))
        .unwrap();
    w.run(3);
    let req = w.pcs[alex].m().pending_joins()[0]["request"]
        .as_str()
        .unwrap()
        .to_string();
    w.pcs[alex].m().approve_join(&req, true, w.now).unwrap();
    w.until("Bo is a friend", |w| {
        w.pcs[bo].m().list_friends()["friends"]
            .as_array()
            .is_some_and(|f| !f.is_empty())
    });
    w
}

fn invited_names(w: &mut World, pc: usize) -> Vec<String> {
    let now = w.now;
    w.pcs[pc]
        .m()
        .invited("c1", now)
        .unwrap()
        .iter()
        .map(|v| v["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

fn in_chat(w: &mut World, pc: usize, id: &str) -> bool {
    w.pcs[pc]
        .m()
        .members("c1")
        .is_ok_and(|ms| ms.iter().any(|p| p["id"] == id))
}

/// The host lists who is invited and not in yet; taking the invitation back empties the list; inviting again and
/// their yes makes them a member and the list is empty again.
#[test]
fn the_host_lists_an_invited_friend_until_they_are_in_and_can_take_it_back() {
    let root = Tmp::new("invited");
    let mut w = friends_and_a_chat(&root);
    let (alex, bo) = (0, 1);
    let bo_key = w.pcs[bo].key().to_hex();
    assert!(
        invited_names(&mut w, alex).is_empty(),
        "nobody is invited yet"
    );

    let now = w.now;
    w.pcs[alex].m().invite_to_chat("c1", &bo_key, now).unwrap();
    assert_eq!(invited_names(&mut w, alex), ["Bo"]);
    assert!(!in_chat(&mut w, alex, "bo"), "invited is not a member");
    let now = w.now;
    let row = w.pcs[alex].m().invited("c1", now).unwrap().remove(0);
    assert_eq!(
        row["key"],
        bo_key.as_str(),
        "the row names the key Cancel takes"
    );
    assert!(row["expires_at"].as_i64().unwrap() > now);
    assert!(
        w.pcs[alex]
            .m()
            .invited("c1", row["expires_at"].as_i64().unwrap())
            .unwrap()
            .is_empty(),
        "a lapsed invitation is not listed"
    );

    assert!(w.pcs[alex].m().cancel_invite("c1", &bo_key).unwrap());
    assert!(invited_names(&mut w, alex).is_empty());
    assert!(
        !w.pcs[alex].m().cancel_invite("c1", &bo_key).unwrap(),
        "nothing is left to take back"
    );
    assert!(w.pcs[alex].m().cancel_invite("nope", &bo_key).is_err());

    let now = w.now;
    w.pcs[alex].m().invite_to_chat("c1", &bo_key, now).unwrap();
    assert_eq!(invited_names(&mut w, alex), ["Bo"]);
    w.until("Bo is invited", |w| {
        w.pcs[bo].saw("peers://invitation", |v| v["chat_id"] == "c1")
    });
    let now = w.now;
    w.pcs[bo].m().accept_invite("c1", true, None, now).unwrap();
    w.until("Bo is in", |w| in_chat(w, alex, "bo"));
    assert!(
        invited_names(&mut w, alex).is_empty(),
        "in, so no longer invited"
    );
    assert!(
        invited_names(&mut w, bo).is_empty(),
        "a member's machine lists none"
    );
    assert!(
        w.pcs[bo].m().cancel_invite("c1", &bo_key).is_err(),
        "only the host takes one back"
    );
}

/// A yes that arrives after the invitation was taken back does not make them a member.
#[test]
fn a_yes_after_the_invitation_was_taken_back_is_not_let_in() {
    let root = Tmp::new("invited-late");
    let mut w = friends_and_a_chat(&root);
    let (alex, bo) = (0, 1);
    let bo_key = w.pcs[bo].key().to_hex();
    let now = w.now;
    w.pcs[alex].m().invite_to_chat("c1", &bo_key, now).unwrap();
    w.until("Bo is invited", |w| {
        w.pcs[bo].saw("peers://invitation", |v| v["chat_id"] == "c1")
    });
    assert!(w.pcs[alex].m().cancel_invite("c1", &bo_key).unwrap());
    let now = w.now;
    w.pcs[bo].m().accept_invite("c1", true, None, now).unwrap();
    w.run(200);
    assert!(!in_chat(&mut w, alex, "bo"), "the late yes is not a member");
}

const ALEX_BOX: &str = "https://alex-box.test";
const BO_BOX: &str = "https://bo-box.test";

/// Each of them turns on a mailbox of their own (`peers::mailbox`, a fake of the Worker in `deploy/mailbox`), and each
/// friend learns the other's address from the signed profile.
fn with_mailboxes(w: &mut World, post: &MemPost) {
    for (pc, url) in [(0, ALEX_BOX), (1, BO_BOX)] {
        w.pcs[pc].m().set_mailboxes(Box::new(post.client()));
        let now = w.now;
        let v = w.pcs[pc].m().set_mailbox(Some(url), now).unwrap();
        assert_eq!(v["state"], "checking");
    }
    w.until("both mailboxes are on", |w| {
        w.pcs
            .iter_mut()
            .all(|pc| pc.m().mailbox_view()["state"] == "on")
    });
    w.run(25);
}

/// `host` hosts `chat` and `member` is in it.
fn chat_of(w: &mut World, host: usize, member: usize, chat: &'static str) {
    let now = w.now;
    w.pcs[host]
        .m()
        .host_chat(chat, "Plans", None, &[], Mode::Ask, None, now)
        .unwrap();
    let key = w.pcs[member].key().to_hex();
    w.pcs[host].m().invite_to_chat(chat, &key, now).unwrap();
    w.until("invited", |w| {
        w.pcs[member].saw("peers://invitation", |v| v["chat_id"] == chat)
    });
    let now = w.now;
    w.pcs[member]
        .m()
        .accept_invite(chat, true, None, now)
        .unwrap();
    w.until("in the chat", |w| {
        w.pcs[member].m().chat_status(chat).unwrap()["link"] == "online"
    });
}

/// A computer starts again from its store, with its mailbox client.
fn start(w: &mut World, pc: usize, net: &MemNetwork, post: &MemPost) {
    let now = w.now;
    w.pcs[pc].events.clear();
    w.pcs[pc].open(net, now);
    w.pcs[pc].m().set_mailboxes(Box::new(post.client()));
}

fn times_shown(w: &mut World, pc: usize, chat: &str, text: &str) -> usize {
    messages(&mut w.pcs[pc], chat)
        .iter()
        .filter(|m| m.2 == text)
        .count()
}

fn saw_mail(w: &World, pc: usize, state: &str, of: (&str, u64)) -> bool {
    w.pcs[pc].saw("peer://mailbox", |v| {
        v["state"] == state && v[of.0] == of.1 && v["to"] == "Bo"
    })
}

/// The brief's case: Alex writes in the chat Bo hosts while Bo's computer is off, and then Alex's turns off too.
/// Bo's computer starts and takes the message from Bo's own mailbox, shown once; Alex's outbox clears on Alex's next
/// start, from Bo's receipt.
#[test]
fn a_message_for_a_computer_that_is_off_waits_in_its_mailbox_and_shows_once() {
    let root = Tmp::new("mailbox-off");
    let (net, post) = (MemNetwork::new(), MemPost::default());
    let mut w = friends(&root, &net);
    let (alex, bo) = (0, 1);
    let bo_key = w.pcs[bo].key();
    with_mailboxes(&mut w, &post);
    chat_of(&mut w, bo, alex, "c1");

    w.pcs[bo].m = None;
    let now = w.now;
    let seq = w.pcs[alex]
        .m()
        .send("c1", "see you at nine", &[], None, now)
        .unwrap()["seq"]
        .as_u64()
        .unwrap();
    w.until("Waiting for Bo", |w| {
        saw_mail(w, alex, "waiting", ("of", seq))
    });
    assert!(
        w.now - now >= seq_shell::peers::mailbox::MAIL_AFTER_MS,
        "a direct send gets its window first"
    );
    w.until("Kept for Bo", |w| saw_mail(w, alex, "kept", ("of", seq)));
    assert_eq!(post.kept(BO_BOX, &bo_key), 1);
    assert_eq!(
        post.kept(ALEX_BOX, &bo_key),
        0,
        "only Bo's own mailbox keeps Bo's mail"
    );

    w.pcs[alex].m = None;
    w.run(5);
    start(&mut w, bo, &net, &post);
    w.until("Bo has it", |w| {
        times_shown(w, bo, "c1", "see you at nine") > 0
    });
    w.run(50);
    assert_eq!(times_shown(&mut w, bo, "c1", "see you at nine"), 1);
    assert_eq!(post.kept(BO_BOX, &bo_key), 0, "taken, then deleted");

    start(&mut w, alex, &net, &post);
    w.until("Alex's outbox cleared", |w| {
        w.pcs[alex].saw("peer://receipt", |v| v["chat_id"] == "c1" && v["of"] == seq)
    });
    w.run(50);
    assert_eq!(
        times_shown(&mut w, bo, "c1", "see you at nine"),
        1,
        "the resend is the same frame: never twice"
    );
    assert_eq!(times_shown(&mut w, alex, "c1", "see you at nine"), 1);
}

/// The other way: Alex hosts, and Bo's computer is off. Alex's message waits, then is kept in Bo's mailbox; Bo's
/// computer starts while Alex's is on, takes it from the mailbox and over the link alike, shows it once, and Alex's
/// tag goes once Bo has it.
#[test]
fn what_a_host_owes_a_computer_that_is_off_is_kept_in_its_mailbox_and_read_once() {
    let root = Tmp::new("mailbox-host");
    let (net, post) = (MemNetwork::new(), MemPost::default());
    let mut w = friends(&root, &net);
    let (alex, bo) = (0, 1);
    let bo_key = w.pcs[bo].key();
    with_mailboxes(&mut w, &post);
    chat_of(&mut w, alex, bo, "c2");

    w.pcs[bo].m = None;
    let now = w.now;
    let at = w.pcs[alex]
        .m()
        .send("c2", "the plan is in", &[], None, now)
        .unwrap()["host_seq"]
        .as_u64()
        .unwrap();
    w.until("Kept for Bo", |w| {
        saw_mail(w, alex, "kept", ("host_seq", at))
    });
    assert!(saw_mail(&w, alex, "waiting", ("host_seq", at)));
    assert_eq!(post.kept(BO_BOX, &bo_key), 1);
    assert!(!saw_mail(&w, alex, "read", ("host_seq", at)));

    start(&mut w, bo, &net, &post);
    w.until("Bo has it", |w| {
        times_shown(w, bo, "c2", "the plan is in") > 0
    });
    w.until("Alex sees it read", |w| {
        saw_mail(w, alex, "read", ("host_seq", at))
    });
    w.run(50);
    assert_eq!(times_shown(&mut w, bo, "c2", "the plan is in"), 1);
    assert_eq!(post.kept(BO_BOX, &bo_key), 0);
}

/// Both off at different times, the host's way: Alex writes in the chat Alex hosts while Bo's computer is off, then
/// Alex's turns off. Bo's starts and has the message from its mailbox alone; once both are on, Bo's ack clears what
/// Alex owed, so nothing goes to the mailbox again and nothing shows twice.
#[test]
fn a_hosts_message_reaches_a_member_from_its_mailbox_while_the_host_is_off() {
    let root = Tmp::new("mailbox-host-off");
    let (net, post) = (MemNetwork::new(), MemPost::default());
    let mut w = friends(&root, &net);
    let (alex, bo) = (0, 1);
    let bo_key = w.pcs[bo].key();
    with_mailboxes(&mut w, &post);
    chat_of(&mut w, alex, bo, "c2");

    w.pcs[bo].m = None;
    let now = w.now;
    let at = w.pcs[alex]
        .m()
        .send("c2", "left the keys inside", &[], None, now)
        .unwrap()["host_seq"]
        .as_u64()
        .unwrap();
    w.until("Kept for Bo", |w| {
        saw_mail(w, alex, "kept", ("host_seq", at))
    });
    w.pcs[alex].m = None;
    w.run(5);
    start(&mut w, bo, &net, &post);
    w.until("Bo has it", |w| {
        times_shown(w, bo, "c2", "left the keys inside") > 0
    });
    assert_eq!(post.kept(BO_BOX, &bo_key), 0);

    start(&mut w, alex, &net, &post);
    w.until("both on", |w| {
        w.pcs[bo].m().chat_status("c2").unwrap()["link"] == "online"
    });
    let drops = post.drops();
    w.now += seq_shell::peers::mailbox::MAIL_AFTER_MS;
    w.run(50);
    assert_eq!(post.drops(), drops, "Bo's ack cleared what Alex owed");
    assert_eq!(times_shown(&mut w, bo, "c2", "left the keys inside"), 1);
}

/// Negative controls: a friend with no mailbox gets nothing dropped (the message still waits for them), and a
/// mailbox that cannot be reached is tried again later, not given up on.
#[test]
fn no_mailbox_means_it_only_waits_and_an_unreachable_one_is_tried_again() {
    let root = Tmp::new("mailbox-none");
    let (net, post) = (MemNetwork::new(), MemPost::default());
    let mut w = friends(&root, &net);
    let (alex, bo) = (0, 1);
    let bo_key = w.pcs[bo].key();
    w.pcs[alex].m().set_mailboxes(Box::new(post.client()));
    chat_of(&mut w, bo, alex, "c1");
    w.pcs[bo].m = None;
    let now = w.now;
    let seq = w.pcs[alex]
        .m()
        .send("c1", "no box", &[], None, now)
        .unwrap()["seq"]
        .as_u64()
        .unwrap();
    w.until("Waiting for Bo", |w| {
        saw_mail(w, alex, "waiting", ("of", seq))
    });
    w.run(100);
    assert_eq!(post.drops(), 0, "Bo named no mailbox");
    assert!(!saw_mail(&w, alex, "kept", ("of", seq)));

    // Bo turns a mailbox on and comes back for a moment, then goes; the mailbox cannot be reached at first.
    start(&mut w, bo, &net, &post);
    let now = w.now;
    w.pcs[bo].m().set_mailbox(Some(BO_BOX), now).unwrap();
    w.until("Bo's mailbox is on", |w| {
        w.pcs[bo].m().mailbox_view()["state"] == "on"
    });
    w.until("Alex has the receipt", |w| {
        w.pcs[alex].saw("peer://receipt", |v| v["of"] == seq)
    });
    w.run(25);
    w.pcs[bo].m = None;
    post.set_down(true);
    let now = w.now;
    let seq = w.pcs[alex]
        .m()
        .send("c1", "down for now", &[], None, now)
        .unwrap()["seq"]
        .as_u64()
        .unwrap();
    w.until("Waiting for Bo", |w| {
        saw_mail(w, alex, "waiting", ("of", seq))
    });
    w.run(100);
    let tried = post.drops();
    assert!(tried >= 1, "it was tried");
    assert!(!saw_mail(&w, alex, "kept", ("of", seq)));
    w.run(100);
    assert_eq!(post.drops(), tried, "not hammered");
    post.set_down(false);
    w.now += seq_shell::peers::mailbox::RETRY_MS;
    w.until("Kept for Bo", |w| saw_mail(w, alex, "kept", ("of", seq)));
    assert_eq!(post.kept(BO_BOX, &bo_key), 1);
}

/// The Worker of `deploy/mailbox` on this computer (workerd through Miniflare, `test/serve.mjs`), on a port of its
/// own with its store in `dir`; it stops when this is dropped (its stdin closes). `None` when `npm ci` has not run
/// there.
struct LocalWorker {
    child: std::process::Child,
    url: String,
}

impl LocalWorker {
    fn start(dir: &Path) -> Option<LocalWorker> {
        use std::io::BufRead as _;
        use std::process::{Command, Stdio};
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../deploy/mailbox");
        if !root.join("node_modules/miniflare").is_dir() {
            eprintln!("SKIPPED: the mailbox end-to-end test needs `npm ci` in deploy/mailbox");
            return None;
        }
        std::fs::create_dir_all(dir).unwrap();
        let mut c = Command::new("node");
        c.arg(root.join("test/serve.mjs"))
            .arg(dir)
            // Miniflare keeps scratch files under its working folder: the test's own, never the checkout.
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        sequence_core::process::hide_console(&mut c);
        let mut child = c.spawn().expect("node runs");
        let out = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = std::io::BufReader::new(out).read_line(&mut line);
            let _ = tx.send(line);
        });
        let line = rx
            .recv_timeout(std::time::Duration::from_secs(60))
            .expect("the Worker started");
        let url = line
            .trim()
            .strip_prefix("READY ")
            .expect("READY <url>")
            .to_string();
        Some(LocalWorker { child, url })
    }
}

impl Drop for LocalWorker {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        for _ in 0..100 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl World {
    /// Pump, letting real time pass too (a real mailbox answers on its own clock), for at most 30 seconds.
    fn until_real(&mut self, what: &str, mut done: impl FnMut(&mut World) -> bool) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < end {
            if done(self) {
                return;
            }
            self.run(1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("never happened: {what}");
    }
}

fn real_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

/// End to end against the real Worker on this computer, through the app's real mailbox client: each person's own
/// Worker; Alex writes while Bo's computer is off, then Alex's turns off; Bo's starts, takes the message from its
/// Worker and shows it once; Alex's next start clears its outbox. Negative control: a key Bo did not list is refused.
#[test]
fn end_to_end_a_message_waits_in_the_local_worker_and_shows_once() {
    use seq_shell::peers::mailbox::{BoxError, BoxEvent, Mailboxes};
    use seq_shell::peers::mailbox_net::MailboxNet;
    let root = Tmp::new("mailbox-e2e");
    let Some(alex_box) = LocalWorker::start(&root.0.join("alex-worker")) else {
        return;
    };
    let Some(bo_box) = LocalWorker::start(&root.0.join("bo-worker")) else {
        return;
    };
    let net = MemNetwork::new();
    let mut w = friends_at(&root, &net, real_now());
    let (alex, bo) = (0, 1);
    let bo_key = w.pcs[bo].key();
    for (pc, url) in [(alex, &alex_box.url), (bo, &bo_box.url)] {
        w.pcs[pc]
            .m()
            .set_mailboxes(Box::new(MailboxNet::start().unwrap()));
        let now = w.now;
        w.pcs[pc].m().set_mailbox(Some(url), now).unwrap();
    }
    w.until_real("both mailboxes are on and linked", |w| {
        w.pcs.iter_mut().all(|pc| {
            let v = pc.m().mailbox_view();
            v["state"] == "on" && v["linked"] == true
        })
    });
    w.run(25);
    chat_of(&mut w, bo, alex, "c1");

    // A key Bo did not list cannot drop there.
    let stranger = Identity::from_seed(&[77; 32]);
    let mut client = MailboxNet::start().unwrap();
    let d = seq_peer::mailbox::seal_drop(&stranger, &bo_key, b"hello", real_now()).unwrap();
    let t = client.drop_to(&bo_box.url, bo_key, d);
    let mut refused = None;
    for _ in 0..600 {
        refused = client.take().into_iter().find_map(|e| match e {
            BoxEvent::Done { ticket, result } if ticket == t => Some(result),
            _ => None,
        });
        if refused.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(
        refused,
        Some(Err(BoxError::Refused(
            seq_peer::mailbox::Refusal::NotAllowed
        )))
    );

    w.pcs[bo].m = None;
    let now = w.now;
    let seq = w.pcs[alex]
        .m()
        .send("c1", "the real thing", &[], None, now)
        .unwrap()["seq"]
        .as_u64()
        .unwrap();
    w.until_real("Kept for Bo", |w| saw_mail(w, alex, "kept", ("of", seq)));
    w.pcs[alex].m = None;

    let now = w.now;
    w.pcs[bo].events.clear();
    w.pcs[bo].open(&net, now);
    w.pcs[bo]
        .m()
        .set_mailboxes(Box::new(MailboxNet::start().unwrap()));
    w.until_real("Bo has it from the Worker", |w| {
        times_shown(w, bo, "c1", "the real thing") > 0
    });
    w.run(50);
    assert_eq!(times_shown(&mut w, bo, "c1", "the real thing"), 1);

    let now = w.now;
    w.pcs[alex].events.clear();
    w.pcs[alex].open(&net, now);
    w.pcs[alex]
        .m()
        .set_mailboxes(Box::new(MailboxNet::start().unwrap()));
    w.until_real("Alex's outbox cleared", |w| {
        w.pcs[alex].saw("peer://receipt", |v| v["chat_id"] == "c1" && v["of"] == seq)
    });
    assert_eq!(times_shown(&mut w, bo, "c1", "the real thing"), 1);
}

fn uniq() -> u128 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    (now << 32) | u128::from(n)
}

/// Every test gets a folder of its own, also when many start in the same clock tick (ticket 985): a shared one is
/// removed by the first test to finish while the other still uses it.
#[test]
fn test_dirs_made_at_the_same_moment_are_distinct() {
    let made: Vec<_> = (0..8)
        .map(|_| std::thread::spawn(|| (0..200).map(|_| Tmp::new("same")).collect::<Vec<_>>()))
        .collect();
    let dirs: Vec<Tmp> = made.into_iter().flat_map(|t| t.join().unwrap()).collect();
    let paths: std::collections::HashSet<_> = dirs.iter().map(|d| d.0.clone()).collect();
    assert_eq!(
        paths.len(),
        dirs.len(),
        "two tests were given the same directory"
    );
}

/// How often owed workspace invite frames go again (`TEAM_RESEND_MS`).
const RESEND_MS: i64 = 60_000;

/// The state of Alex's one workspace invite, as the Team page reads it.
fn ws_sent_state(w: &mut World, pc: usize) -> String {
    let now = w.now;
    w.pcs[pc].m().ws_invites(now)["sent"][0]["state"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn ws_received(w: &mut World, pc: usize) -> Vec<Value> {
    let now = w.now;
    w.pcs[pc].m().ws_invites(now)["received"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Alex and Bo, friends, and the workspace "Studio" Alex's computer shared and hosts: its team id.
fn shared_studio(w: &mut World) -> String {
    let now = w.now;
    w.pcs[0].m().ws_share("Studio", now).unwrap()
}

fn ws_invite_bo(w: &mut World, team: &str) -> String {
    let (now, bo) = (w.now, w.pcs[1].identity().key().to_hex());
    let role = seq_peer::team::TeamRole::Member;
    w.pcs[0].m().ws_invite(team, &bo, role, now).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Alex invites Bo: "sending" until Bo's computer says it stored the invite, never "delivered" before; Bo sees it
/// named by Alex's friend record, and it is still there when Bo's computer opens again from its store.
#[test]
fn a_workspace_invite_is_delivered_only_once_the_friends_computer_stored_it() {
    let root = Tmp::new("ws-receipt");
    let net = MemNetwork::new();
    let mut w = friends(&root, &net);
    let (alex, bo) = (0, 1);
    let team = shared_studio(&mut w);
    ws_invite_bo(&mut w, &team);
    assert_eq!(ws_sent_state(&mut w, alex), "sending");
    let mut states = vec![];
    w.until("delivered", |w| {
        let s = ws_sent_state(w, alex);
        if s == "delivered" {
            assert_eq!(ws_received(w, bo).len(), 1, "delivered only once Bo has it");
        }
        states.push(s);
        states.last().unwrap() == "delivered"
    });
    assert!(
        states.iter().all(|s| s == "sending" || s == "delivered"),
        "{states:?}"
    );
    let got = ws_received(&mut w, bo);
    assert_eq!(
        (got[0]["name"].as_str(), got[0]["friend"].as_str()),
        (Some("Studio"), Some("Alex"))
    );
    w.pcs[bo].m = None;
    w.pcs[bo].open(&net, w.now);
    assert_eq!(
        ws_received(&mut w, bo).len(),
        1,
        "on disk before the receipt"
    );
    assert!(
        w.pcs[alex].m().team_view().is_none(),
        "a workspace is not the Team page's team"
    );
}

/// Alex's saved workspace invites are written by a version this one cannot read: an invite is refused while they do
/// not read, and their bytes are still there after. The control: the same invite over a book that reads is saved.
#[test]
fn an_unreadable_store_of_workspace_invites_is_never_written_over() {
    let root = Tmp::new("ws-unread");
    let net = MemNetwork::new();
    let mut w = friends(&root, &net);
    let alex = 0;
    let team = shared_studio(&mut w);
    let stored = |w: &mut World, put: Option<Value>| {
        w.pcs[alex].m = None;
        let mut db = PeerDb::open(&w.pcs[alex].data.join("peers.db")).unwrap();
        if let Some(v) = put {
            db.write(|t| t.put("ws_invites", &v)).unwrap();
        }
        let got = db.get::<Value>("ws_invites").unwrap();
        drop(db);
        w.pcs[alex].open(&net, w.now);
        got
    };
    let newer = json!({ "out": "from a newer version" });
    stored(&mut w, Some(newer.clone()));
    let (now, bo) = (w.now, w.pcs[1].identity().key().to_hex());
    let role = seq_peer::team::TeamRole::Member;
    assert!(
        w.pcs[alex].m().ws_invite(&team, &bo, role, now).is_err(),
        "refused while the saved invites do not read"
    );
    w.run(20);
    assert_eq!(stored(&mut w, None), Some(newer), "never written over");
    stored(&mut w, Some(json!({ "out": [], "inc": [] })));
    let now = w.now;
    assert!(w.pcs[alex].m().ws_invite(&team, &bo, role, now).is_ok());
    let saved = stored(&mut w, None).unwrap();
    assert_eq!(
        saved["out"].as_array().map(Vec::len),
        Some(1),
        "saved: {saved}"
    );
}

/// Bo's computer is off: Alex's invite waits, is not sent, survives Alex's restart, and is delivered when Bo's computer
/// comes back with nothing more done by either person.
#[test]
fn an_invite_to_a_friend_who_is_off_waits_through_a_restart_and_goes_when_they_are_back() {
    let root = Tmp::new("ws-offline");
    let net = MemNetwork::new();
    let mut w = friends(&root, &net);
    let (alex, bo) = (0, 1);
    let team = shared_studio(&mut w);
    w.pcs[bo].m = None;
    ws_invite_bo(&mut w, &team);
    w.until("waiting", |w| ws_sent_state(w, alex) == "waiting");
    let sent = w.pcs[alex].sent().matches("ws_invite").count();
    w.now += 3 * RESEND_MS;
    w.run(50);
    assert_eq!(ws_sent_state(&mut w, alex), "waiting");
    assert_eq!(
        w.pcs[alex].sent().matches("ws_invite").count(),
        sent,
        "nothing goes to a computer that is off"
    );
    w.pcs[alex].m = None;
    w.pcs[alex].open(&net, w.now);
    assert_eq!(
        ws_sent_state(&mut w, alex),
        "waiting",
        "kept through a restart"
    );
    w.pcs[bo].open(&net, w.now);
    w.until("delivered when Bo is back", |w| {
        ws_sent_state(w, alex) == "delivered"
    });
    assert_eq!(ws_received(&mut w, bo).len(), 1);
}

/// Bo declines: it leaves Bo's list at once, Alex sees "declined", and there is nothing left to withdraw.
#[test]
fn a_declined_workspace_invite_reaches_the_host_and_leaves_the_list() {
    let root = Tmp::new("ws-decline");
    let mut w = friends(&root, &MemNetwork::new());
    let (alex, bo) = (0, 1);
    let team = shared_studio(&mut w);
    let id = ws_invite_bo(&mut w, &team);
    w.until("delivered", |w| ws_sent_state(w, alex) == "delivered");
    let now = w.now;
    assert!(w.pcs[bo].m().ws_decline(&id, now).unwrap());
    assert!(
        ws_received(&mut w, bo).is_empty(),
        "gone from Bo's list at once"
    );
    w.until("declined", |w| ws_sent_state(w, alex) == "declined");
    let now = w.now;
    assert!(!w.pcs[alex].m().ws_withdraw(&id, now).unwrap());
}

/// Alex withdraws while Bo's computer is off: it clears on Bo's computer when it is back, Alex's computer sees
/// "withdrawn", and then sends no more.
#[test]
fn a_withdrawal_while_the_friend_is_off_clears_their_invite_when_they_are_back_and_then_stops() {
    let root = Tmp::new("ws-withdraw");
    let net = MemNetwork::new();
    let mut w = friends(&root, &net);
    let (alex, bo) = (0, 1);
    let team = shared_studio(&mut w);
    let id = ws_invite_bo(&mut w, &team);
    w.until("delivered", |w| ws_sent_state(w, alex) == "delivered");
    w.pcs[bo].m = None;
    let now = w.now;
    assert!(w.pcs[alex].m().ws_withdraw(&id, now).unwrap());
    assert_eq!(ws_sent_state(&mut w, alex), "withdrawing");
    w.run(20);
    w.pcs[bo].open(&net, w.now);
    assert_eq!(
        ws_received(&mut w, bo).len(),
        1,
        "Bo's computer still has it until told"
    );
    w.until("withdrawn", |w| ws_sent_state(w, alex) == "withdrawn");
    assert!(ws_received(&mut w, bo).is_empty());
    let sent = w.pcs[alex].sent().matches("ws_closed").count();
    w.now += 3 * RESEND_MS;
    w.run(50);
    assert_eq!(
        w.pcs[alex].sent().matches("ws_closed").count(),
        sent,
        "answered, so not sent again"
    );
}

/// Unfriending clears what was pending with that friend, both the invites sent to them and the ones from them.
#[test]
fn unfriending_clears_pending_workspace_invites_both_ways() {
    let root = Tmp::new("ws-unfriend");
    let mut w = friends(&root, &MemNetwork::new());
    let (alex, bo) = (0, 1);
    let team = shared_studio(&mut w);
    ws_invite_bo(&mut w, &team);
    w.until("delivered", |w| ws_sent_state(w, alex) == "delivered");
    let (alex_key, bo_key) = (w.pcs[alex].key().to_hex(), w.pcs[bo].key().to_hex());
    assert!(w.pcs[bo].m().remove_friend(&alex_key).unwrap());
    assert!(
        ws_received(&mut w, bo).is_empty(),
        "Bo's computer drops Alex's invite"
    );
    assert!(w.pcs[alex].m().remove_friend(&bo_key).unwrap());
    let now = w.now;
    assert_eq!(
        w.pcs[alex].m().ws_invites(now)["sent"],
        json!([]),
        "Alex's computer drops its invite to Bo"
    );
}

fn ws_received_state(w: &mut World, pc: usize) -> String {
    let got = ws_received(w, pc);
    got.first()
        .and_then(|r| r["state"].as_str())
        .unwrap_or_default()
        .to_string()
}

fn ws_people(w: &mut World, pc: usize) -> Vec<String> {
    let ws = w.pcs[pc].m().ws_workspaces();
    let people = ws
        .first()
        .and_then(|t| t["people"].as_array().cloned())
        .unwrap_or_default();
    people
        .iter()
        .map(|p| p["key"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Bo says yes: "joining" until Alex's computer's chain with Bo in it is on Bo's computer, never joined on the click;
/// then both computers hold the same two people, and the workspace is on neither one's Team page.
#[test]
fn a_yes_is_joined_only_once_the_hosts_chain_with_the_invitee_in_it_comes_back() {
    let root = Tmp::new("ws-join");
    let mut w = friends(&root, &MemNetwork::new());
    let (alex, bo) = (0, 1);
    let team = shared_studio(&mut w);
    let id = ws_invite_bo(&mut w, &team);
    w.until("delivered", |w| ws_sent_state(w, alex) == "delivered");
    let now = w.now;
    assert!(w.pcs[bo].m().ws_join(&id, now).unwrap());
    assert_eq!(ws_received_state(&mut w, bo), "joining");
    assert!(
        w.pcs[bo].m().ws_workspaces().is_empty(),
        "not joined on the click"
    );
    w.until("Bo is in", |w| {
        let joined = !w.pcs[bo].m().ws_workspaces().is_empty();
        let joining = ws_received_state(w, bo) == "joining";
        assert!(joined != joining, "joining until joined, never both");
        joined
    });
    w.until("Alex sees it", |w| ws_sent_state(w, alex) == "joined");
    let keys = [w.pcs[alex].key().to_hex(), w.pcs[bo].key().to_hex()];
    assert_eq!(ws_people(&mut w, alex), keys);
    assert_eq!(ws_people(&mut w, bo), keys, "the same people on both");
    let host = w.pcs[bo].m().ws_workspaces()[0]["host"].clone();
    assert_eq!(host, json!(keys[0]), "hosted by Alex's computer");
    assert!(w.pcs[bo].m().team_view().is_none() && w.pcs[alex].m().team_view().is_none());
}

/// Alex withdraws while Bo's computer is off, and Bo says yes as it comes back, before it hears the withdrawal: the
/// withdrawal wins, Bo's computer says so, and Bo is in no workspace on either computer.
#[test]
fn a_withdrawal_wins_over_a_yes_that_crosses_it() {
    let root = Tmp::new("ws-race");
    let net = MemNetwork::new();
    let mut w = friends(&root, &net);
    let (alex, bo) = (0, 1);
    let team = shared_studio(&mut w);
    let id = ws_invite_bo(&mut w, &team);
    w.until("delivered", |w| ws_sent_state(w, alex) == "delivered");
    w.pcs[bo].m = None;
    let now = w.now;
    assert!(w.pcs[alex].m().ws_withdraw(&id, now).unwrap());
    w.run(20);
    w.pcs[bo].open(&net, w.now);
    let now = w.now;
    assert!(w.pcs[bo].m().ws_join(&id, now).unwrap());
    w.until("Bo's computer is told", |w| {
        ws_received_state(w, bo) == "withdrawn"
    });
    w.until("withdrawn", |w| ws_sent_state(w, alex) == "withdrawn");
    w.run(100);
    let alex_key = w.pcs[alex].key().to_hex();
    assert_eq!(ws_people(&mut w, alex), [alex_key], "Bo never enrolled");
    assert!(w.pcs[bo].m().ws_workspaces().is_empty(), "never joined");
    assert_eq!(ws_received_state(&mut w, bo), "withdrawn");
    // Bo dismisses it: gone from Bo's list at once, and nothing more goes to Alex's computer for it.
    let sent = w.pcs[bo].sent().matches("ws_answer").count();
    let now = w.now;
    assert!(w.pcs[bo].m().ws_decline(&id, now).unwrap());
    assert!(ws_received(&mut w, bo).is_empty(), "dismissed");
    w.now += 3 * RESEND_MS;
    w.run(50);
    assert_eq!(
        w.pcs[bo].sent().matches("ws_answer").count(),
        sent,
        "a dismissed withdrawal owes nothing"
    );
}

/// `pc`'s disk refuses every write of its team chains, as a full disk would; the app is not told how. Dropping the
/// trigger `full` on the connection returned ends it.
fn full_teams(pc: &Pc) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(pc.data.join("peers.db")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER full BEFORE UPDATE ON kv WHEN NEW.key = 'teams'
         BEGIN SELECT RAISE(ABORT, 'the disk is full'); END;",
    )
    .unwrap();
    db
}

/// Alex's computer cannot save the chain that takes Bo out: Bo stays in Alex's chain, nothing is parting, and Bo's
/// computer keeps the workspace however long Alex's computer runs. The control: once the store takes it, the same
/// removal reaches Bo's computer.
#[test]
fn a_removal_the_host_cannot_save_changes_nothing_and_reaches_no_one() {
    let root = Tmp::new("ws-remove-save");
    let mut w = friends(&root, &MemNetwork::new());
    let (alex, bo) = (0, 1);
    let team = bo_joined_studio(&mut w);
    let bo_key = w.pcs[bo].key().to_hex();
    let db = full_teams(&w.pcs[alex]);
    let now = w.now;
    assert!(w.pcs[alex].m().ws_remove(&team, &bo_key, now).is_err());
    assert_eq!(
        ws_people(&mut w, alex).len(),
        2,
        "Bo is still in Alex's chain"
    );
    w.now += 3 * RESEND_MS;
    w.run(50);
    assert!(
        !w.pcs[bo].m().ws_workspaces().is_empty(),
        "no chain took Bo out"
    );
    db.execute_batch("DROP TRIGGER full").unwrap();
    let now = w.now;
    w.pcs[alex].m().ws_remove(&team, &bo_key, now).unwrap();
    w.until("dropped on Bo's computer", |w| {
        w.pcs[bo].m().ws_workspaces().is_empty()
    });
}

/// Alex's computer cannot save the chain with Bo in it: Bo is not in the workspace in this run either, and Alex's
/// invite is not joined. Once the store takes it, Bo's yes sent again lets Bo in (the control).
#[test]
fn a_yes_the_host_cannot_save_admits_no_one_in_memory() {
    let root = Tmp::new("ws-admit-save");
    let mut w = friends(&root, &MemNetwork::new());
    let (alex, bo) = (0, 1);
    let team = shared_studio(&mut w);
    let id = ws_invite_bo(&mut w, &team);
    w.until("delivered", |w| ws_sent_state(w, alex) == "delivered");
    let db = full_teams(&w.pcs[alex]);
    let now = w.now;
    w.pcs[bo].m().ws_join(&id, now).unwrap();
    w.now += 3 * RESEND_MS;
    w.run(50);
    let alex_key = w.pcs[alex].key().to_hex();
    assert_eq!(ws_people(&mut w, alex), [alex_key], "not in memory either");
    assert_eq!(ws_sent_state(&mut w, alex), "delivered");
    db.execute_batch("DROP TRIGGER full").unwrap();
    w.now += RESEND_MS;
    w.until("Bo is in once it is saved", |w| {
        ws_people(w, alex).len() == 2
    });
}

/// Alex and Bo, both in Alex's shared workspace "Studio": its team id.
fn bo_joined_studio(w: &mut World) -> String {
    let team = shared_studio(w);
    let id = ws_invite_bo(w, &team);
    w.until("delivered", |w| ws_sent_state(w, 0) == "delivered");
    let now = w.now;
    w.pcs[1].m().ws_join(&id, now).unwrap();
    w.until("Bo is in", |w| !w.pcs[1].m().ws_workspaces().is_empty());
    team
}

/// Bo leaves while Alex's computer is off: "leaving" until Alex's computer is back and its chain without Bo comes;
/// then the workspace is gone from Bo's computer and Bo from Alex's.
#[test]
fn leaving_a_shared_workspace_reaches_its_host_and_is_done_only_when_the_host_says_so() {
    let root = Tmp::new("ws-leave");
    let net = MemNetwork::new();
    let mut w = friends(&root, &net);
    let (alex, bo) = (0, 1);
    let team = bo_joined_studio(&mut w);
    w.pcs[alex].m = None;
    let now = w.now;
    assert!(w.pcs[bo].m().ws_leave(&team, now).unwrap());
    w.now += 3 * RESEND_MS;
    w.run(50);
    let ws = w.pcs[bo].m().ws_workspaces();
    assert_eq!(
        ws[0]["leaving"],
        json!(true),
        "still there, leaving, while its host is off"
    );
    w.pcs[alex].open(&net, w.now);
    w.until("gone from Bo's computer", |w| {
        w.pcs[bo].m().ws_workspaces().is_empty()
    });
    let alex_key = w.pcs[alex].key().to_hex();
    w.until("Bo gone from Alex's", |w| {
        ws_people(w, alex) == [alex_key.clone()]
    });
}

/// Alex takes Bo out: Bo's computer is told and drops the workspace.
#[test]
fn a_member_the_host_takes_out_has_the_workspace_dropped_on_their_computer() {
    let root = Tmp::new("ws-remove");
    let mut w = friends(&root, &MemNetwork::new());
    let (alex, bo) = (0, 1);
    let team = bo_joined_studio(&mut w);
    let (now, bo_key) = (w.now, w.pcs[bo].key().to_hex());
    w.pcs[alex].m().ws_remove(&team, &bo_key, now).unwrap();
    let alex_key = w.pcs[alex].key().to_hex();
    assert_eq!(ws_people(&mut w, alex), [alex_key]);
    w.until("dropped on Bo's computer", |w| {
        w.pcs[bo].m().ws_workspaces().is_empty()
    });
}

/// Each person's role in `pc`'s one shared workspace, by machine key, as its chain says.
fn ws_roles(w: &mut World, pc: usize) -> Vec<(String, String)> {
    let ws = w.pcs[pc].m().ws_workspaces();
    let people = ws
        .first()
        .and_then(|t| t["people"].as_array().cloned())
        .unwrap_or_default();
    people
        .iter()
        .map(|p| {
            let s = |k: &str| p[k].as_str().unwrap_or_default().to_string();
            (s("key"), s("role"))
        })
        .collect()
}

/// Alex's computer makes Bo an admin of Studio: Alex's chain says so at once, and Bo's computer reads "admin" once
/// that chain is back there. Making Bo a member again reaches Bo's computer the same way.
#[test]
fn the_host_makes_a_member_an_admin_and_the_joined_computer_reads_it() {
    let root = Tmp::new("ws-role");
    let mut w = friends(&root, &MemNetwork::new());
    let (alex, bo) = (0, 1);
    let team = bo_joined_studio(&mut w);
    let keys = [w.pcs[alex].key().to_hex(), w.pcs[bo].key().to_hex()];
    let role_of = |w: &mut World, pc: usize| {
        let roles = ws_roles(w, pc);
        let bo = roles.iter().find(|(k, _)| *k == keys[1]);
        bo.map(|(_, r)| r.clone()).unwrap_or_default()
    };
    assert_eq!(role_of(&mut w, bo), "member", "invited as a member");
    let now = w.now;
    w.pcs[alex]
        .m()
        .ws_set_role(&team, &keys[1], TeamRole::Admin, now)
        .unwrap();
    assert_eq!(
        role_of(&mut w, alex),
        "admin",
        "on the host's chain at once"
    );
    w.until("Bo's computer reads admin", |w| role_of(w, bo) == "admin");
    let now = w.now;
    w.pcs[alex]
        .m()
        .ws_set_role(&team, &keys[1], TeamRole::Member, now)
        .unwrap();
    w.until("and member again", |w| role_of(w, bo) == "member");
    let owner = ws_roles(&mut w, bo)
        .into_iter()
        .find(|(k, _)| *k == keys[0]);
    assert_eq!(owner.map(|(_, r)| r).as_deref(), Some("owner"));
}

/// Bo, a member, cannot change a role from his computer: neither his own nor the host's, and no chain changes. The
/// control: the same call on Alex's computer, the host, goes through.
#[test]
fn a_member_is_refused_a_role_change() {
    let root = Tmp::new("ws-role-member");
    let mut w = friends(&root, &MemNetwork::new());
    let (alex, bo) = (0, 1);
    let team = bo_joined_studio(&mut w);
    let keys = [w.pcs[alex].key().to_hex(), w.pcs[bo].key().to_hex()];
    let before = (ws_roles(&mut w, alex), ws_roles(&mut w, bo));
    let now = w.now;
    for key in &keys {
        let r = w.pcs[bo].m().ws_set_role(&team, key, TeamRole::Admin, now);
        assert!(r.is_err(), "a member's computer changed {key}'s role");
    }
    w.now += 3 * RESEND_MS;
    w.run(50);
    assert_eq!((ws_roles(&mut w, alex), ws_roles(&mut w, bo)), before);
    let now = w.now;
    let ok = w.pcs[alex]
        .m()
        .ws_set_role(&team, &keys[1], TeamRole::Admin, now);
    assert!(ok.is_ok(), "the host's own call: {ok:?}");
}

/// The owner stays the owner: Alex's computer cannot make Alex a member or an admin, nor make anyone an owner, and a
/// role a shared workspace does not use is refused. The chain is as it was after each try.
#[test]
fn the_owner_cannot_be_demoted_and_no_one_else_is_made_owner() {
    let root = Tmp::new("ws-role-owner");
    let mut w = friends(&root, &MemNetwork::new());
    let (alex, bo) = (0, 1);
    let team = bo_joined_studio(&mut w);
    let keys = [w.pcs[alex].key().to_hex(), w.pcs[bo].key().to_hex()];
    let before = ws_roles(&mut w, alex);
    let tries = [
        (&keys[0], TeamRole::Member),
        (&keys[0], TeamRole::Admin),
        (&keys[1], TeamRole::Owner),
        (&keys[1], TeamRole::TechnicalStaff),
    ];
    for (key, role) in tries {
        let now = w.now;
        let r = w.pcs[alex].m().ws_set_role(&team, key, role, now);
        assert!(r.is_err(), "{key} became {role:?}");
        assert_eq!(ws_roles(&mut w, alex), before);
    }
}

/// A value this version cannot read, under `keys` in `pc`'s peer store, with its machine shut meanwhile.
fn plant(pc: &mut Pc, net: &MemNetwork, keys: &[&str]) -> Value {
    let newer = json!("written by a newer version");
    pc.m = None;
    let mut db = PeerDb::open(&pc.data.join("peers.db")).unwrap();
    db.write(|t| keys.iter().try_for_each(|k| t.put(k, &newer)))
        .unwrap();
    drop(db);
    pc.open(net, T0);
    newer
}

/// An agent's thread map and the device sync's place that do not read are set aside when the machine opens, kept under
/// `<key>.unread`, and the status says so: runs and the sync go on from empty instead of failing on every read. The
/// control: values that read are read and nothing is set aside.
#[test]
fn peer_state_that_does_not_read_is_set_aside_and_runs_go_on() {
    let (root, net) = (Tmp::new("unread-state"), MemNetwork::new());
    let mut pc = Pc::new(&root.0, "Alex");
    pc.open(&net, T0);
    let reads = |m: &mut Machine| {
        let thread = m.thread_asked("c1", "claude", None).is_ok();
        let agent = m.chat_agent_of(41).is_ok();
        (
            thread,
            agent,
            m.asked_threads("c1").is_ok(),
            m.sync_state().is_ok(),
        )
    };
    assert_eq!(reads(pc.m()), (true, true, true, true));
    pc.pump(T0 + 1_000);
    pc.m = None;
    let db = PeerDb::open(&pc.data.join("peers.db")).unwrap();
    for key in ["threads.unread", "sync.unread"] {
        assert_eq!(db.get::<Value>(key).unwrap(), None, "nothing set aside");
    }
    drop(db);
    pc.open(&net, T0);
    let newer = plant(&mut pc, &net, &["threads", "sync"]);
    assert_eq!(reads(pc.m()), (true, true, true, true), "runs go on");
    let said = pc.m().peers_status()["last_error"].clone();
    assert!(
        said.as_str().is_some_and(|e| e.contains(".unread")),
        "{said}"
    );
    pc.pump(T0 + 1_000);
    pc.m = None;
    let db = PeerDb::open(&pc.data.join("peers.db")).unwrap();
    for key in ["threads", "sync"] {
        assert_eq!(
            db.get::<Value>(&format!("{key}.unread")).unwrap(),
            Some(newer.clone()),
            "{key} kept aside"
        );
    }
}

/// A hosted chat whose settings do not read is not opened with made-up ones (fetch on, no title): it stays on disk as
/// it is, and the error says which chat. The control: with settings that read it opens.
#[test]
fn a_hosted_chat_whose_settings_do_not_read_is_left_as_it_is() {
    let (root, net) = (Tmp::new("unread-meta"), MemNetwork::new());
    let mut pc = Pc::new(&root.0, "Alex");
    pc.open(&net, T0);
    pc.m().acknowledge(T0).unwrap();
    (pc.m()
        .host_chat("c1", "Docs", None, &[], Mode::Ask, None, T0))
    .unwrap();
    pc.m = None;
    pc.open(&net, T0);
    assert!(pc.m().has_chat("c1"), "it opens");
    pc.m = None;
    let db = rusqlite::Connection::open(pc.data.join("peers.db")).unwrap();
    let bad = "\"written by a newer version\"";
    db.execute("UPDATE chats SET meta = ?1 WHERE chat_id = 'c1'", [bad])
        .unwrap();
    pc.open(&net, T0);
    assert!(!pc.m().has_chat("c1"), "not opened with made-up settings");
    let said = pc.m().peers_status()["last_error"].clone();
    assert!(said.as_str().is_some_and(|e| e.contains("c1")), "{said}");
    pc.pump(T0 + 1_000);
    pc.m = None;
    let meta: String = (db.query_row("SELECT meta FROM chats WHERE chat_id = 'c1'", [], |r| {
        r.get(0)
    }))
    .unwrap();
    assert_eq!(meta, bad, "kept as it was");
}
