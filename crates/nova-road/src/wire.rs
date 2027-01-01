//! One QUIC stream per window. Before admission only the bounded pairing messages are understood.
use crate::exchange::{Client, Handle, binding, refused};
use iroh::{
    EndpointId,
    endpoint::{Connection, ConnectionError, ReadError, RecvStream, SendStream, WriteError},
};
use std::io;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use zeroize::Zeroizing;

pub(crate) const SINGLE: &[u8] = b"nova/road/2";
// The same first stream. A current host accepts another OPEN on each further stream.
pub const ALPN: &[u8] = b"nova/road/3";
pub(crate) const OPEN: u8 = 1;
pub(crate) const PAIR: u8 = 2;
pub(crate) const READY: u8 = 3;
pub(crate) const RESUME: u8 = 4;
pub(crate) const CONTINUE: u8 = 5;
pub(crate) const AWAKE: u8 = 6;
pub(crate) const REMOVED: u8 = 7;
const LIMIT: usize = 1024;

/// Refused the first OPEN, or taken away since.
pub(crate) const NO_ENTRY: u32 = 2;
/// Said with a no to whoever pairs: only the link is at fault. An older device hears the plain no.
pub(crate) const SPENT: &[u8] = b"spent";

/// This computer goes to sleep, or its engine ends. An older one takes it for a line that broke.
pub(crate) const BYE: u32 = 3;

pub(crate) fn is_bye(why: &ConnectionError) -> bool {
    matches!(why, ConnectionError::ApplicationClosed(it) if it.error_code.into_inner() == u64::from(BYE))
}

pub(crate) fn why(peer: &Connection, error: io::Error) -> io::Error {
    if let Some(ConnectionError::ApplicationClosed(close)) = peer.close_reason()
        && close.error_code.into_inner() == u64::from(NO_ENTRY)
    {
        return no_entry();
    }
    // The line can say it before the connection does.
    let said = error.get_ref().and_then(|error| match (error.downcast_ref(), error.downcast_ref()) {
        (Some(ReadError::Reset(code)), _) | (_, Some(WriteError::Stopped(code))) => Some(code.into_inner()),
        _ => None,
    });
    if said == Some(u64::from(NO_ENTRY)) {
        return no_entry();
    }
    error
}

pub(crate) fn no_entry() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, nova_link::Refusal(nova_model::NO_ENTRY))
}

pub(crate) fn gone<E>(_: E) -> io::Error {
    io::ErrorKind::ConnectionAborted.into()
}

pub(crate) async fn send(to: &mut SendStream, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() > LIMIT {
        return Err(refused(()));
    }
    to.write_u16(bytes.len() as u16).await?;
    to.write_all(bytes).await.map_err(gone)
}

pub(crate) async fn read(from: &mut RecvStream) -> io::Result<Vec<u8>> {
    let n = from.read_u16().await? as usize;
    if !(1..=LIMIT).contains(&n) {
        return Err(refused(()));
    }
    let mut bytes = vec![0; n];
    from.read_exact(&mut bytes).await.map_err(gone)?;
    Ok(bytes)
}

pub(crate) async fn join(
    peer: &Connection,
    window: EndpointId,
    id: Handle,
    digits: &str,
    prepared: bool,
    prepare: impl Future<Output = io::Result<()>>,
) -> io::Result<(SendStream, RecvStream)> {
    let (mut to, mut from) = peer.open_bi().await.map_err(gone)?;
    to.write_u8(if prepared { CONTINUE } else { PAIR }).await?;
    to.write_all(&id).await.map_err(gone)?;
    if prepared {
        match from.read_u8().await? {
            READY => return begin(to, from).await,
            PAIR => {}
            _ => return Err(refused(())),
        }
    }
    let context = binding(peer, peer.remote_id(), window, id)?;
    let (client, request) = Client::start(digits.as_bytes())?;
    send(&mut to, &request).await?;
    let answer = read(&mut from).await?;
    let digits = Zeroizing::new(digits.as_bytes().to_vec());
    let finish = move || client.prove(&digits, &answer, &context);
    #[cfg(not(target_arch = "wasm32"))]
    let proof = tokio::task::spawn_blocking(finish).await.map_err(gone)??;
    #[cfg(target_arch = "wasm32")]
    let proof = finish()?;
    prepare.await?;
    send(&mut to, &proof).await?;
    ready(to, from).await
}

pub(crate) async fn resume(peer: &Connection) -> io::Result<(SendStream, RecvStream)> {
    let (mut to, from) = peer.open_bi().await.map_err(gone)?;
    to.write_u8(RESUME).await?;
    ready(to, from).await
}

async fn ready(to: SendStream, mut from: RecvStream) -> io::Result<(SendStream, RecvStream)> {
    if from.read_u8().await? != READY {
        return Err(refused(()));
    }
    begin(to, from).await
}

// Let the host start its wait for Hello only after we received the grant.
async fn begin(mut to: SendStream, from: RecvStream) -> io::Result<(SendStream, RecvStream)> {
    to.write_u8(OPEN).await?;
    Ok((to, from))
}
