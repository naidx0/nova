//! The host may ask any door for the live grant that belongs to a stream.
use nova_link::{Door, Local, Road};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn the_local_door_still_gives_access_to_the_whole_host() {
    let folder = tempfile::tempdir().expect("own folder");
    let local = Local::of(folder.path()).expect("local");
    let mut door = local.listen().expect("listen");
    let (near, far) = tokio::join!(local.dial(), door.admit());
    let mut far = far.expect("accepted");
    assert!(far.thread.is_none() && (far.active)());
    near.expect("dial").write_u8(7).await.expect("send");
    assert_eq!(far.stream.read_u8().await.expect("read"), 7);
}
