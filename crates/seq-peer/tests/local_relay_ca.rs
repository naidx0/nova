//! A relay on this machine whose certificate chains to a root the run made (examples/local_relay): with the
//! `local-relay-ca` feature a debug build trusts that root and only that root, on the main endpoint and on a code's
//! rendezvous, and refuses the option unless every relay is https on a loopback address. 127.0.0.1 only.
//! It runs in the workspace test (seq-relay's dev-dependency turns the feature on); alone:
//! `cargo test -p seq-peer --features local-relay-ca --test peer_suite local_relay_ca::`.
#![cfg(feature = "local-relay-ca")]

#[path = "../examples/local_relay/relay.rs"]
mod relay;

use seq_peer::code::Code;
use seq_peer::codes::{open_maker, CodeBook, CodeSpec, RedeemReply, RedeemStep};
use seq_peer::id::Identity;
use seq_peer::iroh::{IrohNode, IrohOptions, Relays};
use seq_peer::local_relay_ca::MARKER;
use std::time::{Duration, Instant};

const T0: i64 = 1_792_600_000_000;

fn wait(secs: u64, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// Relay only (no direct address at all), through `url`, trusting `root` alone.
fn through(url: &str, root: &[u8]) -> IrohOptions {
    IrohOptions {
        relays: Relays::Custom(vec![url.into()]),
        relay_only: true,
        relay_ca_der: vec![root.to_vec()],
        ..IrohOptions::default()
    }
}

fn node(seed: u8, o: IrohOptions) -> (Identity, IrohNode) {
    let id = Identity::from_seed(&[seed; 32]);
    let node = IrohNode::start(&id, o).unwrap();
    (id, node)
}

fn relays() -> (
    tokio::runtime::Runtime,
    relay::LocalRelay,
    relay::LocalRelay,
) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let a = rt.block_on(relay::start()).unwrap();
    let b = rt.block_on(relay::start()).unwrap();
    (rt, a, b)
}

/// The app's own path: the maker's code carries its relay's place in the list, its rendezvous waits on that relay,
/// and the joiner reaches it with no address hint. Both rendezvous ends meet only through the relay, so this fails
/// if either endpoint kind (the main one, a code's throwaway one) does not trust the run's root.
#[test]
fn a_code_is_redeemed_through_a_relay_whose_root_the_run_gave() {
    let (_rt, r, _) = relays();
    let (alex_id, alex) = node(41, through(&r.url, &r.ca_der));
    let (_, bo) = node(42, through(&r.url, &r.ca_der));
    assert!(
        wait(20, || alex.relay_hint() == 1 && bo.relay_hint() == 1),
        "the relay was not reached: {:?} {:?}",
        alex.relays(),
        bo.relays()
    );
    let start = Instant::now();
    let now = || T0 + start.elapsed().as_millis() as i64;
    let mut book = CodeBook::new(alex_id, "alex", "Alex");
    let (code, _) = book
        .create(CodeSpec::friend(), alex.relay_hint(), now())
        .unwrap();
    assert_eq!(code.relay_hint(), 1);
    let _open = alex.open_code(&code);
    let code_b = Code::parse(&code.link()).unwrap();
    let mut ask = bo.redeem(&code_b, None, &RedeemStep::peek(&code_b));
    let mut got = None;
    assert!(
        wait(30, || {
            while let Some(call) = alex.next_redeem() {
                let id = book
                    .code_at(&call.rendezvous)
                    .map(|c| c.id.clone())
                    .unwrap_or_default();
                let reply = book.redeem(&id, call.from, &call.step, now());
                call.answer(reply);
            }
            got = ask.poll().cloned();
            got.is_some()
        }),
        "no answer through the relay"
    );
    let reply = got.unwrap().unwrap();
    let RedeemReply::Offer { maker, .. } = &reply else {
        panic!("{reply:?}")
    };
    assert_eq!(open_maker(&code_b, maker).unwrap().1.name, "Alex");
}

/// The run's root replaces the public ones, so a relay whose certificate another root signed is never reached. The
/// same relay with its own root is the control: it connects in the same window.
#[test]
fn a_relay_signed_by_a_root_the_run_did_not_give_is_never_reached() {
    let (_rt, a, b) = relays();
    let (_, trusted) = node(43, through(&a.url, &a.ca_der));
    let (_, stranger) = node(44, through(&a.url, &b.ca_der));
    assert!(
        wait(20, || trusted.relay_hint() == 1),
        "{:?}",
        trusted.relays()
    );
    assert!(
        wait(20, || stranger
            .relays()
            .first()
            .is_some_and(|h| h.state == "unreachable")),
        "{:?}",
        stranger.relays()
    );
    assert_eq!(stranger.relay_hint(), 0, "{:?}", stranger.relays());
}

/// Only https relays on a loopback address may come with a root. Relays off with no root is the control: the same
/// list starts, so the refusal is the root's.
#[test]
fn a_relay_root_is_refused_unless_every_relay_is_https_on_loopback() {
    let root = vec![b"root".to_vec()];
    let with = |relays: Relays| IrohOptions {
        relays,
        bind: Some("127.0.0.1:0".parse().unwrap()),
        relay_ca_der: root.clone(),
        ..IrohOptions::default()
    };
    let custom = |v: &[&str]| Relays::Custom(v.iter().map(|s| s.to_string()).collect());
    for refused in [
        Relays::Public,
        Relays::Off,
        custom(&["https://relay.example.com"]),
        custom(&["https://10.0.0.5:4433"]),
        custom(&["https://localhost:4433"]),
        custom(&["https://127.0.0.1.example.com"]),
        custom(&["https://127.0.0.1:4433", "https://relay.example.com"]),
    ] {
        let e = IrohNode::start(&Identity::from_seed(&[45; 32]), with(refused.clone()))
            .err()
            .unwrap_or_else(|| panic!("{refused:?} started with a root"));
        assert!(e.contains(MARKER), "{refused:?}: {e}");
    }
    for never in [custom(&[]), custom(&["http://127.0.0.1:4433"])] {
        assert!(IrohNode::start(&Identity::from_seed(&[45; 32]), with(never)).is_err());
    }
    for kept in [
        custom(&["https://127.0.0.1:1"]),
        custom(&["https://[::1]:1", "https://127.0.0.1:1"]),
    ] {
        assert!(
            IrohNode::start(&Identity::from_seed(&[46; 32]), with(kept.clone())).is_ok(),
            "{kept:?}"
        );
    }
    let off = IrohOptions {
        relay_ca_der: vec![],
        ..with(Relays::Off)
    };
    assert!(IrohNode::start(&Identity::from_seed(&[47; 32]), off).is_ok());
}
