//! Models installed on this computer: Ollama and LM Studio answer on their own local port. One plain HTTP/1.0 GET with a
//! 2 s timeout; no key, no network beyond 127.0.0.1, no process spawned.
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(2);

/// The installed model names, or why there are none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalModels {
    pub models: Vec<String>,
    /// `Some("not running")` when nothing answered on the port.
    pub reason: Option<&'static str>,
}

/// `local_models("ollama" | "lmstudio")` on the provider's default port.
pub fn local_models(provider: &str) -> LocalModels {
    let port = match provider {
        "ollama" => 11434,
        "lmstudio" => 1234,
        _ => {
            return LocalModels {
                models: vec![],
                reason: Some("unknown provider"),
            }
        }
    };
    match local_addr(port) {
        Some(addr) => local_models_at(provider, addr),
        None => LocalModels {
            models: vec![],
            reason: Some("not running"),
        },
    }
}

/// `127.0.0.1:port`, or `None` in a test profile: such a run never asks this computer's own model server.
pub fn local_addr(port: u16) -> Option<SocketAddr> {
    (!sequence_core::fakeguard::test_profile())
        .then(|| SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
}

/// The same, on another address (the tests' own listener).
pub fn local_models_at(provider: &str, addr: SocketAddr) -> LocalModels {
    let path = if provider == "ollama" {
        "/api/tags"
    } else {
        "/v1/models"
    };
    match get(addr, path) {
        Some(body) => LocalModels {
            models: names(&body),
            reason: None,
        },
        None => LocalModels {
            models: vec![],
            reason: Some("not running"),
        },
    }
}

fn get(addr: SocketAddr, path: &str) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&addr, TIMEOUT).ok()?;
    s.set_read_timeout(Some(TIMEOUT)).ok()?;
    s.set_write_timeout(Some(TIMEOUT)).ok()?;
    s.write_all(format!("GET {path} HTTP/1.0\r\nHost: {addr}\r\nAccept: application/json\r\nConnection: close\r\n\r\n").as_bytes()).ok()?;
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n")?;
    head.starts_with("HTTP/1.").then(|| body.to_string())
}

/// Ollama: `{"models":[{"name":..}]}`; LM Studio (OpenAI shape): `{"data":[{"id":..}]}`.
fn names(body: &str) -> Vec<String> {
    let Ok(v) = crate::json_from_str::<Value>(body) else {
        return vec![];
    };
    let (list, key) = if v.get("models").is_some() {
        ("models", "name")
    } else {
        ("data", "id")
    };
    v.get(list)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|m| m.get(key).and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Answers one request with a canned JSON body and returns the request line it saw.
    fn serve(body: &'static str) -> (SocketAddr, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = l.local_addr().unwrap();
        let h = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut buf = Vec::new();
            while !buf.ends_with(b"\r\n\r\n") {
                let mut one = [0u8; 1];
                c.read_exact(&mut one).unwrap();
                buf.push(one[0]);
            }
            write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            String::from_utf8_lossy(&buf)
                .lines()
                .next()
                .unwrap_or("")
                .to_string()
        });
        (addr, h)
    }

    #[test]
    fn ollama_tags_list_the_installed_names() {
        let (addr, h) =
            serve(r#"{"models":[{"name":"llama3.2:3b","size":1},{"name":"qwen2.5-coder:7b"}]}"#);
        let got = local_models_at("ollama", addr);
        assert_eq!(
            got,
            LocalModels {
                models: vec!["llama3.2:3b".into(), "qwen2.5-coder:7b".into()],
                reason: None
            }
        );
        assert_eq!(h.join().unwrap(), "GET /api/tags HTTP/1.0");
    }

    #[test]
    fn lm_studio_models_list_the_installed_ids() {
        let (addr, h) = serve(
            r#"{"object":"list","data":[{"id":"qwen3-8b","object":"model"},{"id":"gemma-3-4b"}]}"#,
        );
        let got = local_models_at("lmstudio", addr);
        assert_eq!(got.models, ["qwen3-8b", "gemma-3-4b"]);
        assert_eq!(got.reason, None);
        assert_eq!(h.join().unwrap(), "GET /v1/models HTTP/1.0");
    }

    #[test]
    fn a_closed_port_is_empty_with_the_reason_not_running() {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = l.local_addr().unwrap();
        drop(l);
        assert_eq!(
            local_models_at("ollama", addr),
            LocalModels {
                models: vec![],
                reason: Some("not running")
            }
        );
        assert_eq!(local_models("nope").reason, Some("unknown provider"));
    }
}
