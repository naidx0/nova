//! A WebSocket client for one purpose: talking to a browser's DevTools port on this machine (127.0.0.1). Handshake,
//! masked text frames out, text frames in (fragments joined, pings answered by the caller). No TLS, no extensions, no
//! compression: about 150 lines instead of a dependency. The server's `Sec-WebSocket-Accept` is not checked: the peer is
//! a loopback port whose path carries the browser's own random id, not a host that could be impersonated.
use base64::Engine;
use std::io;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
use tokio::net::TcpStream;

/// The longest message accepted (a full-page screenshot in base64 is a few MB).
const MAX_MESSAGE: u64 = 64 * 1024 * 1024;

pub struct WsReader {
    r: BufReader<ReadHalf<TcpStream>>,
}

pub struct WsWriter {
    w: WriteHalf<TcpStream>,
    /// Clients mask their frames, servers do not.
    mask: bool,
}

/// What came in.
#[derive(Debug, PartialEq)]
pub enum Msg {
    Text(String),
    Ping(Vec<u8>),
    Close,
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("the OS random source");
    b
}

/// Open `path` on `127.0.0.1:port` as a WebSocket.
pub async fn connect(port: u16, path: &str) -> io::Result<(WsReader, WsWriter)> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await?;
    let key = base64::engine::general_purpose::STANDARD.encode(random::<16>());
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await?;
    let (r, w) = tokio::io::split(s);
    let mut r = BufReader::new(r);
    let mut status = String::new();
    r.read_line(&mut status).await?;
    if !status.contains(" 101 ") {
        return Err(io::Error::other(format!(
            "the browser refused the DevTools connection: {}",
            status.trim()
        )));
    }
    let mut total = 0;
    loop {
        let mut line = String::new();
        let n = r.read_line(&mut line).await?;
        total += n;
        if n == 0 || total > 16 * 1024 {
            return Err(io::Error::other("bad DevTools handshake"));
        }
        if line == "\r\n" {
            break;
        }
    }
    Ok((WsReader { r }, WsWriter { w, mask: true }))
}

impl WsWriter {
    pub async fn send_text(&mut self, text: &str) -> io::Result<()> {
        self.frame(0x1, text.as_bytes()).await
    }
    pub async fn send_pong(&mut self, payload: &[u8]) -> io::Result<()> {
        self.frame(0xA, payload).await
    }
    /// A close frame, then the socket's write side: the peer lets the connection go.
    pub async fn close(&mut self) -> io::Result<()> {
        self.frame(0x8, &[]).await?;
        self.w.shutdown().await
    }
    async fn frame(&mut self, opcode: u8, payload: &[u8]) -> io::Result<()> {
        let mut f = vec![0x80 | opcode];
        let m = if self.mask { 0x80 } else { 0 };
        match payload.len() {
            n if n < 126 => f.push(m | n as u8),
            n if n <= 0xFFFF => {
                f.push(m | 126);
                f.extend((n as u16).to_be_bytes());
            }
            n => {
                f.push(m | 127);
                f.extend((n as u64).to_be_bytes());
            }
        }
        if self.mask {
            let key = random::<4>();
            f.extend(key);
            f.extend(payload.iter().enumerate().map(|(i, b)| b ^ key[i % 4]));
        } else {
            f.extend(payload);
        }
        self.w.write_all(&f).await?;
        self.w.flush().await
    }
}

impl WsReader {
    /// The next message; `Ok(Msg::Close)` when the peer closes, an error when the socket drops.
    pub async fn recv(&mut self) -> io::Result<Msg> {
        let mut text: Vec<u8> = vec![];
        loop {
            let mut h = [0u8; 2];
            self.r.read_exact(&mut h).await?;
            let (fin, op) = (h[0] & 0x80 != 0, h[0] & 0x0F);
            let masked = h[1] & 0x80 != 0;
            let len = match h[1] & 0x7F {
                126 => {
                    let mut b = [0u8; 2];
                    self.r.read_exact(&mut b).await?;
                    u16::from_be_bytes(b) as u64
                }
                127 => {
                    let mut b = [0u8; 8];
                    self.r.read_exact(&mut b).await?;
                    u64::from_be_bytes(b)
                }
                n => n as u64,
            };
            if len > MAX_MESSAGE || text.len() as u64 + len > MAX_MESSAGE {
                return Err(io::Error::other("a DevTools message was too large"));
            }
            let mut key = [0u8; 4];
            if masked {
                self.r.read_exact(&mut key).await?;
            }
            let mut p = vec![0u8; len as usize];
            self.r.read_exact(&mut p).await?;
            if masked {
                p.iter_mut().enumerate().for_each(|(i, b)| *b ^= key[i % 4]);
            }
            match op {
                0x8 => return Ok(Msg::Close),
                0x9 => return Ok(Msg::Ping(p)),
                0xA => continue,
                0x0..=0x2 => {
                    text.extend(p);
                    if fin {
                        return String::from_utf8(text)
                            .map(Msg::Text)
                            .map_err(|_| io::Error::other("a DevTools message was not text"));
                    }
                }
                _ => return Err(io::Error::other("unknown WebSocket frame")),
            }
        }
    }
}

/// The server side, for tests: a fake DevTools endpoint on a local listener.
#[cfg(test)]
pub async fn accept(l: &tokio::net::TcpListener) -> io::Result<(WsReader, WsWriter, String)> {
    let (s, _) = l.accept().await?;
    let (r, w) = tokio::io::split(s);
    let mut r = BufReader::new(r);
    let mut path = String::new();
    r.read_line(&mut path).await?;
    let path = path
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_string();
    loop {
        let mut line = String::new();
        r.read_line(&mut line).await?;
        if line == "\r\n" || line.is_empty() {
            break;
        }
    }
    let mut w = w;
    w.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: x\r\n\r\n")
        .await?;
    Ok((WsReader { r }, WsWriter { w, mask: false }, path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn text_frames_cross_both_ways_at_every_length_class() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut r, mut w, path) = accept(&l).await.unwrap();
            assert_eq!(path, "/devtools/browser/abc");
            // Echo three messages back, then a ping and a close.
            for _ in 0..3 {
                let Msg::Text(t) = r.recv().await.unwrap() else {
                    panic!()
                };
                w.send_text(&t).await.unwrap();
            }
            w.frame(0x9, b"hi").await.unwrap();
            w.frame(0x8, b"").await.unwrap();
        });
        let (mut r, mut w) = connect(port, "/devtools/browser/abc").await.unwrap();
        // 5 bytes (7-bit length), 300 bytes (16-bit), 70 000 bytes (64-bit), multi-byte text in the middle one.
        for m in ["hello".to_string(), "é".repeat(150), "x".repeat(70_000)] {
            w.send_text(&m).await.unwrap();
            assert_eq!(r.recv().await.unwrap(), Msg::Text(m));
        }
        assert_eq!(r.recv().await.unwrap(), Msg::Ping(b"hi".to_vec()));
        assert_eq!(r.recv().await.unwrap(), Msg::Close);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn fragments_join_and_a_refused_handshake_is_an_error() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (_r, mut w, _) = accept(&l).await.unwrap();
            // "ab" + "cd": a text frame without FIN, then its continuation.
            w.w.write_all(&[0x01, 2, b'a', b'b', 0x80, 2, b'c', b'd'])
                .await
                .unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        });
        let (mut r, _w) = connect(port, "/x").await.unwrap();
        assert_eq!(r.recv().await.unwrap(), Msg::Text("abcd".into()));

        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = [0u8; 512];
            let _ = s.read(&mut buf).await;
            let _ = s.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").await;
        });
        let e = connect(port, "/x").await.err().expect("refused");
        assert!(e.to_string().contains("403"), "{e}");
    }
}
