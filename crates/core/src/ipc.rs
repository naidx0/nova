//! Local IPC between `seqd mcp` / `seqd mcp-approve` and the process that owns the harness.
//! Unix: a Unix domain socket at `path`. Windows (and other non-Unix): a TCP listener on
//! 127.0.0.1 with an OS-chosen port; `path` is then a small file holding `port token`, and every
//! connection must send the token as its first line, so other local users can't drive approvals.
use std::path::Path;
use tokio::io::{AsyncRead, AsyncWrite};

pub type Reader = Box<dyn AsyncRead + Send + Unpin>;
pub type Writer = Box<dyn AsyncWrite + Send + Unpin>;

// Keep the accepted Unix socket accessible for per-request send buffer sizing.
#[cfg(unix)]
pub type ReplyWriter = tokio::net::unix::OwnedWriteHalf;
#[cfg(not(unix))]
pub type ReplyWriter = Writer;

#[cfg(any(not(unix), test))]
mod tcp {
    use super::{token_ok, Reader, Writer, TOKEN_WAIT};
    use crate::sync::Mutex;
    use std::collections::HashMap;
    use std::io::Read;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, OnceLock};
    use std::time::SystemTime;
    use tokio::io::AsyncWriteExt;

    /// Cap endpoint file reads (a valid file is `"<port> <64-hex-token>"`, ~70 bytes).
    const ENDPOINT_FILE_MAX: u64 = 1024;
    /// Bound the endpoint cache so processes touching many ephemeral paths never leak memory.
    const ENDPOINT_CACHE_CAP: usize = 64;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(super) struct Endpoint {
        pub port: u16,
        pub token: Arc<str>,
    }

    #[derive(Clone, Debug)]
    struct CachedEndpoint {
        mtime: SystemTime,
        len: u64,
        endpoint: Endpoint,
    }

    #[derive(Default)]
    pub(super) struct EndpointCache {
        entries: Mutex<HashMap<PathBuf, CachedEndpoint>>,
    }

    impl EndpointCache {
        fn get_if_fresh(&self, path: &Path, stamp: Option<(SystemTime, u64)>) -> Option<Endpoint> {
            let (mtime, len) = stamp?;
            let guard = self.entries.lock().unwrap();
            let hit = guard.get(path)?;
            (hit.mtime == mtime && hit.len == len).then(|| hit.endpoint.clone())
        }

        fn insert(&self, path: &Path, stamp: Option<(SystemTime, u64)>, endpoint: Endpoint) {
            let Some((mtime, len)) = stamp else {
                return;
            };
            let mut guard = self.entries.lock().unwrap();
            if guard.len() >= ENDPOINT_CACHE_CAP && !guard.contains_key(path) {
                guard.clear();
            }
            guard.insert(
                path.to_path_buf(),
                CachedEndpoint {
                    mtime,
                    len,
                    endpoint,
                },
            );
        }

        pub(super) fn invalidate(&self, path: &Path) {
            self.entries.lock().unwrap().remove(path);
        }

        #[cfg(test)]
        pub(super) fn load_with<F>(&self, path: &Path, read_file: F) -> std::io::Result<Endpoint>
        where
            F: FnOnce(&Path) -> std::io::Result<String>,
        {
            let meta = match std::fs::metadata(path) {
                Ok(m) => m,
                Err(e) => {
                    self.invalidate(path);
                    return Err(e);
                }
            };
            let stamp = meta.modified().ok().map(|mtime| (mtime, meta.len()));
            if let Some(hit) = self.get_if_fresh(path, stamp) {
                return Ok(hit);
            }
            let txt = read_file(path)?;
            let endpoint = parse_endpoint(&txt)?;
            self.insert(path, stamp, endpoint.clone());
            Ok(endpoint)
        }

        pub(super) async fn load(&self, path: &Path) -> std::io::Result<(Endpoint, bool)> {
            let meta = match std::fs::metadata(path) {
                Ok(m) => m,
                Err(e) => {
                    self.invalidate(path);
                    return Err(e);
                }
            };
            let stamp = meta.modified().ok().map(|mtime| (mtime, meta.len()));
            if let Some(hit) = self.get_if_fresh(path, stamp) {
                return Ok((hit, true));
            }
            let owned = path.to_path_buf();
            let (txt, post_stamp) = tokio::task::spawn_blocking(move || read_endpoint_file(&owned))
                .await
                .map_err(|e| std::io::Error::other(format!("endpoint reader panicked: {e}")))??;
            let endpoint = parse_endpoint(&txt)?;
            self.insert(path, post_stamp.or(stamp), endpoint.clone());
            Ok((endpoint, false))
        }
    }

    fn read_endpoint_file(path: &Path) -> std::io::Result<(String, Option<(SystemTime, u64)>)> {
        let file = std::fs::File::open(path)?;
        let stamp = file
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok().map(|mtime| (mtime, m.len())));
        let mut txt = String::new();
        file.take(ENDPOINT_FILE_MAX).read_to_string(&mut txt)?;
        Ok((txt, stamp))
    }

    fn endpoint_cache() -> &'static EndpointCache {
        static CACHE: OnceLock<EndpointCache> = OnceLock::new();
        CACHE.get_or_init(EndpointCache::default)
    }

    pub(super) fn parse_endpoint(txt: &str) -> std::io::Result<Endpoint> {
        let mut it = txt.split_whitespace();
        let port: u16 = it
            .next()
            .and_then(|p| p.parse().ok())
            .ok_or_else(|| std::io::Error::other("bad port file"))?;
        let token: Arc<str> = Arc::from(it.next().unwrap_or_default());
        Ok(Endpoint { port, token })
    }

    pub(super) struct Incoming {
        stream: tokio::net::TcpStream,
        token: Arc<str>,
    }

    impl Incoming {
        #[cfg(test)]
        pub(super) fn nodelay(&self) -> std::io::Result<bool> {
            self.stream.nodelay()
        }

        pub(super) async fn authenticate(self) -> std::io::Result<(Reader, Writer)> {
            let (r, w) = self.stream.into_split();
            let mut br = tokio::io::BufReader::new(r);
            if token_ok(&mut br, &self.token, TOKEN_WAIT).await {
                Ok((Box::new(br), Box::new(w)))
            } else {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "ipc token check failed",
                ))
            }
        }
    }

    pub(super) struct Listener {
        inner: tokio::net::TcpListener,
        token: Arc<str>,
    }

    pub(super) fn bind(path: &Path) -> std::io::Result<Listener> {
        let std_l = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        std_l.set_nonblocking(true)?;
        let port = std_l.local_addr()?.port();
        let token: Arc<str> = Arc::from(token());
        std::fs::write(path, format!("{port} {token}"))?;
        endpoint_cache().invalidate(path);
        Ok(Listener {
            inner: tokio::net::TcpListener::from_std(std_l)?,
            token,
        })
    }

    fn token() -> String {
        use std::hash::{BuildHasher, Hasher};
        let mut s = String::new();
        for i in 0..4u64 {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(i ^ std::process::id() as u64);
            h.write_u128(
                SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0),
            );
            s.push_str(&format!("{:016x}", h.finish()));
        }
        s
    }

    impl Listener {
        pub(super) async fn accept(&self) -> std::io::Result<Incoming> {
            let (s, _) = self.inner.accept().await?;
            let _ = s.set_nodelay(true);
            Ok(Incoming {
                stream: s,
                token: Arc::clone(&self.token),
            })
        }
    }

    /// Write the auth token line and `payload` as one coalesced buffer so loopback TCP never
    /// triggers Nagle + Delayed-ACK between the token and the request line.
    pub(super) async fn write_with_token<W: tokio::io::AsyncWrite + Unpin>(
        w: &mut W,
        token: &str,
        payload: &[u8],
    ) -> std::io::Result<()> {
        let mut buf = Vec::with_capacity(token.len() + 1 + payload.len());
        buf.extend_from_slice(token.as_bytes());
        buf.push(b'\n');
        buf.extend_from_slice(payload);
        w.write_all(&buf).await
    }

    pub(super) async fn connect_stream(
        path: &Path,
    ) -> std::io::Result<(tokio::net::TcpStream, Arc<str>)> {
        let cache = endpoint_cache();
        let (ep, from_cache) = cache.load(path).await?;
        let (s, token) = match tokio::net::TcpStream::connect(("127.0.0.1", ep.port)).await {
            Ok(s) => (s, ep.token),
            Err(first_err) if from_cache => {
                // If the server restarted within the same mtime tick with the same byte length,
                // drop the stale entry, reload from disk, and retry once if the endpoint changed.
                cache.invalidate(path);
                let (fresh, _) = cache.load(path).await?;
                if fresh == ep {
                    return Err(first_err);
                }
                let s = tokio::net::TcpStream::connect(("127.0.0.1", fresh.port)).await?;
                (s, fresh.token)
            }
            Err(err) => return Err(err),
        };
        let _ = s.set_nodelay(true);
        Ok((s, token))
    }

    pub(super) async fn connect_and_write(
        path: &Path,
        payload: &[u8],
    ) -> std::io::Result<(Reader, Writer)> {
        let (s, token) = connect_stream(path).await?;
        let (r, mut w) = s.into_split();
        write_with_token(&mut w, &token, payload).await?;
        Ok((Box::new(r), Box::new(w)))
    }
}

/// An accepted local IPC connection waiting for authentication.
/// Call [`Incoming::authenticate`] inside the per-connection task so a slow or silent client
/// cannot stall the accept loop for other clients.
pub struct Incoming {
    #[cfg(unix)]
    stream: tokio::net::UnixStream,
    #[cfg(not(unix))]
    inner: tcp::Incoming,
}

impl Incoming {
    /// Validate the connection and return its reader and writer halves.
    /// On Unix domain sockets this completes immediately; on loopback TCP it checks the client's
    /// first line against the listener's per-process token.
    pub async fn authenticate(self) -> std::io::Result<(Reader, ReplyWriter)> {
        #[cfg(unix)]
        {
            let (r, w) = self.stream.into_split();
            Ok((Box::new(r), w))
        }
        #[cfg(not(unix))]
        {
            self.inner.authenticate().await
        }
    }
}

pub struct Listener {
    #[cfg(unix)]
    inner: tokio::net::UnixListener,
    #[cfg(not(unix))]
    inner: tcp::Listener,
}

/// Bind the listener for `path` (replacing a stale socket or port file).
pub fn bind(path: &Path) -> std::io::Result<Listener> {
    let _ = std::fs::remove_file(path);
    #[cfg(unix)]
    {
        Ok(Listener {
            inner: tokio::net::UnixListener::bind(path)?,
        })
    }
    #[cfg(not(unix))]
    {
        Ok(Listener {
            inner: tcp::bind(path)?,
        })
    }
}

/// The longest first line a client may send: the token is 64 hex digits.
#[cfg_attr(unix, allow(dead_code))]
const TOKEN_LINE_MAX: u64 = 256;
/// How long a client has to send its token.
#[cfg_attr(unix, allow(dead_code))]
const TOKEN_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// The longest request line the approval and harness sockets read; a `Write` input can carry a
/// file's text, so the cap is generous but finite.
pub const REQUEST_LINE_MAX: u64 = 4 * 1024 * 1024;

/// The next line `br` reads, at most `max` bytes: `None` at a clean close, on a read error, and for
/// a line with no end inside `max` — a client that sends one cannot be trusted with more.
pub async fn bounded_line<R: tokio::io::AsyncBufRead + Unpin>(
    br: &mut R,
    max: u64,
) -> Option<String> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt};
    let mut line = String::new();
    match br.take(max).read_line(&mut line).await {
        Ok(0) => None,
        Ok(_) if line.ends_with('\n') => Some(line),
        _ => None,
    }
}

/// Whether `br`'s first line is `token`, within `wait` and `TOKEN_LINE_MAX` bytes. (Used by the Windows listener,
/// whose clients arrive over loopback TCP; unix sockets are protected by the folder's mode.)
/// A client that sends nothing, or a line that never ends, times out inside its own task.
#[cfg_attr(unix, allow(dead_code))]
async fn token_ok<R: tokio::io::AsyncBufRead + Unpin>(
    br: &mut R,
    token: &str,
    wait: std::time::Duration,
) -> bool {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt};
    let mut first = String::new();
    let mut limited = br.take(TOKEN_LINE_MAX);
    matches!(
        tokio::time::timeout(wait, limited.read_line(&mut first)).await,
        Ok(Ok(_))
    ) && first.ends_with('\n')
        && first.trim() == token
}

impl Listener {
    /// Next accepted connection. Call [`Incoming::authenticate`] inside the spawned connection
    /// task so an unauthenticated or stalled client cannot head-of-line block the accept loop.
    pub async fn accept(&self) -> std::io::Result<Incoming> {
        #[cfg(unix)]
        {
            let (s, _) = self.inner.accept().await?;
            Ok(Incoming { stream: s })
        }
        #[cfg(not(unix))]
        {
            Ok(Incoming {
                inner: self.inner.accept().await?,
            })
        }
    }
}

/// Connect to the listener behind `path` and send `payload` in a single write.
/// On non-Unix (loopback TCP), the auth token line and `payload` are coalesced into one buffer
/// and `TCP_NODELAY` is enabled, avoiding Nagle + Delayed-ACK stalls.
pub async fn connect_and_write(path: &Path, payload: &[u8]) -> std::io::Result<(Reader, Writer)> {
    #[cfg(unix)]
    {
        use tokio::io::AsyncWriteExt;
        let s = tokio::net::UnixStream::connect(path).await?;
        let (r, mut w) = s.into_split();
        if !payload.is_empty() {
            w.write_all(payload).await?;
        }
        Ok((Box::new(r), Box::new(w)))
    }
    #[cfg(not(unix))]
    {
        tcp::connect_and_write(path, payload).await
    }
}

/// Connect to the listener behind `path`.
pub async fn connect(path: &Path) -> std::io::Result<(Reader, Writer)> {
    connect_and_write(path, &[]).await
}

#[cfg(test)]
mod tests {
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll};
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};

    #[tokio::test]
    async fn a_token_line_is_checked_within_a_time_and_a_size() {
        use tokio::io::AsyncReadExt;
        let ok = |input: &'static [u8], wait_ms: u64| async move {
            let mut br = BufReader::new(input);
            super::token_ok(&mut br, "tok", Duration::from_millis(wait_ms)).await
        };
        assert!(ok(b"tok\n", 500).await, "the right token passes");
        assert!(!ok(b"wrong\n", 500).await, "a wrong token fails");
        // A client that connects and says nothing is let go, not waited on for ever.
        let (_quiet, theirs) = tokio::io::duplex(64);
        let mut br = BufReader::new(theirs);
        let t0 = std::time::Instant::now();
        let r = tokio::time::timeout(
            Duration::from_secs(5),
            super::token_ok(&mut br, "tok", Duration::from_millis(100)),
        )
        .await;
        assert_eq!(r, Ok(false), "a silent client must not hold the listener");
        assert!(t0.elapsed() < Duration::from_secs(2));
        // A line that never ends is cut at the size cap, not buffered without limit.
        let flood: &'static [u8] = Box::leak(vec![b'a'; 100_000].into_boxed_slice());
        let mut br = BufReader::new(flood);
        assert!(!super::token_ok(&mut br, "tok", Duration::from_millis(500)).await);
        let mut rest = Vec::new();
        br.read_to_end(&mut rest).await.unwrap();
        assert!(
            rest.len() > 90_000,
            "only the cap was read, {} left",
            rest.len()
        );
    }

    #[tokio::test]
    async fn a_request_line_is_read_up_to_a_cap() {
        let ok = |input: &'static [u8]| async move {
            let mut br = BufReader::new(input);
            super::bounded_line(&mut br, 64).await
        };
        assert_eq!(
            ok(b"{\"run\":\"r\"}\n").await.as_deref(),
            Some("{\"run\":\"r\"}\n")
        );
        assert_eq!(ok(b"{\"run\":\"r\"}\n").await.map(|l| l.len()), Some(12));
        assert!(ok(b"").await.is_none(), "a clean close reads none");
        // A line with no end inside the cap is refused, not buffered without limit.
        let flood: &'static [u8] = Box::leak(vec![b'a'; 1024].into_boxed_slice());
        assert!(ok(flood).await.is_none());
    }

    #[tokio::test]
    async fn round_trip() {
        let p = std::env::temp_dir().join(format!("seq-ipc-{}", std::process::id()));
        let l = super::bind(&p).unwrap();
        let srv = tokio::spawn(async move {
            let (r, mut w) = l.accept().await.unwrap().authenticate().await.unwrap();
            let mut s = String::new();
            BufReader::new(r).read_line(&mut s).await.unwrap();
            w.write_all(format!("echo {s}").as_bytes()).await.unwrap();
        });
        let (r, _w) = super::connect_and_write(&p, b"hi\n").await.unwrap();
        let mut s = String::new();
        BufReader::new(r).read_line(&mut s).await.unwrap();
        assert_eq!(s, "echo hi\n");
        srv.await.unwrap();
        let _ = std::fs::remove_file(&p);
    }

    #[tokio::test]
    async fn slow_unauthenticated_client_does_not_stall_other_clients() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("harness.sock");
        let l = super::tcp::bind(&path).unwrap();
        let txt = std::fs::read_to_string(&path).unwrap();
        let ep = super::tcp::parse_endpoint(&txt).unwrap();

        let srv = tokio::spawn(async move {
            while let Ok(conn) = l.accept().await {
                tokio::spawn(async move {
                    let Ok((r, mut w)) = conn.authenticate().await else {
                        return;
                    };
                    let mut br = BufReader::new(r);
                    if let Some(line) = super::bounded_line(&mut br, super::REQUEST_LINE_MAX).await
                    {
                        let _ = w.write_all(format!("echo {line}").as_bytes()).await;
                    }
                });
            }
        });

        // Client 1 connects over raw TCP and never sends its auth token.
        let _silent = tokio::net::TcpStream::connect(("127.0.0.1", ep.port))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;

        // Client 2 sends a valid coalesced request and must not wait for Client 1's 2s TOKEN_WAIT.
        let t0 = std::time::Instant::now();
        let (r, _w) = super::tcp::connect_and_write(&path, b"ping\n")
            .await
            .unwrap();
        let mut br = BufReader::new(r);
        let reply = tokio::time::timeout(
            Duration::from_secs(5),
            super::bounded_line(&mut br, super::REQUEST_LINE_MAX),
        )
        .await
        .expect("second client timed out")
        .expect("second client received reply");
        let elapsed = t0.elapsed();
        assert_eq!(reply, "echo ping\n");
        assert!(
            elapsed < Duration::from_millis(500),
            "silent client stalled valid client for {elapsed:?}"
        );
        srv.abort();
    }

    #[tokio::test]
    async fn unauthenticated_tcp_client_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auth.sock");
        let l = super::tcp::bind(&path).unwrap();
        let txt = std::fs::read_to_string(&path).unwrap();
        let ep = super::tcp::parse_endpoint(&txt).unwrap();

        let srv = tokio::spawn(async move {
            let conn = l.accept().await.unwrap();
            conn.authenticate().await
        });

        let mut bad = tokio::net::TcpStream::connect(("127.0.0.1", ep.port))
            .await
            .unwrap();
        bad.write_all(b"wrong-token\n{\"op\":\"caps\"}\n")
            .await
            .unwrap();
        let err = srv.await.unwrap().err().expect("wrong token must fail");
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
    }

    #[tokio::test]
    async fn tcp_streams_enable_nodelay_on_client_and_server() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nodelay.sock");
        let l = super::tcp::bind(&path).unwrap();
        let srv = tokio::spawn(async move {
            let conn = l.accept().await.unwrap();
            conn.nodelay().unwrap()
        });
        let (client, _tok) = super::tcp::connect_stream(&path).await.unwrap();
        let client_nodelay = client.nodelay().unwrap();
        let server_nodelay = srv.await.unwrap();
        assert!(client_nodelay, "client TcpStream must set TCP_NODELAY");
        assert!(server_nodelay, "server TcpStream must set TCP_NODELAY");
    }

    struct WriteRecorder {
        writes: Vec<Vec<u8>>,
    }

    impl AsyncWrite for WriteRecorder {
        fn poll_write(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            self.writes.push(buf.to_vec());
            Poll::Ready(Ok(buf.len()))
        }

        fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn write_with_token_coalesces_auth_and_payload_into_one_write() {
        let mut spy = WriteRecorder { writes: Vec::new() };
        super::tcp::write_with_token(&mut spy, "secret-tok", b"{\"op\":\"caps\"}\n")
            .await
            .unwrap();
        assert_eq!(
            spy.writes.len(),
            1,
            "auth token and payload must coalesce into one write, saw {} writes",
            spy.writes.len()
        );
        assert_eq!(spy.writes[0], b"secret-tok\n{\"op\":\"caps\"}\n");
    }

    #[test]
    fn endpoint_cache_reuses_unchanged_file_and_reloads_on_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("endpoint");
        std::fs::write(&path, "41234 tok-a").unwrap();

        let cache = super::tcp::EndpointCache::default();
        let reads = AtomicUsize::new(0);
        let reader = |p: &std::path::Path| {
            reads.fetch_add(1, Ordering::SeqCst);
            std::fs::read_to_string(p)
        };

        let first = cache.load_with(&path, reader).unwrap();
        assert_eq!(first.port, 41234);
        assert_eq!(first.token.as_ref(), "tok-a");
        assert_eq!(reads.load(Ordering::SeqCst), 1);

        let second = cache.load_with(&path, reader).unwrap();
        assert_eq!(second, first);
        assert_eq!(
            reads.load(Ordering::SeqCst),
            1,
            "unchanged endpoint file should be served from cache"
        );

        std::fs::write(&path, "51234 tok-restarted-b").unwrap();
        let third = cache.load_with(&path, reader).unwrap();
        assert_eq!(third.port, 51234);
        assert_eq!(third.token.as_ref(), "tok-restarted-b");
        assert_eq!(
            reads.load(Ordering::SeqCst),
            2,
            "changed endpoint file must invalidate cache and reload"
        );
    }

    #[tokio::test]
    async fn tcp_client_recovers_when_server_rebinds_same_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rebind.sock");

        // First server instance populates the global endpoint cache.
        let l1 = super::tcp::bind(&path).unwrap();
        let s1 = tokio::spawn(async move {
            let (r, mut w) = l1.accept().await.unwrap().authenticate().await.unwrap();
            let mut br = BufReader::new(r);
            let line = super::bounded_line(&mut br, super::REQUEST_LINE_MAX)
                .await
                .unwrap();
            w.write_all(format!("v1:{line}").as_bytes()).await.unwrap();
        });
        let (r, _w) = super::tcp::connect_and_write(&path, b"one\n")
            .await
            .unwrap();
        let reply = super::bounded_line(&mut BufReader::new(r), super::REQUEST_LINE_MAX)
            .await
            .unwrap();
        assert_eq!(reply, "v1:one\n");
        s1.await.unwrap();

        // Second server instance binds another file and replaces `path` externally (simulating
        // another process restarting and rewriting the endpoint file without invalidating our
        // in-process cache).
        let alt = dir.path().join("rebind-new.sock");
        let l2 = super::tcp::bind(&alt).unwrap();
        let new_txt = std::fs::read_to_string(&alt).unwrap();
        std::fs::write(&path, new_txt).unwrap();
        let s2 = tokio::spawn(async move {
            let (r, mut w) = l2.accept().await.unwrap().authenticate().await.unwrap();
            let mut br = BufReader::new(r);
            let line = super::bounded_line(&mut br, super::REQUEST_LINE_MAX)
                .await
                .unwrap();
            w.write_all(format!("v2:{line}").as_bytes()).await.unwrap();
        });
        let (r, _w) = super::tcp::connect_and_write(&path, b"two\n")
            .await
            .unwrap();
        let reply = super::bounded_line(&mut BufReader::new(r), super::REQUEST_LINE_MAX)
            .await
            .unwrap();
        assert_eq!(reply, "v2:two\n");
        s2.await.unwrap();
    }
}
