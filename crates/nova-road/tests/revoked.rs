//! A locked key store must not bring a removed window back when the engine reopens.
#![allow(clippy::unwrap_used)]
mod support;

use iroh::{Endpoint, EndpointAddr, RelayMode, address_lookup::memory::MemoryLookup, endpoint::presets};
use nova_link::{Door as _, Road as _};
use nova_road::{Device, Identity};
use std::{
    path::Path,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use support::Memory;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};

async fn local(book: &MemoryLookup, who: Identity) -> Device {
    let builder = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .address_lookup(book.clone());
    let device = who.bind(builder, RelayMode::Disabled).await.unwrap();
    book.set_endpoint_info(EndpointAddr::new(device.id()).with_ip_addr(device.sockets()[0]));
    device
}

fn recover(folder: &Path, store: Arc<Memory>) -> Identity {
    Identity::in_folder(store, folder).expect("recover the saved list before listening")
}

#[tokio::test]
async fn an_unsaved_removal_outlives_the_engine_without_forgetting_the_other_window() {
    let folder = tempfile::tempdir().unwrap();
    let store = Memory::new();
    let book = MemoryLookup::new();
    let lost = local(&book, Identity::open(Memory::new()).unwrap()).await;
    let kept = local(&book, Identity::open(Memory::new()).unwrap()).await;
    let host = local(&book, recover(folder.path(), store.clone())).await;
    let id = host.id();
    let mut door = host.door();
    for client in [&lost, &kept] {
        let offer = host.invite().await.unwrap();
        let first = client.pair(offer.link(), offer.digits()).await.unwrap();
        let mut line = first.dial().await.unwrap();
        line.write_u8(1).await.unwrap();
        assert_eq!(door.next().await.unwrap().read_u8().await.unwrap(), 1);
    }
    store.locked.store(true, Ordering::Release);
    assert!(host.remove(lost.id()).await.is_err());
    assert_eq!(host.devices().unwrap().len(), 1);
    drop(door);
    host.close().await;
    drop(host);
    assert!(Identity::in_folder(store.clone(), folder.path()).is_err());
    store.locked.store(false, Ordering::Release);
    for _ in 0..2 {
        let host = local(&book, recover(folder.path(), store.clone())).await;
        assert!(host.id() == id);
        let peers = host.devices().unwrap();
        assert!(peers.len() == 1 && peers[0].id == kept.id(), "the removed grant returned after restart");
        let mut door = host.door();
        let mut old = lost.road(id).unwrap().dial().await.unwrap();
        let _ = old.write_u8(2).await;
        assert!(timeout(Duration::from_secs(2), old.read_u8()).await.unwrap().is_err());
        let mut good = kept.road(id).unwrap().dial().await.unwrap();
        good.write_u8(3).await.unwrap();
        let mut accepted = timeout(Duration::from_secs(2), door.next()).await.unwrap().unwrap();
        assert_eq!(accepted.read_u8().await.unwrap(), 3);
        host.close().await;
    }
    lost.close().await;
    kept.close().await;
}

#[tokio::test]
async fn a_new_invitation_survives_the_previous_failed_removal() {
    let folder = tempfile::tempdir().unwrap();
    let store = Memory::new();
    let book = MemoryLookup::new();
    let client = local(&book, Identity::open(Memory::new()).unwrap()).await;
    let host = local(&book, recover(folder.path(), store.clone())).await;
    let mut door = host.door();
    for pass in 0..2 {
        let offer = host.invite().await.unwrap();
        let road = client.pair(offer.link(), offer.digits()).await.unwrap();
        let mut line = road.dial().await.unwrap();
        line.write_u8(4).await.unwrap();
        assert_eq!(door.next().await.unwrap().read_u8().await.unwrap(), 4);
        if pass == 0 {
            store.locked.store(true, Ordering::Release);
            assert!(host.remove(client.id()).await.is_err());
            let mut holds = std::fs::read_dir(folder.path().join("removed")).unwrap();
            let marker = holds.next().unwrap().unwrap();
            assert_eq!(marker.metadata().unwrap().len(), 0);
            assert!(marker.file_name().to_string_lossy() != client.id().to_string());
            assert!(holds.next().is_none());
            store.locked.store(false, Ordering::Release);
        }
    }
    drop(door);
    host.close().await;
    let after = local(&book, recover(folder.path(), store)).await;
    assert!(
        after.devices().unwrap().iter().any(|peer| peer.incoming && peer.id == client.id()),
        "the old hold undid the new invitation"
    );
    after.close().await;
    client.close().await;
}

#[test]
fn an_unreadable_stop_list_cannot_open_the_host() {
    let folder = tempfile::tempdir().unwrap();
    let store = Memory::new();
    let id = recover(folder.path(), store.clone()).id();
    let bad = folder.path().join("removed").join("unrecognized");
    std::fs::write(&bad, b"broken").unwrap();
    assert!(Identity::in_folder(store.clone(), folder.path()).is_err());
    assert_eq!(std::fs::read(&bad).unwrap(), b"broken");
    std::fs::remove_file(&bad).unwrap();
    assert!(recover(folder.path(), store).id() == id);
}
