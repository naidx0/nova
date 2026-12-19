//! Slice 5: whole sessions over sealed transports. A tap under each machine's sealing layer records every byte that
//! leaves it, which is all a relay ever gets. The same chat runs twice: unsealed (the control: the tap sees the words)
//! and sealed (the tap sees none of them), and both runs must work the same.
use seq_peer::blob;
use seq_peer::id::Identity;
use seq_peer::member::{MemberEvent, MemberSession};
use seq_peer::prompt::VecSink;
use seq_peer::roster::{invite_hash, MemberOp};
use seq_peer::transport::{LinkStatus, MemHub, Received, Route, Transport, TransportError};
use seq_peer::wire::{Presence, PresenceState};
use seq_peer::{ChatSpec, Consent, HostSession, KeyId, Policy, Sealed};
use sequence_core::group::{AgentOrigin, ChatMember};
use sequence_core::sync::Mutex;
use sequence_core::AgentEvent;
use std::sync::Arc;

const T0: i64 = 1_792_600_000_000;

/// Records every frame a machine sends, then passes it on.
struct Tap<T: Transport> {
    inner: T,
    rec: Arc<Mutex<Vec<u8>>>,
}

impl<T: Transport> Transport for Tap<T> {
    fn local(&self) -> KeyId {
        self.inner.local()
    }
    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        {
            let mut r = self.rec.lock().unwrap();
            r.extend_from_slice(&bytes);
            r.push(b'\n');
        }
        self.inner.send(to, bytes)
    }
    fn try_recv(&mut self) -> Option<Received> {
        self.inner.try_recv()
    }
    fn status(&self) -> LinkStatus {
        self.inner.status()
    }
}

fn link(
    hub: &MemHub,
    id: &Identity,
    rec: &Arc<Mutex<Vec<u8>>>,
    sealed: bool,
) -> Box<dyn Transport> {
    let tap = Tap {
        inner: hub.connect(id.key()),
        rec: rec.clone(),
    };
    if sealed {
        Box::new(Sealed::new(tap, id.clone()))
    } else {
        Box::new(tap)
    }
}

const FILE: &[u8] = b"MAGICFILE: the roadmap for next quarter";

struct Outcome {
    wire: Vec<u8>,
    host_prompts: usize,
    ana_stream: String,
    bo_file: Option<Vec<u8>>,
    bo_thread: Vec<String>,
    bo_presence: bool,
}

/// Alex hosts; Ana and Bo join with invites. Ana prompts Alex's agent, which streams an answer; Bo shares a file
/// Ana fetches; Ana opens a side thread with Bo and says what she is doing.
fn chat(sealed: bool) -> Outcome {
    let hub = MemHub::new(4096);
    let rec = Arc::new(Mutex::new(vec![]));
    let alex = Identity::from_seed(&[1; 32]);
    let ana_id = Identity::from_seed(&[2; 32]);
    let bo_id = Identity::from_seed(&[3; 32]);
    let mut host = HostSession::open(
        alex.clone(),
        &Consent::acknowledge(&alex, T0),
        ChatSpec::new("c1", "Secret project", "alex", "Alex"),
        Policy::default(),
        T0,
    )
    .unwrap();
    host.local_op(
        MemberOp::AddAgent {
            member: ChatMember::agent(
                "claude",
                "Claude",
                "claude",
                AgentOrigin::AddedBy { by: "alex".into() },
            ),
            attribution: None,
        },
        T0,
    )
    .unwrap();
    for code in ["code-ana", "code-bo"] {
        host.local_op(
            MemberOp::Invite {
                code_hash: invite_hash(code),
                expires_at: T0 + 3_600_000,
                // An invite waits for a yes unless it is auto-accept; this test is about
                // what happens after the join, so its invite is auto-accept.
                auto_accept: true,
            },
            T0,
        )
        .unwrap();
    }
    let mut ht = link(&hub, &alex, &rec, sealed);
    let mut hsink = VecSink::default();
    let member = |id: &Identity, p: &str, n: &str, code: &str| {
        let mut s = MemberSession::new(
            id.clone(),
            p,
            n,
            "c1",
            alex.key(),
            Some(code.into()),
            Policy::default(),
        );
        s.set_consent(Consent::acknowledge(id, T0)).unwrap();
        s
    };
    let mut ana = member(&ana_id, "ana", "Ana", "code-ana");
    let mut bo = member(&bo_id, "bo", "Bo", "code-bo");
    let mut at = link(&hub, &ana_id, &rec, sealed);
    let mut bt = link(&hub, &bo_id, &rec, sealed);
    let (mut asink, mut bsink) = (VecSink::default(), VecSink::default());
    let mut now = T0;
    let (mut ana_ev, mut bo_ev) = (vec![], vec![]);
    let mut step = |host: &mut HostSession,
                    ana: &mut MemberSession,
                    bo: &mut MemberSession,
                    hsink: &mut VecSink,
                    now: &mut i64,
                    rounds: usize| {
        for _ in 0..rounds {
            *now += 20;
            host.pump(ht.as_mut(), hsink, *now);
            ana.pump(at.as_mut(), &mut asink, *now);
            bo.pump(bt.as_mut(), &mut bsink, *now);
            ana_ev.extend(ana.take_events());
            bo_ev.extend(bo.take_events());
        }
    };
    step(&mut host, &mut ana, &mut bo, &mut hsink, &mut now, 60);
    assert!(host.roster().person("ana").is_some() && host.roster().person("bo").is_some());
    ana.send_text(
        "purple elephant: @claude please review the zebra module",
        &["claude".to_string()],
        now,
    )
    .unwrap();
    step(&mut host, &mut ana, &mut bo, &mut hsink, &mut now, 30);
    for w in ["striped ", "answer ", "from ", "claude"] {
        host.agent_event(
            "r1",
            "claude",
            AgentEvent::Text {
                delta: w.into(),
                phase: None,
            },
            now,
        )
        .unwrap();
        step(&mut host, &mut ana, &mut bo, &mut hsink, &mut now, 2);
    }
    host.agent_done("r1");
    let hash = blob::file_hash(FILE);
    bo.share("roadmap.txt", "text/plain", FILE, None, now)
        .unwrap();
    step(&mut host, &mut ana, &mut bo, &mut hsink, &mut now, 60);
    ana.send_thread("lunch at the noodle bar?", &["bo".to_string()], now)
        .unwrap();
    // Ana and Bo are friends, so her app lets this chat see what she is doing (activity
    // is for friends and teammates only); the point here is that it then travels sealed.
    ana.set_share_activity(true);
    ana.send_presence(
        Presence {
            member: "ana".into(),
            state: PresenceState::Online,
            doing: Some("editing quarterly plan".into()),
            agents: vec![],
        },
        now,
    );
    step(&mut host, &mut ana, &mut bo, &mut hsink, &mut now, 40);
    ana.fetch(&hash, now).unwrap();
    step(&mut host, &mut ana, &mut bo, &mut hsink, &mut now, 60);
    let wire = rec.lock().unwrap().clone();
    Outcome {
        wire,
        host_prompts: hsink.0.len(),
        ana_stream: ana.stream("r1").map(|r| r.text()).unwrap_or_default(),
        bo_file: ana.file(&hash).map(|b| b.to_vec()),
        bo_thread: bo_ev
            .iter()
            .filter_map(|e| match e {
                MemberEvent::Thread { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect(),
        bo_presence: bo_ev
            .iter()
            .any(|e| matches!(e, MemberEvent::Presence { .. })),
    }
}

/// Words that must never be readable on the wire: what people wrote, the agent's answer, the file, names, the
/// invite codes and the chat's title.
const SECRETS: [&str; 10] = [
    "purple elephant",
    "zebra module",
    "striped",
    "noodle bar",
    "quarterly plan",
    "TUFHSUNGSUxF", // the file's first bytes, base64 encoded as a chunk carries them
    "roadmap.txt",
    "code-ana",
    "Secret project",
    r#"\"name\":\"Ana\""#, // her name in her hello, as it sits inside the signed body
];

fn seen(wire: &[u8], what: &str) -> bool {
    wire.windows(what.len()).any(|w| w == what.as_bytes())
}

#[test]
fn the_same_chat_works_sealed_and_the_wire_carries_none_of_its_words() {
    let plain = chat(false);
    let sealed = chat(true);
    // Both runs did everything.
    for o in [&plain, &sealed] {
        assert_eq!(o.host_prompts, 1);
        assert_eq!(o.ana_stream, "striped answer from claude");
        assert_eq!(o.bo_file.as_deref(), Some(FILE));
        assert_eq!(o.bo_thread, ["lunch at the noodle bar?"]);
        assert!(o.bo_presence);
    }
    // The control: without sealing the tap reads every word, so the tap and the words are right.
    for s in SECRETS {
        assert!(seen(&plain.wire, s), "the control should show {s:?}");
    }
    // Sealed: none of them.
    assert!(sealed.wire.len() > 5_000, "traffic went through the tap");
    for s in SECRETS {
        assert!(!seen(&sealed.wire, s), "{s:?} is readable on the wire");
    }
    // Every sealed frame is a sealed frame, nothing else.
    for line in sealed.wire.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        assert!(
            line.starts_with(b"s1."),
            "{}",
            String::from_utf8_lossy(line)
        );
    }
}

#[test]
fn a_sealed_machine_refuses_an_unsealed_one() {
    let hub = MemHub::new(64);
    let alex = Identity::from_seed(&[1; 32]);
    let eve = Identity::from_seed(&[9; 32]);
    let mut host = Sealed::new(hub.connect(alex.key()), alex.clone());
    let mut plain = hub.connect(eve.key());
    while host.try_recv().is_some() {}
    plain
        .send(
            &Route::Peer(alex.key()),
            b"{\"v\":1,\"key\":\"x\"}".to_vec(),
        )
        .unwrap();
    assert!(
        std::iter::from_fn(|| host.try_recv()).all(|r| !matches!(r, Received::Frame { .. })),
        "nothing unsealed reaches the session"
    );
    assert_eq!(host.stats().dropped, 1);
}

#[test]
fn a_sealed_chat_survives_a_lossy_link() {
    use seq_peer::transport::Faults;
    use seq_peer::HostEvent;
    let hub = MemHub::new(4096);
    hub.set_faults(Faults {
        drop_pct: 15,
        dup_pct: 10,
        reorder_pct: 10,
        seed: 42,
    });
    let rec = Arc::new(Mutex::new(vec![]));
    let alex = Identity::from_seed(&[1; 32]);
    let ana_id = Identity::from_seed(&[2; 32]);
    let mut host = HostSession::open(
        alex.clone(),
        &Consent::acknowledge(&alex, T0),
        ChatSpec::new("c1", "Lossy", "alex", "Alex"),
        Policy::default(),
        T0,
    )
    .unwrap();
    host.local_op(
        MemberOp::Invite {
            code_hash: invite_hash("c"),
            expires_at: T0 + 3_600_000,
            // An invite waits for a yes unless it is auto-accept; this test is about
            // what happens after the join, so its invite is auto-accept.
            auto_accept: true,
        },
        T0,
    )
    .unwrap();
    let mut ht = link(&hub, &alex, &rec, true);
    let mut ana = MemberSession::new(
        ana_id.clone(),
        "ana",
        "Ana",
        "c1",
        alex.key(),
        Some("c".into()),
        Policy::default(),
    );
    let mut at = link(&hub, &ana_id, &rec, true);
    let (mut hs, mut asink) = (VecSink::default(), VecSink::default());
    let mut now = T0;
    let mut got: Vec<String> = vec![];
    let mut queued = false;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while got.len() < 30 {
        assert!(
            std::time::Instant::now() < end,
            "only {} arrived",
            got.len()
        );
        now += 50;
        host.pump(ht.as_mut(), &mut hs, now);
        ana.pump(at.as_mut(), &mut asink, now);
        if !queued && ana.roster().is_some_and(|r| r.person("ana").is_some()) {
            for i in 0..30 {
                ana.send_text(&format!("m{i}"), &[], now).unwrap();
            }
            queued = true;
        }
        got.extend(host.take_events().into_iter().filter_map(|e| match e {
            HostEvent::Message { text, .. } => Some(text),
            _ => None,
        }));
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(
        got,
        (0..30).map(|i| format!("m{i}")).collect::<Vec<_>>(),
        "each once, in order"
    );
    assert!(hub.dropped() > 0, "the link really lost frames");
}
