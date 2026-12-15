//! Two machines linked through Sequence peer chats run Claude on completely separate accounts.
//!
//! The architecture this regression test pins down: a wire chat frame carries text, mentions, roster billing
//! attribution and delegation metadata only. `run` settings on a frame are refused (`Refusal::HostSettings`), and
//! `PeerPrompt.settings` is filled from the executing machine's local session copy. `RunRequest` is then built locally
//! in `peers::Machine::queue_runs` and never serialised. `peers::commands::start_run` turns it into a local `Turn`;
//! `Live::open_with` resolves the account only through that machine's `Live::account_for(thread_id, agent)`. There is
//! no requester account id, config dir, credential or token field for a peer to supply. Before a run event enters
//! the chat stream, the executing machine's own account config homes (including canonical and `~` spellings) and
//! account ids are scrubbed to placeholders; the tap below then reads every plaintext frame above sealing. Because
//! sealing transmits exactly those bytes, the absent markers never reach the peer in plaintext or inside a sealed payload.
//!
//! Fake binaries only: the tokens are inert canaries in fixture credential files, never read by the test or the CLI.

use seq_accounts::{Account, Accounts};
use seq_peer::id::KeyVault;
use seq_peer::prompt::RunSettings;
use seq_shell::peers::commands::{now_ms, spawn_pump, Peers, PeersApp};
use seq_shell::peers::machine::{Machine, NetFactory, REDEEM_RETRY_MS};
use seq_shell::peers::net::{MemNetwork, Tap};
use seq_shell::peers::testing::MemVault;
use seq_shell::{Api, Emit, Events, Turn};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::asks::ApprovalRequest;
use sequence_core::detect::DetectedCli;
use sequence_core::runs::RunRegistry;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::oneshot;

const T0: i64 = 1_792_600_000_000;
const ALICE_TOKEN: &str = "canary-alice-mac-cred-marker-01";
const ALICE_SECOND_TOKEN: &str = "canary-alice-second-cred-marker-02";
const STUDIO_TOKEN: &str = "canary-studio-win-cred-marker-03";

static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p =
            std::env::temp_dir().join(format!("seq-peer-accounts-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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
    Box::new(move |id, _settings| {
        Ok(Box::new(net.join(id.key())) as Box<dyn seq_shell::peers::net::Net>)
    })
}

struct PeerPc {
    name: &'static str,
    peer_dir: PathBuf,
    home: PathBuf,
    vault: Arc<MemVault>,
    m: Option<Machine>,
    tap: Tap,
    events: Vec<(String, Value)>,
}

impl PeerPc {
    fn new(root: &Path, name: &'static str) -> PeerPc {
        let home = root.join(format!("{name}-home"));
        let peer_dir = root.join(format!("{name}-peer-state"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&peer_dir).unwrap();
        PeerPc {
            name,
            peer_dir,
            home,
            vault: Arc::new(MemVault::default()),
            m: None,
            tap: Tap::default(),
            events: vec![],
        }
    }

    fn open(&mut self, net: &MemNetwork, now: i64) {
        let mut m = Machine::open(
            &self.peer_dir,
            &VaultRef(self.vault.clone()),
            self.name,
            factory(net),
            now,
        )
        .unwrap();
        m.set_tap(self.tap.clone()).unwrap();
        m.set_home(Some(self.home.clone()));
        m.set_runner(true);
        self.m = Some(m);
    }

    fn m(&mut self) -> &mut Machine {
        self.m.as_mut().expect("peer machine is open")
    }

    fn key(&self) -> seq_peer::id::KeyId {
        self.m.as_ref().expect("peer machine is open").key()
    }

    fn pump(&mut self, now: i64) {
        let events = {
            let m = self.m();
            m.pump(now).unwrap();
            m.take_events()
        };
        self.events.extend(events);
    }

    fn saw(&self, name: &str, pred: impl Fn(&Value) -> bool) -> bool {
        self.events.iter().any(|(n, v)| n == name && pred(v))
    }

    fn sent(&self) -> String {
        self.tap
            .lock()
            .unwrap()
            .iter()
            .map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn pump_pair(a: &mut PeerPc, b: &mut PeerPc, now: &mut i64) {
    *now += 20;
    a.pump(*now);
    b.pump(*now);
}

fn until_pair(
    what: &str,
    a: &mut PeerPc,
    b: &mut PeerPc,
    now: &mut i64,
    mut done: impl FnMut(&mut PeerPc, &mut PeerPc) -> bool,
) {
    for _ in 0..1500 {
        if done(a, b) {
            return;
        }
        pump_pair(a, b, now);
    }
    panic!("never happened: {what}");
}

/// A friend link and one hosted chat, driven through the real peer flow before the app pumps take over.
fn link_and_host_chat(
    alice: &mut PeerPc,
    studio: &mut PeerPc,
    now: &mut i64,
    alice_project: &Path,
    studio_project: &Path,
) {
    alice.m().acknowledge(*now).unwrap();
    studio.m().acknowledge(*now).unwrap();
    let made = studio
        .m()
        .create_invite("friend", None, false, None, *now)
        .unwrap();
    let code = made["code"].as_str().unwrap().to_string();
    let seen = alice
        .m()
        .redeem_blocking(&code, false, *now, || studio.m().pump(*now).unwrap())
        .unwrap();
    assert_eq!(seen["offer"]["maker"]["name"], "studio-box");
    let joined = alice
        .m()
        .redeem_blocking(&code, true, *now, || studio.m().pump(*now).unwrap())
        .unwrap();
    assert_eq!(joined["reply"], "pending", "{joined}");
    pump_pair(alice, studio, now);
    pump_pair(alice, studio, now);
    let waiting = studio.m().pending_joins();
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    let request = waiting[0]["request"].as_str().unwrap().to_string();
    studio.m().approve_join(&request, true, *now).unwrap();
    *now += REDEEM_RETRY_MS + 1_000;
    until_pair("the friend link completes", alice, studio, now, |a, _| {
        a.m().list_friends()["friends"]
            .as_array()
            .is_some_and(|f| f.len() == 1)
    });

    studio
        .m()
        .host_chat(
            "c1",
            "Separate Accounts",
            Some(studio_project.to_path_buf()),
            &[("claude".into(), "Claude".into(), "claude".into())],
            Mode::Auto,
            None,
            *now,
        )
        .unwrap();
    studio
        .m()
        .agent_settings(
            "c1",
            "claude",
            Some(RunSettings {
                mode: Mode::Auto,
                model: None,
                effort: None,
            }),
        )
        .unwrap();
    studio
        .m()
        .invite_to_chat_as("c1", &alice.key().to_hex(), Some(Mode::Auto), *now)
        .unwrap();
    until_pair(
        "the invitation reaches the laptop",
        alice,
        studio,
        now,
        |a, _| a.saw("peers://invitation", |v| v["chat_id"] == "c1"),
    );
    alice
        .m()
        .accept_invite("c1", true, Some(alice_project.to_path_buf()), *now)
        .unwrap();
    until_pair(
        "both machines share the roster",
        alice,
        studio,
        now,
        |a, s| {
            a.m()
                .members("c1")
                .is_ok_and(|m| m.iter().any(|p| p["kind"] == "person"))
                && s.m()
                    .members("c1")
                    .is_ok_and(|m| m.iter().any(|p| p["kind"] == "person"))
        },
    );
    alice.events.clear();
    studio.events.clear();
}

#[derive(Default)]
struct RecordEvents(Mutex<Vec<(String, Value)>>);
impl Events for RecordEvents {
    fn emit(&self, topic: &str, payload: Value) {
        self.0.lock().unwrap().push((topic.to_string(), payload));
    }
}

fn heard(events: &RecordEvents, topic: &str, needle: &str) -> bool {
    events
        .0
        .lock()
        .unwrap()
        .iter()
        .any(|(name, payload)| name == topic && payload.to_string().contains(needle))
}

fn heard_agent_answer(events: &RecordEvents, needle: &str) -> bool {
    events.0.lock().unwrap().iter().any(|(name, payload)| {
        name == "peer://message"
            && payload["from"] == "claude"
            && payload.to_string().contains(needle)
    })
}

fn all_events(events: &RecordEvents) -> String {
    events
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|(name, payload)| format!("{name}:{payload}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn path_needles(path: &Path) -> Vec<String> {
    let raw = path.to_string_lossy().into_owned();
    let mut out = vec![raw.clone(), raw.replace('\\', "/")];
    let escaped = raw.replace('\\', "\\\\");
    if !out.contains(&escaped) {
        out.push(escaped);
    }
    out
}

fn heard_path(events: &RecordEvents, topic: &str, path: &Path) -> bool {
    path_needles(path)
        .iter()
        .any(|needle| heard(events, topic, needle))
}

fn text_has_path(text: &str, path: &Path) -> bool {
    path_needles(path)
        .iter()
        .any(|needle| text.contains(needle))
}

fn fake(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

fn claude_account(data: &Path, home: &Path, label: &str, token: &str) -> Account {
    std::fs::create_dir_all(data).unwrap();
    let accounts = Accounts::open(data, home).unwrap();
    let account = accounts.add("claude", label, None, false).unwrap();
    std::fs::write(account.home.join(".signed-in"), "").unwrap();
    std::fs::write(
        account.home.join(".credentials.json"),
        format!("{{\"token\":\"{token}\"}}"),
    )
    .unwrap();
    account
}

struct AppRig {
    api: Arc<Api>,
    live: Arc<seq_shell::live::Live>,
    events: Arc<RecordEvents>,
    _asks: UnboundedReceiver<ApprovalRequest>,
}

impl Drop for AppRig {
    fn drop(&mut self) {
        // The pump retains Live. Run the app's exit hook before Tokio waits on Windows pipe reads.
        self.live.close_sessions();
    }
}

fn app_rig(data: &Path, home: &Path, socket_dir: &Path) -> AppRig {
    let (hub, asks) = ApprovalHub::new(Mode::Auto);
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(RunRegistry::default());
    let events = Arc::new(RecordEvents::default());
    let program = fake("fake-claude");
    let detected = move || {
        vec![DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: program.clone(),
        }]
    };
    let live = seq_shell::live::Live::new_in(
        store.clone(),
        hub.clone(),
        runs.clone(),
        socket_dir.join("approvals.sock"),
        socket_dir.join("seqd-not-built"),
        events.clone(),
        data.to_path_buf(),
        home.to_path_buf(),
        Box::new(detected),
    );
    let api = Arc::new(Api {
        store,
        trace_db_path: None,
        hub,
        socket: socket_dir.join("approvals.sock"),
        runs,
        events: events.clone(),
        live: Default::default(),
    });
    assert!(api.live.set(live.clone()).is_ok());
    assert!(live.api.set(Arc::downgrade(&api)).is_ok());
    AppRig {
        api,
        live,
        events,
        _asks: asks,
    }
}

async fn until(what: &str, mut done: impl FnMut() -> bool, detail: impl FnOnce() -> String) {
    for _ in 0..1500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never happened: {what}\n{}", detail());
}

fn transcript_written(config: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(config.join("projects")) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.path().is_dir()
            && std::fs::read_dir(entry.path()).is_ok_and(|mut files| {
                files.any(|f| f.is_ok_and(|f| f.path().extension().is_some_and(|x| x == "jsonl")))
            })
    })
}

fn send_prompt(peers: &Peers, text: &str) {
    peers
        .with(|m| m.send("c1", text, &["claude".into()], None, now_ms()))
        .unwrap();
}

struct PeeredApps {
    alice_peer: PeerPc,
    studio_peer: PeerPc,
    alice_project: PathBuf,
    alice_data: PathBuf,
    studio_data: PathBuf,
    alice_peers: Peers,
    alice: AppRig,
    studio: AppRig,
}

fn peered_apps<T>(root: &Tmp, prepare: impl FnOnce(&PeerPc, &PeerPc) -> T) -> (PeeredApps, T) {
    let mut alice_peer = PeerPc::new(&root.0, "mac-laptop");
    let mut studio_peer = PeerPc::new(&root.0, "studio-box");
    let alice_project = alice_peer.home.join("work").join("zebra-editor");
    let studio_project = studio_peer.home.join("work").join("zebra-editor");
    std::fs::create_dir_all(&alice_project).unwrap();
    std::fs::create_dir_all(&studio_project).unwrap();
    let empty_asks = root.0.join("empty-asks.json");
    std::fs::write(&empty_asks, "[]").unwrap();
    std::env::set_var("FAKE_ASKS_FILE", &empty_asks);
    let net = MemNetwork::new();
    alice_peer.open(&net, T0);
    studio_peer.open(&net, T0);
    let mut peer_now = T0;
    link_and_host_chat(
        &mut alice_peer,
        &mut studio_peer,
        &mut peer_now,
        &alice_project,
        &studio_project,
    );

    let alice_data = alice_peer.home.join("sequence-data");
    let studio_data = studio_peer.home.join("sequence-data");
    let prepared = prepare(&alice_peer, &studio_peer);
    let alice_machine = alice_peer.m.take().unwrap();
    let studio_machine = studio_peer.m.take().unwrap();
    let alice_peers: Peers = Arc::new(PeersApp::on(alice_machine));
    let studio_peers: Peers = Arc::new(PeersApp::on(studio_machine));
    let alice = app_rig(&alice_data, &alice_peer.home, &root.0.join("alice-app"));
    let studio = app_rig(&studio_data, &studio_peer.home, &root.0.join("studio-app"));
    let _ = alice.live.peers.set(alice_peers.clone());
    let _ = studio.live.peers.set(studio_peers.clone());
    spawn_pump(alice.live.clone(), alice_peers.clone());
    spawn_pump(studio.live.clone(), studio_peers.clone());
    (
        PeeredApps {
            alice_peer,
            studio_peer,
            alice_project,
            alice_data,
            studio_data,
            alice_peers,
            alice,
            studio,
        },
        prepared,
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn peered_machines_run_claude_on_their_own_accounts_with_no_credential_crossover() {
    let _serial = ENV.lock().await;
    let root = Tmp::new("flow");
    let launches = root.0.join("claude-pids");
    let _launches = EnvVar::set("FAKE_LAUNCHES", &launches);
    let (
        PeeredApps {
            alice_peer,
            studio_peer,
            alice_project,
            alice_data,
            studio_data,
            alice_peers,
            alice,
            studio,
        },
        (alice_account, studio_account),
    ) = peered_apps(&root, |alice_pc, studio_pc| {
        let alice_data = alice_pc.home.join("sequence-data");
        let studio_data = studio_pc.home.join("sequence-data");
        let alice_account =
            claude_account(&alice_data, &alice_pc.home, "alice personal", ALICE_TOKEN);
        let studio_account = claude_account(
            &studio_data,
            &studio_pc.home,
            "studio enterprise",
            STUDIO_TOKEN,
        );
        assert_eq!(alice_account.id, "acc_claude_alice_personal");
        assert_eq!(studio_account.id, "acc_claude_studio_enterprise");
        Accounts::open(&studio_data, &studio_pc.home)
            .unwrap()
            .set_default("global", "claude", &studio_account.id)
            .unwrap();
        (alice_account, studio_account)
    });

    let local_thread = alice
        .api
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "Alice local",
            "claude",
            None,
            "chat",
            Some(&alice_project.to_string_lossy()),
        )
        .unwrap();
    let local_events = Arc::new(Mutex::new(Vec::<sequence_core::AgentEvent>::new()));
    let emit_events = local_events.clone();
    let emit: Emit = Arc::new(move |ev| {
        emit_events.lock().unwrap().push(ev);
        true
    });
    let (local_done_tx, local_done) = oneshot::channel();
    seq_shell::start_turn(
        &alice.api,
        Turn {
            thread_id: local_thread,
            prompt: "LOCAL-ALICE-TURN answer in the laptop account".into(),
            agent: "claude".into(),
            mode: Mode::Auto,
            model: None,
            effort: None,
            project: Some(alice_project.to_string_lossy().into_owned()),
            unattended: false,
            role: None,
            peer: false,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        },
        emit,
        Some(Box::new(move |outcome| {
            let _ = local_done_tx.send(outcome);
        })),
    )
    .await
    .unwrap();

    send_prompt(
        &alice_peers,
        "@claude REMOTE-TURN-ONE answer in the studio account",
    );
    let local_outcome = tokio::time::timeout(Duration::from_secs(30), local_done)
        .await
        .expect("the laptop turn finished")
        .unwrap();
    assert!(matches!(
        local_outcome,
        Some(seq_providers::failover::Outcome::Finished)
    ));
    until(
        "the first remote turn reaches the laptop",
        || heard_agent_answer(&alice.events, "REMOTE-TURN-ONE"),
        || {
            format!(
                "laptop events:\n{}\nstudio events:\n{}",
                all_events(&alice.events),
                all_events(&studio.events)
            )
        },
    )
    .await;

    let local_text = local_events
        .lock()
        .unwrap()
        .iter()
        .map(|ev| serde_json::to_string(ev).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        path_needles(&alice_account.home)
            .iter()
            .any(|p| local_text.contains(&format!("config_dir={p}"))),
        "laptop turn did not use Alice's account home: {local_text}"
    );
    assert!(
        !path_needles(&studio_account.home)
            .iter()
            .any(|p| local_text.contains(&format!("config_dir={p}"))),
        "the studio account entered the laptop turn: {local_text}"
    );

    let studio_text = all_events(&studio.events);
    assert!(
        studio_text.contains("REMOTE-TURN-ONE"),
        "the studio turn never ran: {studio_text}"
    );
    assert!(
        heard_path(&studio.events, "thread://event", &studio_account.home),
        "studio did not spawn Claude with its own account home: {studio_text}"
    );
    assert!(
        !heard_path(&studio.events, "thread://event", &alice_account.home),
        "Alice's account home entered the studio run: {studio_text}"
    );
    assert!(transcript_written(&studio_account.home));
    assert!(transcript_written(&alice_account.home));

    let second = claude_account(
        &alice_data,
        &alice_peer.home,
        "alice secondary",
        ALICE_SECOND_TOKEN,
    );
    Accounts::open(&alice_data, &alice_peer.home)
        .unwrap()
        .set_default("global", "claude", &second.id)
        .unwrap();
    let switched_thread = alice
        .api
        .store
        .lock()
        .unwrap()
        .create_thread_as(
            "Alice switched",
            "claude",
            None,
            "chat",
            Some(&alice_project.to_string_lossy()),
        )
        .unwrap();
    assert_eq!(
        alice.live.account_for(switched_thread, "claude").account_id,
        second.id,
        "the local default switch itself did not take effect"
    );

    send_prompt(
        &alice_peers,
        "@claude REMOTE-TURN-TWO the laptop default changed",
    );
    until(
        "the second remote turn reaches the laptop",
        || heard_agent_answer(&alice.events, "REMOTE-TURN-TWO"),
        || {
            format!(
                "laptop events:\n{}\nstudio events:\n{}",
                all_events(&alice.events),
                all_events(&studio.events)
            )
        },
    )
    .await;
    let studio_text = all_events(&studio.events);
    assert!(studio_text.contains("REMOTE-TURN-TWO"), "{studio_text}");
    assert!(
        heard_path(&studio.events, "thread://event", &studio_account.home),
        "after Alice switched defaults, studio stopped using its own account: {studio_text}"
    );
    assert!(
        !heard_path(&studio.events, "thread://event", &second.home),
        "Alice's second account entered the studio run: {studio_text}"
    );

    let wire = format!("{}\n{}", alice_peer.sent(), studio_peer.sent());
    assert!(
        wire.contains("REMOTE-TURN-ONE") && wire.contains("REMOTE-TURN-TWO"),
        "positive control: the tap did not read the peer frames"
    );
    for forbidden in [
        ALICE_TOKEN,
        ALICE_SECOND_TOKEN,
        STUDIO_TOKEN,
        &alice_account.id,
        &second.id,
        &studio_account.id,
        "CLAUDE_CONFIG_DIR",
        "default-claude",
    ] {
        assert!(
            !wire.contains(forbidden),
            "{forbidden} crossed the peer wire"
        );
    }
    for path in [
        &alice_account.home,
        &second.home,
        &studio_account.home,
        &alice_data,
        &studio_data,
    ] {
        assert!(
            !text_has_path(&wire, path),
            "config path {} crossed the peer wire",
            path.display()
        );
    }

    // The local runtime must not shut down with a pipe reader waiting on a warm Claude.
    let pids: Vec<u32> = std::fs::read_to_string(launches)
        .unwrap()
        .lines()
        .map(|s| s.parse().unwrap())
        .collect();
    let running = || {
        pids.iter()
            .copied()
            .any(sequence_core::process::pid_running)
    };
    assert!(running(), "a real fake Claude was still warm at teardown");
    let apps = [Arc::downgrade(&alice.live), Arc::downgrade(&studio.live)];
    drop((alice, studio));
    let stopped = tokio::time::timeout(Duration::from_secs(3), async {
        while running() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    if stopped.is_err() {
        // Even a failing regression must release the reader before Tokio shuts down.
        for live in apps.iter().filter_map(std::sync::Weak::upgrade) {
            live.close_sessions();
        }
        panic!("fake Claude outlived the paired apps: {pids:?}");
    }
}

struct EnvVar(&'static str);
impl EnvVar {
    fn set(key: &'static str, value: &Path) -> EnvVar {
        std::env::set_var(key, value);
        EnvVar(key)
    }
}
impl Drop for EnvVar {
    fn drop(&mut self) {
        std::env::remove_var(self.0);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fallback_default_claude_home_is_the_executing_machines_own_home() {
    let _serial = ENV.lock().await;
    let root = Tmp::new("fallback");
    let capture_path = root.0.join("fallback-home-capture.json");
    let _capture_env = EnvVar::set("FAKE_HOME_CAPTURE", &capture_path);
    let (
        PeeredApps {
            alice_peer,
            studio_peer,
            alice_data,
            studio_data,
            alice_peers,
            alice,
            studio,
            ..
        },
        (alice_account, studio_default),
    ) = peered_apps(&root, |alice_pc, studio_pc| {
        let alice_data = alice_pc.home.join("sequence-data");
        let alice_account =
            claude_account(&alice_data, &alice_pc.home, "alice personal", ALICE_TOKEN);
        let default_home = studio_pc.home.join(".claude");
        std::fs::create_dir_all(&default_home).unwrap();
        std::fs::write(default_home.join(".signed-in"), "").unwrap();
        std::fs::write(
            default_home.join(".credentials.json"),
            format!("{{\"token\":\"{STUDIO_TOKEN}\"}}"),
        )
        .unwrap();
        let studio_data = studio_pc.home.join("sequence-data");
        assert!(
            Accounts::open(&studio_data, &studio_pc.home)
                .unwrap()
                .list()
                .unwrap()
                .is_empty(),
            "the fallback case must start with no registered studio account"
        );
        (alice_account, default_home)
    });

    send_prompt(
        &alice_peers,
        "@claude REMOTE-FALLBACK-TURN use the studio default home",
    );
    until(
        "the fallback remote turn reaches the laptop",
        || heard_agent_answer(&alice.events, "REMOTE-FALLBACK-TURN"),
        || {
            format!(
                "laptop events:\n{}\nstudio events:\n{}",
                all_events(&alice.events),
                all_events(&studio.events)
            )
        },
    )
    .await;

    let capture: Value = serde_json::from_slice(&std::fs::read(&capture_path).unwrap()).unwrap();
    assert!(
        capture["CLAUDE_CONFIG_DIR"].is_null(),
        "fallback must not set CLAUDE_CONFIG_DIR: {capture}"
    );
    assert_eq!(
        PathBuf::from(capture["EFFECTIVE_CLAUDE_CONFIG_DIR"].as_str().unwrap()),
        studio_default,
        "the executing machine's fallback home was not used: {capture}"
    );
    #[cfg(not(windows))]
    assert_eq!(
        capture["HOME"].as_str(),
        Some(studio_peer.home.to_string_lossy().as_ref()),
        "the fallback run inherited or received the wrong machine home: {capture}"
    );
    #[cfg(windows)]
    assert_eq!(
        capture["USERPROFILE"].as_str(),
        Some(studio_peer.home.to_string_lossy().as_ref()),
        "the fallback run inherited or received the wrong machine home: {capture}"
    );
    assert!(
        all_events(&studio.events).contains("REMOTE-FALLBACK-TURN"),
        "the studio fallback turn never ran"
    );

    let wire = format!("{}\n{}", alice_peer.sent(), studio_peer.sent());
    assert!(
        wire.contains("REMOTE-FALLBACK-TURN"),
        "positive control: the tap did not read the peer frames"
    );
    for forbidden in [
        ALICE_TOKEN,
        STUDIO_TOKEN,
        &alice_account.id,
        "CLAUDE_CONFIG_DIR",
        "default-claude",
    ] {
        assert!(
            !wire.contains(forbidden),
            "{forbidden} crossed the peer wire"
        );
    }
    for path in [
        &alice_account.home,
        &studio_default,
        &alice_data,
        &studio_data,
    ] {
        assert!(
            !text_has_path(&wire, path),
            "config path {} crossed the peer wire",
            path.display()
        );
    }
}
