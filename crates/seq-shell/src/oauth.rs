//! Settings > Providers, "Sign in with browser" (T46): the verbs around seq-accounts' loopback OAuth. `oauth_start`
//! binds the port and returns the URL the app opens; `oauth_finish` waits for the browser, keeps the result through
//! `add_custom_provider` (an endpoint account on the installed harness; the key in the OS credential store) and sends
//! `oauth://done` with the account row (or the one-line reason); `oauth_cancel` stops a wait. The started sign-ins
//! wait here by their `state`.
use crate::{e, Api, Events, R};
use seq_accounts::oauth::{self, Pending, TokenExchange};
use seq_accounts::{Account, Accounts};
use sequence_core::sync::Mutex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// How long the browser has to come back.
pub const WAIT: Duration = Duration::from_secs(300);

/// What `oauth_start` returns: the URL to open and the `state` the other verbs take.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct OAuthStart {
    pub provider: String,
    pub auth_url: String,
    pub state: String,
}

#[derive(Default)]
struct Waiting {
    pending: HashMap<String, Pending>,
    cancel: HashMap<String, Arc<AtomicBool>>,
}

fn waiting() -> &'static Mutex<Waiting> {
    static W: OnceLock<Mutex<Waiting>> = OnceLock::new();
    W.get_or_init(Mutex::default)
}

/// Whether Connect offers "Sign in with browser" for `provider`.
pub fn supported(provider: &str) -> bool {
    oauth::supported(provider)
}

/// Starts a sign-in and keeps it for [`finish`] under its state.
pub fn start(provider: &str) -> R<OAuthStart> {
    let p = oauth::start(provider).map_err(e)?;
    let out = OAuthStart {
        provider: p.provider.clone(),
        auth_url: p.auth_url.clone(),
        state: p.state.clone(),
    };
    let mut w = waiting().lock().unwrap();
    w.cancel.insert(p.state.clone(), p.canceller());
    w.pending.insert(p.state.clone(), p);
    Ok(out)
}

/// Stops the wait for `state` (its `oauth_finish` returns "sign-in cancelled").
pub fn cancel(state: &str) -> R<()> {
    let mut w = waiting().lock().unwrap();
    let flag = w.cancel.remove(state).ok_or("no sign-in is waiting")?;
    flag.store(true, Ordering::SeqCst);
    w.pending.remove(state);
    Ok(())
}

/// Waits for the sign-in under `state`, keeps the result through `keep`, and sends `oauth://done`: `{state, account}`
/// or `{state, error}`.
pub fn finish(
    db: &Accounts,
    state: &str,
    timeout: Duration,
    exchange: &dyn TokenExchange,
    events: &dyn Events,
    keep: &oauth::Keep<'_>,
) -> R<Account> {
    let pending = waiting().lock().unwrap().pending.remove(state);
    let got = match pending {
        Some(p) => oauth::finish(p, timeout, exchange, db, keep).map_err(e),
        None => Err("no sign-in is waiting".to_string()),
    };
    waiting().lock().unwrap().cancel.remove(state);
    let payload = match &got {
        Ok(a) => serde_json::json!({ "state": state, "account": a }),
        Err(why) => serde_json::json!({ "state": state, "error": why }),
    };
    events.emit("oauth://done", payload);
    got
}

/// Opens `url` in the person's browser with the platform's opener (no console window).
pub fn open_in_browser(url: &str) -> R<()> {
    oauth::open_command(url)
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("could not open the browser: {err}"))
}

impl Api {
    /// Starts "Sign in with browser" for `provider`; the app opens `auth_url`, then calls [`Api::oauth_finish`].
    pub fn oauth_start(&self, provider: &str) -> R<OAuthStart> {
        start(provider)
    }

    /// Blocks until the browser comes back (at most [`WAIT`]), then sends `oauth://done`. Run it off the UI thread.
    /// The result is a provider endpoint account on the first installed harness that takes a base URL.
    pub fn oauth_finish(&self, state: &str) -> R<Account> {
        let db = crate::accounts::db(self)?;
        let found = self.installed_ids();
        let keep = move |db: &Accounts, name: &str, base: &str, key: Option<&str>| {
            crate::accounts::add_custom_provider(
                db,
                name,
                base,
                key,
                &|p| found.iter().any(|k| k == p),
                &|u| crate::accounts::endpoint_models(u, &seq_clis::CurlHttp),
            )
            .map_err(seq_accounts::Error::Invalid)
        };
        finish(&db, state, WAIT, &oauth::CurlExchange, &*self.events, &keep)
    }

    /// "Cancel" beside "Waiting for the browser".
    pub fn oauth_cancel(&self, state: &str) -> R<()> {
        cancel(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    struct Fake;
    impl TokenExchange for Fake {
        fn post_json(&self, _: &str, _: &serde_json::Value) -> Result<String, String> {
            Ok(r#"{"key":"sk-or-shell"}"#.into())
        }
    }

    #[derive(Default)]
    struct Seen(Mutex<Vec<(String, serde_json::Value)>>);
    impl Events for Seen {
        fn emit(&self, topic: &str, payload: serde_json::Value) {
            self.0.lock().unwrap().push((topic.into(), payload));
        }
    }

    fn open(tag: &str) -> Accounts {
        let d = std::env::temp_dir().join(format!("seqs-oauth-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Accounts::open(d.join("data"), d.join("home"))
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()))
    }

    #[test]
    fn finish_with_a_fake_browser_and_exchange_keeps_the_key_and_sends_done_with_the_account() {
        let db = open("done");
        let s = start("custom_openrouter").unwrap();
        assert!(s.auth_url.contains(&format!("state={}", s.state)));
        let port: u16 = s
            .auth_url
            .split("localhost%3A")
            .nth(1)
            .and_then(|r| r.split('%').next())
            .and_then(|p| p.parse().ok())
            .unwrap();
        let state = s.state.clone();
        let browser = std::thread::spawn(move || {
            let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(c, "GET /callback/{state}?code=c1 HTTP/1.1\r\n\r\n").unwrap();
            let mut page = String::new();
            let _ = c.read_to_string(&mut page);
            page
        });
        let seen = Seen::default();
        // #557: the browser's key becomes an endpoint account on the installed harness (Codex here), labelled with
        // the provider's name and carrying the first model the server listed.
        let keep = |db: &Accounts, name: &str, base: &str, key: Option<&str>| {
            crate::accounts::add_custom_provider(db, name, base, key, &|p| p == "codex", &|_| {
                Ok(crate::accounts::EndpointModels {
                    models: vec!["openai/gpt-oss-20b".into()],
                    anthropic: false,
                })
            })
            .map_err(seq_accounts::Error::Invalid)
        };
        let a = finish(&db, &s.state, Duration::from_secs(10), &Fake, &seen, &keep).unwrap();
        assert!(browser.join().unwrap().contains("You can close this tab."));
        assert_eq!(a.provider, "codex");
        assert_eq!(a.kind, seq_accounts::AccountKind::Endpoint);
        assert_eq!(a.label, "OpenRouter");
        assert_eq!(a.model.as_deref(), Some("openai/gpt-oss-20b"));
        assert_eq!(
            db.endpoint_key(&a.id).as_ref().map(|k| k.expose()),
            Some("sk-or-shell")
        );
        let got = seen.0.lock().unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "oauth://done");
        assert_eq!(got[0].1["account"]["id"], a.id.as_str());
        assert!(
            !got[0].1.to_string().contains("sk-or-shell"),
            "the key is not in the event"
        );
    }

    #[test]
    fn a_cancelled_or_unknown_sign_in_sends_done_with_its_reason() {
        let db = open("cancel");
        let s = start("custom_openrouter").unwrap();
        cancel(&s.state).unwrap();
        let seen = Seen::default();
        let keep = |_: &Accounts, _: &str, _: &str, _: Option<&str>| {
            unreachable!("a refused sign-in never makes an account")
        };
        assert_eq!(
            finish(&db, &s.state, Duration::from_secs(10), &Fake, &seen, &keep).unwrap_err(),
            "no sign-in is waiting"
        );
        assert_eq!(
            seen.0.lock().unwrap()[0].1["error"],
            "no sign-in is waiting"
        );
        assert_eq!(cancel("nobody").unwrap_err(), "no sign-in is waiting");
        assert!(
            start("claude").is_err(),
            "Anthropic keeps the CLI login and the key"
        );
        assert!(supported("custom_openrouter") && !supported("codex"));
    }
}
