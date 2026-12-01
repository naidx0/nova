//! The layered memory's local embedder (brain plan slice 2): Ollama's `nomic-embed-text` on its own port. One
//! plain HTTP/1.0 POST per call, 2 s to connect and 20 s to read, in the style of [`crate::local`]; no key, nothing
//! beyond 127.0.0.1, no process spawned. No Ollama or no model means no embedder and the recall stays lexical.
use crate::local::local_models_at;
use sequence_core::memembed::Embedder;
use serde_json::Value;
use std::io::{Read, Write};
#[cfg(test)]
use std::net::Ipv4Addr;
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// The model the semantic channel's vectors are keyed under (`mem_vec` reads them by this name).
const MODEL: &str = "nomic-embed-text";
const CONNECT: Duration = Duration::from_secs(2);
const READ: Duration = Duration::from_secs(5);

/// Ollama as the memory embedder: `addr` is its port (127.0.0.1:11434 by default, a test's own listener).
pub struct OllamaEmbedder {
    pub addr: SocketAddr,
    pub model: String,
}

impl OllamaEmbedder {
    /// `Some` only when Ollama answers on its port and lists a `nomic-embed-text` model; else `None`, so a machine
    /// without it gets no embedder and an unchanged recall.
    pub fn detect() -> Option<Self> {
        Self::detect_at(crate::local::local_addr(11434)?)
    }

    fn detect_at(addr: SocketAddr) -> Option<Self> {
        local_models_at("ollama", addr)
            .models
            .iter()
            .any(|m| m.starts_with(MODEL))
            .then(|| Self {
                addr,
                model: MODEL.into(),
            })
    }
}

impl Embedder for OllamaEmbedder {
    fn model(&self) -> &str {
        &self.model
    }

    /// Measured on this Mac (nomic-embed-text, 5 notes x 7 queries): unrelated pairs reach 0.39, the right note scores
    /// 0.44 to 0.72 and ranked first 5 of 5. The generic 0.3 floor let every unrelated query through.
    fn floor(&self) -> f32 {
        0.42
    }

    /// One POST to `/api/embed`: `{"model":..,"input":[texts]}` in, `{"embeddings":[[f32..]..]}` out. `None` on any
    /// failure — the model is not running, the answer is not JSON, or its count or dimensions do not match the ask.
    fn embed(&self, texts: &[String]) -> Option<Vec<Vec<f32>>> {
        let mut s = TcpStream::connect_timeout(&self.addr, CONNECT).ok()?;
        s.set_read_timeout(Some(READ)).ok()?;
        s.set_write_timeout(Some(READ)).ok()?;
        let body = serde_json::json!({"model": self.model, "input": texts}).to_string();
        s.write_all(
            format!(
                "POST /api/embed HTTP/1.0\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                self.addr,
                body.len()
            )
            .as_bytes(),
        )
        .ok()?;
        let mut raw = Vec::new();
        let _ = s.read_to_end(&mut raw);
        let text = String::from_utf8_lossy(&raw);
        let (head, body) = text.split_once("\r\n\r\n")?;
        if !head.starts_with("HTTP/1.") {
            return None;
        }
        let v = crate::json_from_str::<Value>(body).ok()?;
        let list = v.get("embeddings")?.as_array()?;
        if list.len() != texts.len() {
            return None;
        }
        let mut out = Vec::with_capacity(list.len());
        for e in list {
            out.push(
                e.as_array()?
                    .iter()
                    .map(|n| n.as_f64().map(|f| f as f32))
                    .collect::<Option<Vec<f32>>>()?,
            );
        }
        let dim = out.first().map(Vec::len)?;
        out.iter().all(|v| v.len() == dim).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_floor_sits_above_what_unrelated_text_scores() {
        let x = OllamaEmbedder {
            addr: std::net::SocketAddr::from(([127, 0, 0, 1], 1)),
            model: "nomic-embed-text".into(),
        };
        assert!(sequence_core::memembed::Embedder::floor(&x) > 0.39);
    }

    use super::*;
    use std::net::TcpListener;

    /// Answers one request with a canned JSON body and returns the whole request it saw (head and body).
    fn serve(body: &'static str) -> (SocketAddr, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = l.local_addr().unwrap();
        let h = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut buf = Vec::new();
            let mut part = [0u8; 4096];
            loop {
                match request_len(&buf) {
                    Some(want) if buf.len() >= want => break,
                    _ => match c.read(&mut part) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&part[..n]),
                    },
                }
            }
            write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            String::from_utf8_lossy(&buf).into_owned()
        });
        (addr, h)
    }

    /// The request's full length (head + Content-Length) once the head has arrived; `None` while it has not.
    fn request_len(buf: &[u8]) -> Option<usize> {
        let at = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
        let head = String::from_utf8_lossy(&buf[..at]).to_ascii_lowercase();
        let body: usize = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0);
        Some(at + 4 + body)
    }

    fn embedder(addr: SocketAddr) -> OllamaEmbedder {
        OllamaEmbedder {
            addr,
            model: "nomic-embed-text".into(),
        }
    }

    #[test]
    fn embed_posts_the_texts_and_parses_the_vectors() {
        let (addr, h) = serve(r#"{"embeddings":[[0.5,0.5],[0.1,0.9]]}"#);
        let got = embedder(addr).embed(&["alpha".into(), "beta".into()]);
        assert_eq!(got, Some(vec![vec![0.5, 0.5], vec![0.1, 0.9]]));
        let saw = h.join().unwrap();
        assert!(saw.starts_with("POST /api/embed HTTP/1.0"), "{saw}");
        assert!(saw.contains("\"model\":\"nomic-embed-text\""), "{saw}");
        assert!(saw.contains("\"input\":[\"alpha\",\"beta\"]"), "{saw}");
    }

    #[test]
    fn a_dead_port_means_none_not_an_error() {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = l.local_addr().unwrap();
        drop(l);
        assert_eq!(embedder(addr).embed(&["alpha".into()]), None);
        assert!(OllamaEmbedder::detect_at(addr).is_none());
    }

    #[test]
    fn a_wrong_count_or_dimension_means_none() {
        let (addr, h) = serve(r#"{"embeddings":[[0.5,0.5]]}"#);
        assert_eq!(embedder(addr).embed(&["alpha".into(), "beta".into()]), None);
        h.join().unwrap();
        // Two answers for two texts, but the dimensions disagree.
        let (addr, h) = serve(r#"{"embeddings":[[0.5,0.5],[0.1]]}"#);
        assert_eq!(embedder(addr).embed(&["alpha".into(), "beta".into()]), None);
        h.join().unwrap();
    }

    #[test]
    fn detect_is_none_without_the_model() {
        let (addr, h) = serve(r#"{"models":[{"name":"llama3.2:3b"}]}"#);
        assert!(OllamaEmbedder::detect_at(addr).is_none());
        assert_eq!(
            h.join().unwrap().lines().next().unwrap_or(""),
            "GET /api/tags HTTP/1.0"
        );
        // With the model pulled it is Some, and the embedder keeps the channel's model name.
        let (addr, h) =
            serve(r#"{"models":[{"name":"llama3.2:3b"},{"name":"nomic-embed-text:latest"}]}"#);
        let x = OllamaEmbedder::detect_at(addr).unwrap();
        assert_eq!(x.model(), "nomic-embed-text");
        h.join().unwrap();
    }
}
