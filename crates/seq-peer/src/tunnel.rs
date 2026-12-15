//! Fail-closed loopback preview tunnel and live coding thread stream framing for Nova Connect.
//!
//! All tunnel frames are length-prefixed and strictly bounded (`MAX_TUNNEL_CHUNK`,
//! `MAX_TUNNEL_FRAME`). Port forwarding is restricted to loopback (`127.0.0.1`), non-privileged
//! ports (`>= 1024`), at most `MAX_ACTIVE_TUNNELS` concurrent streams, and an explicitly
//! authenticated peer session.
use crate::id::KeyId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::net::SocketAddr;

/// Maximum payload bytes carried in a single [`TunnelFrame::Data`] or [`TunnelFrame::ThreadDelta`] chunk.
pub const MAX_TUNNEL_CHUNK: usize = 64 * 1024;
/// Maximum encoded payload size (excluding the 4-byte length prefix) of any [`TunnelFrame`].
pub const MAX_TUNNEL_FRAME: usize = MAX_TUNNEL_CHUNK + 4 * 1024;
/// Minimum allowed local port for loopback forwarding (rejects privileged ports `< 1024`).
pub const MIN_TUNNEL_PORT: u16 = 1024;
/// Maximum simultaneous forwarded loopback streams per authenticated peer session.
pub const MAX_ACTIVE_TUNNELS: usize = 8;

/// A single Nova Connect tunnel or live coding stream frame carried inside an encrypted peer stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TunnelFrame {
    /// Open a loopback TCP stream to `127.0.0.1:<remote_port>` (`remote_port >= 1024`).
    OpenPort { stream_id: u32, remote_port: u16 },
    /// Acknowledgement for an [`TunnelFrame::OpenPort`] request.
    OpenAck {
        stream_id: u32,
        ok: bool,
        error: Option<String>,
    },
    /// Bounded raw byte chunk for an open forwarded stream.
    Data { stream_id: u32, bytes: Vec<u8> },
    /// Close an open forwarded stream.
    Close { stream_id: u32 },
    /// Live remote coding thread delta event.
    ThreadDelta {
        thread_id: String,
        seq: u64,
        chunk: String,
        done: bool,
    },
}

/// Errors produced by tunnel frame encoding, decoding, or loopback policy enforcement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelError {
    PrivilegedPort(u16),
    PortNotAllowed(u16),
    ChunkTooLarge { len: usize, max: usize },
    FrameTooLarge { len: usize, max: usize },
    MalformedFrame(&'static str),
    UnauthenticatedPeer,
    TooManyTunnels { active: usize, max: usize },
    DuplicateStream(u32),
    UnknownStream(u32),
    Io(String),
}

impl fmt::Display for TunnelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PrivilegedPort(p) => {
                write!(
                    f,
                    "port {p} is privileged; loopback tunnels require ports >= {MIN_TUNNEL_PORT}"
                )
            }
            Self::PortNotAllowed(p) => write!(f, "port {p} is not in the tunnel allowlist"),
            Self::ChunkTooLarge { len, max } => {
                write!(f, "tunnel chunk size {len} exceeds maximum {max}")
            }
            Self::FrameTooLarge { len, max } => {
                write!(f, "tunnel frame size {len} exceeds maximum {max}")
            }
            Self::MalformedFrame(why) => write!(f, "malformed tunnel frame: {why}"),
            Self::UnauthenticatedPeer => {
                write!(f, "tunnel requires an authenticated peer session")
            }
            Self::TooManyTunnels { active, max } => {
                write!(f, "active tunnel count {active} reached maximum {max}")
            }
            Self::DuplicateStream(id) => write!(f, "tunnel stream {id} is already open"),
            Self::UnknownStream(id) => write!(f, "tunnel stream {id} is not open"),
            Self::Io(msg) => write!(f, "tunnel I/O error: {msg}"),
        }
    }
}

impl std::error::Error for TunnelError {}

/// Maximum UTF-8 byte length of `ThreadDelta::thread_id`.
const MAX_THREAD_ID_LEN: usize = 256;
/// Maximum UTF-8 byte length of `OpenAck::error`.
const MAX_ERROR_LEN: usize = 1024;

const TAG_OPEN_PORT: u8 = 1;
const TAG_OPEN_ACK: u8 = 2;
const TAG_DATA: u8 = 3;
const TAG_CLOSE: u8 = 4;
const TAG_THREAD_DELTA: u8 = 5;

fn read_u8(buf: &[u8], pos: &mut usize) -> Result<u8, TunnelError> {
    let b = *buf
        .get(*pos)
        .ok_or(TunnelError::MalformedFrame("unexpected end of frame"))?;
    *pos += 1;
    Ok(b)
}

fn read_u16(buf: &[u8], pos: &mut usize) -> Result<u16, TunnelError> {
    let end = pos
        .checked_add(2)
        .ok_or(TunnelError::MalformedFrame("length overflow"))?;
    let slice = buf
        .get(*pos..end)
        .ok_or(TunnelError::MalformedFrame("unexpected end of frame"))?;
    *pos = end;
    let arr: [u8; 2] = slice
        .try_into()
        .map_err(|_| TunnelError::MalformedFrame("invalid u16"))?;
    Ok(u16::from_be_bytes(arr))
}

fn read_u32(buf: &[u8], pos: &mut usize) -> Result<u32, TunnelError> {
    let end = pos
        .checked_add(4)
        .ok_or(TunnelError::MalformedFrame("length overflow"))?;
    let slice = buf
        .get(*pos..end)
        .ok_or(TunnelError::MalformedFrame("unexpected end of frame"))?;
    *pos = end;
    let arr: [u8; 4] = slice
        .try_into()
        .map_err(|_| TunnelError::MalformedFrame("invalid u32"))?;
    Ok(u32::from_be_bytes(arr))
}

fn read_u64(buf: &[u8], pos: &mut usize) -> Result<u64, TunnelError> {
    let end = pos
        .checked_add(8)
        .ok_or(TunnelError::MalformedFrame("length overflow"))?;
    let slice = buf
        .get(*pos..end)
        .ok_or(TunnelError::MalformedFrame("unexpected end of frame"))?;
    *pos = end;
    let arr: [u8; 8] = slice
        .try_into()
        .map_err(|_| TunnelError::MalformedFrame("invalid u64"))?;
    Ok(u64::from_be_bytes(arr))
}

fn read_bytes<'a>(buf: &'a [u8], pos: &mut usize, len: usize) -> Result<&'a [u8], TunnelError> {
    let end = pos
        .checked_add(len)
        .ok_or(TunnelError::MalformedFrame("length overflow"))?;
    let slice = buf
        .get(*pos..end)
        .ok_or(TunnelError::MalformedFrame("unexpected end of frame"))?;
    *pos = end;
    Ok(slice)
}

fn read_bool(buf: &[u8], pos: &mut usize) -> Result<bool, TunnelError> {
    match read_u8(buf, pos)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(TunnelError::MalformedFrame("invalid boolean byte")),
    }
}

/// Encode a [`TunnelFrame`] into a length-prefixed binary envelope, failing closed on invalid
/// ports or oversized chunks.
pub fn encode_frame(frame: &TunnelFrame) -> Result<Vec<u8>, TunnelError> {
    let mut payload = Vec::new();
    match frame {
        TunnelFrame::OpenPort {
            stream_id,
            remote_port,
        } => {
            if *remote_port < MIN_TUNNEL_PORT {
                return Err(TunnelError::PrivilegedPort(*remote_port));
            }
            payload.push(TAG_OPEN_PORT);
            payload.extend_from_slice(&stream_id.to_be_bytes());
            payload.extend_from_slice(&remote_port.to_be_bytes());
        }
        TunnelFrame::OpenAck {
            stream_id,
            ok,
            error,
        } => {
            payload.push(TAG_OPEN_ACK);
            payload.extend_from_slice(&stream_id.to_be_bytes());
            payload.push(u8::from(*ok));
            match error {
                Some(msg) => {
                    let msg_bytes = msg.as_bytes();
                    if msg_bytes.len() > MAX_ERROR_LEN {
                        return Err(TunnelError::ChunkTooLarge {
                            len: msg_bytes.len(),
                            max: MAX_ERROR_LEN,
                        });
                    }
                    payload.push(1);
                    payload.extend_from_slice(&(msg_bytes.len() as u16).to_be_bytes());
                    payload.extend_from_slice(msg_bytes);
                }
                None => payload.push(0),
            }
        }
        TunnelFrame::Data { stream_id, bytes } => {
            if bytes.len() > MAX_TUNNEL_CHUNK {
                return Err(TunnelError::ChunkTooLarge {
                    len: bytes.len(),
                    max: MAX_TUNNEL_CHUNK,
                });
            }
            payload.push(TAG_DATA);
            payload.extend_from_slice(&stream_id.to_be_bytes());
            payload.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
            payload.extend_from_slice(bytes);
        }
        TunnelFrame::Close { stream_id } => {
            payload.push(TAG_CLOSE);
            payload.extend_from_slice(&stream_id.to_be_bytes());
        }
        TunnelFrame::ThreadDelta {
            thread_id,
            seq,
            chunk,
            done,
        } => {
            let tid_bytes = thread_id.as_bytes();
            if tid_bytes.is_empty() || tid_bytes.len() > MAX_THREAD_ID_LEN {
                return Err(TunnelError::MalformedFrame("invalid thread_id length"));
            }
            let chunk_bytes = chunk.as_bytes();
            if chunk_bytes.len() > MAX_TUNNEL_CHUNK {
                return Err(TunnelError::ChunkTooLarge {
                    len: chunk_bytes.len(),
                    max: MAX_TUNNEL_CHUNK,
                });
            }
            payload.push(TAG_THREAD_DELTA);
            payload.extend_from_slice(&(tid_bytes.len() as u16).to_be_bytes());
            payload.extend_from_slice(tid_bytes);
            payload.extend_from_slice(&seq.to_be_bytes());
            payload.push(u8::from(*done));
            payload.extend_from_slice(&(chunk_bytes.len() as u32).to_be_bytes());
            payload.extend_from_slice(chunk_bytes);
        }
    }

    if payload.len() > MAX_TUNNEL_FRAME {
        return Err(TunnelError::FrameTooLarge {
            len: payload.len(),
            max: MAX_TUNNEL_FRAME,
        });
    }

    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// Decode a length-prefixed binary envelope into a [`TunnelFrame`], failing closed on malformed,
/// privileged-port, or oversized frames.
pub fn decode_frame(bytes: &[u8]) -> Result<TunnelFrame, TunnelError> {
    if bytes.len() < 4 {
        return Err(TunnelError::MalformedFrame("missing length prefix"));
    }
    let prefix: [u8; 4] = bytes[..4]
        .try_into()
        .map_err(|_| TunnelError::MalformedFrame("invalid length prefix"))?;
    let declared_len = u32::from_be_bytes(prefix) as usize;
    if declared_len == 0 {
        return Err(TunnelError::MalformedFrame("empty tunnel frame"));
    }
    if declared_len > MAX_TUNNEL_FRAME {
        return Err(TunnelError::FrameTooLarge {
            len: declared_len,
            max: MAX_TUNNEL_FRAME,
        });
    }
    if bytes.len() != 4 + declared_len {
        return Err(TunnelError::MalformedFrame("frame length mismatch"));
    }

    let payload = &bytes[4..];
    let mut pos = 0usize;
    let tag = read_u8(payload, &mut pos)?;
    let frame = match tag {
        TAG_OPEN_PORT => {
            let stream_id = read_u32(payload, &mut pos)?;
            let remote_port = read_u16(payload, &mut pos)?;
            if remote_port < MIN_TUNNEL_PORT {
                return Err(TunnelError::PrivilegedPort(remote_port));
            }
            TunnelFrame::OpenPort {
                stream_id,
                remote_port,
            }
        }
        TAG_OPEN_ACK => {
            let stream_id = read_u32(payload, &mut pos)?;
            let ok = read_bool(payload, &mut pos)?;
            let has_error = read_bool(payload, &mut pos)?;
            let error = if has_error {
                let err_len = usize::from(read_u16(payload, &mut pos)?);
                if err_len > MAX_ERROR_LEN {
                    return Err(TunnelError::ChunkTooLarge {
                        len: err_len,
                        max: MAX_ERROR_LEN,
                    });
                }
                let raw = read_bytes(payload, &mut pos, err_len)?;
                let text = std::str::from_utf8(raw)
                    .map_err(|_| TunnelError::MalformedFrame("error is not valid UTF-8"))?;
                Some(text.to_string())
            } else {
                None
            };
            TunnelFrame::OpenAck {
                stream_id,
                ok,
                error,
            }
        }
        TAG_DATA => {
            let stream_id = read_u32(payload, &mut pos)?;
            let data_len = read_u32(payload, &mut pos)? as usize;
            if data_len > MAX_TUNNEL_CHUNK {
                return Err(TunnelError::ChunkTooLarge {
                    len: data_len,
                    max: MAX_TUNNEL_CHUNK,
                });
            }
            let data = read_bytes(payload, &mut pos, data_len)?.to_vec();
            TunnelFrame::Data {
                stream_id,
                bytes: data,
            }
        }
        TAG_CLOSE => {
            let stream_id = read_u32(payload, &mut pos)?;
            TunnelFrame::Close { stream_id }
        }
        TAG_THREAD_DELTA => {
            let tid_len = usize::from(read_u16(payload, &mut pos)?);
            if tid_len == 0 || tid_len > MAX_THREAD_ID_LEN {
                return Err(TunnelError::MalformedFrame("invalid thread_id length"));
            }
            let tid_raw = read_bytes(payload, &mut pos, tid_len)?;
            let thread_id = std::str::from_utf8(tid_raw)
                .map_err(|_| TunnelError::MalformedFrame("thread_id is not valid UTF-8"))?
                .to_string();
            let seq = read_u64(payload, &mut pos)?;
            let done = read_bool(payload, &mut pos)?;
            let chunk_len = read_u32(payload, &mut pos)? as usize;
            if chunk_len > MAX_TUNNEL_CHUNK {
                return Err(TunnelError::ChunkTooLarge {
                    len: chunk_len,
                    max: MAX_TUNNEL_CHUNK,
                });
            }
            let chunk_raw = read_bytes(payload, &mut pos, chunk_len)?;
            let chunk = std::str::from_utf8(chunk_raw)
                .map_err(|_| TunnelError::MalformedFrame("chunk is not valid UTF-8"))?
                .to_string();
            TunnelFrame::ThreadDelta {
                thread_id,
                seq,
                chunk,
                done,
            }
        }
        _ => return Err(TunnelError::MalformedFrame("unknown tunnel frame tag")),
    };

    if pos != payload.len() {
        return Err(TunnelError::MalformedFrame("trailing bytes in frame"));
    }
    Ok(frame)
}

/// Fail-closed loopback forwarding guard bound to an authenticated peer session.
#[derive(Debug, Clone)]
pub struct LoopbackGuard {
    authenticated_peer: Option<KeyId>,
    allowed_ports: Option<BTreeSet<u16>>,
    active: BTreeMap<u32, u16>,
}

impl LoopbackGuard {
    /// Create a guard for an explicitly authenticated peer session.
    pub fn new(authenticated_peer: KeyId) -> Self {
        Self {
            authenticated_peer: Some(authenticated_peer),
            allowed_ports: None,
            active: BTreeMap::new(),
        }
    }

    /// Create a guard for an authenticated peer session restricted to specific local ports
    /// (any port `< 1024` in `ports` is still rejected fail-closed).
    pub fn with_allowed_ports(
        authenticated_peer: KeyId,
        ports: impl IntoIterator<Item = u16>,
    ) -> Self {
        Self {
            authenticated_peer: Some(authenticated_peer),
            allowed_ports: Some(ports.into_iter().collect()),
            active: BTreeMap::new(),
        }
    }

    /// Create a fail-closed guard with no authenticated peer session (every request is rejected).
    pub fn unauthenticated() -> Self {
        Self {
            authenticated_peer: None,
            allowed_ports: None,
            active: BTreeMap::new(),
        }
    }

    pub fn authenticated_peer(&self) -> Option<&KeyId> {
        self.authenticated_peer.as_ref()
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Validate that `port` may be forwarded and return its strictly loopback `127.0.0.1` target.
    pub fn validate_port(&self, port: u16) -> Result<SocketAddr, TunnelError> {
        if self.authenticated_peer.is_none() {
            return Err(TunnelError::UnauthenticatedPeer);
        }
        if port < MIN_TUNNEL_PORT {
            return Err(TunnelError::PrivilegedPort(port));
        }
        if let Some(allowed) = &self.allowed_ports {
            if !allowed.contains(&port) {
                return Err(TunnelError::PortNotAllowed(port));
            }
        }
        Ok(SocketAddr::from(([127, 0, 0, 1], port)))
    }

    /// Reserve a stream slot for `stream_id` targeting `127.0.0.1:<port>`.
    pub fn open_stream(&mut self, stream_id: u32, port: u16) -> Result<SocketAddr, TunnelError> {
        let addr = self.validate_port(port)?;
        if self.active.contains_key(&stream_id) {
            return Err(TunnelError::DuplicateStream(stream_id));
        }
        if self.active.len() >= MAX_ACTIVE_TUNNELS {
            return Err(TunnelError::TooManyTunnels {
                active: self.active.len(),
                max: MAX_ACTIVE_TUNNELS,
            });
        }
        self.active.insert(stream_id, port);
        Ok(addr)
    }

    /// Release an active stream slot.
    pub fn close_stream(&mut self, stream_id: u32) -> bool {
        self.active.remove(&stream_id).is_some()
    }

    /// Return the loopback target address for an active stream, if open.
    pub fn target_addr(&self, stream_id: u32) -> Option<SocketAddr> {
        self.active
            .get(&stream_id)
            .map(|&port| SocketAddr::from(([127, 0, 0, 1], port)))
    }
}

/// Async loopback TCP proxy enforcing [`LoopbackGuard`] for forwarded streams.
#[cfg(any(feature = "iroh", feature = "ws"))]
pub struct LoopbackProxy {
    guard: LoopbackGuard,
    streams: BTreeMap<u32, tokio::net::TcpStream>,
}

#[cfg(any(feature = "iroh", feature = "ws"))]
impl LoopbackProxy {
    pub fn new(guard: LoopbackGuard) -> Self {
        Self {
            guard,
            streams: BTreeMap::new(),
        }
    }

    pub fn active_count(&self) -> usize {
        self.guard.active_count()
    }

    pub async fn handle_frame(
        &mut self,
        frame: TunnelFrame,
    ) -> Result<Option<TunnelFrame>, TunnelError> {
        use tokio::io::AsyncWriteExt;

        match frame {
            TunnelFrame::OpenPort {
                stream_id,
                remote_port,
            } => {
                let addr = self.guard.open_stream(stream_id, remote_port)?;
                match tokio::net::TcpStream::connect(addr).await {
                    Ok(stream) => {
                        self.streams.insert(stream_id, stream);
                        Ok(Some(TunnelFrame::OpenAck {
                            stream_id,
                            ok: true,
                            error: None,
                        }))
                    }
                    Err(err) => {
                        self.guard.close_stream(stream_id);
                        Ok(Some(TunnelFrame::OpenAck {
                            stream_id,
                            ok: false,
                            error: Some(err.to_string()),
                        }))
                    }
                }
            }
            TunnelFrame::Data { stream_id, bytes } => {
                if bytes.len() > MAX_TUNNEL_CHUNK {
                    return Err(TunnelError::ChunkTooLarge {
                        len: bytes.len(),
                        max: MAX_TUNNEL_CHUNK,
                    });
                }
                let stream = self
                    .streams
                    .get_mut(&stream_id)
                    .ok_or(TunnelError::UnknownStream(stream_id))?;
                stream
                    .write_all(&bytes)
                    .await
                    .map_err(|e| TunnelError::Io(e.to_string()))?;
                stream
                    .flush()
                    .await
                    .map_err(|e| TunnelError::Io(e.to_string()))?;
                Ok(None)
            }
            TunnelFrame::Close { stream_id } => {
                if let Some(mut stream) = self.streams.remove(&stream_id) {
                    let _ = stream.shutdown().await;
                }
                self.guard.close_stream(stream_id);
                Ok(None)
            }
            TunnelFrame::OpenAck { .. } | TunnelFrame::ThreadDelta { .. } => Ok(None),
        }
    }

    pub async fn read_chunk(&mut self, stream_id: u32) -> Result<TunnelFrame, TunnelError> {
        use tokio::io::AsyncReadExt;

        let stream = self
            .streams
            .get_mut(&stream_id)
            .ok_or(TunnelError::UnknownStream(stream_id))?;
        let mut buf = vec![0u8; MAX_TUNNEL_CHUNK];
        let n = stream
            .read(&mut buf)
            .await
            .map_err(|e| TunnelError::Io(e.to_string()))?;
        if n == 0 {
            self.streams.remove(&stream_id);
            self.guard.close_stream(stream_id);
            Ok(TunnelFrame::Close { stream_id })
        } else {
            buf.truncate(n);
            Ok(TunnelFrame::Data {
                stream_id,
                bytes: buf,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::Identity;

    #[test]
    fn tunnel_frame_round_trip_and_fail_closed_limits() {
        let frames = [
            TunnelFrame::OpenPort {
                stream_id: 7,
                remote_port: 3000,
            },
            TunnelFrame::OpenAck {
                stream_id: 7,
                ok: true,
                error: None,
            },
            TunnelFrame::OpenAck {
                stream_id: 8,
                ok: false,
                error: Some("connection refused".into()),
            },
            TunnelFrame::Data {
                stream_id: 7,
                bytes: b"GET / HTTP/1.1\r\n\r\n".to_vec(),
            },
            TunnelFrame::Close { stream_id: 7 },
            TunnelFrame::ThreadDelta {
                thread_id: "42".into(),
                seq: 3,
                chunk: "compiling...".into(),
                done: false,
            },
        ];

        for frame in &frames {
            let encoded = encode_frame(frame).unwrap();
            let decoded = decode_frame(&encoded).unwrap();
            assert_eq!(&decoded, frame);
        }

        // Privileged ports (< 1024) are rejected fail-closed.
        assert_eq!(
            encode_frame(&TunnelFrame::OpenPort {
                stream_id: 1,
                remote_port: 80,
            }),
            Err(TunnelError::PrivilegedPort(80))
        );

        // Oversized Data chunk (> MAX_TUNNEL_CHUNK) is rejected fail-closed.
        assert!(matches!(
            encode_frame(&TunnelFrame::Data {
                stream_id: 1,
                bytes: vec![0u8; MAX_TUNNEL_CHUNK + 1],
            }),
            Err(TunnelError::ChunkTooLarge { .. })
        ));

        // Oversized frame length prefix (> MAX_TUNNEL_FRAME) is rejected fail-closed.
        let mut oversized = ((MAX_TUNNEL_FRAME as u32) + 1).to_be_bytes().to_vec();
        oversized.push(1);
        assert!(matches!(
            decode_frame(&oversized),
            Err(TunnelError::FrameTooLarge { .. })
        ));
    }

    #[test]
    fn tunnel_loopback_guard_enforces_auth_ports_and_concurrency() {
        // Unauthenticated peer is rejected fail-closed.
        let mut unauth = LoopbackGuard::unauthenticated();
        assert_eq!(
            unauth.open_stream(1, 3000),
            Err(TunnelError::UnauthenticatedPeer)
        );

        let peer = Identity::generate().unwrap().key();
        let mut guard = LoopbackGuard::new(peer);

        // Privileged ports rejected.
        assert_eq!(guard.open_stream(1, 0), Err(TunnelError::PrivilegedPort(0)));
        assert_eq!(
            guard.open_stream(1, 1023),
            Err(TunnelError::PrivilegedPort(1023))
        );

        // Allowed non-privileged ports bind strictly to 127.0.0.1 up to MAX_ACTIVE_TUNNELS.
        for i in 0..MAX_ACTIVE_TUNNELS {
            let addr = guard.open_stream((i + 1) as u32, 4000 + i as u16).unwrap();
            assert_eq!(addr, SocketAddr::from(([127, 0, 0, 1], 4000 + i as u16)));
        }
        assert_eq!(guard.active_count(), MAX_ACTIVE_TUNNELS);

        // 9th concurrent stream rejected fail-closed.
        assert_eq!(
            guard.open_stream(99, 4999),
            Err(TunnelError::TooManyTunnels {
                active: MAX_ACTIVE_TUNNELS,
                max: MAX_ACTIVE_TUNNELS,
            })
        );

        // Closing frees a slot.
        assert!(guard.close_stream(1));
        assert!(guard.open_stream(99, 4999).is_ok());
    }

    #[cfg(any(feature = "iroh", feature = "ws"))]
    #[tokio::test]
    async fn tunnel_async_loopback_round_trip_and_fail_closed_rejections() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(port >= MIN_TUNNEL_PORT);

        let echo_task = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 256];
            let n = sock.read(&mut buf).await.unwrap();
            sock.write_all(&buf[..n]).await.unwrap();
            let _ = sock.shutdown().await;
        });

        let peer = Identity::generate().unwrap().key();
        let mut proxy = LoopbackProxy::new(LoopbackGuard::new(peer));

        // 1. OpenPort -> OpenAck(ok: true)
        let open_wire = encode_frame(&TunnelFrame::OpenPort {
            stream_id: 1,
            remote_port: port,
        })
        .unwrap();
        let open_frame = decode_frame(&open_wire).unwrap();
        let ack = proxy.handle_frame(open_frame).await.unwrap();
        assert_eq!(
            ack,
            Some(TunnelFrame::OpenAck {
                stream_id: 1,
                ok: true,
                error: None,
            })
        );

        // 2. Data -> echoed back from 127.0.0.1 listener
        let payload = b"hello nova connect loopback".to_vec();
        let data_wire = encode_frame(&TunnelFrame::Data {
            stream_id: 1,
            bytes: payload.clone(),
        })
        .unwrap();
        let data_frame = decode_frame(&data_wire).unwrap();
        assert_eq!(proxy.handle_frame(data_frame).await.unwrap(), None);

        let echoed = proxy.read_chunk(1).await.unwrap();
        assert_eq!(
            echoed,
            TunnelFrame::Data {
                stream_id: 1,
                bytes: payload,
            }
        );

        // 3. Close tears down the forwarded stream
        let close_wire = encode_frame(&TunnelFrame::Close { stream_id: 1 }).unwrap();
        let close_frame = decode_frame(&close_wire).unwrap();
        assert_eq!(proxy.handle_frame(close_frame).await.unwrap(), None);
        assert_eq!(proxy.active_count(), 0);

        echo_task.await.unwrap();

        // 4. Privileged port rejected fail-closed by proxy
        assert_eq!(
            proxy
                .handle_frame(TunnelFrame::OpenPort {
                    stream_id: 2,
                    remote_port: 22,
                })
                .await,
            Err(TunnelError::PrivilegedPort(22))
        );

        // 5. Oversized data chunk rejected fail-closed by proxy
        assert!(matches!(
            proxy
                .handle_frame(TunnelFrame::Data {
                    stream_id: 1,
                    bytes: vec![0u8; MAX_TUNNEL_CHUNK + 1],
                })
                .await,
            Err(TunnelError::ChunkTooLarge { .. })
        ));
    }
}
