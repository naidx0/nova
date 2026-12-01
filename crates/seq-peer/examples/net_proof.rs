//! Two processes, two machines' worth of network: the friend code, the yes, the chat invitation and a framed prompt over
//! iroh with relays off, between addresses that are not loopback. Run one in each of two network namespaces (see
//! `scripts/net-proof.sh`, which builds the routed network and runs both):
//!   net_proof maker  <bind-ip> <dir>
//!   net_proof joiner <bind-ip> <dir>
//! `dir` is shared and carries the code and the rendezvous address, which a real code carries in its relay hint. Prints
//! `PROVED` and exits 0 on success, anything else on failure. Nothing leaves the machine except to the other process.
use seq_peer::code::Code;
use seq_peer::codes::{joiner_card, open_maker, CodeBook, CodeSpec, RedeemReply, RedeemStep};
use seq_peer::id::Identity;
use seq_peer::iroh::{IrohChannel, IrohNode, IrohOptions, Relays};
use seq_peer::member::MemberSession;
use seq_peer::prompt::VecSink;
use seq_peer::roster::MemberOp;
use seq_peer::social::{ChatInvitation, Friend, Profile, Social};
use seq_peer::transport::{LinkStatus, PeerAddr};
use seq_peer::{ChatSpec, Consent, HostSession, Policy, Sealed};
use sequence_core::group::{AgentOrigin, ChatMember};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const T0: i64 = 1_792_600_000_000;

fn wait(secs: u64, mut step: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if step() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn now(t: &Instant) -> i64 {
    T0 + t.elapsed().as_millis() as i64
}

struct Pc {
    id: Identity,
    node: IrohNode,
}

fn start(seed: u8, ip: &str) -> Pc {
    let id = Identity::from_seed(&[seed; 32]);
    let node = IrohNode::start(
        &id,
        IrohOptions {
            relays: Relays::Off,
            bind: Some(format!("{ip}:0").parse().expect("a bind ip")),
            redial_min: Duration::from_millis(200),
            redial_max: Duration::from_secs(2),
            ..IrohOptions::default()
        },
    )
    .expect("start");
    assert!(
        wait(15, || node.status() == LinkStatus::Online
            && node.addr().is_some()),
        "no endpoint: {:?}",
        node.last_error()
    );
    Pc { id, node }
}

fn channel(pc: &Pc, name: &str) -> Sealed<IrohChannel> {
    Sealed::new(pc.node.channel(name).expect("channel"), pc.id.clone())
}

fn put(dir: &Path, name: &str, v: &str) {
    let tmp = dir.join(format!(".{name}.tmp"));
    std::fs::write(&tmp, v).expect("write");
    std::fs::rename(tmp, dir.join(name)).expect("rename");
}

fn get(dir: &Path, name: &str, secs: u64) -> String {
    let p = dir.join(name);
    assert!(wait(secs, || p.exists()), "{name} never appeared");
    std::fs::read_to_string(p).expect("read")
}

fn maker(ip: &str, dir: &Path) {
    let clock = Instant::now();
    let alex = start(1, ip);
    let mut book = CodeBook::new(alex.id.clone(), "alex", "Alex");
    book.set_addr(alex.node.addr());
    let (code, _) = book
        .create(CodeSpec::friend(), alex.node.relay_hint(), now(&clock))
        .expect("code");
    let rv = alex.node.open_code(&code);
    assert!(wait(15, || rv.addr().is_some()), "no rendezvous");
    let rv_addr = rv.addr().unwrap().expect("rv addr");
    put(dir, "rv.json", &serde_json::to_string(&rv_addr).unwrap());
    put(dir, "code", &code.link());
    println!(
        "maker: code made, waiting for the joiner at {:?}",
        alex.node.addr()
    );

    // Answer redemptions until the joiner has asked, say yes once, then keep answering until it is accepted.
    let mut approved: Option<seq_peer::codes::Admission> = None;
    assert!(
        wait(60, || {
            while let Some(call) = alex.node.next_redeem() {
                let id = book
                    .code_at(&call.rendezvous)
                    .map(|c| c.id.clone())
                    .unwrap_or_default();
                let reply = book.redeem(&id, call.from, &call.step, now(&clock));
                call.answer(reply);
            }
            if approved.is_none() {
                if let Some(r) = book.pending().first().map(|r| r.id.clone()) {
                    approved = Some(book.approve(&r, now(&clock)).expect("approve"));
                    println!("maker: said yes");
                }
            }
            approved.is_some() && dir.join("accepted").exists()
        }),
        "the joiner was never accepted"
    );
    let a = approved.unwrap();
    let mut social = Social::new(alex.id.clone(), Profile::new("Alex", T0), None).unwrap();
    social.add_friend(Friend {
        key: a.key,
        person_id: a.person_id.clone(),
        name: a.name.clone(),
        since: now(&clock),
        addr: a.addr.clone(),
    });
    alex.node.allow(a.key);
    alex.node
        .add_addr(a.key, a.addr.clone().expect("joiner addr"));

    let mut host = HostSession::open(
        alex.id.clone(),
        &Consent::acknowledge(&alex.id, T0),
        ChatSpec::new("c1", "Editor", "alex", "Alex"),
        Policy::default(),
        T0,
    )
    .unwrap();
    host.local_op(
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
    host.local_op(
        MemberOp::AddKnown {
            id: "bo".into(),
            name: "Bo".into(),
            key: a.key,
            access: None,
        },
        now(&clock),
    )
    .unwrap();
    let mut ht = channel(&alex, "c1");
    let mut st = channel(&alex, "social");
    let mut sink = VecSink::default();
    social
        .invite(&ChatInvitation {
            chat_id: "c1".into(),
            title: "Editor".into(),
            host: alex.id.key(),
            host_addr: alex.node.addr(),
            by: "alex".into(),
            by_name: "Alex".into(),
            to: a.key,
            expires_at: now(&clock) + 3_600_000,
            sender: None,
            at: None,
        })
        .unwrap();
    assert!(
        wait(60, || {
            host.pump(&mut ht, &mut sink, now(&clock));
            social.pump(&mut st, now(&clock));
            !sink.0.is_empty()
        }),
        "no prompt arrived: {:?}",
        alex.node.last_error()
    );
    let p = &sink.0[0];
    assert_eq!(
        (p.agent.as_str(), p.from.as_str(), p.billed_to.as_str()),
        ("claude", "bo", "alex")
    );
    assert_eq!(p.from_key, a.key);
    put(dir, "proved", "1");
    println!(
        "PROVED maker: a prompt from another machine reached {} on this plan",
        p.agent
    );
}

fn joiner(ip: &str, dir: &Path) {
    let clock = Instant::now();
    let bo = start(2, ip);
    let rv_addr: PeerAddr = serde_json::from_str(&get(dir, "rv.json", 30)).unwrap();
    let code = Code::parse(&get(dir, "code", 30)).expect("code");
    let ask = |step: RedeemStep| -> RedeemReply {
        let mut r = bo.node.redeem(&code, Some(rv_addr.clone()), &step);
        let mut got = None;
        assert!(
            wait(40, || {
                got = r.poll().cloned();
                got.is_some()
            }),
            "no answer from the maker: {:?}",
            bo.node.last_error()
        );
        got.unwrap().expect("redeem")
    };
    let RedeemReply::Offer { maker, .. } = ask(RedeemStep::peek(&code)) else {
        panic!("no offer")
    };
    let (maker_key, card) = open_maker(&code, &maker).expect("maker card");
    println!(
        "joiner: the code is from {} (safety number {})",
        card.name,
        maker_key.fingerprint()
    );
    let join = RedeemStep::join(
        &code,
        joiner_card(&bo.id, &code, "bo", "Bo", bo.node.addr(), None, now(&clock)),
    );
    assert!(
        matches!(ask(join.clone()), RedeemReply::Pending { .. }),
        "expected to wait for a yes"
    );
    println!("joiner: asked, waiting for the yes");
    let accepted = loop {
        std::thread::sleep(Duration::from_millis(500));
        if let RedeemReply::Accepted { maker, .. } = ask(join.clone()) {
            break maker;
        }
    };
    let (ak, acard) = open_maker(&code, &accepted).expect("maker card");
    put(dir, "accepted", "1");
    let mut social = Social::new(bo.id.clone(), Profile::new("Bo", T0), None).unwrap();
    social.add_friend(Friend {
        key: ak,
        person_id: acard.person_id.clone(),
        name: acard.name.clone(),
        since: now(&clock),
        addr: acard.addr.clone(),
    });
    bo.node.allow(ak);
    bo.node
        .add_addr(ak, acard.addr.clone().expect("maker addr"));
    bo.node.keep(ak);
    let mut st = channel(&bo, "social");
    assert!(
        wait(60, || {
            social.pump(&mut st, now(&clock));
            !social.invitations().is_empty()
        }),
        "no chat invitation: {:?}",
        bo.node.last_error()
    );
    let inv = social.take_invitation("c1").expect("invitation");
    let mut m = MemberSession::new(
        bo.id.clone(),
        "bo",
        "Bo",
        &inv.chat_id,
        inv.host,
        None,
        Policy::default(),
    );
    m.set_consent(Consent::acknowledge(&bo.id, T0)).unwrap();
    let mut mt = channel(&bo, &inv.chat_id);
    let mut sink = VecSink::default();
    assert!(
        wait(60, || {
            m.pump(&mut mt, &mut sink, now(&clock));
            m.roster().is_some_and(|r| r.person("bo").is_some())
        }),
        "never welcomed into the chat"
    );
    m.send_prompt(
        "please check the zebra parser",
        &["claude".to_string()],
        now(&clock),
    )
    .unwrap();
    assert!(
        wait(60, || {
            m.pump(&mut mt, &mut sink, now(&clock));
            social.pump(&mut st, now(&clock));
            dir.join("proved").exists()
        }),
        "the maker never confirmed the prompt"
    );
    println!("PROVED joiner: friend code, yes, invitation and prompt across the network");
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() != 4 {
        eprintln!("usage: net_proof maker|joiner <bind-ip> <dir>");
        std::process::exit(2);
    }
    let dir = PathBuf::from(&a[3]);
    std::fs::create_dir_all(&dir).expect("dir");
    let r = std::panic::catch_unwind(|| match a[1].as_str() {
        "maker" => maker(&a[2], &dir),
        "joiner" => joiner(&a[2], &dir),
        other => panic!("unknown role {other}"),
    });
    if r.is_err() {
        std::process::exit(1);
    }
}
