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

/// It has answered on a direct way, and that did not arrive. Until something large came through there, calls on it are left to
/// the relay. Who has no relay is let in all the same.
#[tokio::test(start_paused = true)]
async fn a_call_on_a_way_that_lost_an_answer_is_left_to_the_relay_as_long_as_that_brings_it() {
    let way = |port| TransportAddr::Ip(SocketAddr::from(([192, 168, 1, 7], port)));
    let relay = TransportAddr::Relay("https://relay.example".parse().expect("a relay"));
    let (bad, good) = (way(4000), way(4001));
    let failed = Failed::default();
    let after = |ms| tokio::time::sleep(Duration::from_millis(ms));
    assert!(!failed.leaves_to_relay(&bad), "nothing is known of it");
    failed.mark(&bad);
    for _ in 0..5 {
        // The kit sends the first packet several times, and again after one second.
        assert!(failed.leaves_to_relay(&bad) && failed.leaves_to_relay(&bad) && !failed.leaves_to_relay(&good));
        after(1000).await;
        assert!(failed.leaves_to_relay(&bad));
        after(900).await;
        assert!(!failed.leaves_to_relay(&relay));
        after(900).await;
    }
    // The relay brings nobody.
    assert!(failed.leaves_to_relay(&bad));
    after(1000).await;
    assert!(failed.leaves_to_relay(&bad));
    after(2000).await;
    assert!(!failed.leaves_to_relay(&bad), "it has no other way");
    assert!(failed.leaves_to_relay(&bad), "one of them is enough");
    after(60_000).await;
    assert!(failed.leaves_to_relay(&bad), "a minute later it is another call");
    failed.works(&bad);
    assert!(!failed.leaves_to_relay(&bad));
}

/// With real sockets and a real relay: the line goes over the relay, the kit looks at the direct way beside it and takes it,
/// and from then on a call may come there again.
#[cfg(feature = "relay-test")]
#[tokio::test]
async fn a_way_that_lost_an_answer_is_taken_again_after_something_large_came_through() {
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
    let mut door = host.door();
    let offer = host.invite().await.expect("offer");
    let road = window.pair(offer.link(), offer.digits()).await.expect("pair");
    let way = TransportAddr::Ip(window.sockets()[0]);
    let until = async |it: &dyn Fn() -> bool, what: &str| {
        let waits = async {
            while !it() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        timeout(Duration::from_secs(20), waits).await.expect(what);
    };
    let relay = |at: &Device, of: &Device| at.access.path(of.id()).expect("path").map(|it| it.relay);
    // By then each knows the address of the other one, and the first packet of a call goes there as well.
    until(&|| relay(&host, &window) == Some(false), "nobody took the direct way").await;
    door.ready.recv().await.expect("the line of the pairing").live.peer.close(0u32.into(), b"");
    drop(road.dial().await.expect("the same"));
    until(&|| relay(&window, &host).is_none(), "the line stayed").await;
    host.failed.mark(&way);
    let _here = road.dial().await.expect("a line");
    let there = timeout(Duration::from_secs(20), door.ready.recv()).await.expect("in time").expect("granted");
    let first = there.live.peer.paths().get(iroh::endpoint::PathId::ZERO).map(|it| it.is_relay());
    assert_eq!(first, Some(true), "answered on the way that lost an answer");
    until(&|| relay(&host, &window) == Some(false), "nobody took the direct way again").await;
    until(&|| host.failed.ways().is_empty(), "a call may not come there again").await;
    tokio::join!(host.close(), window.close());
}
