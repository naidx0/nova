//! Whole sessions over the real iroh transport, between endpoints on this machine (127.0.0.1, relays off, no
//! lookup services: nothing leaves the machine and no internet is needed). Each machine is its own `IrohNode` keyed
//! by its machine key, every chat and the social frames are channels on it, sealed end to end on top.
//! Covered: a friend code redeemed over the code's rendezvous, then a chat invitation and a framed prompt; an
//! invitation code that brings a stranger in; a streamed run resuming after the connection drops; a stranger refused
//! at the handshake before a single frame.
//! It runs in the workspace test (seq-relay's dev-dependency turns the feature on); alone:
//! `cargo test -p seq-peer --features iroh --test peer_suite iroh_e2e::`.
#![cfg(feature = "iroh")]

use seq_peer::code::Code;
use seq_peer::codes::{
    joiner_card, open_maker, CodeBook, CodeEvent, CodeSpec, RedeemReply, RedeemStep, Target,
};
use seq_peer::id::Identity;
use seq_peer::iroh::{IrohChannel, IrohNode, IrohOptions, Relays};
use seq_peer::member::{MemberEvent, MemberSession};
use seq_peer::prompt::VecSink;
use seq_peer::roster::MemberOp;
use seq_peer::social::{ChatInvitation, Friend, Profile, Social, Status};
use seq_peer::transport::{LinkStatus, PeerAddr, Rung};
use seq_peer::{ChatSpec, Consent, HostEvent, HostSession, KeyId, Policy, Sealed};
use sequence_core::group::{AgentOrigin, ChatMember};
use sequence_core::AgentEvent;
use std::time::{Duration, Instant};

const T0: i64 = 1_792_600_000_000;

fn opts() -> IrohOptions {
    IrohOptions {
        relays: Relays::Off,
        bind: Some("127.0.0.1:0".parse().unwrap()),
        redial_min: Duration::from_millis(100),
        redial_max: Duration::from_millis(800),
        ..IrohOptions::default()
    }
}

struct Pc {
    id: Identity,
    node: IrohNode,
}

impl Pc {
    fn new(seed: u8) -> Pc {
        Pc::with(seed, opts())
    }

    fn with(seed: u8, opts: IrohOptions) -> Pc {
        let id = Identity::from_seed(&[seed; 32]);
        let node = IrohNode::start(&id, opts).unwrap();
        assert!(
            wait(10, || node.status() == LinkStatus::Online
                && node.addr().is_some()),
            "the endpoint did not bind: {:?}",
            node.last_error()
        );
        Pc { id, node }
    }

    fn key(&self) -> KeyId {
        self.id.key()
    }

    fn addr(&self) -> PeerAddr {
        self.node.addr().unwrap()
    }

    fn channel(&self, name: &str) -> Sealed<IrohChannel> {
        Sealed::new(self.node.channel(name).unwrap(), self.id.clone())
    }
}

/// Run `step` until it says done, up to `secs` seconds.
fn wait(secs: u64, mut step: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if step() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

struct Clock(Instant);
impl Clock {
    fn now(&self) -> i64 {
        T0 + self.0.elapsed().as_millis() as i64
    }
}

struct Host {
    s: HostSession,
    t: Sealed<IrohChannel>,
    sink: VecSink,
}

impl Host {
    fn open(pc: &Pc, chat: &str) -> Host {
        let mut s = HostSession::open(
            pc.id.clone(),
            &Consent::acknowledge(&pc.id, T0),
            ChatSpec::new(chat, "Editor", "alex", "Alex"),
            Policy::default(),
            T0,
        )
        .unwrap();
        s.local_op(
            MemberOp::AddAgent {
                member: ChatMember::agent(
                    "claude",
                    "claude",
                    "claude",
                    AgentOrigin::AddedBy { by: "alex".into() },
                ),
                attribution: None,
            },
            T0,
        )
        .unwrap();
        Host {
            s,
            t: pc.channel(chat),
            sink: VecSink::default(),
        }
    }

    fn pump(&mut self, now: i64) {
        self.s.pump(&mut self.t, &mut self.sink, now);
    }
}

struct Member {
    s: MemberSession,
    t: Sealed<IrohChannel>,
    sink: VecSink,
}

impl Member {
    fn join(pc: &Pc, person: &str, name: &str, chat: &str, host: KeyId) -> Member {
        let mut s = MemberSession::new(
            pc.id.clone(),
            person,
            name,
            chat,
            host,
            None,
            Policy::default(),
        );
        s.set_consent(Consent::acknowledge(&pc.id, T0)).unwrap();
        Member {
            s,
            t: pc.channel(chat),
            sink: VecSink::default(),
        }
    }

    fn pump(&mut self, now: i64) {
        self.s.pump(&mut self.t, &mut self.sink, now);
    }

    fn welcomed(&self, person: &str) -> bool {
        self.s.roster().is_some_and(|r| r.person(person).is_some())
    }
}

/// The maker's app: every step a joiner sends goes to the code book, and the book's answer goes back.
fn answer_codes(pc: &Pc, book: &mut CodeBook, now: i64) {
    while let Some(call) = pc.node.next_redeem() {
        let id = book
            .code_at(&call.rendezvous)
            .map(|c| c.id.clone())
            .unwrap_or_default();
        let reply = book.redeem(&id, call.from, &call.step, now);
        call.answer(reply);
    }
}

#[test]
fn a_friend_code_then_an_invitation_then_a_framed_prompt_over_iroh() {
    let clock = Clock(Instant::now());
    let alex = Pc::new(1);
    let bo = Pc::new(2);
    // Alex makes a friend code (no relay here, so no hint) and opens its rendezvous.
    let mut book = CodeBook::new(alex.id.clone(), "alex", "Alex");
    book.set_addr(Some(alex.addr()));
    let (code, open) = book
        .create(CodeSpec::friend(), alex.node.relay_hint(), clock.now())
        .unwrap();
    assert_eq!(alex.node.relay_hint(), 0);
    let rv = alex.node.open_code(&code);
    assert!(wait(10, || rv.addr().is_some()));
    let rv_addr = rv.addr().unwrap().unwrap();
    assert_eq!(rv.rendezvous(), open.rendezvous);
    // Bo reads the link. Peek: who made it and what it is, before he says who he is.
    let code_b = Code::parse(&code.link()).unwrap();
    let ask = |step: RedeemStep, book: &mut CodeBook| -> RedeemReply {
        let mut r = bo.node.redeem(&code_b, Some(rv_addr.clone()), &step);
        let mut got = None;
        assert!(wait(20, || {
            answer_codes(&alex, book, clock.now());
            got = r.poll().cloned();
            got.is_some()
        }));
        got.unwrap().unwrap()
    };
    let offer = ask(RedeemStep::peek(&code_b), &mut book);
    let RedeemReply::Offer { maker, .. } = &offer else {
        panic!("{offer:?}")
    };
    let (maker_key, maker_card) = open_maker(&code_b, maker).unwrap();
    assert_eq!((maker_key, maker_card.name.as_str()), (alex.key(), "Alex"));
    // Join: waits for Alex's one yes.
    let card = joiner_card(
        &bo.id,
        &code_b,
        "bo",
        "Bo",
        Some(bo.addr()),
        None,
        clock.now(),
    );
    let join = RedeemStep::join(&code_b, card);
    assert!(matches!(
        ask(join.clone(), &mut book),
        RedeemReply::Pending { .. }
    ));
    let request = book.pending()[0].id.clone();
    let a = book.approve(&request, clock.now()).unwrap();
    // Alex's app: Bo is a friend; his machine may connect.
    let mut alex_social = Social::new(alex.id.clone(), Profile::new("Alex", T0), None).unwrap();
    alex_social
        .set_presence(Status::Busy, Some("reviewing the zebra parser"), T0 + 1)
        .unwrap();
    alex_social.add_friend(Friend {
        key: a.key,
        person_id: a.person_id.clone(),
        name: a.name.clone(),
        since: clock.now(),
        addr: a.addr.clone(),
    });
    alex.node.allow(a.key);
    alex.node.add_addr(a.key, a.addr.clone().unwrap());
    // Bo asks again with the same code: accepted. His app adds Alex.
    let RedeemReply::Accepted { maker, .. } = ask(join, &mut book) else {
        panic!("accepted after the yes")
    };
    let (ak, acard) = open_maker(&code_b, &maker).unwrap();
    let mut bo_social = Social::new(bo.id.clone(), Profile::new("Bo", T0), None).unwrap();
    bo_social.add_friend(Friend {
        key: ak,
        person_id: acard.person_id.clone(),
        name: acard.name.clone(),
        since: clock.now(),
        addr: acard.addr.clone(),
    });
    bo.node.allow(ak);
    bo.node.add_addr(ak, acard.addr.clone().unwrap());
    drop(rv);
    // Friends keep in touch: Bo keeps a connection to Alex; their profiles cross, sealed.
    let mut at = alex.channel("social");
    let mut bt = bo.channel("social");
    bo.node.keep(alex.key());
    assert!(
        wait(20, || {
            alex_social.pump(&mut at, clock.now());
            bo_social.pump(&mut bt, clock.now());
            bo_social
                .profile_of(&alex.key())
                .is_some_and(|p| p.activity.as_deref() == Some("reviewing the zebra parser"))
                && alex_social.profile_of(&bo.key()).is_some()
        }),
        "profiles crossed: {:?} {:?}",
        bo.node.last_error(),
        alex.node.last_error()
    );
    // Alex hosts a chat and invites his friend Bo: Bo accepts and is in at once.
    let mut host = Host::open(&alex, "c1");
    host.s
        .local_op(
            MemberOp::AddKnown {
                id: "bo".into(),
                name: "Bo".into(),
                key: bo.key(),
                access: None,
            },
            clock.now(),
        )
        .unwrap();
    alex_social
        .invite(&ChatInvitation {
            chat_id: "c1".into(),
            title: "Editor".into(),
            host: alex.key(),
            host_addr: Some(alex.addr()),
            by: "alex".into(),
            by_name: "Alex".into(),
            to: bo.key(),
            expires_at: clock.now() + 3_600_000,
            sender: None,
            at: None,
        })
        .unwrap();
    assert!(wait(20, || {
        host.pump(clock.now());
        alex_social.pump(&mut at, clock.now());
        bo_social.pump(&mut bt, clock.now());
        !bo_social.invitations().is_empty()
    }));
    let inv = bo_social.take_invitation("c1").unwrap();
    let mut m = Member::join(&bo, "bo", "Bo", &inv.chat_id, inv.host);
    assert!(
        wait(20, || {
            host.pump(clock.now());
            m.pump(clock.now());
            m.welcomed("bo")
        }),
        "welcomed"
    );
    // Bo prompts Alex's agent: it runs on Alex's machine, on Alex's plan, framed as a peer's words.
    m.s.send_prompt(
        "please check the zebra parser",
        &["claude".to_string()],
        clock.now(),
    )
    .unwrap();
    assert!(wait(20, || {
        host.pump(clock.now());
        m.pump(clock.now());
        !host.sink.0.is_empty()
    }));
    let p = &host.sink.0[0];
    assert_eq!((p.agent.as_str(), p.from.as_str()), ("claude", "bo"));
    assert_eq!(p.billed_to, "alex");
    assert_eq!(p.from_key, bo.key());
    assert!(!p.own);
    assert!(p.text.contains("<peer-message"), "{}", p.text);
    assert!(p.text.contains("please check the zebra parser"));
    assert!(alex.node.stats().frames_in > 0 && bo.node.stats().frames_in > 0);
    // Straight between the two machines, no relay in the path.
    let link = alex
        .node
        .peers()
        .into_iter()
        .find(|p| p.key == bo.key())
        .unwrap();
    assert!(link.direct && link.rung == Some(Rung::Lan), "{link:?}");
}

#[test]
fn a_relay_that_does_not_answer_does_not_stop_two_machines_on_one_network() {
    let clock = Clock(Instant::now());
    // Nothing listens there: every attempt to reach the relay is refused.
    let dead = || IrohOptions {
        relays: Relays::Custom(vec!["https://127.0.0.1:1".into()]),
        ..opts()
    };
    let alex = Pc::with(31, dead());
    let bo = Pc::with(32, dead());
    assert_eq!(alex.addr().relay, None, "no relay ever answered");
    // The list says which relay does not answer.
    assert!(
        wait(30, || alex
            .node
            .relays()
            .iter()
            .any(|r| r.state == "unreachable")),
        "{:?}",
        alex.node.relays()
    );
    let listed = alex.node.relays();
    assert_eq!(
        (listed.len(), listed[0].url.as_str()),
        (1, "https://127.0.0.1:1/")
    );
    assert!(
        Pc::new(33).node.relays().is_empty(),
        "relays off: none listed"
    );
    let mut host = Host::open(&alex, "c5");
    let known = MemberOp::AddKnown {
        id: "bo".into(),
        name: "Bo".into(),
        key: bo.key(),
        access: None,
    };
    host.s.local_op(known, clock.now()).unwrap();
    alex.node.allow(bo.key());
    bo.node.add_addr(alex.key(), alex.addr());
    bo.node.keep(alex.key());
    let mut m = Member::join(&bo, "bo", "Bo", "c5", alex.key());
    assert!(wait(20, || {
        host.pump(clock.now());
        m.pump(clock.now());
        m.welcomed("bo")
    }));
    for (pc, other) in [(&alex, &bo), (&bo, &alex)] {
        let links = pc.node.peers();
        let link = links.iter().find(|p| p.key == other.key()).unwrap();
        assert_eq!((link.rung, link.direct), (Some(Rung::Lan), true));
    }
}

#[test]
fn an_invitation_code_brings_a_stranger_into_a_chat_over_iroh() {
    let clock = Clock(Instant::now());
    let alex = Pc::new(11);
    let cy = Pc::new(12);
    let mut host = Host::open(&alex, "c2");
    let mut book = CodeBook::new(alex.id.clone(), "alex", "Alex");
    let target = Target::Chat {
        chat_id: "c2".into(),
        title: "Editor".into(),
        host: alex.key(),
        host_addr: Some(alex.addr()),
    };
    let (code, _) = book
        .create(
            CodeSpec::invitation(target).auto_accept(true),
            0,
            clock.now(),
        )
        .unwrap();
    let rv = alex.node.open_code(&code);
    assert!(wait(10, || rv.addr().is_some()));
    let hint = rv.addr().unwrap().unwrap();
    let card = joiner_card(
        &cy.id,
        &code,
        "cy",
        "Cy",
        Some(cy.addr()),
        None,
        clock.now(),
    );
    let mut r = cy
        .node
        .redeem(&code, Some(hint), &RedeemStep::join(&code, card));
    let mut reply = None;
    assert!(wait(20, || {
        answer_codes(&alex, &mut book, clock.now());
        // Alex's app acts on the admission: a roster entry signed by Alex, and Cy's machine may connect.
        for ev in book.take_events() {
            if let CodeEvent::Admitted { admission } = ev {
                host.s
                    .local_op(
                        MemberOp::Admit {
                            id: admission.person_id.clone(),
                            name: admission.name.clone(),
                            key: admission.key,
                            access: None,
                        },
                        clock.now(),
                    )
                    .unwrap();
                alex.node.allow(admission.key);
            }
        }
        reply = r.poll().cloned();
        reply.is_some()
    }));
    let Ok(RedeemReply::Accepted {
        target:
            Some(Target::Chat {
                host: h,
                host_addr,
                chat_id,
                ..
            }),
        ..
    }) = reply.unwrap()
    else {
        panic!("accepted into the chat")
    };
    cy.node.add_addr(h, host_addr.unwrap());
    cy.node.keep(h);
    let mut m = Member::join(&cy, "cy", "Cy", &chat_id, h);
    assert!(wait(20, || {
        host.pump(clock.now());
        m.pump(clock.now());
        m.welcomed("cy")
    }));
    assert!(host.s.roster().person("cy").is_some());
}

#[test]
fn a_streamed_run_resumes_after_the_connection_drops() {
    let clock = Clock(Instant::now());
    let alex = Pc::new(21);
    let bo = Pc::new(22);
    let mut host = Host::open(&alex, "c3");
    host.s
        .local_op(
            MemberOp::AddKnown {
                id: "bo".into(),
                name: "Bo".into(),
                key: bo.key(),
                access: None,
            },
            clock.now(),
        )
        .unwrap();
    alex.node.allow(bo.key());
    bo.node.add_addr(alex.key(), alex.addr());
    bo.node.keep(alex.key());
    let mut m = Member::join(&bo, "bo", "Bo", "c3", alex.key());
    assert!(wait(20, || {
        host.pump(clock.now());
        m.pump(clock.now());
        m.welcomed("bo")
    }));
    m.s.take_events();
    let dials_before = bo.node.stats().dials;
    let mut expected = String::new();
    let mut downs = 0;
    for i in 0..300 {
        let w = format!("w{i} ");
        expected.push_str(&w);
        host.s
            .agent_event(
                "r1",
                "claude",
                AgentEvent::Text {
                    delta: w,
                    phase: None,
                },
                clock.now(),
            )
            .unwrap();
        if i == 100 {
            // The connection drops in the middle of the run (both ends hear it).
            alex.node.drop_peer(&bo.key());
        }
        host.pump(clock.now());
        m.pump(clock.now());
        for e in m.s.take_events() {
            if matches!(e, MemberEvent::Welcome { .. }) {
                downs += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    host.s.agent_done("r1");
    // The redial runs on a 1 s tick, so the welcome can land after the loop: count it here too.
    let done = wait(30, || {
        host.pump(clock.now());
        m.pump(clock.now());
        for e in m.s.take_events() {
            if matches!(e, MemberEvent::Welcome { .. }) {
                downs += 1;
            }
        }
        m.s.stream("r1").is_some_and(|r| r.text() == expected)
    });
    assert!(
        done,
        "the run arrived whole after the drop: {} of {} bytes; {:?}",
        m.s.stream("r1").map_or(0, |r| r.text().len()),
        expected.len(),
        bo.node.last_error()
    );
    assert!(downs >= 1, "the member was welcomed again after the drop");
    assert!(
        bo.node.stats().dials > dials_before,
        "the member dialed again"
    );
}

#[test]
fn a_stranger_is_refused_at_the_handshake_before_a_single_frame() {
    let clock = Clock(Instant::now());
    let alex = Pc::new(31);
    let bo = Pc::new(32);
    let eve = Pc::new(39);
    let mut host = Host::open(&alex, "c4");
    host.s
        .local_op(
            MemberOp::AddKnown {
                id: "bo".into(),
                name: "Bo".into(),
                key: bo.key(),
                access: None,
            },
            clock.now(),
        )
        .unwrap();
    alex.node.allow(bo.key());
    for pc in [&bo, &eve] {
        pc.node.add_addr(alex.key(), alex.addr());
        pc.node.keep(alex.key());
    }
    let mut mb = Member::join(&bo, "bo", "Bo", "c4", alex.key());
    let mut me = Member::join(&eve, "eve", "Eve", "c4", alex.key());
    // Positive control: Bo is welcomed.
    assert!(wait(20, || {
        host.pump(clock.now());
        mb.pump(clock.now());
        me.pump(clock.now());
        mb.welcomed("bo")
    }));
    // Eve keeps dialing for a while: every connection is closed at the handshake.
    wait(3, || {
        host.pump(clock.now());
        mb.pump(clock.now());
        me.pump(clock.now());
        false
    });
    assert!(alex.node.stats().refused >= 1, "{:?}", alex.node.stats());
    assert!(!eve.node.connected(&alex.key()));
    assert!(me.s.roster().is_none(), "Eve never got a welcome");
    assert!(
        eve.node
            .last_error()
            .is_some_and(|e| e.contains("does not let this one in") || e.contains("cannot reach")),
        "{:?}",
        eve.node.last_error()
    );
    // The host never saw a frame from her: no join request, nothing dropped, nothing refused in the session.
    assert!(host.s.join_requests().is_empty());
    let evs = host.s.take_events();
    assert!(
        !evs.iter().any(|e| matches!(
            e,
            HostEvent::Dropped { from, .. } | HostEvent::Refused { key: from, .. } if *from == eve.key()
        )),
        "{evs:?}"
    );
    // A guessed code reaches nobody: its rendezvous key is not the endpoint at that address.
    let mut book = CodeBook::new(alex.id.clone(), "alex", "Alex");
    let (code, _) = book.create(CodeSpec::friend(), 0, clock.now()).unwrap();
    let rv = alex.node.open_code(&code);
    assert!(wait(10, || rv.addr().is_some()));
    let guess = Code::generate(seq_peer::code::CodeKind::Friend, 0).unwrap();
    let mut r = eve
        .node
        .redeem(&guess, rv.addr().unwrap().ok(), &RedeemStep::peek(&guess));
    let mut got = None;
    assert!(wait(30, || {
        answer_codes(&alex, &mut book, clock.now());
        got = r.poll().cloned();
        got.is_some()
    }));
    assert!(got.unwrap().is_err(), "a guessed code gets no answer");
    assert!(alex.node.next_redeem().is_none());
}
