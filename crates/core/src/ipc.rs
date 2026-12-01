//! Local IPC between `seqd mcp` / `seqd mcp-approve` and the process that owns the harness.
//! Unix: a Unix domain socket at `path`. Windows (and other non-Unix): a TCP listener on
//! 127.0.0.1 with an OS-chosen port; `path` is then a small file holding `port token`, and every
//! connection must send the token as its first line, so other local users can't drive approvals.
use std::path::Path;
use tokio::io::{AsyncRead, AsyncWrite};

pub type Reader = Box<dyn AsyncRead + Send + Unpin>;
pub type Writer = Box<dyn AsyncWrite + Send + Unpin>;

pub struct Listener {
    #[cfg(unix)]
    inner: tokio::net::UnixListener,
    #[cfg(not(unix))]
    inner: tokio::net::TcpListener,
    #[cfg(not(unix))]
    token: String,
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
        let std_l = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        std_l.set_nonblocking(true)?;
        let port = std_l.local_addr()?.port();
        let token = token();
        std::fs::write(path, format!("{port} {token}"))?;
        Ok(Listener {
            inner: tokio::net::TcpListener::from_std(std_l)?,
            token,
        })
    }
}

#[cfg(not(unix))]
fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut s = String::new();
    for i in 0..4u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(i ^ std::process::id() as u64);
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        s.push_str(&format!("{:016x}", h.finish()));
    }
    s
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
/// whose clients arrive over loopback TCP and are taken one at a time; unix sockets are protected by the folder's
/// mode.) A client that sends nothing, or a line that never ends, gives up its turn instead of holding everyone's.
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
    /// Next authenticated connection.
    pub async fn accept(&self) -> std::io::Result<(Reader, Writer)> {
        #[cfg(unix)]
        {
            let (s, _) = self.inner.accept().await?;
            let (r, w) = s.into_split();
            Ok((Box::new(r), Box::new(w)))
        }
        #[cfg(not(unix))]
        loop {
            let (s, _) = self.inner.accept().await?;
            let (r, w) = s.into_split();
            let mut br = tokio::io::BufReader::new(r);
            if token_ok(&mut br, &self.token, TOKEN_WAIT).await {
                return Ok((Box::new(br), Box::new(w)));
            }
        }
    }
}

/// Connect to the listener behind `path`.
pub async fn connect(path: &Path) -> std::io::Result<(Reader, Writer)> {
    #[cfg(unix)]
    {
        let s = tokio::net::UnixStream::connect(path).await?;
        let (r, w) = s.into_split();
        Ok((Box::new(r), Box::new(w)))
    }
    #[cfg(not(unix))]
    {
        use tokio::io::AsyncWriteExt;
        let txt = std::fs::read_to_string(path)?;
        let mut it = txt.split_whitespace();
        let port: u16 = it
            .next()
            .and_then(|p| p.parse().ok())
            .ok_or_else(|| std::io::Error::other("bad port file"))?;
        let token = it.next().unwrap_or_default().to_string();
        let s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await?;
        let (r, mut w) = s.into_split();
        w.write_all(format!("{token}\n").as_bytes()).await?;
        Ok((Box::new(r), Box::new(w)))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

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
            let (r, mut w) = l.accept().await.unwrap();
            let mut s = String::new();
            BufReader::new(r).read_line(&mut s).await.unwrap();
            w.write_all(format!("echo {s}").as_bytes()).await.unwrap();
        });
        let (r, mut w) = super::connect(&p).await.unwrap();
        w.write_all(b"hi\n").await.unwrap();
        let mut s = String::new();
        BufReader::new(r).read_line(&mut s).await.unwrap();
        assert_eq!(s, "echo hi\n");
        srv.await.unwrap();
        let _ = std::fs::remove_file(&p);
    }
}
