//! A model-written summary and gloss for the corpus (the `Summarizer` the corpus takes, `sequence_core::corpus`):
//! the first small chat model a running Ollama lists, asked for JSON over one plain HTTP/1.0 POST per document, in the
//! style of [`crate::embed_ollama`]. No Ollama or no chat model means no writer and the caller's fallback (the
//! extractive one) keeps working. A model that answers late or not in JSON is `None` for that document, the same
//! contract: the document stays unsummarized for a later call.
use crate::local::local_models_at;
use sequence_core::corpus::summarize::{Summarizer, Summary};
use serde_json::Value;
use std::io::{Read, Write};
#[cfg(test)]
use std::net::Ipv4Addr;
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// The chat models looked for, best first (`nomic-embed-text` embeds only and is not one).
const CHAT_MODELS: &[&str] = &[
    "llama3.2",
    "qwen3",
    "qwen2.5",
    "gemma3",
    "mistral",
    "phi4-mini",
    "phi3",
];
const CONNECT: Duration = Duration::from_secs(2);
const READ: Duration = Duration::from_secs(30);

/// Ollama as the corpus's summary writer: `addr` is its port (127.0.0.1:11434 by default, a test's own listener).
pub struct OllamaSummarizer {
    pub addr: SocketAddr,
    pub model: String,
}

impl OllamaSummarizer {
    /// `Some` only when Ollama answers on its port and lists a chat model; else `None`, so a machine without it keeps
    /// the fallback writer.
    pub fn detect() -> Option<Self> {
        Self::detect_at(crate::local::local_addr(11434)?)
    }

    fn detect_at(addr: SocketAddr) -> Option<Self> {
        let models = local_models_at("ollama", addr).models;
        let model = CHAT_MODELS
            .iter()
            .find_map(|want| models.iter().find(|m| m.starts_with(want)).cloned())?;
        Some(Self { addr, model })
    }
}

fn prompt(title: &str, text: &str) -> String {
    format!(
        "Summarize the document in two lines at most, then list up to 8 other words someone might search it with \
         that it does not already say. Answer only as JSON: {{\"summary\": \"...\", \"gloss\": \"word word ...\"}}.\n\
         Document title: {title}\n\n{text}"
    )
}

/// The JSON object a chat model answered with, wherever it sits in its reply (some wrap it in words).
fn parse_reply(v: &Value) -> Option<Summary> {
    let text = v.get("response")?.as_str()?;
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    let v: Value = crate::json_from_str(&text[start..=end]).ok()?;
    let summary = v.get("summary")?.as_str()?;
    if summary.trim().is_empty() {
        return None;
    }
    let gloss = v
        .get("gloss")
        .and_then(|g| {
            g.as_str().map(String::from).or_else(|| {
                g.as_array().map(|a| {
                    a.iter()
                        .filter_map(|w| w.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
            })
        })
        .unwrap_or_default();
    Some(Summary {
        gloss,
        summary: summary.into(),
    })
}

impl Summarizer for OllamaSummarizer {
    /// One POST to `/api/generate`: `{"model":..,"prompt":..,"stream":false,"format":"json"}` in,
    /// `{"response": "{..}"}` out. `None` on any failure — the model is not running, it answered late, or its JSON
    /// could not be read.
    fn summarize(&self, title: &str, text: &str) -> Option<Summary> {
        let mut s = TcpStream::connect_timeout(&self.addr, CONNECT).ok()?;
        s.set_read_timeout(Some(READ)).ok()?;
        s.set_write_timeout(Some(READ)).ok()?;
        let body = serde_json::json!({
            "model": self.model,
            "prompt": prompt(title, text),
            "stream": false,
            "format": "json",
        })
        .to_string();
        s.write_all(
            format!(
                "POST /api/generate HTTP/1.0\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
        parse_reply(&crate::json_from_str::<Value>(body).ok()?)
    }
}

#[cfg(test)]
mod tests {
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

    fn summarizer(addr: SocketAddr) -> OllamaSummarizer {
        OllamaSummarizer {
            addr,
            model: "llama3.2:3b".into(),
        }
    }

    #[test]
    fn summarize_posts_the_document_and_parses_the_json_answer() {
        let (addr, h) = serve(
            r#"{"response":"{\"summary\":\"Refunds in five days.\",\"gloss\":\"reimbursement payout\"}"}"#,
        );
        let s = summarizer(addr)
            .summarize("Refund policy", "Refunds are paid within five days.")
            .unwrap();
        assert_eq!(s.summary, "Refunds in five days.");
        assert_eq!(s.gloss, "reimbursement payout");
        let saw = h.join().unwrap();
        assert!(saw.starts_with("POST /api/generate HTTP/1.0"), "{saw}");
        assert!(saw.contains("\"model\":\"llama3.2:3b\""), "{saw}");
        assert!(saw.contains("\"format\":\"json\""), "{saw}");
        assert!(saw.contains("Refund policy"), "{saw}");
        assert!(saw.contains("within five days"), "{saw}");
    }

    #[test]
    fn a_reply_wrapped_in_words_still_parses_and_a_list_gloss_joins() {
        let v: Value = crate::json_from_str(
            r#"{"response":"Here is the JSON:\n{\"summary\":\"S.\",\"gloss\":[\"a\",\"b\"]}"}"#,
        )
        .unwrap();
        let s = parse_reply(&v).unwrap();
        assert_eq!((s.summary.as_str(), s.gloss.as_str()), ("S.", "a b"));
    }

    #[test]
    fn a_dead_port_or_junk_means_none_not_an_error() {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = l.local_addr().unwrap();
        drop(l);
        assert_eq!(summarizer(addr).summarize("t", "x"), None);
        let (addr, h) = serve(r#"{"response":"I cannot summarize that."}"#);
        assert_eq!(summarizer(addr).summarize("t", "x"), None);
        h.join().unwrap();
        let v: Value = crate::json_from_str(r#"{"response":"{\"summary\":\" \"}"}"#).unwrap();
        assert_eq!(parse_reply(&v), None, "an empty summary is no answer");
    }

    #[test]
    fn detect_is_none_without_a_chat_model_and_prefers_the_first_listed() {
        let (addr, h) = serve(r#"{"models":[{"name":"nomic-embed-text:latest"}]}"#);
        assert!(OllamaSummarizer::detect_at(addr).is_none());
        h.join().unwrap();
        let (addr, h) = serve(
            r#"{"models":[{"name":"mistral:latest"},{"name":"llama3.2:3b"},{"name":"nomic-embed-text:latest"}]}"#,
        );
        let s = OllamaSummarizer::detect_at(addr).unwrap();
        assert_eq!(s.model, "llama3.2:3b", "llama3.2 outranks mistral");
        h.join().unwrap();
    }
}
