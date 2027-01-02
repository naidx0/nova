//! Offer one transport version at a time on a private endpoint.
use super::*;
use crate::control::Temporary;
use iroh::address_lookup::memory::MemoryLookup;
use nova_link::{Door as _, Road as _};

async fn device(book: &MemoryLookup) -> Device {
    let builder = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .expect("loopback")
        .address_lookup(book.clone());
    let source = Identity::open(Arc::new(Temporary::default())).expect("temporary key");
    let device = source.bind(builder, RelayMode::Disabled).await.expect("no relay");
    book.set_endpoint_info(EndpointAddr::new(device.id()).with_ip_addr(device.sockets()[0]));
    device
}

#[tokio::test]
async fn the_public_protocol_is_the_one_two_current_devices_use() {
    let book = MemoryLookup::new();
    let (host, window) = tokio::join!(device(&book), device(&book));
    let _door = host.door();
    let peer = dial::call(&window.endpoint, &window.relays, host.id()).await.expect("connected");
    assert_eq!(peer.alpn(), ALPN);
    tokio::join!(host.close(), window.close());
}

#[tokio::test]
async fn an_unknown_version_cannot_pair_and_a_single_stream_host_can_reopen() {
    let book = MemoryLookup::new();
    let (host, window) = tokio::join!(device(&book), device(&book));
    let mut door = host.door();
    let offer = host.invite().await.expect("offer");
    host.endpoint.set_alpns(vec![b"nova/road/unknown".to_vec()]);
    let pairing = window.pair(offer.link(), offer.digits());
    assert!(timeout(Duration::from_secs(2), pairing).await.expect("prompt reply").is_err());
    assert!(host.devices().expect("host list").is_empty());
    assert!(window.pending().expect("window list").is_empty());
    host.endpoint.set_alpns(vec![b"nova/road/2".to_vec()]);
    let road = window.pair(offer.link(), offer.digits()).await.expect("compatible host");
    for n in [45, 46] {
        let mut a = road.dial().await.expect("next window");
        let mut b = timeout(Duration::from_secs(2), door.next()).await.expect("first stream only").expect("granted");
        b.write_u8(n).await.expect("answer");
        assert_eq!(a.read_u8().await.expect("answer arrived"), n);
    }
    tokio::join!(host.close(), window.close());
}

#[tokio::test]
async fn only_a_paired_host_can_wake_a_waiting_window() {
    let book = MemoryLookup::new();
    let (host, window) = tokio::join!(device(&book), device(&book));
    let (_host, _window) = (host.door(), window.door());
    let mut awake = window.awake.subscribe();
    host.tells(window.id(), crate::wire::AWAKE).await.expect("unpaired knock");
    assert!(matches!(awake.try_recv(), Err(broadcast::error::TryRecvError::Empty)));
    let offer = host.invite().await.expect("offer");
    let _road = window.pair(offer.link(), offer.digits()).await.expect("pair");
    assert_eq!(host.access.own_windows().expect("paired"), [window.id()]);
    host.tells(window.id(), crate::wire::AWAKE).await.expect("paired knock");
    assert_eq!(awake.try_recv().expect("ready"), host.id());
    tokio::join!(host.close(), window.close());
}

/// Some routers give another port to each look at the address outside, two or three times a minute.
#[test]
fn another_port_alone_is_no_other_network() {
    let id = SecretKey::generate().public();
    let at = |all: &[&str]| {
        all.iter().fold(EndpointAddr::new(id), |it, ip| it.with_ip_addr(ip.parse().expect("an address")))
    };
    let home = places(&at(&["192.168.1.7:4000", "203.0.113.9:5001"]));
    assert_eq!(home, places(&at(&["203.0.113.9:61022", "192.168.1.7:4000"])));
    assert_ne!(home, places(&at(&["192.168.1.7:4000"])));
    assert_ne!(home, places(&at(&["192.168.1.7:4000", "198.51.100.4:5001"])));
    let relay = "https://relay.example".parse().expect("a relay");
    assert_ne!(home, places(&at(&["192.168.1.7:4000", "203.0.113.9:5001"]).with_relay_url(relay)));
}

/// The lid is shut, and with it the network goes or changes. Whoever said goodbye is not there before it is awake.
#[tokio::test]
async fn who_said_goodbye_is_not_there_again_because_its_network_changed() {
    let book = MemoryLookup::new();
    let (host, window) = tokio::join!(device(&book), device(&book));
    let (_host, _window) = (host.door(), window.door());
    let offer = host.invite().await.expect("offer");
    let _road = window.pair(offer.link(), offer.digits()).await.expect("pair");
    let mut awake = window.awake.subscribe();
    host.leaves();
    host.comes_back().await;
    assert!(awake.is_empty(), "it is asleep");
    host.back().await;
    assert_eq!(timeout(Duration::from_secs(5), awake.recv()).await.expect("in time").expect("heard"), host.id());
    tokio::join!(host.close(), window.close());
}

/// Whoever serves the line lets go of it before the connection is closed with its reason.
#[tokio::test]
async fn a_line_that_is_let_go_after_a_removal_carries_the_reason_itself() {
    let book = MemoryLookup::new();
    let (host, window) = tokio::join!(device(&book), device(&book));
    let mut door = host.door();
    let offer = host.invite().await.expect("offer");
    let road = window.pair(offer.link(), offer.digits()).await.expect("pair");
    for (ends, removed) in [(false, false), (false, true), (true, true)] {
        let mut here = road.dial().await.expect("a line");
        let mut there = timeout(Duration::from_secs(2), door.ready.recv()).await.expect("in time").expect("granted");
        let live = there.live.clone();
        live.revoked.store(removed, Ordering::Release);
        if ends {
            let _ = there.shutdown().await;
        }
        drop(there);
        let heard = timeout(Duration::from_secs(2), here.read_u8()).await.expect("it ends").expect_err("nothing came");
        assert!(live.peer.close_reason().is_none(), "the connection still stands");
        assert_eq!(nova_link::Refusal::notice(&heard).is_some(), removed, "{heard:?}");
        // Whoever speaks first hears the same.
        let heard = async {
            loop {
                if let Err(heard) = here.write_u8(1).await {
                    return heard;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let heard = timeout(Duration::from_secs(2), heard).await.expect("nobody takes it");
        assert_eq!(nova_link::Refusal::notice(&heard).is_some(), removed, "{heard:?}");
    }
    tokio::join!(host.close(), window.close());
}

/// Its own address stays while the way out is gone. Nobody can be asked without a relay, so nobody is away for being silent.
#[tokio::test]
async fn an_address_of_its_own_is_no_proof_that_the_net_works() {
    let device = device(&MemoryLookup::new()).await;
    assert!(!device.endpoint.bound_sockets().is_empty());
    assert!(!device.works().await);
    device.close().await;
}

/// A greeting that is not done in time says less than an answer that got lost: whoever called can have left in that moment. So
/// its way counts again by itself, a little later each time.
#[tokio::test(start_paused = true)]
async fn a_greeting_that_hung_sets_its_way_aside_for_a_while_only() {
    let way = |port| TransportAddr::Ip(SocketAddr::from(([192, 168, 1, 7], port)));
    let (slow, bad) = (way(4000), way(4001));
    let relay = TransportAddr::Relay("https://relay.example".parse().expect("a relay"));
    let (failed, who) = (Failed::default(), SecretKey::generate().public());
    let leaves = |way: &TransportAddr| failed.leaves(way, true, || false);
    let after = |s| tokio::time::sleep(Duration::from_secs(s));
    failed.mark(&bad, who);
    for round in 0..2 {
        for lasts in [20, 40, 80, 160, 300, 300] {
            failed.doubts(&slow);
            failed.doubts(&bad);
            after(lasts - 1).await;
            assert!(leaves(&slow), "{round}: not for {lasts} s");
            after(1).await;
            assert!(!leaves(&slow), "{round}: for longer than {lasts} s");
            assert!(!leaves(&relay));
            failed.came(who);
            assert!(leaves(&bad), "there an answer got lost");
        }
        failed.works(&slow);
    }
}

/// It has answered on a direct way, and that did not arrive. Until something large came through there, calls on it are left to
/// the relay. Who has no relay is let in all the same.
#[tokio::test(start_paused = true)]
async fn a_call_on_a_way_that_lost_an_answer_is_left_to_the_relay_as_long_as_that_brings_it() {
    let way = |port| TransportAddr::Ip(SocketAddr::from(([192, 168, 1, 7], port)));
    let relay = TransportAddr::Relay("https://relay.example".parse().expect("a relay"));
    let (bad, good, beside) = (way(4000), way(4001), way(4002));
    let (failed, who) = (Failed::default(), SecretKey::generate().public());
    let leaves = |way: &TransportAddr| failed.leaves(way, true, || false);
    let after = |ms| tokio::time::sleep(Duration::from_millis(ms));
    assert!(!leaves(&bad), "nothing is known of it");
    failed.mark(&bad, who);
    after(2500).await;
    assert!(leaves(&beside), "who just missed an answer calls again, and here it can come first");
    after(2500).await;
    for _ in 0..5 {
        // The kit sends the first packet several times, and again after one second.
        assert!(leaves(&bad) && leaves(&bad) && !leaves(&good));
        after(1000).await;
        assert!(leaves(&bad));
        after(900).await;
        assert!(!leaves(&relay));
        failed.came(who);
        after(900).await;
    }
    // Another way takes it, and the relay brings nobody for that reason.
    assert!(leaves(&bad));
    after(1000).await;
    assert!(!leaves(&good));
    failed.came(who);
    after(1500).await;
    assert!(leaves(&bad), "it was taken elsewhere");
    after(60_000).await;
    // The relay brings nobody.
    assert!(leaves(&bad));
    after(1000).await;
    assert!(leaves(&bad));
    after(2000).await;
    assert!(!leaves(&bad), "it has no other way");
    assert!(leaves(&bad), "one of them is enough");
    after(60_000).await;
    assert!(leaves(&bad), "a minute later it is another call");
    failed.works(&bad);
    assert!(!leaves(&bad));
}

/// The kit sends the first packet of a call again after one second, and after two more. By then it is let in when nobody else
/// brought it: later where an answer got lost and the relay is there, at once where a line stands and the answer got lost elsewhere.
#[tokio::test(start_paused = true)]
async fn a_call_is_left_to_others_only_as_long_as_they_may_bring_it() {
    let way = |port| TransportAddr::Ip(SocketAddr::from(([192, 168, 1, 7], port)));
    let (here, elsewhere, who) = (way(4000), way(4001), SecretKey::generate().public());
    for (missed, relay, stands, at) in [
        (&here, true, false, 3),
        (&here, true, true, 3),
        (&here, false, false, 1),
        (&elsewhere, true, false, 1),
        (&elsewhere, true, true, 0),
        (&elsewhere, false, false, 0),
    ] {
        let (failed, began, mut comes_in) = (Failed::default(), Instant::now(), None);
        let leaves = || failed.leaves(&here, relay, || stands);
        failed.mark(missed, who);
        for after in [0, 1, 2] {
            tokio::time::sleep(Duration::from_secs(after)).await;
            if !leaves() {
                comes_in = Some(began.elapsed().as_secs());
                break;
            }
        }
        let missed = missed == &here;
        assert_eq!(comes_in, Some(at), "missed here {missed}, relay {relay}, a line stands {stands}");
        // Another call that began in the same moment. Where an answer got lost one of them is enough.
        assert_eq!(leaves(), missed, "the second of two, relay {relay}, a line stands {stands}");
    }
}

/// Nobody said yet who calls there. It waits no longer for others who come, nor when one of its packets gets lost. After a longer
/// silence it is another call.
#[tokio::test(start_paused = true)]
async fn a_call_waits_no_longer_for_others_and_after_a_silence_it_is_another_one() {
    let way = TransportAddr::Ip(SocketAddr::from(([192, 168, 1, 7], 4000)));
    let (failed, other) = (Failed::default(), SecretKey::generate().public());
    failed.doubts(&way);
    let left = async |after| {
        tokio::time::sleep(Duration::from_secs(after)).await;
        failed.came(other);
        failed.leaves(&way, true, || false)
    };
    assert_eq!([left(0).await, left(1).await, left(2).await], [true, true, false], "nobody brought it");
    assert_eq!([left(1).await, left(3).await], [true, false], "the second one got lost");
    assert!(left(1).await);
    // The relay brought that one.
    assert_eq!([left(4).await, left(1).await, left(2).await], [true, true, false], "four seconds later");
}

/// The kit tries how large a packet may be, three times each size, and counts what it loses so as lost.
#[test]
fn only_what_was_said_counts_as_lost() {
    let way = |words: u64, lost: u64, tries: &[u64]| {
        let (said, tried) = (1200 * words, 3 * tries.iter().sum::<u64>());
        let mut it = PathStats::default();
        (it.sent_plpmtud_probes, it.lost_plpmtud_probes) = (3 * tries.len() as u64, 3 * tries.len() as u64);
        (it.sent_bytes, it.lost_bytes) = (said + tried, 1200 * lost + tried);
        it.lost_packets = lost + it.lost_plpmtud_probes;
        it
    };
    let none = way(0, 0, &[]);
    for tries in [&[][..], &[1420], &[1326, 1263, 1294]] {
        for (words, gone, counts) in [(2, 0, 0), (9, 0, 0), (9, 3, 0), (9, 7, 7), (3, 3, 3)] {
            assert_eq!(lost(&none, &way(words, gone, tries)), counts, "{gone} of {words} words, and {tries:?}");
        }
    }
}

/// Real sockets, and a real relay that reaches both.
#[cfg(feature = "relay-test")]
async fn two_and_a_relay() -> (iroh_relay::server::Server, Device, Device) {
    use iroh_relay::server::{RelayConfig, Server, ServerConfig};
    let mut settings = ServerConfig::default();
    settings.relay = Some(RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(settings).await.expect("relay");
    let url: RelayUrl = format!("http://{}", relay.http_addr().expect("address")).parse().expect("address");
    let device = async || {
        let ways =
            Endpoint::builder(presets::Minimal).clear_ip_transports().bind_addr("127.0.0.1:0").expect("loopback");
        let who = Identity::open(Arc::new(Temporary::default())).expect("temporary key");
        let device = who.bind(ways, RelayMode::Custom(url.clone().into())).await.expect("online");
        timeout(Duration::from_secs(20), device.wait_online()).await.expect("relay");
        device
    };
    let (host, window) = tokio::join!(device(), device());
    (relay, host, window)
}

#[cfg(feature = "relay-test")]
async fn until(it: impl Fn() -> bool, what: &str) {
    let waits = async {
        while !it() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(20), waits).await.expect(what);
}

#[cfg(feature = "relay-test")]
fn relayed(at: &Device, of: &Device) -> Option<bool> {
    at.access.path(of.id()).expect("path").map(|it| it.relay)
}

/// The line goes over the relay, the kit looks at the direct way beside it and takes it, and from then on a call may come there
/// again.
#[cfg(feature = "relay-test")]
#[tokio::test]
async fn a_way_that_lost_an_answer_is_taken_again_after_something_large_came_through() {
    let (_relay, host, window) = two_and_a_relay().await;
    let (mut door, log) = (host.door(), Arc::<Mutex<String>>::default());
    let to = log.clone();
    host.logs_to(Arc::new(move |words| *to.lock().unwrap() += &format!("{words}\n")));
    let offer = host.invite().await.expect("offer");
    let road = window.pair(offer.link(), offer.digits()).await.expect("pair");
    let way = TransportAddr::Ip(window.sockets()[0]);
    // By then each knows the address of the other one, and the first packet of a call goes there as well.
    until(|| relayed(&host, &window) == Some(false), "nobody took the direct way").await;
    door.ready.recv().await.expect("the line of the pairing").live.peer.close(0u32.into(), b"");
    drop(road.dial().await.expect("the same"));
    until(|| relayed(&window, &host).is_none(), "the line stayed").await;
    host.failed.mark(&way, window.id());
    let _here = road.dial().await.expect("a line");
    let there = timeout(Duration::from_secs(20), door.ready.recv()).await.expect("in time").expect("granted");
    let first = there.live.peer.paths().get(iroh::endpoint::PathId::ZERO).map(|it| it.is_relay());
    assert_eq!(first, Some(true), "answered on the way that lost an answer");
    until(|| relayed(&host, &window) == Some(false), "nobody took the direct way again").await;
    until(|| host.failed.ways().is_empty(), "a call may not come there again").await;
    let again = "Connection from computer 1 is up, over the relay.\nConnection from computer 1 now goes direct.\n";
    until(|| log.lock().unwrap().ends_with(again), "the log does not say so").await;
    tokio::join!(host.close(), window.close());
}

/// Words get lost also on a line that this computer opened itself. What it notes then of the way there goes as soon as a line of
/// its own takes that way again, at once or beside the relay. Else it would keep the other one waiting for good.
#[cfg(feature = "relay-test")]
#[tokio::test]
async fn what_was_noted_on_a_line_of_ones_own_goes_when_that_way_works_again() {
    let (_relay, host, window) = two_and_a_relay().await;
    let mut door = host.door();
    let offer = host.invite().await.expect("offer");
    let road = window.pair(offer.link(), offer.digits()).await.expect("pair");
    let (here, there) = (TransportAddr::Ip(window.sockets()[0]), TransportAddr::Ip(host.sockets()[0]));
    until(|| relayed(&window, &host) == Some(false), "nobody took the direct way").await;
    let mut line = door.ready.recv().await.expect("the line of the pairing");
    drop(road.dial().await.expect("the same"));
    for over_the_relay in [false, true] {
        line.live.peer.close(0u32.into(), b"");
        until(|| relayed(&window, &host).is_none(), "the line stayed").await;
        window.failed.mark(&there, host.id());
        if over_the_relay {
            host.failed.mark(&here, window.id());
        }
        let _here = road.dial().await.expect("a line");
        line = timeout(Duration::from_secs(20), door.ready.recv()).await.expect("in time").expect("granted");
        until(|| window.failed.ways().is_empty(), "a call may not come there again").await;
    }
    tokio::join!(host.close(), window.close());
}

/// A call that gets no answer can also have come to a computer that is busy, and then the line to it is good and somebody
/// waits for something on it.
#[cfg(feature = "relay-test")]
#[tokio::test]
async fn a_line_is_not_closed_again_and_again_for_calls_that_get_no_answer() {
    let (_relay, host, window) = two_and_a_relay().await;
    let mut door = host.door();
    let offer = host.invite().await.expect("offer");
    let road = window.pair(offer.link(), offer.digits()).await.expect("pair");
    let (mut lines, mut closed) = (vec![], 0);
    for _ in 0..3 {
        lines.push(road.dial().await.expect("a line"));
        let there = timeout(Duration::from_secs(20), door.ready.recv()).await.expect("in time").expect("granted");
        let both = |line: &Connection| {
            let ways = line.paths();
            ways.iter().any(|it| it.is_selected() && !it.is_relay()) && ways.iter().any(|it| it.is_relay())
        };
        until(|| both(&there.live.peer), "not on the direct way with the relay beside it").await;
        host.access.frees(window.id());
        closed += usize::from(there.live.peer.close_reason().is_some());
    }
    assert_eq!(closed, 1, "once helps, if that was it");
    tokio::join!(host.close(), window.close());
}

/// On this machine only, and no relay knows of it.
#[cfg(feature = "relay-test")]
async fn without_a_relay() -> Endpoint {
    let ways = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled).clear_ip_transports();
    ways.bind_addr("127.0.0.1:0").expect("loopback").bind().await.expect("socket")
}

/// A call there is left to the relay for two seconds, then one is let in. Those two seconds are theirs, whoever else comes over the
/// relay meanwhile, also when nobody knows yet who calls there.
#[cfg(feature = "relay-test")]
#[tokio::test]
async fn who_has_only_the_direct_way_does_not_wait_longer_because_others_come_over_the_relay() {
    let (_relay, host, window) = two_and_a_relay().await;
    let _door = host.door();
    let over = host.relays.urls::<Vec<_>>().into_iter().map(TransportAddr::Relay).collect::<Vec<_>>();
    for known in [true, false] {
        let alone = without_a_relay().await;
        let way = TransportAddr::Ip(alone.bound_sockets()[0]);
        if known {
            host.failed.mark(&way, alone.id());
        } else {
            host.failed.doubts(&way);
        }
        let others = async {
            loop {
                let other = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Custom(window.relays.clone()));
                let other = other.clear_ip_transports().bind().await.expect("only the relay");
                let to = EndpointAddr::from_parts(host.id(), over.clone());
                other.connect(to, ALPN).await.expect("a line").close(0u32.into(), b"");
                other.close().await;
            }
        };
        let call = alone.connect(EndpointAddr::new(host.id()).with_ip_addr(host.sockets()[0]), ALPN);
        tokio::select! {
            () = others => {}
            line = timeout(Duration::from_secs(6), call) => drop(line.expect("kept waiting").expect("a line")),
        }
    }
    tokio::join!(host.close(), window.close());
}

/// Somebody missed an answer a moment ago. Who it was calls again, and can come on another way first. So a call on any direct way
/// is left to the relay, but nobody waits long for that: who has nothing else is let in after a second, when they call again. A
/// computer that wakes makes two calls at once.
#[cfg(feature = "relay-test")]
#[tokio::test]
async fn who_has_only_the_direct_way_waits_for_a_second_when_somebody_else_missed_an_answer() {
    let (_relay, host, window) = two_and_a_relay().await;
    let (_door, alone) = (host.door(), without_a_relay().await);
    host.failed.mark(&TransportAddr::Ip(window.sockets()[0]), window.id());
    let (began, to) = (Instant::now(), EndpointAddr::new(host.id()).with_ip_addr(host.sockets()[0]));
    let (one, two) = tokio::join!(alone.connect(to.clone(), ALPN), alone.connect(to, ALPN));
    let _both = (one.expect("a line"), two.expect("a line"));
    assert!(began.elapsed() < Duration::from_millis(2500), "{:?}", began.elapsed());
    tokio::join!(host.close(), window.close());
}

/// The kit sends a call only where a line to that computer stands already. Who missed an answer elsewhere says nothing of that way.
#[cfg(feature = "relay-test")]
#[tokio::test]
async fn a_call_on_a_way_on_which_a_line_stands_does_not_wait_when_somebody_else_missed_an_answer() {
    let (_relay, host, window) = two_and_a_relay().await;
    let mut door = host.door();
    let offer = host.invite().await.expect("offer");
    let road = window.pair(offer.link(), offer.digits()).await.expect("pair");
    let _line = (road.dial().await.expect("a line"), door.ready.recv().await.expect("the same"));
    until(|| relayed(&window, &host) == Some(false), "nobody took the direct way").await;
    until(|| relayed(&host, &window) == Some(false), "nobody took the direct way").await;
    let (elsewhere, other) = (SocketAddr::from(([192, 0, 2, 7], 4000)), SecretKey::generate().public());
    host.failed.mark(&TransportAddr::Ip(elsewhere), other);
    let (began, to) = (Instant::now(), EndpointAddr::new(host.id()).with_ip_addr(host.sockets()[0]));
    drop(window.endpoint.connect(to, ALPN).await.expect("a line"));
    // It calls again after one second and after three.
    assert!(began.elapsed() < Duration::from_millis(900), "{:?}", began.elapsed());
    tokio::join!(host.close(), window.close());
}

/// Without its relay a computer hears of nobody there. Another of their ways may still be good, so a call is left for a second.
#[cfg(feature = "relay-test")]
#[tokio::test]
async fn who_has_lost_its_relay_leaves_a_call_for_a_second_only() {
    let (relay, host, window) = two_and_a_relay().await;
    let (_door, alone) = (host.door(), without_a_relay().await);
    host.failed.mark(&TransportAddr::Ip(alone.bound_sockets()[0]), alone.id());
    relay.shutdown().await.expect("stopped");
    until(|| !dial::seems(&host.endpoint), "it takes its relay for there").await;
    let (began, to) = (Instant::now(), EndpointAddr::new(host.id()).with_ip_addr(host.sockets()[0]));
    drop(alone.connect(to, ALPN).await.expect("a line"));
    // It calls again after one second and after three, and only then it was let in before.
    assert!(began.elapsed() < Duration::from_millis(2500), "{:?}", began.elapsed());
    tokio::join!(host.close(), window.close());
}

/// Sixteen others did not say yet what they want, and for more there is no place. What comes on a way that lost an answer is let go
/// of all the same, before the relay brings that call too. Else both go at once, and nothing of it is left when there is a place.
#[cfg(feature = "relay-test")]
#[tokio::test]
async fn what_the_relay_brings_of_a_call_waits_for_a_place_and_is_not_thrown_away() {
    let (_relay, host, window) = two_and_a_relay().await;
    let _door = host.door();
    let (alone, there, mut others) = (without_a_relay().await, host.sockets()[0], vec![]);
    for _ in 0..16 {
        others.push(alone.connect(EndpointAddr::new(host.id()).with_ip_addr(there), ALPN).await.expect("a line"));
    }
    host.failed.mark(&TransportAddr::Ip(window.sockets()[0]), window.id());
    let mut ways = host.relays.urls::<Vec<_>>().into_iter().map(TransportAddr::Relay).collect::<Vec<_>>();
    ways.push(TransportAddr::Ip(there));
    let (began, line) = (Instant::now(), window.endpoint.connect(EndpointAddr::from_parts(host.id(), ways), ALPN));
    let leave = async {
        // It calls again after one second, after three and after six.
        tokio::time::sleep(Duration::from_millis(3500)).await;
        others.clear();
        std::future::pending::<()>().await
    };
    tokio::select! {
        line = line => drop(line.expect("a line")),
        () = leave => {}
    }
    let took = began.elapsed();
    assert!(took > Duration::from_secs(3), "there was a place all the time: {took:?}");
    assert!(took < Duration::from_secs(5), "in only with the next call: {took:?}");
    tokio::join!(host.close(), window.close());
}
