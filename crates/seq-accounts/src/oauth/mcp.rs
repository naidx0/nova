//! MCP authorization for an HTTP connector (modelcontextprotocol.io, specification 2025-11-25, "Authorization"). The
//! connector's 401 named its protected resource metadata (`seq_http_bridge::parse_challenge`); [`start`] reads it and
//! its authorization server's metadata through [`Fetch`], refuses what it cannot trust, binds the loopback listener and
//! builds the authorize URL (PKCE S256, `state`, `resource`); [`finish`] takes the browser's one GET back and exchanges
//! the code at the token endpoint [`start`] checked, and its [`Commit`] keeps `Bearer <token>` in the credential store
//! as `Sequence connector/<id>/Authorization`, the header the bridge sends. Every address read or posted to is https,
//! and the authorize and token endpoints are on the issuer's own origin. The token is never in a file, a log, an error,
//! a URL or the browser's page. A refresh token is kept beside it ([`OAUTH_REFRESH_KEY`], with the issuer and client id
//! it belongs to) and traded by [`refresh`]. Neither [`finish`] nor [`refresh`] writes: the caller runs the [`Commit`]
//! each gives back under the one lock a Remove takes, so no two writers interleave.
//! The client id is the caller's, or, when none is given, dynamic client registration (RFC 7591) at the issuer's
//! `registration_endpoint`, checked like every other endpoint; a server with neither is refused before the browser
//! opens.
use super::{answer, challenge, encode, random_b64, take_code, CLOSE_PAGE};
use crate::{Error, Result};
use sequence_core::connectors::{OAUTH_KEY, OAUTH_REFRESH_KEY};
use std::net::TcpListener;
use std::sync::{atomic::AtomicBool, Arc};
use std::time::Duration;

/// Why a request brought back no answer to read, in one line of ours that never quotes the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    /// The server answered HTTP 400 or 401: from a token endpoint, its refusal (RFC 6749 section 5.2).
    Status(String),
    /// Anything else: another HTTP status (a 404, a 429, a 5xx), a proxy that refused the tunnel, the host not found or
    /// not reached, TLS failed, the time ran out (curl 6, 7, 35, 28), or an answer over 64 KiB or not text. Nothing says
    /// a grant is dead.
    Other(String),
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Failed::Status(s) | Failed::Other(s)) = self;
        f.write_str(s)
    }
}

/// HTTP for the sign-in: the system curl ([`super::CurlExchange`]), or a fake in tests. Neither call follows a redirect.
pub trait Fetch: Send + Sync {
    /// GETs `url`: the body, or what failed.
    fn get_url(&self, url: &str) -> std::result::Result<String, Failed>;
    /// POSTs `form` (`application/x-www-form-urlencoded`) to `url`: the body, or what failed.
    fn post_form(&self, url: &str, form: &str) -> std::result::Result<String, Failed>;
    /// POSTs `body` (`application/json`, already serialized) to `url`: the body, or what failed.
    fn post_json(&self, url: &str, body: &str) -> std::result::Result<String, Failed>;
}

fn no(why: impl std::fmt::Display) -> Error {
    Error::Invalid(format!("{why}; sign-in refused"))
}

/// An https address: its origin (`https://host[:port]`, lowercase, port 443 left out) and its path.
struct Https {
    origin: String,
    path: String,
}

/// `u` if it is `https://` and a plain host (letters, digits, `.` and `-`) with an optional port, then printable ASCII
/// with no `#` or `\`. Anything else (a user part, an IP literal in brackets, a fragment) is refused rather than read,
/// so the host checked here is the host a client connects to.
fn https(u: &str, what: &str) -> Result<Https> {
    let bad = || no(format!("the {what} is not https"));
    let rest = u.strip_prefix("https://").ok_or_else(bad)?;
    if !rest
        .bytes()
        .all(|b| b.is_ascii_graphic() && b != b'#' && b != b'\\')
    {
        return Err(bad());
    }
    let (auth, tail) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let (host, port) = auth.split_once(':').unwrap_or((auth, "443"));
    let name = |b: u8| b.is_ascii_alphanumeric() || b == b'.' || b == b'-';
    let digits = !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit());
    if host.is_empty() || !host.bytes().all(name) || !digits {
        return Err(bad());
    }
    let port = if port == "443" {
        String::new()
    } else {
        format!(":{port}")
    };
    let path = tail.split('?').next().unwrap_or_default();
    let origin = format!("https://{}{port}", host.to_ascii_lowercase());
    Ok(Https {
        origin,
        path: path.trim_end_matches('/').into(),
    })
}

/// The host (and port) an issuer names, and nothing of its path: what a refusal shows of it, at most 64 characters.
fn issuer_host(issuer: &str) -> String {
    let host = https(issuer, "issuer").map(|h| h.origin);
    let Ok(host) = host else {
        return "the server the sign-in started at".into();
    };
    host.trim_start_matches("https://")
        .chars()
        .take(64)
        .collect()
}

/// The JSON document at the first of `urls` that answers with one.
fn document(fetch: &dyn Fetch, urls: &[String], what: &str) -> Result<serde_json::Value> {
    let read = |u: &String| {
        fetch
            .get_url(u)
            .ok()
            .and_then(|t| crate::json_from_str(&t).ok())
    };
    let found = urls.iter().find_map(read);
    found.ok_or_else(|| no(format!("the {what} could not be read")))
}

/// A sign-in that has started: the URL to open and the bound port. The state, the verifier and the token endpoint stay
/// inside; Debug shows the connector and the port only.
pub struct Pending {
    pub connector: String,
    pub auth_url: String,
    pub listener_port: u16,
    state: String,
    verifier: String,
    client_id: String,
    redirect: String,
    resource: String,
    scope: Option<String>,
    issuer: String,
    iss_sent: bool,
    token: String,
    listener: TcpListener,
    cancel: Arc<AtomicBool>,
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Pending");
        d.field("connector", &self.connector);
        d.field("listener_port", &self.listener_port);
        d.finish_non_exhaustive()
    }
}

impl Pending {
    /// Setting it to true makes [`finish`] stop waiting.
    pub fn canceller(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }
}

/// What a connector's metadata names, every address checked: its resource, its issuer and the issuer's endpoints.
struct Found {
    resource: String,
    issuer: String,
    /// The issuer says its authorization responses carry `iss` (RFC 9207).
    iss_sent: bool,
    authorize: String,
    token: String,
    /// RFC 7591, when the issuer names it: where Nova registers as a client.
    register: Option<String>,
}

/// Reads connector `url`'s metadata from its 401's `resource_metadata` (else the well-known path) and its authorization
/// server's. Refused in one line: an address that is not https, metadata for another server, an issuer that names
/// another issuer, no S256 in `code_challenge_methods_supported`, or an authorize or token endpoint on another origin
/// than the issuer's (the person sees the authorize page's host, never the token endpoint's). `pinned`, a vetted
/// catalogue row's own issuer, refuses any other one before its metadata is read: the line names the host expected.
fn discover(
    fetch: &dyn Fetch,
    url: &str,
    resource_metadata: Option<&str>,
    pinned: Option<&str>,
) -> Result<Found> {
    let server = https(url, "connector")?;
    let known = |o: &str, p: &str, name: &str| format!("{o}/.well-known/{name}{p}");
    let prm = match resource_metadata {
        Some(m) => vec![https(m, "resource metadata").map(|_| m.to_string())?],
        // RFC 9728: the address with the connector's path first, then the root one.
        None => [server.path.as_str(), ""]
            .map(|p| known(&server.origin, p, "oauth-protected-resource"))
            .to_vec(),
    };
    let prm = document(fetch, &prm, "resource metadata")?;
    let resource = prm["resource"].as_str().unwrap_or_default().to_string();
    // RFC 9728 section 3.3: the connector's own address or a path above it, never a sibling on the same host.
    let res = https(&resource, "resource")?;
    let under = server.path == res.path || server.path.starts_with(&format!("{}/", res.path));
    if res.origin != server.origin || !under {
        return Err(no("the resource metadata is for another server"));
    }
    let named = prm["authorization_servers"][0].as_str().unwrap_or_default();
    if let Some(want) = pinned.filter(|p| !p.is_empty()) {
        if named.trim_end_matches('/') != want.trim_end_matches('/') {
            let host = want.trim_start_matches("https://").trim_end_matches('/');
            return Err(no(format!(
                "this connector signs in at {host}, and its server named another place"
            )));
        }
    }
    let issuer = https(named, "authorization server")?;
    let names = ["oauth-authorization-server", "openid-configuration"];
    let asm = names.map(|n| known(&issuer.origin, &issuer.path, n));
    let asm = document(fetch, &asm, "authorization server metadata")?;
    if asm["issuer"].as_str().map(|s| s.trim_end_matches('/')) != Some(named.trim_end_matches('/'))
    {
        return Err(no("the authorization server metadata names another issuer"));
    }
    let iss_sent = asm["authorization_response_iss_parameter_supported"] == true;
    let methods = asm["code_challenge_methods_supported"].as_array();
    if !methods.is_some_and(|m| m.iter().any(|m| m == "S256")) {
        return Err(no("the authorization server does not offer PKCE S256"));
    }
    let endpoint = |key: &str, what: &str| -> Result<String> {
        let u = asm[key].as_str().unwrap_or_default();
        let at = https(u, what)?.origin;
        if at != issuer.origin {
            let host = |o: &str| o.trim_start_matches("https://").to_string();
            let why = format!(
                "the {what} is on {}, not on {}",
                host(&at),
                host(&issuer.origin)
            );
            return Err(no(why));
        }
        Ok(u.to_string())
    };
    let authorize = endpoint("authorization_endpoint", "authorize endpoint")?;
    let token = endpoint("token_endpoint", "token endpoint")?;
    let register = match asm["registration_endpoint"].as_str() {
        Some(u) if !u.is_empty() => {
            Some(endpoint("registration_endpoint", "registration endpoint")?)
        }
        _ => None,
    };
    let issuer = named.trim_end_matches('/').to_string();
    Ok(Found {
        resource,
        issuer,
        iss_sent,
        authorize,
        token,
        register,
    })
}

/// RFC 7591: register Nova at the issuer's `registration_endpoint` with the redirect the listener already bound. The
/// answer is untrusted: only `client_id` is read (a `client_secret` a server sends is dropped — a public client), it
/// must be printable, and a `redirect_uris` it echoes must keep the one the authorize URL will carry. The answer is
/// never quoted: it is a server's document, and a refusal's line is ours.
fn register(fetch: &dyn Fetch, endpoint: &str, redirect: &str) -> Result<String> {
    let body = serde_json::json!({
        "client_name": "Sequence Nova",
        "redirect_uris": [redirect],
        "grant_types": ["authorization_code"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    let text = fetch
        .post_json(endpoint, &body.to_string())
        .map_err(|_| no("the client registration failed"))?;
    if text.len() > 65_536 {
        return Err(no("the registration answer is too large"));
    }
    let v: serde_json::Value = crate::json_from_str(&text).unwrap_or_default();
    let id = v["client_id"].as_str().unwrap_or_default();
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(no("the registration answer carried no client id"));
    }
    if v["redirect_uris"]
        .as_array()
        .is_some_and(|us| !us.iter().any(|u| u.as_str() == Some(redirect)))
    {
        return Err(no("the registration answer dropped the sign-in address"));
    }
    Ok(id.into())
}

/// Starts the sign-in of connector `id` at `url` from its 401 (`resource_metadata` and `scope`), on metadata
/// [`discover`] checked. The client is `client_id`, or, when it is `None`, one registered at the issuer's
/// `registration_endpoint` after the listener is bound (the registration carries the redirect it will answer); a
/// server that names none is refused before anything is opened. `issuer`, when given, is the only authorization server
/// the connector may name ([`discover`]).
pub fn start(
    fetch: &dyn Fetch,
    id: &str,
    url: &str,
    resource_metadata: Option<&str>,
    scope: Option<&str>,
    client_id: Option<&str>,
    issuer: Option<&str>,
) -> Result<Pending> {
    seq_vault::connector_name(id, OAUTH_KEY).map_err(|_| no("not a connector id"))?;
    let found = discover(fetch, url, resource_metadata, issuer)?;
    let (resource, authorize) = (found.resource, found.authorize);
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let client_id = match client_id {
        Some(c) => c.to_string(),
        None => match &found.register {
            Some(ep) => register(fetch, ep, &redirect)?,
            None => {
                return Err(no(
                    "the server registers no clients and Nova has no client id it knows",
                ))
            }
        },
    };
    let (state, verifier) = (random_b64(24)?, random_b64(48)?);
    let mut q = vec![("response_type", "code"), ("client_id", &*client_id)];
    q.extend([("redirect_uri", &*redirect), ("state", &*state)]);
    let ch = challenge(&verifier);
    q.extend([("code_challenge", &*ch), ("code_challenge_method", "S256")]);
    q.push(("resource", &*resource));
    q.extend(scope.filter(|s| !s.is_empty()).map(|s| ("scope", s)));
    let sep = if authorize.contains('?') { '&' } else { '?' };
    let auth_url = format!("{authorize}{sep}{}", form(&q));
    Ok(Pending {
        connector: id.into(),
        auth_url,
        listener_port: port,
        state,
        verifier,
        client_id,
        redirect,
        resource,
        scope: scope.map(str::to_string),
        issuer: found.issuer,
        iss_sent: found.iss_sent,
        token: found.token,
        listener,
        cancel: Arc::default(),
    })
}

/// `k=v&...` with every value percent-encoded.
fn form(pairs: &[(&str, &str)]) -> String {
    let each = pairs.iter().map(|(k, v)| format!("{k}={}", encode(v)));
    each.collect::<Vec<_>>().join("&")
}

/// The access token of a token response, and its refresh token if one came: a bearer token of printable characters
/// with every scope asked for. The response is never quoted, since it may hold the token.
fn bearer(text: &str, asked: Option<&str>) -> Result<(String, Option<String>)> {
    let v: serde_json::Value = crate::json_from_str(text).unwrap_or_default();
    let kind = v["token_type"].as_str().unwrap_or_default();
    let tok = v["access_token"].as_str().unwrap_or_default();
    let plain = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic());
    if !kind.eq_ignore_ascii_case("bearer") || !plain(tok) {
        return Err(no("the token endpoint sent no bearer token"));
    }
    let refresh = v["refresh_token"].as_str().map(str::to_string);
    if !refresh.as_deref().is_none_or(plain) {
        return Err(no(
            "the token endpoint sent a refresh token that is not plain text",
        ));
    }
    if let (Some(asked), Some(got)) = (asked, v["scope"].as_str()) {
        let missing = asked
            .split_whitespace()
            .find(|s| !got.split_whitespace().any(|g| g == *s));
        if let Some(s) = missing {
            return Err(no(format!(
                "the token lacks the scope {s} that was asked for"
            )));
        }
    }
    Ok((tok.into(), refresh))
}

fn vault(e: seq_vault::VaultError) -> Error {
    Error::Vault(e.to_string())
}

/// What a sign-in or a refresh keeps: `Bearer <access>`, and the refresh token with the issuer and client id it belongs
/// to (none came: the one kept before is deleted, since it belongs to whoever signed in last time and a refresh would
/// bring that grant back). Both are checked against the store's limit here, before anything is written.
fn keep(issuer: &str, client: &str, access: &str, refresh: Option<&str>) -> Result<Then> {
    let access = format!("Bearer {access}");
    let item = refresh.map(|r| {
        serde_json::json!({"issuer": issuer, "client_id": client, "refresh_token": r}).to_string()
    });
    if access.len().max(item.as_ref().map_or(0, String::len)) > seq_vault::MAX_SECRET {
        return Err(no("the token endpoint sent a token too long to keep"));
    }
    Ok(Then::Keep { access, item })
}

/// Writes the refresh item (or deletes the one kept) first, then the access item. When the access write fails, the
/// refresh item just written is deleted again, so a failed sign-in never leaves its refresh token beside another
/// account's access token for a later refresh to switch to.
fn write(store: &dyn seq_vault::Store, id: &str, access: &str, item: Option<&str>) -> Result<()> {
    match item {
        Some(i) => seq_vault::connector_store_in(store, id, OAUTH_REFRESH_KEY, i),
        None => seq_vault::connector_delete_in(store, id, OAUTH_REFRESH_KEY),
    }
    .map_err(vault)?;
    let Err(e) = seq_vault::connector_store_in(store, id, OAUTH_KEY, access) else {
        return Ok(());
    };
    if item.is_some() {
        if let Err(d) = seq_vault::connector_delete_in(store, id, OAUTH_REFRESH_KEY) {
            let why = format!("{e}; the new refresh token could not be deleted either: {d}");
            return Err(Error::Vault(why));
        }
    }
    Err(vault(e))
}

/// Waits up to `timeout` for the browser's one GET back, closes the listener (so a second answer, or one after the
/// timeout, finds nothing), exchanges the code at the token endpoint [`start`] checked and answers the browser. Nothing is
/// written here: the [`Commit`] it gives back keeps `Bearer <token>` under `Sequence connector/<id>/Authorization` (a
/// refresh token beside it, or, when none came, the one kept before deleted) when the caller runs it. Refused in one
/// line: a wrong state, an error from the server, a cancel or the timeout, a response whose `iss` names another issuer,
/// or none when the issuer says it sends one (RFC 9207; nothing posted), and a token that is not a bearer token, lacks
/// a scope that was asked for, or is too long to keep.
pub fn finish(p: Pending, timeout: Duration, fetch: &dyn Fetch) -> Result<Commit> {
    let (mut sock, code, iss) = take_code(&p.listener, &p.cancel, timeout, &p.state, "the server")?;
    drop(p.listener);
    // RFC 9207 (the mix-up defense RFC 9700 section 4.4.2 asks for): the response names the server that answered. A
    // hostile issuer can send the browser on to an honest one with this sign-in's state; that code is never posted.
    let from = iss.as_deref().map(|i| i.trim_end_matches('/'));
    if from.map_or(p.iss_sent, |i| i != p.issuer) {
        let page = "Sign-in did not finish. You can close this tab.";
        answer(&mut sock, "200 OK", page);
        let host = issuer_host(&p.issuer);
        return Err(no(format!(
            "the browser came back from another server than {host}"
        )));
    }
    let mut body = vec![("grant_type", "authorization_code"), ("code", &*code)];
    body.extend([("redirect_uri", &*p.redirect), ("client_id", &*p.client_id)]);
    body.extend([("code_verifier", &*p.verifier), ("resource", &*p.resource)]);
    let then = fetch
        .post_form(&p.token, &form(&body))
        .map_err(|_| no("the token exchange failed"))
        .and_then(|text| bearer(&text, p.scope.as_deref()))
        .and_then(|(tok, refresh)| keep(&p.issuer, &p.client_id, &tok, refresh.as_deref()));
    let page = if then.is_ok() {
        CLOSE_PAGE
    } else {
        "Sign-in did not finish. You can close this tab."
    };
    answer(&mut sock, "200 OK", page);
    Ok(Commit {
        id: p.connector,
        kept: None,
        then: then?,
    })
}

/// Connector `id`'s refresh item, if one is kept.
pub fn load(store: &dyn seq_vault::Store, id: &str) -> Result<Option<String>> {
    seq_vault::connector_load_from(store, id, OAUTH_REFRESH_KEY).map_err(vault)
}

/// What a [`finish`] or a [`refresh`] decided for the store, done by [`Commit::run`]. The caller runs every commit under
/// the one lock a Remove takes, so no Remove, sign-in or refresh lands between a commit's read and its writes; the
/// network work (the browser, the token endpoint) happens before, without it. Debug shows the connector only.
#[must_use = "nothing is kept or deleted until Commit::run"]
pub struct Commit {
    id: String,
    /// The refresh item a refresh started from; none for a sign-in, which replaces whatever is kept.
    kept: Option<String>,
    then: Then,
}

enum Then {
    /// Write the refresh item (none: delete the one kept), then `Bearer <access>`.
    Keep {
        access: String,
        item: Option<String>,
    },
    /// Delete the refresh item, for this reason.
    Delete(&'static str),
}

impl std::fmt::Debug for Commit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Commit");
        d.field("connector", &self.id).finish_non_exhaustive()
    }
}

impl Commit {
    /// A refresh's commit reads the refresh item again: unless it is still the one the refresh started from (a Remove,
    /// a new sign-in or another refresh landed meanwhile), nothing is written or deleted. Then keeps both new items, or
    /// deletes the refresh item and says the connector needs a new sign-in. A sign-in's commit keeps its items.
    pub fn run(self, store: &dyn seq_vault::Store) -> Result<()> {
        if let Some(kept) = &self.kept {
            if load(store, &self.id)?.as_deref() != Some(kept.as_str()) {
                return Err(Error::Invalid(
                    "the connector was removed or signed in again while refreshing; nothing kept"
                        .into(),
                ));
            }
        }
        match self.then {
            Then::Keep { access, item } => write(store, &self.id, &access, item.as_deref()),
            Then::Delete(why) => {
                seq_vault::connector_delete_in(store, &self.id, OAUTH_REFRESH_KEY)
                    .map_err(vault)?;
                Err(Error::Invalid(format!(
                    "{why}; the connector needs a new sign-in"
                )))
            }
        }
    }
}

/// Trades connector `id`'s kept refresh token (at `url`; `resource_metadata` from a 401, if there was one) for a new
/// access token at the token endpoint of metadata fetched and checked again now, as [`start`] does. The refresh token
/// goes only into the form posted, and only to the issuer it came from. Nothing is written here: the [`Commit`] it
/// gives back replaces both items, or deletes the refresh item (an unreadable item, an issuer other than the one that
/// gave it, or the token endpoint's refusal: an HTTP 400 or 401, or an `error` answer, RFC 6749 section 5.2). Refused
/// here, the item kept: no refresh token kept, metadata it cannot trust (nothing posted), a token endpoint that cannot
/// be reached or answers another error status ("could not reach <host>, try again"), and a 200 that is neither a
/// token nor an error ([`Error::NotAToken`]). `pinned` is as [`start`]'s `issuer`.
pub fn refresh(
    fetch: &dyn Fetch,
    kept: Option<String>,
    id: &str,
    url: &str,
    resource_metadata: Option<&str>,
    pinned: Option<&str>,
) -> Result<Commit> {
    let none =
        || Error::Invalid("no refresh token is kept; the connector needs a new sign-in".into());
    let kept = kept.ok_or_else(none)?;
    let v: serde_json::Value = crate::json_from_str(&kept).unwrap_or_default();
    let commit = |then| Commit {
        id: id.into(),
        kept: Some(kept.clone()),
        then,
    };
    let field = |k: &str| v[k].as_str().filter(|s| !s.is_empty());
    let (Some(issuer), Some(client), Some(rt)) =
        (field("issuer"), field("client_id"), field("refresh_token"))
    else {
        return Ok(commit(Then::Delete("the kept refresh token is unreadable")));
    };
    let found = discover(fetch, url, resource_metadata, pinned)?;
    if found.issuer != issuer {
        let why = "the connector now names another authorization server";
        return Ok(commit(Then::Delete(why)));
    }
    let mut body = vec![("grant_type", "refresh_token"), ("refresh_token", rt)];
    body.extend([("client_id", client), ("resource", &*found.resource)]);
    let text = match fetch.post_form(&found.token, &form(&body)) {
        Ok(text) => text,
        Err(Failed::Status(_)) => {
            return Ok(commit(Then::Delete(
                "the token endpoint refused the refresh",
            )))
        }
        Err(Failed::Other(_)) => {
            let at = https(&found.token, "token endpoint")?.origin;
            let host = at.trim_start_matches("https://");
            return Err(Error::Invalid(format!("could not reach {host}, try again")));
        }
    };
    // RFC 6749 section 5.2's error answer, sent with a 200 by some servers: a refusal like a 400's.
    let said: serde_json::Value = crate::json_from_str(&text).unwrap_or_default();
    if !said["error"].is_null() {
        return Ok(commit(Then::Delete(
            "the token endpoint refused the refresh",
        )));
    }
    let not = |_| Error::NotAToken("the token endpoint answered without a token; try again".into());
    let (access, next) = bearer(&text, None).map_err(not)?;
    let then = keep(issuer, client, &access, Some(next.as_deref().unwrap_or(rt)))?;
    Ok(commit(then))
}

#[cfg(test)]
mod tests {
    /// Round 3 (6): a refusal names the issuer's host and port only: never its path or query, never more than 64
    /// characters, never a character a host cannot have.
    #[test]
    fn a_refusal_names_the_issuers_host_only() {
        let long = format!(
            "https://Auth.Example.test:8443/tenant/{}?q=1",
            "x".repeat(500)
        );
        assert_eq!(super::issuer_host(&long), "auth.example.test:8443");
        assert_eq!(
            super::issuer_host("https://auth.example.test/"),
            "auth.example.test"
        );
        let wide = format!("https://{}.test", "a".repeat(200));
        assert_eq!(super::issuer_host(&wide).chars().count(), 64);
        let odd = "https://auth.example.test\u{202e}/x";
        assert_eq!(super::issuer_host(odd), "the server the sign-in started at");
    }
}
