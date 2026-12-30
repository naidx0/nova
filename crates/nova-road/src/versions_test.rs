//! Offer one transport version at a time on a private endpoint.
use super::*;
use crate::control::Temporary;
use iroh::{EndpointAddr, address_lookup::memory::MemoryLookup};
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
