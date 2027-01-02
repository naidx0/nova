//! Entire PAKE, key store and revocation on independent QUIC endpoints, with no external services.
#![allow(clippy::unwrap_used)]
mod support;
use iroh::{Endpoint, EndpointAddr, RelayMode, address_lookup::memory::MemoryLookup, endpoint::presets};
use nova_link::{Door as _, Road as _};
use nova_road::{Device, Identity};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use support::Memory;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};
use zeroize::Zeroizing;

/// Only so that nothing hangs for ever. On a busy computer a pairing alone can take seconds.
const HANGS: Duration = Duration::from_secs(20);

async fn local(book: &MemoryLookup, store: Arc<Memory>) -> Device {
    let identity = Identity::open(store).unwrap();
    let builder = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .address_lookup(book.clone());
    let device = identity.bind(builder, RelayMode::Disabled).await.unwrap();
    book.set_endpoint_info(EndpointAddr::new(device.id()).with_ip_addr(device.sockets()[0]));
    device
}

#[tokio::test]
async fn pair_once_work_after_reopening_and_lose_access_even_in_an_open_stream() {
    let book = MemoryLookup::new();
    let (a, b) = (Memory::new(), Memory::new());
    let host = local(&book, a.clone()).await;
    let window = local(&book, b.clone()).await;
    let other = local(&book, Memory::new()).await;
    let mut door = host.door();
    assert!(window.road(host.id()).is_err());
    let invite = host.invite().await.unwrap();
    let road = window.pair(invite.link(), invite.digits()).await.unwrap();
    let refused = other.pair(invite.link(), invite.digits()).await.err().expect("link already taken");
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    // It says so by now, and no longer only that it did not work.
    assert_eq!(nova_road::Unpaired::of(&refused), Some(nova_road::Unpaired::Spent));
    assert!(host.devices().unwrap().iter().any(|p| p.id == window.id() && p.incoming && !p.outgoing));
    assert!(window.devices().unwrap().iter().any(|p| p.id == host.id() && !p.incoming && p.outgoing));
    assert!(host.road(window.id()).is_err());
    let mut line = road.dial().await.unwrap();
    line.write_all(b"one").await.unwrap();
    let mut back = timeout(Duration::from_secs(2), door.next()).await.unwrap().unwrap();
    let mut bytes = [0u8; 3];
    back.read_exact(&mut bytes).await.unwrap();
    assert_eq!(&bytes, b"one");
    let ids = (host.id(), window.id());
    drop((door, road, line, back));
    tokio::join!(host.close(), window.close());

    let host = local(&book, a.clone()).await;
    let window = local(&book, b).await;
    assert!(ids == (host.id(), window.id()));
    let mut door = host.door();
    let road = window.road(host.id()).unwrap();
    let mut line = road.dial().await.unwrap();
    line.write_all(b"twoleft").await.unwrap();
    let mut back = timeout(Duration::from_secs(2), door.next()).await.unwrap().unwrap();
    back.read_exact(&mut bytes).await.unwrap();
    assert_eq!(&bytes, b"two");
    host.remove(window.id()).await.unwrap();
    assert!(back.read_u8().await.is_err());
    assert!(back.write_all(b"late").await.is_err());
    assert!(timeout(Duration::from_secs(2), line.read_u8()).await.unwrap().is_err());
    assert!(host.devices().unwrap().is_empty());
    drop(door);
    host.close().await;
    let host = local(&book, a).await;
    let mut door = host.door();
    assert!(host.devices().unwrap().is_empty());
    if let Ok(mut rejected) = road.dial().await {
        let _ = rejected.write_all(b"out").await;
        assert!(timeout(Duration::from_secs(2), rejected.read_u8()).await.unwrap().is_err());
    }
    assert!(timeout(Duration::from_millis(80), door.next()).await.is_err());
    tokio::join!(host.close(), window.close(), other.close());
}

#[tokio::test]
async fn three_wrong_tries_close_the_offer_and_a_locked_host_cannot_grant_access() {
    let book = MemoryLookup::new();
    let store = Memory::new();
    let host = local(&book, store.clone()).await;
    let window = local(&book, Memory::new()).await;
    let mut door = host.door();
    let invite = host.invite().await.unwrap();
    let mut wrong = Zeroizing::new(invite.digits().as_bytes().to_vec());
    wrong[0] = b'0' + (wrong[0] - b'0' + 1) % 10;
    for _ in 0..3 {
        assert!(window.pair(invite.link(), std::str::from_utf8(&wrong).unwrap()).await.is_err());
    }
    assert!(window.pair(invite.link(), invite.digits()).await.is_err());
    let fresh = host.invite().await.unwrap();
    assert!(window.pair(invite.link(), invite.digits()).await.is_err());
    store.locked.store(true, Ordering::Release);
    assert!(window.pair(fresh.link(), fresh.digits()).await.is_err());
    assert!(host.devices().unwrap().is_empty());
    assert!(window.devices().unwrap().is_empty());
    assert!(timeout(Duration::from_millis(80), door.next()).await.is_err());
    tokio::join!(host.close(), window.close());
}

#[tokio::test]
async fn only_one_of_two_windows_can_finish_the_same_invitation() {
    let book = MemoryLookup::new();
    let host = local(&book, Memory::new()).await;
    let one = local(&book, Memory::new()).await;
    let two = local(&book, Memory::new()).await;
    let _door = host.door();
    let invite = host.invite().await.unwrap();
    let (a, b) = tokio::join!(one.pair(invite.link(), invite.digits()), two.pair(invite.link(), invite.digits()));
    assert_ne!(a.is_ok(), b.is_ok());
    assert_eq!(host.devices().unwrap().len(), 1);
    tokio::join!(host.close(), one.close(), two.close());
}

#[tokio::test]
async fn a_valid_quic_identity_without_a_grant_gets_no_stream() {
    let book = MemoryLookup::new();
    let host = local(&book, Memory::new()).await;
    let mut door = host.door();
    let visitor = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .relay_mode(RelayMode::Disabled)
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .bind()
        .await
        .unwrap();
    let at = EndpointAddr::new(host.id()).with_ip_addr(host.sockets()[0]);
    let peer = visitor.connect(at, nova_road::ALPN).await.unwrap();
    let (mut send, mut recv) = peer.open_bi().await.unwrap();
    send.write_all(&[1]).await.unwrap();
    tokio::select! {
        _=door.next()=>panic!("a stream reached the host"),
        reply=timeout(Duration::from_secs(2),recv.read_u8())=>assert!(reply.unwrap().is_err()),
    }
    assert!(host.devices().unwrap().is_empty());
    tokio::join!(host.close(), visitor.close());
}

/// Only a link that is no good any more is called so. A request that broke off says nothing about it.
#[tokio::test]
async fn a_request_that_breaks_off_does_not_make_a_good_link_a_bad_one() {
    use iroh::endpoint::ConnectionError;
    let book = MemoryLookup::new();
    let host = local(&book, Memory::new()).await;
    let _door = host.door();
    let visitor = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .relay_mode(RelayMode::Disabled)
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .bind()
        .await
        .unwrap();
    let invite = host.invite().await.unwrap();
    let good = u128::from_str_radix(invite.link().rsplit_once('.').unwrap().1, 16).unwrap();
    for (id, reason) in [(good, &b""[..]), (good ^ 1, b"spent")] {
        let at = EndpointAddr::new(host.id()).with_ip_addr(host.sockets()[0]);
        let peer = visitor.connect(at, nova_road::ALPN).await.unwrap();
        let (mut send, _recv) = peer.open_bi().await.unwrap();
        send.write_all(&[&[2], &id.to_be_bytes()[..]].concat()).await.unwrap();
        send.finish().unwrap();
        let ConnectionError::ApplicationClosed(close) = timeout(HANGS, peer.closed()).await.unwrap() else {
            panic!("no answer")
        };
        assert_eq!((close.error_code.into_inner(), &close.reason[..]), (1, reason));
    }
    let window = local(&book, Memory::new()).await;
    window.pair(invite.link(), invite.digits()).await.expect("it is still good");
    tokio::join!(host.close(), window.close(), visitor.close());
}

/// When each of two computers uses the other one there are two connections, and what goes on the older one counts as well.
#[tokio::test]
async fn both_ways_are_in_the_count_of_the_bytes() {
    let book = MemoryLookup::new();
    let (a, b) = (local(&book, Memory::new()).await, local(&book, Memory::new()).await);
    let (mut at_a, mut at_b) = (a.door(), b.door());
    let invite = a.invite().await.unwrap();
    let mut first = b.pair(invite.link(), invite.digits()).await.unwrap().dial().await.unwrap();
    first.write_all(b"one").await.unwrap();
    let mut hears = at_a.next().await.unwrap();
    let invite = b.invite().await.unwrap();
    let mut second = a.pair(invite.link(), invite.digits()).await.unwrap().dial().await.unwrap();
    second.write_all(b"two").await.unwrap();
    let _other = at_b.next().await.unwrap();
    let before = b.path(a.id()).unwrap().expect("a way");
    first.write_all(&[7; 50_000]).await.unwrap();
    hears.read_exact(&mut vec![0; 50_003]).await.unwrap();
    let after = b.path(a.id()).unwrap().expect("a way");
    assert!(after.sent - before.sent > 50_000, "{} bytes", after.sent - before.sent);
    tokio::join!(a.close(), b.close());
}

#[tokio::test]
async fn a_direct_connection_cannot_count_as_relay_proof() {
    let book = MemoryLookup::new();
    let host = local(&book, Memory::new()).await;
    let window = local(&book, Memory::new()).await;
    let mut door = host.door();
    let invite = host.invite().await.unwrap();
    let road = window.pair(invite.link(), invite.digits()).await.unwrap();
    let mut client = road.dial().await.unwrap();
    client.write_all(b"one").await.unwrap();
    let mut server = door.next().await.unwrap();
    let mut bytes = [0; 3];
    server.read_exact(&mut bytes).await.unwrap();
    let path = window.path(host.id()).unwrap().expect("selected path");
    assert!(!path.relay);
    assert!(path.sent > 0 && path.received > 0);
    host.remove(window.id()).await.unwrap();
    assert!(host.path(window.id()).unwrap().is_none());
    tokio::join!(host.close(), window.close());
}

#[tokio::test]
async fn a_locked_window_cannot_leave_a_grant_behind() {
    let book = MemoryLookup::new();
    let store = Memory::new();
    let host = local(&book, Memory::new()).await;
    let window = local(&book, store.clone()).await;
    let mut door = host.door();
    let invite = host.invite().await.unwrap();
    store.locked.store(true, Ordering::Release);
    assert!(window.pair(invite.link(), invite.digits()).await.is_err());
    assert!(host.devices().unwrap().is_empty());
    assert!(window.devices().unwrap().is_empty());
    assert!(timeout(Duration::from_millis(80), door.next()).await.is_err());
    store.locked.store(false, Ordering::Release);
    let road = window.pair(invite.link(), invite.digits()).await.unwrap();
    assert!(road.dial().await.is_ok());
    assert_eq!(host.devices().unwrap().len(), 1);
    tokio::join!(host.close(), window.close());
}

/// The window can prepare the grant, but the store locks between the host's commit and its own last write.
#[derive(Default)]
struct LocksOnThirdWrite {
    store: Arc<Memory>,
    writes: std::sync::atomic::AtomicUsize,
    /// Fails only after this, for a test that needs the host to be done first.
    after: std::sync::Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

impl nova_road::KeyStore for LocksOnThirdWrite {
    fn read(&self) -> std::io::Result<Option<Zeroizing<Vec<u8>>>> {
        self.store.read()
    }
    fn replace(&self, bytes: &[u8]) -> std::io::Result<()> {
        if self.writes.fetch_add(1, Ordering::SeqCst) == 2 {
            if let Some(after) = self.after.lock().unwrap().take() {
                after.recv_timeout(Duration::from_secs(5)).map_err(std::io::Error::other)?;
            }
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        self.store.replace(bytes)
    }
}

#[tokio::test]
async fn a_lost_last_write_can_resume_only_an_existing_grant() {
    for remove in [false, true] {
        let book = MemoryLookup::new();
        let (a, b) = (Memory::new(), Memory::new());
        let host = local(&book, a.clone()).await;
        let door = host.door();
        let store = Arc::new(LocksOnThirdWrite { store: b.clone(), ..Default::default() });
        let identity = Identity::open(store).unwrap();
        let builder = Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .address_lookup(book.clone());
        let window = identity.bind(builder, RelayMode::Disabled).await.unwrap();
        let offer = host.invite().await.unwrap();
        assert!(window.pair(offer.link(), offer.digits()).await.is_err());
        assert_eq!(host.devices().unwrap().len(), 1);
        assert!(window.devices().unwrap().is_empty());
        assert!(window.road(host.id()).is_err());
        if remove {
            host.remove(window.id()).await.unwrap();
        }
        drop((offer, door));
        tokio::join!(host.close(), window.close());

        let host = local(&book, a).await;
        let window = local(&book, b).await;
        let mut door = host.door();
        assert!(window.pending().unwrap() == [host.id()]);
        assert!(window.road(host.id()).is_err());
        let recovered = timeout(Duration::from_secs(2), window.resume_pair(host.id())).await.unwrap();
        if remove {
            assert!(recovered.is_err());
            assert!(host.devices().unwrap().is_empty());
            assert!(window.devices().unwrap().is_empty());
            assert!(timeout(Duration::from_millis(80), door.next()).await.is_err());
            window.remove(host.id()).await.unwrap();
        } else {
            let road = recovered.unwrap();
            let mut client = road.dial().await.unwrap();
            client.write_all(b"now").await.unwrap();
            let mut server = timeout(Duration::from_secs(2), door.next()).await.unwrap().unwrap();
            let mut bytes = [0; 3];
            server.read_exact(&mut bytes).await.unwrap();
            assert_eq!(&bytes, b"now");
            assert!(window.road(host.id()).is_ok());
        }
        assert!(window.pending().unwrap().is_empty());
        assert!(window.resume_pair(host.id()).await.is_err());
        tokio::join!(host.close(), window.close());
    }
}

#[tokio::test]
async fn cancel_while_a_new_invitation_is_being_made() {
    let host = local(&MemoryLookup::new(), Memory::new()).await;
    let mut creating = std::pin::pin!(host.invite());
    // Registration runs on a worker. Keep its caller here, on the far side of the first await.
    std::future::poll_fn(|cx| {
        assert!(creating.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    host.cancel().unwrap();
    assert!(creating.await.is_err(), "a cancelled code must never appear");
    let fresh = host.invite().await.unwrap();
    let mut second = std::pin::pin!(host.invite());
    std::future::poll_fn(|cx| {
        assert!(second.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    let latest = host.invite().await.unwrap();
    assert!(second.await.is_err(), "an older request must not replace the newest one");
    assert!(latest.link() != fresh.link());
    host.close().await;
}

#[tokio::test]
async fn removal_stops_the_stream_before_an_unrelated_store_write_finishes() {
    use nova_road::KeyStore;
    use std::sync::{Mutex, mpsc};
    struct Slow {
        inner: Arc<Memory>,
        block: Mutex<Option<(tokio::sync::oneshot::Sender<()>, mpsc::Receiver<()>)>>,
    }
    impl KeyStore for Slow {
        fn read(&self) -> std::io::Result<Option<Zeroizing<Vec<u8>>>> {
            self.inner.read()
        }
        fn replace(&self, bytes: &[u8]) -> std::io::Result<()> {
            if let Some((ready, release)) = self.block.lock().unwrap().take() {
                let _ = ready.send(());
                release.recv_timeout(Duration::from_secs(5)).map_err(std::io::Error::other)?;
            }
            self.inner.replace(bytes)
        }
    }
    let book = MemoryLookup::new();
    let store = Arc::new(Slow { inner: Memory::new(), block: Mutex::new(None) });
    let host = Identity::open(store.clone())
        .unwrap()
        .bind(
            Endpoint::builder(presets::Minimal)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .unwrap()
                .address_lookup(book.clone()),
            RelayMode::Disabled,
        )
        .await
        .unwrap();
    book.set_endpoint_info(EndpointAddr::new(host.id()).with_ip_addr(host.sockets()[0]));
    let (a, b) = tokio::join!(local(&book, Memory::new()), local(&book, Memory::new()));
    let mut door = host.door();
    let invite = host.invite().await.unwrap();
    let road = a.pair(invite.link(), invite.digits()).await.unwrap();
    let mut line = road.dial().await.unwrap();
    line.write_all(b"hello").await.unwrap();
    let mut at_host = door.next().await.unwrap();
    assert_eq!(at_host.read_u8().await.unwrap(), b'h');
    let second = host.invite().await.unwrap();
    let (ready, arrived) = tokio::sync::oneshot::channel();
    let (release, blocked) = mpsc::channel();
    *store.block.lock().unwrap() = Some((ready, blocked));
    let id = b.id();
    let pairing = tokio::spawn(async move { b.pair(second.link(), second.digits()).await });
    timeout(HANGS, arrived).await.unwrap().unwrap();
    let mut remove = std::pin::pin!(host.remove(a.id()));
    assert!(timeout(Duration::from_millis(50), &mut remove).await.is_err());
    let denied = at_host.read_u8().await.is_err();
    let listed = host.devices().unwrap().iter().any(|p| p.id == a.id());
    release.send(()).unwrap();
    remove.await.unwrap();
    let _next = pairing.await.unwrap().unwrap();
    assert!(denied && !listed, "still admitted while the store is busy");
    assert!(host.devices().unwrap().iter().all(|p| p.id == id));
    assert!(host.devices().unwrap().iter().any(|p| p.id == id));
    drop(door);
    host.close().await;
    let reopened = local(&book, store.inner.clone()).await;
    let grants = reopened.devices().unwrap();
    assert!(grants.len() == 1 && grants[0].id == id);
    reopened.close().await;
}

#[tokio::test]
async fn opening_the_engine_finishes_an_interrupted_pair_only_if_the_host_still_allows_it() {
    for removed in [false, true] {
        let book = MemoryLookup::new();
        let store = Memory::new();
        let host = local(&book, Memory::new()).await;
        let mut door = host.door();
        let (let_fail, after) = std::sync::mpsc::channel();
        let after = std::sync::Mutex::new(Some(after));
        let closing = Arc::new(LocksOnThirdWrite { store: store.clone(), after, ..Default::default() });
        let window = Identity::open(closing)
            .unwrap()
            .bind(
                Endpoint::builder(presets::Minimal)
                    .clear_ip_transports()
                    .bind_addr("127.0.0.1:0")
                    .unwrap()
                    .address_lookup(book.clone()),
                RelayMode::Disabled,
            )
            .await
            .unwrap();
        let offer = host.invite().await.unwrap();
        // The failed write drops the connection. If the last byte has not reached the host by then, no stream ever comes.
        let (paired, old) = tokio::join!(window.pair(offer.link(), offer.digits()), async {
            let old = timeout(Duration::from_secs(10), door.next()).await.unwrap().unwrap();
            let_fail.send(()).unwrap();
            old
        });
        assert!(paired.is_err());
        assert_eq!(host.devices().unwrap().len(), 1);
        assert!(window.pending().unwrap() == [host.id()]);
        drop((old, offer));
        window.close().await;
        if removed {
            host.remove(window.id()).await.unwrap();
        }

        let folder = tempfile::tempdir().unwrap();
        let reopened = local(&book, store).await;
        assert!(window.id() == reopened.id());
        assert!(reopened.road(host.id()).is_err());
        let mut managed = reopened.managed(folder.path());
        let serving = tokio::spawn(async move { managed.next().await });
        let control = nova_road::Control::of(folder.path()).unwrap();
        timeout(Duration::from_secs(2), async {
            while control.devices().await.is_err() {
                assert!(!serving.is_finished());
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("local service started");
        if removed {
            assert!(timeout(Duration::from_millis(250), door.next()).await.is_err());
            assert!(control.devices().await.unwrap().is_empty());
            assert!(host.devices().unwrap().is_empty());
            assert!(control.road(host.id()).dial().await.is_err());
        } else {
            timeout(Duration::from_secs(2), async {
                while control.devices().await.unwrap().is_empty() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("the engine must resume an unfinished last write without the digits");
            assert!(reopened.pending().unwrap().is_empty());
            let mut stream = control.road(host.id()).dial().await.unwrap();
            stream.write_all(b"next").await.unwrap();
            let mut server = timeout(Duration::from_secs(2), door.next()).await.unwrap().unwrap();
            let mut bytes = [0; 4];
            timeout(Duration::from_secs(2), server.read_exact(&mut bytes)).await.unwrap().unwrap();
            assert_eq!(&bytes, b"next");
        }
        serving.abort();
        tokio::join!(host.close(), reopened.close());
    }
}

#[tokio::test]
async fn a_key_for_one_thread_never_comes_out_of_an_unrestricted_door() {
    let book = MemoryLookup::new();
    let store = Memory::new();
    let host = local(&book, store.clone()).await;
    let guest = local(&book, Memory::new()).await;
    let owner = local(&book, Memory::new()).await;
    let thread = nova_model::ThingId::new();
    let mut door = host.door();
    let invite = host.invite_thread(thread).await.unwrap();
    let road = guest.pair(invite.link(), invite.digits()).await.unwrap();
    let mut line = road.dial().await.unwrap();
    line.write_u8(1).await.unwrap();
    assert!(host.guests().unwrap() == [(guest.id(), thread)]);
    assert!(host.devices().unwrap().iter().any(|p| p.id == guest.id() && p.incoming));
    assert!(timeout(Duration::from_millis(200), door.next()).await.is_err());

    // An invitation never changes the rights of an existing key by accident.
    let both = host.invite().await.unwrap();
    assert!(guest.pair(both.link(), both.digits()).await.is_err());
    drop((door, line));
    host.close().await;
    let host = local(&book, store.clone()).await;
    let mut door = host.door();
    assert!(host.guests().unwrap() == [(guest.id(), thread)]);
    let mut again = road.dial().await.unwrap();
    again.write_u8(2).await.unwrap();
    let other = host.invite().await.unwrap();
    let full = owner.pair(other.link(), other.digits()).await.unwrap();
    let mut ok = full.dial().await.unwrap();
    ok.write_u8(3).await.unwrap();
    let mut stream = timeout(Duration::from_secs(2), door.next()).await.unwrap().unwrap();
    assert_eq!(stream.read_u8().await.unwrap(), 3);
    host.remove(guest.id()).await.unwrap();
    drop(door);
    host.close().await;
    let host = local(&book, store).await;
    assert!(host.guests().unwrap().is_empty());
    let peers = host.devices().unwrap();
    assert!(peers.len() == 1 && peers[0].id == owner.id());
    tokio::join!(host.close(), guest.close(), owner.close());
}

/// One window and two computers that both just answered. A second stream may take a way that is there already, but only the
/// one to the computer that was meant.
#[tokio::test]
async fn what_is_for_one_computer_never_goes_to_the_other() {
    let book = MemoryLookup::new();
    let window = local(&book, Memory::new()).await;
    let (shop, home) = (local(&book, Memory::new()).await, local(&book, Memory::new()).await);
    let mut ways = vec![];
    for host in [&shop, &home] {
        let mut door = host.door();
        let invite = host.invite().await.unwrap();
        let road = window.pair(invite.link(), invite.digits()).await.unwrap();
        let mut line = road.dial().await.unwrap();
        line.write_all(b"one").await.unwrap();
        let mut there = door.next().await.unwrap();
        there.write_all(b"yes").await.unwrap();
        assert_eq!(line.read_u8().await.unwrap(), b'y');
        ways.push((road, door, line, there));
    }
    for (road, door, ..) in &mut ways {
        let mut line = road.dial().await.unwrap();
        line.write_all(b"two").await.unwrap();
        let there = timeout(Duration::from_secs(5), door.next()).await;
        assert_eq!(there.expect("it went to the other computer").unwrap().read_u8().await.unwrap(), b't');
    }
    drop(ways);
    tokio::join!(window.close(), shop.close(), home.close());
}

#[tokio::test]
async fn invitation_expires_before_the_next_pairing_attempt() {
    let book = MemoryLookup::new();
    let host = local(&book, Memory::new()).await;
    let window = local(&book, Memory::new()).await;
    let _door = host.door();
    let old = host.invite().await.unwrap();
    tokio::time::pause();
    tokio::time::advance(nova_road::DEVICE_CODE).await;
    tokio::time::resume();
    let refused = window.pair(old.link(), old.digits()).await.err().expect("expired");
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(host.devices().unwrap().is_empty());
    let fresh = host.invite().await.unwrap();
    assert!(window.pair(fresh.link(), fresh.digits()).await.is_ok());
    tokio::join!(host.close(), window.close());
}

/// Whoever takes a computer away expects that this is the end of it on both, whichever of the two they sit at.
#[tokio::test]
async fn a_computer_that_is_taken_away_forgets_the_other_one_too() {
    for from_window in [true, false] {
        let book = MemoryLookup::new();
        let host = local(&book, Memory::new()).await;
        let window = local(&book, Memory::new()).await;
        let _doors = (host.door(), window.door());
        let invite = host.invite().await.unwrap();
        window.pair(invite.link(), invite.digits()).await.unwrap();
        let (leaves, stays) = if from_window { (&window, &host) } else { (&host, &window) };
        leaves.remove(stays.id()).await.unwrap();
        assert!(leaves.devices().unwrap().is_empty());
        let gone = async {
            while !stays.devices().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(HANGS, gone).await.expect("it still lets the other one in");
        tokio::join!(host.close(), window.close());
    }
}

/// What is written down of the lines of a device.
fn log_of(device: &Device) -> Arc<std::sync::Mutex<Vec<String>>> {
    let all = Arc::<std::sync::Mutex<Vec<String>>>::default();
    let to = all.clone();
    device.logs_to(Arc::new(move |words| to.lock().unwrap().push(words.into())));
    all
}

/// Who looks why a computer was away finds on both sides when a line to it came, and why it went.
#[tokio::test]
async fn each_line_says_that_it_is_open_and_why_it_is_over_and_names_nobody() {
    let book = MemoryLookup::new();
    let (host, window) = (local(&book, Memory::new()).await, local(&book, Memory::new()).await);
    let logs = [log_of(&host), log_of(&window)];
    let both = async |there: &str, here: &str| {
        for (log, words) in logs.iter().zip([there, here]) {
            let says = async {
                while !log.lock().unwrap().iter().any(|it| it.contains(words)) {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            };
            if timeout(HANGS, says).await.is_err() {
                panic!("{words:?} is not in {:?}", log.lock().unwrap());
            }
            log.lock().unwrap().clear();
        }
    };
    let (mut door, _hears) = (host.door(), window.door());
    let invite = host.invite().await.unwrap();
    let road = window.pair(invite.link(), invite.digits()).await.unwrap();
    let mut line = road.dial().await.unwrap();
    line.write_u8(1).await.unwrap();
    let there = timeout(HANGS, door.next()).await.unwrap().unwrap();
    both("Connection from computer 1 is up, direct.", "Connection to computer 1 is up, direct.").await;
    // Whoever writes it down does not keep the line.
    drop((line, there));
    both(
        "Connection from computer 1 ended: it was closed there.",
        "Connection to computer 1 ended: nothing was using it.",
    )
    .await;
    let mut line = road.dial().await.unwrap();
    line.write_u8(1).await.unwrap();
    let _there = timeout(HANGS, door.next()).await.unwrap().unwrap();
    both("Connection from computer 1 is up, direct.", "Connection to computer 1 is up, direct.").await;
    host.leaves();
    both(
        "Connection from computer 1 ended: this computer is going to sleep or Nova is quitting here.",
        "Connection to computer 1 ended: that computer is going to sleep or Nova is quitting there.",
    )
    .await;
    host.back().await;
    let mut line = road.dial().await.unwrap();
    line.write_u8(1).await.unwrap();
    let _there = timeout(HANGS, door.next()).await.unwrap().unwrap();
    both("Connection from computer 1 is up, direct.", "Connection to computer 1 is up, direct.").await;
    host.remove(window.id()).await.unwrap();
    both(
        "Connection from computer 1 ended: that computer was removed here.",
        "Connection to computer 1 ended: that computer no longer gives this one access.",
    )
    .await;
    tokio::join!(host.close(), window.close());
}

/// Each says no after 20 ms. One after another they take more than a second, in which the way may come back by itself.
/// Two windows are open. The second one reads what was said before the other computer slept only after that is awake again.
#[tokio::test]
async fn a_goodbye_from_before_it_woke_says_nothing_any_more() {
    let book = MemoryLookup::new();
    let (host, window) = (local(&book, Memory::new()).await, local(&book, Memory::new()).await);
    let (mut door, _hears) = (host.door(), window.door());
    let invite = host.invite().await.unwrap();
    let road = window.pair(invite.link(), invite.digits()).await.unwrap();
    let mut lines = vec![];
    for n in 0..2 {
        let mut here = road.dial().await.unwrap();
        here.write_u8(n).await.unwrap();
        let mut there = timeout(HANGS, door.next()).await.unwrap().unwrap();
        assert_eq!(there.read_u8().await.unwrap(), n);
        lines.push((here, there));
    }
    let (mut late, _there) = lines.pop().unwrap();
    let (mut first, _too) = lines.pop().unwrap();
    let calls = road.calls();
    host.leaves();
    assert!(timeout(HANGS, first.read_u8()).await.unwrap().is_err());
    timeout(HANGS, road.gone()).await.expect("it said so");
    host.back().await;
    timeout(HANGS, calls).await.expect("it calls");
    assert!(!nova_link::is_gone(&road).await, "it is awake");
    assert!(timeout(HANGS, late.read_u8()).await.unwrap().is_err());
    assert!(!nova_link::is_gone(&road).await, "that was said before it slept");
    tokio::join!(host.close(), window.close());
}

/// Whoever was let into one session learns that the line is lost, as ever, and not that the person shut their computer.
#[tokio::test]
async fn a_guest_hears_no_goodbye() {
    let book = MemoryLookup::new();
    let host = local(&book, Memory::new()).await;
    let (window, guest) = (local(&book, Memory::new()).await, local(&book, Memory::new()).await);
    let (_door, _hears) = (host.door(), window.door());
    let invite = host.invite().await.unwrap();
    let own = window.pair(invite.link(), invite.digits()).await.unwrap();
    let invite = host.invite_thread(nova_model::ThingId::new()).await.unwrap();
    let lent = guest.pair(invite.link(), invite.digits()).await.unwrap();
    let (mut mine, mut theirs) = (own.dial().await.unwrap(), lent.dial().await.unwrap());
    mine.write_u8(1).await.unwrap();
    theirs.write_u8(1).await.unwrap();
    host.leaves();
    timeout(HANGS, own.gone()).await.expect("the person's own window hears it");
    assert!(timeout(Duration::from_millis(500), lent.gone()).await.is_err(), "the guest was told");
    assert!(!nova_link::is_gone(&lent).await);
    let again = timeout(Duration::from_millis(500), lent.dial()).await;
    assert!(!nova_link::is_gone(&lent).await && !again.is_ok_and(|it| it.is_err()), "nor does one who calls again");
    tokio::join!(host.close(), window.close(), guest.close());
}

#[tokio::test]
async fn relays_are_asked_all_at_once() {
    let mut all = vec![];
    for _ in 0..70 {
        let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        all.push(format!("http://{}", door.local_addr().unwrap()).parse::<iroh::RelayUrl>().unwrap());
        tokio::spawn(async move {
            while let Ok((line, _)) = door.accept().await {
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    drop(line);
                });
            }
        });
    }
    let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
    let device = Identity::open(Memory::new()).unwrap().bind(builder, RelayMode::Custom(all.into_iter().collect()));
    let device = device.await.unwrap();
    let began = std::time::Instant::now();
    device.look().await;
    assert!(began.elapsed() < Duration::from_millis(900), "asked for {:?}", began.elapsed());
    device.close().await;
}

/// A way to the relay that can be cut without a word to this computer: its own addresses stay as they are, as when the
/// router is there and the internet is not. Each try fails at once then. A closed port takes two seconds for that on Windows.
#[cfg(feature = "relay-test")]
async fn way_to(relay: std::net::SocketAddr) -> (u16, tokio::sync::watch::Sender<bool>) {
    let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = door.local_addr().unwrap().port();
    let (cut, is_cut) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        while let Ok((mut line, _)) = door.accept().await {
            let mut is_cut = is_cut.clone();
            tokio::spawn(async move {
                let mut other = tokio::net::TcpStream::connect(relay).await.unwrap();
                tokio::select! {
                    biased;
                    _ = is_cut.wait_for(|cut| *cut) => {}
                    _ = tokio::io::copy_bidirectional(&mut line, &mut other) => {}
                }
            });
        }
    });
    (port, cut)
}

#[cfg(feature = "relay-test")]
#[tokio::test]
async fn a_computer_whose_way_to_the_relay_was_gone_is_found_again_at_once() {
    use iroh_relay::server::{RelayConfig, Server, ServerConfig};
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.unwrap();
    let at = relay.http_addr().unwrap();
    let (port, cut) = way_to(at).await;
    let device = async |port: u16| {
        let relays = RelayMode::Custom(format!("http://127.0.0.1:{port}").parse::<iroh::RelayUrl>().unwrap().into());
        let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
        let device = Identity::open(Memory::new()).unwrap().bind(builder, relays).await.unwrap();
        timeout(HANGS, device.wait_online()).await.unwrap();
        device
    };
    let (host, window) = (device(port).await, device(at.port()).await);
    let mut door = host.door();
    // The window hears from the host through this one.
    let _own = window.door();
    let invite = host.invite().await.unwrap();
    let road = window.pair(invite.link(), invite.digits()).await.unwrap();
    let mut first = road.dial().await.unwrap();
    first.write_all(b"one").await.unwrap();
    drop(door.next().await.unwrap());
    drop(first);

    cut.send_replace(true);
    tokio::time::sleep(Duration::from_secs(12)).await;
    let again = tokio::spawn(async move {
        loop {
            if let Ok(mut line) = road.dial().await {
                let _ = line.write_all(b"two").await;
                return line;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    });
    cut.send_replace(false);
    let began = std::time::Instant::now();
    timeout(Duration::from_secs(30), door.next()).await.expect("never").unwrap();
    assert!(began.elapsed() < Duration::from_secs(3), "found after {:?}", began.elapsed());
    again.abort();
    tokio::join!(host.close(), window.close());
}

/// What the way to the relay does, step by step. Whoever knocks while it is gone is the usual line of the kit: it is held
/// until `Usual`. Whoever only opens the door and says nothing is Nova, asking whether the relay is there.
#[cfg(feature = "relay-test")]
#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    Open,
    Gone,
    /// There again, but not for the usual line.
    Back,
    /// The same. With the first call that comes to the host over the second line it is let in. The host's
    /// answer leaves only after that: so the caller's half of the greeting goes the usual way.
    BackUntilCalled,
    /// The usual line is let in as soon as Nova asks.
    BackUntilAsked,
    Usual,
}

#[cfg(feature = "relay-test")]
struct Ordered {
    port: u16,
    way: Arc<tokio::sync::watch::Sender<Way>>,
    /// How many lines were opened beside the usual one.
    second: Arc<std::sync::atomic::AtomicUsize>,
    /// It ends with this.
    _relay: iroh_relay::server::Server,
}

#[cfg(feature = "relay-test")]
async fn ordered(server: iroh_relay::server::Server) -> Ordered {
    let relay = server.http_addr().unwrap();
    let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = door.local_addr().unwrap().port();
    let way = Arc::new(tokio::sync::watch::Sender::new(Way::Open));
    let second = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (sets, counts) = (way.clone(), second.clone());
    tokio::spawn(async move {
        while let Ok((mut line, _)) = door.accept().await {
            let (sets, counts, mut way) = (sets.clone(), counts.clone(), sets.subscribe());
            tokio::spawn(async move {
                let at = *way.borrow_and_update();
                let says =
                    async |ms| matches!(timeout(Duration::from_millis(ms), line.peek(&mut [0])).await, Ok(Ok(1)));
                if at == Way::Gone {
                    // Nova hears no.
                    if !says(20).await {
                        return;
                    }
                    way.wait_for(|it| matches!(it, Way::Open | Way::Usual)).await.unwrap();
                } else if !says(5).await {
                    if at == Way::BackUntilAsked {
                        sets.send_replace(Way::Usual);
                    }
                    if !says(5000).await {
                        return;
                    }
                }
                let beside = !matches!(at, Way::Open | Way::Gone);
                counts.fetch_add(usize::from(beside), Ordering::Relaxed);
                let mut other = tokio::net::TcpStream::connect(relay).await.unwrap();
                let ((mut from, mut to), (mut hears, mut asks)) = (line.split(), other.split());
                let held = tokio::sync::watch::Sender::new(false);
                let mut lets = held.subscribe();
                let comes = async {
                    let mut buf = vec![0; 64 << 10];
                    while let Ok(n @ 1..) = hears.read(&mut buf).await {
                        // A first packet fills up to 1200 bytes. Nothing of the relay's own is that long.
                        let called = n > 1000 && beside && *sets.borrow() == Way::BackUntilCalled;
                        if called {
                            held.send_replace(true);
                        }
                        if to.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                        if called {
                            sets.send_replace(Way::Usual);
                            tokio::time::sleep(Duration::from_millis(300)).await;
                            held.send_replace(false);
                        }
                    }
                };
                let goes = async {
                    let mut buf = vec![0; 64 << 10];
                    while let Ok(n @ 1..) = from.read(&mut buf).await {
                        lets.wait_for(|held| !held).await.unwrap();
                        if asks.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                tokio::select! {
                    _ = way.wait_for(|it| *it == Way::Gone) => {}
                    () = comes => {}
                    () = goes => {}
                }
            });
        }
    });
    Ordered { port, way, second, _relay: server }
}

#[cfg(feature = "relay-test")]
async fn two_of_which_one_can_be_cut(guest: bool) -> (Device, Device, Ordered, nova_road::Road) {
    use iroh_relay::server::{RelayConfig, Server, ServerConfig};
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.unwrap();
    let at = relay.http_addr().unwrap();
    let ordered = ordered(relay).await;
    let device = async |port: u16| {
        let relays = RelayMode::Custom(format!("http://127.0.0.1:{port}").parse::<iroh::RelayUrl>().unwrap().into());
        let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
        let device = Identity::open(Memory::new()).unwrap().bind(builder, relays).await.unwrap();
        timeout(HANGS, device.wait_online()).await.unwrap();
        device
    };
    let (host, window) = (device(ordered.port).await, device(at.port()).await);
    let mut door = host.door();
    let own = window.door();
    let invite =
        if guest { host.invite_thread(nova_model::ThingId::new()).await } else { host.invite().await }.unwrap();
    let road = window.pair(invite.link(), invite.digits()).await.unwrap();
    let mut first = road.dial().await.unwrap();
    first.write_all(b"one").await.unwrap();
    drop(timeout(HANGS, door.admit()).await.expect("first").unwrap());
    drop(first);
    drop((door, own));
    (host, window, ordered, road)
}

/// Calls all the time, as a window does, until it is answered.
#[cfg(feature = "relay-test")]
fn calls(road: nova_road::Road) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            if let Ok(mut line) = road.dial().await {
                let _ = line.write_all(b"two").await;
                // Until it is answered or lost.
                if line.read_u8().await.is_ok() {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
}

/// One computer whose way was gone comes back in the order `back`, and the other one calls it all the time, as a window does.
/// How long until it was reached: since the way was back, and since the usual line was let in.
#[cfg(feature = "relay-test")]
async fn reached_after(back: Way, guest: bool) -> (Duration, Duration, usize) {
    let (host, window, ordered, road) = two_of_which_one_can_be_cut(guest).await;
    let mut door = host.door();
    let _own = window.door();
    ordered.way.send_replace(Way::Gone);
    tokio::time::sleep(Duration::from_secs(3)).await;
    let calls = calls(road);
    tokio::time::sleep(Duration::from_millis(200)).await;
    ordered.way.send_replace(back);
    let began = std::time::Instant::now();
    let mut way = ordered.way.subscribe();
    let usual = tokio::spawn(async move {
        way.wait_for(|it| *it == Way::Usual).await.unwrap();
        std::time::Instant::now()
    });
    let mut line = timeout(HANGS, door.admit()).await.expect("never").unwrap().stream;
    line.write_u8(1).await.unwrap();
    let took = began.elapsed();
    let since = timeout(HANGS, usual).await.expect("in that order").unwrap().elapsed();
    timeout(HANGS, calls).await.expect("no answer").unwrap();
    drop(line);
    let second = ordered.second.load(Ordering::Relaxed);
    tokio::join!(host.close(), window.close());
    (took, since, second)
}

/// The second line goes, too, before the usual one is back. The kit waits longer and longer with both.
#[cfg(feature = "relay-test")]
#[tokio::test]
async fn a_way_that_goes_once_more_before_the_usual_line_is_back_is_found_again_as_well() {
    let (host, window, ordered, road) = two_of_which_one_can_be_cut(false).await;
    let mut door = host.door();
    let _own = window.door();
    for nth in ["first", "second"] {
        ordered.way.send_replace(Way::Gone);
        tokio::time::sleep(Duration::from_secs(2)).await;
        let calls = calls(road.clone());
        ordered.way.send_replace(Way::Back);
        let began = std::time::Instant::now();
        let mut line = timeout(HANGS, door.admit()).await.expect("never").unwrap().stream;
        assert!(began.elapsed() < Duration::from_secs(2), "the {nth} time after {:?}", began.elapsed());
        line.write_u8(1).await.unwrap();
        timeout(HANGS, calls).await.expect("no answer").unwrap();
    }
    tokio::join!(host.close(), window.close());
}

#[cfg(feature = "relay-test")]
#[tokio::test]
async fn whoever_calls_while_the_usual_line_comes_back_is_not_left_behind() {
    let (own, guest) =
        tokio::join!(reached_after(Way::BackUntilCalled, false), reached_after(Way::BackUntilCalled, true));
    eprintln!("own {own:?}, guest {guest:?}");
    assert!(own.2 > 0 && guest.2 > 0, "the second line was not even opened");
    // Who is no window of ours hears of nothing, and may have to call once more until the first call comes through.
    assert!(own.0 < Duration::from_secs(2), "own {own:?}");
    assert!(own.1 < Duration::from_secs(1) && guest.1 < Duration::from_secs(1), "own {own:?}, guest {guest:?}");
}

#[cfg(feature = "relay-test")]
#[tokio::test]
async fn a_usual_line_that_came_back_by_itself_is_left_alone() {
    let (took, _, second) = reached_after(Way::BackUntilAsked, false).await;
    assert_eq!(second, 0, "a second line took it away again");
    assert!(took < Duration::from_secs(2), "found after {took:?}");
}
