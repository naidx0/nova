//! Nova's own Google sign-in for Gmail and Calendar (#1051 slice 3): OAuth 2.0 for native apps at Google's fixed
//! endpoints (RFC 8252 loopback on 127.0.0.1, PKCE S256, RFC 7636) as the person's own OAuth client: a "Desktop app"
//! client id and the client secret Google issues with it, which Google treats as not secret for an installed app. No
//! discovery: that is [`super::mcp`]. [`finish`] keeps the access token under `Sequence connector/<id>/`
//! [`GOOGLE_TOKEN_VAR`], the variable the wrapper hands the connector's server, and the refresh item (client, refresh
//! token, expiry) under [`OAUTH_REFRESH_KEY`], which no server is ever given. [`fresh`] trades the refresh token when
//! the access token nears its end.
//!
//! Refresh for a stdio server: the wrapper loads the environment once, so it calls [`fresh`] before it starts the server
//! and restarts the server when [`fresh`] keeps a new token. Reading the token through the harness socket instead would need a
//! server that speaks Nova's socket; a restart works with any server that reads its token from the environment, and
//! needs no new socket op, so it is the smaller one.
//!
//! No token, secret, code or verifier is ever in a file, a log, an error or a Debug, and only the client id and the
//! PKCE challenge are in the authorize URL.
use super::mcp::{Failed, Fetch};
use super::{answer, challenge, encode, random_b64, take_code, CLOSE_PAGE};
use crate::{Error, Result};
use sequence_core::accounts::GOOGLE_TOKEN_VAR;
use sequence_core::connectors::OAUTH_REFRESH_KEY;
use serde_json::{json, Value};
use std::net::TcpListener;
use std::sync::{atomic::AtomicBool, Arc};
use std::time::Duration;

/// Google's authorize endpoint for installed apps.
pub const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// Google's token endpoint.
pub const TOKEN: &str = "https://oauth2.googleapis.com/token";
/// Read-only scopes, the default grant (plan rule 3); wider ones come with the grant row (slice 4).
pub const GMAIL_READ: &str = "https://www.googleapis.com/auth/gmail.readonly";
pub const CALENDAR_READ: &str = "https://www.googleapis.com/auth/calendar.readonly";
pub const DRIVE_READ: &str = "https://www.googleapis.com/auth/drive.readonly";
/// A token with less than this many seconds left is refreshed.
pub const MARGIN_SECS: u64 = 300;

/// Where the sign-in goes: [`Endpoints::google`], or a fake in tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
}

impl Endpoints {
    pub fn google() -> Self {
        Endpoints {
            authorize: AUTHORIZE.into(),
            token: TOKEN.into(),
        }
    }
}

/// The person's own OAuth client. Debug shows the id only.
#[derive(Clone)]
pub struct Client {
    pub id: String,
    pub secret: Option<String>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// A sign-in that has started: the URL to open and the bound port. Debug shows the connector and the port only.
pub struct Pending {
    pub connector: String,
    pub auth_url: String,
    pub listener_port: u16,
    state: String,
    verifier: String,
    client: Client,
    redirect: String,
    token: String,
    listener: TcpListener,
    cancel: Arc<AtomicBool>,
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pending")
            .field("connector", &self.connector)
            .field("listener_port", &self.listener_port)
            .finish_non_exhaustive()
    }
}

impl Pending {
    /// Setting it to true makes [`finish`] stop waiting.
    pub fn canceller(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }
}

fn no(why: impl std::fmt::Display) -> Error {
    Error::Invalid(format!("{why}; sign-in refused"))
}

fn vault(e: seq_vault::VaultError) -> Error {
    Error::Vault(e.to_string())
}

/// `k=v&...` with every value percent-encoded.
fn form(pairs: &[(&str, &str)]) -> String {
    let each = pairs.iter().map(|(k, v)| format!("{k}={}", encode(v)));
    each.collect::<Vec<_>>().join("&")
}

fn now() -> u64 {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    t.map_or(0, |d| d.as_secs())
}

/// Starts connector `id`'s Google sign-in as `client` for `scopes`: binds 127.0.0.1 on a free port and builds the
/// authorize URL (PKCE S256, `state`, offline access so a refresh token comes, consent so it comes on a second sign-in).
pub fn start(ep: &Endpoints, client: Client, id: &str, scopes: &[&str]) -> Result<Pending> {
    seq_vault::connector_name(id, GOOGLE_TOKEN_VAR).map_err(|_| no("not a connector id"))?;
    if client.id.trim().is_empty() || scopes.is_empty() {
        return Err(no("enter your Google OAuth client id"));
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let (state, verifier) = (random_b64(24)?, random_b64(48)?);
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let (scope, ch) = (scopes.join(" "), challenge(&verifier));
    let mut q = vec![("response_type", "code"), ("client_id", &*client.id)];
    q.extend([("redirect_uri", &*redirect), ("scope", &*scope)]);
    q.extend([("state", &*state), ("code_challenge", &*ch)]);
    q.extend([
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
    ]);
    q.push(("prompt", "consent"));
    let auth_url = format!("{}?{}", ep.authorize, form(&q));
    Ok(Pending {
        connector: id.into(),
        auth_url,
        listener_port: port,
        state,
        verifier,
        client,
        redirect,
        token: ep.token.clone(),
        listener,
        cancel: Arc::default(),
    })
}

/// A token answer: the bearer access token, its refresh token if one came, and its lifetime. Never quoted.
struct Tokens {
    access: String,
    refresh: Option<String>,
    expires_in: u64,
}

fn tokens(text: &str) -> Result<Tokens> {
    let v: Value = crate::json_from_str(text).unwrap_or_default();
    let plain = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic());
    let access = v["access_token"].as_str().filter(|t| plain(t));
    let bearer = v["token_type"]
        .as_str()
        .is_some_and(|k| k.eq_ignore_ascii_case("bearer"));
    let (Some(access), true) = (access, bearer) else {
        return Err(no("Google sent no bearer token"));
    };
    let refresh = v["refresh_token"].as_str();
    if !refresh.is_none_or(plain) {
        return Err(no("Google sent a refresh token that is not plain text"));
    }
    Ok(Tokens {
        access: access.into(),
        refresh: refresh.map(str::to_string),
        expires_in: v["expires_in"].as_u64().unwrap_or(3600),
    })
}

/// The refresh item (client, refresh token, expiry) and the access token to keep, both checked against the store's
/// limit before anything is written.
fn items(c: &Client, t: &Tokens, rt: &str, at: u64) -> Result<(String, String)> {
    let mut item = json!({"client_id": c.id, "refresh_token": rt, "expires_at": at.saturating_add(t.expires_in)});
    if let Some(s) = &c.secret {
        item["client_secret"] = s.as_str().into();
    }
    let item = item.to_string();
    if t.access.len().max(item.len()) > seq_vault::MAX_SECRET {
        return Err(no("Google sent a token too long to keep"));
    }
    Ok((item, t.access.clone()))
}

/// Keeps the refresh item first, then the access token; a failed access write deletes the item just written, so a
/// half sign-in never stays.
fn put(store: &dyn seq_vault::Store, id: &str, item: &str, access: &str) -> Result<()> {
    seq_vault::connector_store_in(store, id, OAUTH_REFRESH_KEY, item).map_err(vault)?;
    if let Err(e) = seq_vault::connector_store_in(store, id, GOOGLE_TOKEN_VAR, access) {
        let _ = seq_vault::connector_delete_in(store, id, OAUTH_REFRESH_KEY);
        return Err(vault(e));
    }
    Ok(())
}

/// What an [`exchange`] got from Google, kept only by [`Commit::run`]. The caller runs it under the lock a Cancel and a
/// Remove take, after it saw neither came, so a stopped sign-in never writes anything. Debug shows the connector only.
#[must_use = "nothing is kept until Commit::run"]
pub struct Commit {
    id: String,
    item: String,
    access: String,
}

impl std::fmt::Debug for Commit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Commit");
        d.field("connector", &self.id).finish_non_exhaustive()
    }
}

impl Commit {
    /// Keeps the refresh item, then the access token, in `store` (the OS credential store).
    pub fn run(self, store: &dyn seq_vault::Store) -> Result<()> {
        put(store, &self.id, &self.item, &self.access)
    }
}

/// Waits up to `timeout` for the browser's one GET back, checks `state`, exchanges the code with the PKCE verifier at
/// the token endpoint and answers the browser. Nothing is written here: the [`Commit`] keeps both tokens when the caller
/// runs it. Refused in one line: a wrong state, Google's error, a cancel or the timeout, a failed exchange, no bearer
/// token, no refresh token, or a token too long.
pub fn exchange(p: Pending, timeout: Duration, fetch: &dyn Fetch) -> Result<Commit> {
    let (mut sock, code, _) = take_code(&p.listener, &p.cancel, timeout, &p.state, "Google")?;
    drop(p.listener);
    let mut body = vec![("grant_type", "authorization_code"), ("code", &*code)];
    body.extend([
        ("code_verifier", &*p.verifier),
        ("redirect_uri", &*p.redirect),
    ]);
    body.push(("client_id", &*p.client.id));
    body.extend(p.client.secret.as_deref().map(|s| ("client_secret", s)));
    let kept = fetch
        .post_form(&p.token, &form(&body))
        .map_err(|_| no("the token exchange failed"))
        .and_then(|text| tokens(&text))
        .and_then(|t| {
            let rt = t
                .refresh
                .clone()
                .ok_or_else(|| no("Google sent no refresh token"))?;
            items(&p.client, &t, &rt, now())
        });
    let page = match kept {
        Ok(_) => CLOSE_PAGE,
        Err(_) => "Sign-in did not finish. You can close this tab.",
    };
    answer(&mut sock, "200 OK", page);
    let (item, access) = kept?;
    Ok(Commit {
        id: p.connector,
        item,
        access,
    })
}

/// [`exchange`], then its [`Commit`] run at once on `store`: for a caller with nothing to check in between.
pub fn finish(
    p: Pending,
    timeout: Duration,
    fetch: &dyn Fetch,
    store: &dyn seq_vault::Store,
) -> Result<()> {
    exchange(p, timeout, fetch)?.run(store)
}

/// Makes sure connector `id`'s kept access token has more than [`MARGIN_SECS`] left at `now` (Unix seconds): false when
/// it has, true when a new one was traded for the refresh token at the token endpoint and kept (the wrapper restarts
/// the server with it). The token itself is never read back here: the wrapper loads it as any secret. Google's
/// refusal (a 400 or 401, or an `error` answer) deletes both items: "sign in to Google again". An endpoint that cannot
/// be reached keeps them: "try again". A Remove or a new sign-in that lands during the refresh wins: nothing is written.
pub fn fresh(
    fetch: &dyn Fetch,
    ep: &Endpoints,
    store: &dyn seq_vault::Store,
    id: &str,
    now: u64,
) -> Result<bool> {
    let refresh_item =
        || seq_vault::connector_load_from(store, id, OAUTH_REFRESH_KEY).map_err(vault);
    let again = || Error::Invalid("not signed in to Google; sign in to Google again".into());
    let item = refresh_item()?.ok_or_else(again)?;
    let v: Value = crate::json_from_str(&item).unwrap_or_default();
    let field = |k: &str| v[k].as_str().filter(|s| !s.is_empty());
    let unchanged = || -> Result<()> {
        if refresh_item()?.as_deref() != Some(item.as_str()) {
            let why = "the connector was removed or signed in again while refreshing; nothing kept";
            return Err(Error::Invalid(why.into()));
        }
        Ok(())
    };
    let end = || -> Result<bool> {
        unchanged()?;
        seq_vault::connector_delete_in(store, id, GOOGLE_TOKEN_VAR).map_err(vault)?;
        seq_vault::connector_delete_in(store, id, OAUTH_REFRESH_KEY).map_err(vault)?;
        let why = "Google refused the refresh; sign in to Google again";
        Err(Error::Invalid(why.into()))
    };
    let (Some(client), Some(rt)) = (field("client_id"), field("refresh_token")) else {
        return end();
    };
    if v["expires_at"]
        .as_u64()
        .is_some_and(|at| at > now.saturating_add(MARGIN_SECS))
    {
        return Ok(false);
    }
    let c = Client {
        id: client.into(),
        secret: field("client_secret").map(str::to_string),
    };
    let mut body = vec![("grant_type", "refresh_token"), ("refresh_token", rt)];
    body.push(("client_id", client));
    body.extend(c.secret.as_deref().map(|s| ("client_secret", s)));
    let text = match fetch.post_form(&ep.token, &form(&body)) {
        Ok(text) => text,
        Err(Failed::Status(_)) => return end(),
        Err(Failed::Other(_)) => {
            return Err(Error::Invalid("could not reach Google, try again".into()))
        }
    };
    let said: Value = crate::json_from_str(&text).unwrap_or_default();
    if !said["error"].is_null() {
        return end();
    }
    let not = |_| Error::NotAToken("Google answered without a token; try again".into());
    let t = tokens(&text).map_err(not)?;
    unchanged()?;
    let (item, access) = items(&c, &t, t.refresh.as_deref().unwrap_or(rt), now)?;
    put(store, id, &item, &access)?;
    Ok(true)
}
