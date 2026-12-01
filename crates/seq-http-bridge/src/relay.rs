//! The HTTPS client for a hosted member relay (`https://host`), for the app only: seqd carries no network crate
//! (seq-guards `no_network_crate_reaches_seqd`), so `sequence_core::memberrelay::RelayTransport` takes this through its
//! `RelayHttp` seam. Plain `http://` is refused except to a loopback host (the same rule as the connector bridge).
use sequence_core::memberrelay::RelayHttp;
use std::time::Duration;

/// A reply body larger than the relay's own limits allow is cut off here: a full box is 512 bodies of 256 KB.
const MAX_REPLY: usize = 512 * (256 * 1024 + 1) + 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);

pub struct HttpsRelay {
    client: reqwest::Client,
}

impl HttpsRelay {
    pub fn new() -> Result<Self, String> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { client })
    }

    async fn go(
        &self,
        base: &str,
        method: &str,
        path: &str,
        body: &str,
    ) -> Result<(u16, String), String> {
        let url = crate::url_allowed(&format!("{base}{path}"))?;
        let req = match method {
            "GET" => self.client.get(url),
            "POST" => self
                .client
                .post(url)
                .header("content-type", "application/json")
                .body(body.to_string()),
            m => return Err(format!("relay method {m} is not supported")),
        };
        let mut resp = req.send().await.map_err(|e| format!("relay {base}: {e}"))?;
        let status = resp.status().as_u16();
        let mut out = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
            if out.len() + chunk.len() > MAX_REPLY {
                return Err("the relay's reply is larger than a box can be".into());
            }
            out.extend_from_slice(&chunk);
        }
        Ok((status, String::from_utf8_lossy(&out).into_owned()))
    }
}

impl RelayHttp for HttpsRelay {
    /// Blocking, so it runs on its own thread with its own runtime: safe to call from inside an async task.
    fn call(
        &self,
        base: &str,
        method: &str,
        path: &str,
        body: &str,
    ) -> Result<(u16, String), String> {
        std::thread::scope(|s| {
            s.spawn(|| {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?
                    .block_on(self.go(base, method, path, body))
            })
            .join()
            .unwrap_or_else(|_| Err("the relay client stopped".into()))
        })
    }
}
