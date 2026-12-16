//! Linking by account: a person's computers signed in to the same GitHub account (the Nova GitHub App: at first run or
//! in Settings > Profile in the app, or `seq-node --github` on a server) find each other and link, with no server of
//! ours. The account keeps one secret gist holding
//! [`GIST_FILE`]: each computer lists its peer key and name there, and the computer that hosts a link leaves a device
//! code for each listed computer it has not linked yet. The other computer redeems that code, and both say the two
//! yeses of a device pairing (840) on their own, but only for keys the account lists: a key it does not list waits for
//! its person's yes, as every device code does. Code pairing stays the way to link without an account. Each computer's
//! line also names the relay it listens on, so linked computers that both restarted without each other's address
//! find each other again (the network has no address lookup of its own), and the host of the Nova Connect it uses, so
//! a linked computer with none set can offer that one to its person ([`connect_found`]).
//!
//! A computer the account linked becomes a full member of the person's device circle, the same as one linked by a
//! typed code, and each side records it ([`joined`]) until its person has been told once, with Remove. A computer the
//! person removed stays removed while the account still lists it: the circle keeps the removal in every member's
//! store, and no round asks, answers, leaves or takes a code for it; only a link made by hand in Devices brings it
//! back.
//!
//! The token is the GitHub App session from the OS credential store (`github_app::token`), or `seq-node`'s own memory
//! when the computer has none, never a file, and it reaches curl on its standard input, never its command line. The
//! gist holds keys, names, relays (never a direct address), Nova Connect hosts and device codes that end in ten
//! minutes, never a token, session, machine key or Add a device invite. A
//! secret gist is unlisted, not private: a code read from it lets a stranger ask, and the ask waits for a yes because
//! the stranger's key is not on the account's list (`seq-node` asks no typed yes when signed in, so nobody answers it
//! there). Whoever can write the gist (the account, or a token for it) can list a key of their own and is linked as one
//! of the person's computers, and each of them then says so once, with Remove: the account is the person's circle,
//! which is what linking by account means.
use super::commands::{now_ms, Peers};
use super::devices::Rejoin;
use super::machine::{Machine, RedeemTicket, Redeemed, R};
use seq_peer::code::Code;
use seq_peer::codes::{CodeState, Target};
use seq_peer::id::KeyId;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// GitHub's REST API.
pub const API: &str = "https://api.github.com";
/// The gist file the account's computers meet in.
pub const GIST_FILE: &str = "sequence-devices.json";
/// The gist's description, shown on the person's gist list.
pub const GIST_DESCRIPTION: &str =
    "Your computers signed in to this account find each other here. Deleting it unlists them.";
/// A refused token: the app shows Sign in again.
pub const SIGNED_OUT: &str = "GitHub refused the sign-in. Sign in again.";
/// The app's sign-in has no gist access: the app's owner adds the Gists permission and the person approves it.
pub const NO_GISTS: &str =
    "GitHub did not let the app keep your device list. The app needs the Gists permission.";
/// How many listed computers, codes and removals a board keeps (a person's own computers, not a directory; the newest
/// removals).
const MAX_DEVICES: usize = 32;
const MAX_INVITES: usize = 64;
const MAX_REMOVALS: usize = 64;
/// The most circle entries one removal line names.
const MAX_ADDS: usize = 32;
/// A computer's line is written again at least this often, so a gone computer's age shows.
const REFRESH_MS: i64 = 6 * 60 * 60 * 1000;
/// A code with less life than this left is not used; a new one is left instead.
const MARGIN_MS: i64 = 60_000;
/// A redeem step with no answer after this long is dropped and tried again on a later round.
const REDEEM_WAIT_MS: i64 = 30_000;
/// How often the background round reads the account's list, and steps while a link is under way.
const ROUND_MS: i64 = 30_000;
const BUSY_MS: i64 = 2_000;

/// The account's list: its computers, and the device codes left for the ones not linked yet.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Board {
    #[serde(default)]
    pub devices: Vec<Entry>,
    #[serde(default)]
    pub invites: Vec<Invite>,
    /// The person's "Friends can find me by my GitHub name" (`github_friend`): the newest of their computers' choices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub findable: Option<Findable>,
    /// The computers the person removed, each written here by the computer that removed it while it holds the removal,
    /// so a computer whose circle never heard of a removal holds that computer out too. An older build reads the list
    /// without it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<RemovalLine>,
}

/// A removal on the account's list: the removed computer's key, the key of the computer that removed it, when it first
/// wrote it (by its own clock, never weighed against another's) and what it took out of the circle (hex keys and
/// hashes); the four name the removal. `yes` once the person said yes to the key since.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemovalLine {
    pub key: String,
    pub by: String,
    pub at: i64,
    /// The circle entries that added the computer which this removal took out and the remover's earlier removals of it
    /// did not ([`seq_peer::circle::Circle::taken_by`]). An add made after the removal, which only a yes makes, is not
    /// among them: that is how a yes and a removal are put in order without a clock. Empty when the remover's circle had
    /// no removal of it (it started again without it): then no yes answers the line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub adds: Vec<String>,
    /// The person's yes to the key answers the removal: it holds no one out, and the computer that wrote it lets it go
    /// and takes it off (it writes a removal it holds again whenever it is missing, so the answer stays on the line).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub yes: bool,
}

/// One computer's "Friends can find me by my GitHub name" and when it was set (on by default, set at 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Findable {
    pub on: bool,
    pub at: i64,
}

/// One computer: its peer key (hex), its name, how many devices it has linked, and when it last wrote this line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub linked: usize,
    pub at: i64,
    /// The relay this computer listens on (`https://...`, never a direct address): a linked computer that lost its
    /// address dials it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
    /// The Nova Connect this computer uses, as its host ([`crate::account::public_host`]): a linked computer with none
    /// set offers it to its person. Never a session, key or invite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect: Option<String>,
    /// Another computer removed this one, and the person at it asked to link again (until it links): the computers that
    /// know the removal leave it a code, and its ask on any computer waits for the person's yes there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
}

/// A device code `from` left for `to`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Invite {
    pub from: String,
    pub to: String,
    pub code: String,
    pub expires_at: i64,
}

/// A relay URL a computer may put on the account's list: `https://`, short, nothing else.
fn relay_ok(r: &str) -> bool {
    let a = seq_peer::transport::PeerAddr {
        relay: Some(r.into()),
        direct: vec![],
    };
    a.valid()
}

/// A Nova Connect host a computer may put on the account's list: one [`crate::account::public_host`] gives back as is.
fn connect_ok(h: &str) -> bool {
    crate::account::public_host(&format!("https://{h}")).as_deref() == Some(h)
}

impl Board {
    /// What GitHub handed back, kept only where it is well formed: hex keys, short names and codes, and caps.
    fn clean(mut self) -> Board {
        let key = |k: &str| KeyId::from_hex(k).is_some();
        self.devices.retain(|e| key(&e.key) && e.name.len() <= 128);
        self.devices.truncate(MAX_DEVICES);
        for e in self.devices.iter_mut() {
            e.relay = e.relay.take().filter(|r| relay_ok(r));
            e.connect = e.connect.take().filter(|h| connect_ok(h));
        }
        self.invites
            .retain(|i| key(&i.from) && key(&i.to) && i.code.len() <= 256);
        self.invites.truncate(MAX_INVITES);
        let hash = |h: &String| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit());
        (self.removed).retain(|r| {
            key(&r.key) && key(&r.by) && r.adds.len() <= MAX_ADDS && r.adds.iter().all(hash)
        });
        let over = self.removed.len().saturating_sub(MAX_REMOVALS);
        self.removed.drain(..over);
        self
    }

    fn listed(&self, me: &KeyId) -> Vec<KeyId> {
        (self.devices.iter())
            .filter_map(|e| KeyId::from_hex(&e.key))
            .filter(|k| k != me)
            .collect()
    }
}

/// One call to GitHub's REST API at `path` (`/user`, `/gists`): its status and body. Tests answer with a fake GitHub.
pub trait GhApi {
    fn call(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: Option<&Value>,
    ) -> Result<(u16, String), String>;

    /// Like [`GhApi::call`], returning any `ETag` response header and optionally sending `If-Match`.
    fn call_with_etag(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: Option<&Value>,
        _if_match: Option<&str>,
    ) -> Result<(u16, String, Option<String>), String> {
        self.call(method, path, token, body)
            .map(|(code, body)| (code, body, None))
    }
}

/// The real calls, through the system curl (TLS stays out of the binary, as the other sign-ins do). The token and
/// the body go in a config on its standard input, never on its command line.
pub struct CurlGh;

/// The curl [`CurlGh`] runs: the system's by its fixed path, as a sign-in's ([`seq_accounts::oauth::system_curl`]),
/// never one found on PATH; none there fails closed.
fn curl_command() -> Result<std::process::Command, String> {
    let curl = seq_accounts::oauth::system_curl().ok_or(seq_accounts::oauth::NO_CURL)?;
    let mut c = std::process::Command::new(curl);
    sequence_core::process::hide_console(&mut c);
    Ok(c)
}

/// A value inside a curl config's double quotes.
fn quoted(v: &str) -> Result<String, String> {
    if v.chars().any(|c| c.is_control()) {
        return Err("a request to GitHub had a control character".into());
    }
    Ok(v.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The environment variable that points the GitHub calls at another API (a fake GitHub on this machine for a test).
pub const API_VAR: &str = "SEQUENCE_GITHUB_API";

/// Where the GitHub calls go, and so where the person's token goes. A run that reaches GitHub (`profile` false: the
/// normal and release one) always uses [`API`] and ignores `over` ([`API_VAR`]), so no variable can send the token to
/// another host. A debug run (`profile`: one the GitHub site refuses, [`gh_base`]) reaches only this machine: `over`
/// must be an http(s) address whose host is loopback, and with none it is refused, so it never reads or writes a real
/// gist.
pub fn api_base_in(profile: bool, over: Option<&str>) -> Result<String, String> {
    const NEVER: &str = "A test profile never reaches GitHub.";
    if !profile {
        return Ok(API.to_string());
    }
    let base = over.map(str::trim).filter(|b| !b.is_empty()).ok_or(NEVER)?;
    let base = base.trim_end_matches('/');
    let rest = (base.strip_prefix("http://"))
        .or_else(|| base.strip_prefix("https://"))
        .ok_or("not a GitHub API address")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !on_this_machine(authority) {
        return Err(NEVER.into());
    }
    Ok(base.to_string())
}

/// `authority` (host and optional port, no user part) names this machine: `localhost` or a loopback IP.
fn on_this_machine(authority: &str) -> bool {
    let (host, port) = match authority.strip_prefix('[') {
        Some(v6) => match v6.split_once(']') {
            Some((h, after)) => (h, after.strip_prefix(':')),
            None => return false,
        },
        None => match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        },
    };
    let port_ok = port.is_none_or(|p| p.parse::<u16>().is_ok());
    let host_ok = host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    port_ok && host_ok
}

/// Where the gist calls go for a run whose GitHub site is `site`: a run the sign-in may not take to github.com reaches
/// only this machine here too (one rule for both, [`crate::github_app::Site`]).
fn gh_base(site: &crate::github_app::Site, over: Option<&str>) -> Result<String, String> {
    api_base_in(!site.reaches_github(), over)
}

/// A call anyone may make with no sign-in: reading a person's public gists.
fn public_read(method: &str, path: &str) -> bool {
    method == "GET" && (path.starts_with("/users/") || path.starts_with("/gists/"))
}

/// The curl config for one call to [`API`]: the address, method, headers and body.
pub fn curl_config(
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> Result<String, String> {
    config_at(API, method, path, token, body)
}

/// [`curl_config`] at `base`. An empty `token` is a public read, with no sign-in; DELETE removes one gist and nothing
/// else (turning off "Friends can find me by my GitHub name").
pub fn config_at(
    base: &str,
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> Result<String, String> {
    config_at_with_if_match(base, method, path, token, body, None)
}

/// [`config_at`] with an optional `If-Match` precondition header for optimistic concurrency on gist writes.
pub fn config_at_with_if_match(
    base: &str,
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
    if_match: Option<&str>,
) -> Result<String, String> {
    let delete = method == "DELETE" && path.starts_with("/gists/");
    if !(matches!(method, "GET" | "POST" | "PATCH") || delete) || !path.starts_with('/') {
        return Err("not a GitHub API call".into());
    }
    let anonymous = token.is_empty() && public_read(method, path);
    if !anonymous
        && (token.is_empty()
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    {
        return Err(SIGNED_OUT.into());
    }
    let mut c = format!(
        "url = \"{}\"\nrequest = \"{method}\"\n",
        quoted(&format!("{base}{path}"))?
    );
    let auth = format!("Authorization: Bearer {token}");
    let mut headers = vec![
        "Accept: application/vnd.github+json",
        "X-GitHub-Api-Version: 2022-11-28",
        "User-Agent: sequence-nova",
    ];
    if !anonymous {
        headers.push(auth.as_str());
    }
    for h in headers {
        c += &format!("header = \"{}\"\n", quoted(h)?);
    }
    if let Some(etag) = if_match.map(str::trim).filter(|e| !e.is_empty()) {
        c += &format!("header = \"{}\"\n", quoted(&format!("If-Match: {etag}"))?);
    }
    if let Some(b) = body {
        c += "header = \"Content-Type: application/json\"\n";
        c += &format!("data-binary = \"{}\"\n", quoted(&b.to_string())?);
    }
    Ok(c)
}

/// Split curl `-i` output into `(etag, body)`, skipping any intermediate `100 Continue` or proxy header blocks.
fn split_http_response(raw: &str) -> (Option<String>, String) {
    let mut rest = raw;
    let mut etag = None;
    loop {
        if !rest.starts_with("HTTP/") {
            break;
        }
        let Some((sep_idx, sep_len)) = rest
            .find("\r\n\r\n")
            .map(|i| (i, 4))
            .or_else(|| rest.find("\n\n").map(|i| (i, 2)))
        else {
            break;
        };
        let headers = &rest[..sep_idx];
        etag = headers.lines().find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("etag")
                .then(|| v.trim().to_string())
                .filter(|v| !v.is_empty())
        });
        rest = &rest[sep_idx + sep_len..];
    }
    (etag, rest.to_string())
}

impl GhApi for CurlGh {
    fn call(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: Option<&Value>,
    ) -> Result<(u16, String), String> {
        self.call_with_etag(method, path, token, body, None)
            .map(|(code, body, _)| (code, body))
    }

    fn call_with_etag(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: Option<&Value>,
        if_match: Option<&str>,
    ) -> Result<(u16, String, Option<String>), String> {
        use std::io::{Read, Write};
        use std::process::Stdio;
        let base = gh_base(
            &crate::github_app::Site::here(),
            std::env::var(API_VAR).ok().as_deref(),
        )?;
        let config = config_at_with_if_match(&base, method, path, token, body, if_match)?;
        let mut c = curl_command()?;
        c.args([
            "-sS",
            "-i",
            "--max-time",
            "15",
            "-w",
            "\n%{http_code}",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        let mut child = c
            .spawn()
            .map_err(|e| format!("could not start curl: {e}"))?;
        if let Some(mut i) = child.stdin.take() {
            let _ = i.write_all(config.as_bytes());
        }
        let mut out = Vec::new();
        if let Some(o) = child.stdout.take() {
            let _ = o.take(1024 * 1024 + 8).read_to_end(&mut out);
        }
        let _ = child.wait();
        let cut = out.iter().rposition(|&b| b == b'\n').unwrap_or(0);
        let code: u16 = String::from_utf8_lossy(&out[cut.min(out.len())..])
            .trim()
            .parse()
            .unwrap_or(0);
        out.truncate(cut);
        if code == 0 {
            return Err("GitHub did not answer".into());
        }
        let raw = String::from_utf8_lossy(&out);
        let (etag, body) = split_http_response(&raw);
        Ok((code, body, etag))
    }
}

/// Who the token signs in as: the login, and the name and picture the person gave GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GhUser {
    pub login: String,
    pub id: u64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

pub(super) fn ok_json<T: for<'de> Deserialize<'de>>(
    r: Result<(u16, String), String>,
) -> Result<T, String> {
    match r? {
        (200 | 201, body) => serde_json::from_str(&body)
            .map_err(|_| "GitHub answered something Nova could not read.".to_string()),
        (401, _) => Err(SIGNED_OUT.into()),
        (403 | 404, _) => Err(NO_GISTS.into()),
        (code, _) => Err(format!("GitHub answered {code}.")),
    }
}

/// `GET /user`: the account the token signs in as.
pub fn whoami(api: &dyn GhApi, token: &str) -> Result<GhUser, String> {
    match api.call("GET", "/user", token, None)? {
        (200, body) => serde_json::from_str(&body)
            .map_err(|_| "GitHub answered something Nova could not read.".to_string()),
        (401, _) => Err(SIGNED_OUT.into()),
        (code, _) => Err(format!("GitHub answered {code}.")),
    }
}

/// The account's list as read, the gist it lives in (`None`: not made yet), and its last `ETag` for `If-Match`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Remote {
    pub gist: Option<String>,
    pub board: Board,
    pub etag: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct GistFile {
    #[serde(default)]
    pub(super) content: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Gist {
    pub(super) id: String,
    /// When GitHub made it: the same for every computer, wherever a list read puts the gist.
    #[serde(default)]
    pub(super) created_at: String,
    #[serde(default)]
    pub(super) public: bool,
    #[serde(default)]
    pub(super) files: std::collections::BTreeMap<String, GistFile>,
}

pub(super) fn gist_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A list that is on the account but does not read: the round ends there, since writing over it would lose what it
/// holds (a removal among it).
pub const UNREADABLE: &str = "GitHub handed back a device list Nova could not read.";

/// The account's lists, its secret gists holding [`GIST_FILE`], as GitHub lists them (the newest first): the first is
/// the one every computer reads, as every version of the app has.
fn lists(api: &dyn GhApi, token: &str) -> Result<Vec<Gist>, String> {
    let gists: Vec<Gist> = ok_json(api.call("GET", "/gists?per_page=100", token, None))?;
    let list = |g: &Gist| !g.public && gist_id_ok(&g.id) && g.files.contains_key(GIST_FILE);
    Ok(gists.into_iter().filter(list).collect())
}

/// Reads the account's list: its secret gist holding [`GIST_FILE`] ([`lists`]), or an empty list when there is none
/// yet; one that is there but does not read is [`UNREADABLE`].
pub fn fetch(api: &dyn GhApi, token: &str) -> Result<Remote, String> {
    let Some(found) = lists(api, token)?.into_iter().next() else {
        return Ok(Remote::default());
    };
    let path = format!("/gists/{}", found.id);
    let (code, body, etag) = api.call_with_etag("GET", &path, token, None, None)?;
    let full: Gist = ok_json(Ok((code, body)))?;
    let board = (full.files.get(GIST_FILE))
        .and_then(|f| f.content.as_deref())
        .and_then(|c| serde_json::from_str::<Board>(c).ok())
        .ok_or(UNREADABLE)?
        .clean();
    Ok(Remote {
        gist: Some(found.id),
        board,
        etag,
    })
}

/// Writes the list back: into its gist, or a new secret gist the first time. `false` when another computer wrote
/// concurrently (HTTP 412 `If-Match` mismatch) or made a list at the same time and its list is the one read: the gist
/// made here is taken back, and `remote` names that list so the caller re-reads and retries.
pub fn store(api: &dyn GhApi, token: &str, remote: &mut Remote) -> Result<bool, String> {
    let content = serde_json::to_string_pretty(&remote.board).map_err(|e| e.to_string())?;
    let files = json!({ GIST_FILE: { "content": content } });
    match &remote.gist {
        Some(id) => {
            let body = json!({ "files": files });
            let (code, resp, etag) = api.call_with_etag(
                "PATCH",
                &format!("/gists/{id}"),
                token,
                Some(&body),
                remote.etag.as_deref(),
            )?;
            if code == 412 {
                return Ok(false);
            }
            let _: Value = ok_json(Ok((code, resp)))?;
            remote.etag = etag;
        }
        None => {
            let body = json!({ "description": GIST_DESCRIPTION, "public": false, "files": files });
            let (code, resp, etag) =
                api.call_with_etag("POST", "/gists", token, Some(&body), None)?;
            let made: Gist = ok_json(Ok((code, resp)))?;
            if !gist_id_ok(&made.id) {
                return Err("GitHub answered something Nova could not read.".into());
            }
            // Two computers that found no list each made one. The one GitHub made first is taken back by the computer
            // that made it, ranked by when GitHub made each (then id), never by list order, which each computer may
            // read differently: two that see both never both take theirs back. One that sees neither keeps its own
            // until the next read finds the newest.
            let rank = |g: &Gist| (g.created_at.clone(), g.id.clone());
            let newer = (lists(api, token)?.into_iter())
                .filter(|g| g.id != made.id && rank(g) > rank(&made))
                .max_by_key(rank);
            if let Some(newer) = newer {
                let _ = api.call("DELETE", &format!("/gists/{}", made.id), token, None);
                remote.gist = Some(newer.id);
                remote.etag = None;
                return Ok(false);
            }
            remote.gist = Some(made.id);
            remote.etag = etag;
        }
    }
    Ok(true)
}

/// The person removed `key` (here, or on another of their computers: the circle carries the removal to every member and
/// keeps it in each one's store; this computer also keeps its own removals, which outlive a circle started again) and
/// it is not linked now. The account never links it again on its own; a link the person makes by hand in Devices
/// brings it back, and a removal of that link holds again. A removal made here holds while a circle says the computer
/// is in it (one that never heard of the removal may), until the person says yes to it: here, which links it, or on
/// another computer, which answers the removal on the account's list.
fn removed(m: &Machine, key: &KeyId) -> bool {
    let circle = (m.social.circle()).is_some_and(|c| c.was_removed(key));
    m.removed_here(key) || (circle && !m.is_linked(&key.to_hex()))
}

/// This computer has its own link with `key` (hex): the link's chat, where its turns run. A member of the circle it
/// has not linked with itself is linked by the circle's word only.
fn direct(m: &Machine, key: &str) -> bool {
    KeyId::from_hex(key).is_some_and(|k| m.social.devices().iter().any(|d| d.key == k))
}

/// Where a computer keeps the removals it wrote on the account's list: each removed key (hex), the time it first wrote
/// it (a removal written again after another computer's write lost it is the same removal), the circle it removed it
/// from and what that took out ([`RemovalLine::adds`]).
const REMOVALS: &str = "account_removals";

/// What this computer keeps under `key`, empty while nothing is. One that does not read (a newer version's, or damaged)
/// is set aside under `<key>.unread`, kept and never deleted, the store's error says so once, and the step goes on from
/// empty. An error only when even that fails (one is set aside there already): the caller then writes nothing.
pub(crate) fn kept<T: serde::de::DeserializeOwned + Default>(m: &mut Machine, key: &str) -> R<T> {
    let why = match m.db.get(key) {
        Ok(v) => return Ok(v.unwrap_or_default()),
        Err(why) => why,
    };
    match m.db.write(|t| t.set_aside(key)) {
        Ok(()) => {
            m.note_error(format!("{why}; it is kept as {key}.unread"));
            Ok(T::default())
        }
        Err(_) => {
            m.note_error(why.clone());
            Err(why)
        }
    }
}

/// The removals this computer keeps. One list that does not read stops every step that weighs removals: reading it as
/// empty would forget a removed computer.
fn removals(m: &mut Machine) -> R<Vec<Written>> {
    let got = m.db.get(REMOVALS);
    if let Err(why) = &got {
        m.note_error(why.clone());
    }
    Ok(got?.unwrap_or_default())
}

/// The person linked these keys (hex) here again: the removals of them this computer kept are over, so one made again,
/// even before the next read of the list, is a new line whatever the clock or the circle says.
pub(crate) fn forget_removals(m: &mut Machine, keys: &[KeyId]) {
    let Ok(was) = removals(m) else {
        return;
    };
    let left: Vec<Written> = (was.iter())
        .filter(|w| !keys.iter().any(|k| k.to_hex() == w.0))
        .cloned()
        .collect();
    if left != was {
        let _ = m.save(REMOVALS, &left);
    }
}

/// Where a removed computer keeps each removal of it it heard in the circle: the remover (hex) and what it took out of
/// this computer's membership. The line that removal writes on the account's list carries the same, whenever it is
/// written and read, so it is behind a yes that links this computer again; a removal made after that yes took out
/// what the yes added, never the same.
const HEARD: &str = "account_heard";

/// `by` removed this computer, and the circle said so: `took` is what it took out. Nothing when it names nothing (a
/// line with no entries is never matched by them).
pub(crate) fn note_heard(m: &mut Machine, by: KeyId, took: Vec<String>) {
    if took.is_empty() || took.len() > MAX_ADDS {
        return;
    }
    let Ok(mut heard) = kept::<Vec<(String, Vec<String>)>>(m, HEARD) else {
        return;
    };
    let it = (by.to_hex(), took);
    if !heard.contains(&it) {
        heard.push(it);
        let over = heard.len().saturating_sub(MAX_REMOVALS);
        heard.drain(..over);
        let _ = m.save(HEARD, &heard);
    }
}

/// Where a computer keeps the keys (hex) its person said yes to, each with the circle entries that made it a member
/// here right after the yes and the lines of its removals this computer had read on the account's list before the yes:
/// every read of the list answers the removals of the key those entries outlive, and those lines.
const YES: &str = "account_yes";

/// Where a computer keeps the removal lines on the account's list as it last read it: a yes said here before its next
/// read comes after each of them.
const LISTED: &str = "account_listed";

/// A removal line as written: the key (hex), the remover (hex), its time and what it took out. Two computers' times
/// are never compared: a removal made again is a new stamp ([`keep_removals`]).
type Stamp = (String, String, i64, Vec<String>);

fn stamp(r: &RemovalLine) -> Stamp {
    (r.key.clone(), r.by.clone(), r.at, r.adds.clone())
}

/// One yes kept here: the key (hex), the circle entries that made it a member here right after the yes, and the lines
/// of its removals read on the list before the yes.
type Yes = (String, Vec<String>, Vec<Stamp>);

/// Where a removed computer keeps the lines for its own key (remover, time, adds) it read on the account's list while it
/// was out, before its person asked again, or acted on: once its person's yes links it again they are behind it.
const SEEN_OUT: &str = "account_seen_out";

/// An ask to link again that waits is over once the computer it was made on left a newer code for this one (`newer`:
/// the person there said no, or the code's life ended) or a code's life passed since it was made, by this computer's
/// own clock, unless a yes from there waits here: then it is out again, where its person can ask again. The pump asks
/// with no list read (signed out too), so the code's life ends it all the same.
pub(crate) fn end_ask(m: &mut Machine, newer: impl Fn(&str, &str) -> bool, now: i64) -> R<()> {
    if m.rejoin() != Some(Rejoin::Asked) {
        return Ok(());
    }
    let ask: Option<(String, String, i64)> = kept(m, ASKED)?;
    let yes = m.device_list().confirm;
    let over = ask.is_none_or(|(from, code, at)| {
        let life = now - at >= seq_peer::codes::DEVICE_TTL_MS;
        (newer(&from, &code) || life) && !yes.iter().any(|c| c.request == from)
    });
    match over {
        true => m.set_rejoin(Rejoin::Out),
        false => Ok(()),
    }
}

/// When the ask `end_ask` waits on ends by the code's life alone, in Unix ms (`None` while no ask waits or the
/// state is not `Asked`). The pump's deadline read cannot run `kept` (it may write), so it reads the raw value:
/// one that does not parse simply gives no deadline, and `end_ask` still ends it on the next pass for any reason.
/// `None` too once that life has passed at `now`: only a held yes keeps such an ask, and the hold's own end is its
/// deadline; a past one here would wake the pump with nothing to do.
pub(crate) fn rejoin_deadline(m: &Machine, now: i64) -> Option<i64> {
    if m.rejoin() != Some(Rejoin::Asked) {
        return None;
    }
    let ask: Option<(String, String, i64)> = m.db.get(ASKED).ok().flatten();
    ask.map(|(_, _, at)| at + seq_peer::codes::DEVICE_TTL_MS)
        .filter(|end| *end > now)
}

/// Where a computer asking to link again keeps the code it asked on (the hex key of the computer that left it, the code,
/// and when it asked by its own clock): its ask is held there until that computer leaves it a newer code or the code's
/// life has passed.
const ASKED: &str = "account_asked";

/// The person here said no to an ask on this code: it is over, so the computer it was left for gets a fresh one and
/// can ask again at once (it never uses a code twice).
fn refused_here(m: &Machine, code: &str) -> bool {
    (Code::parse(code).ok())
        .and_then(|c| m.book.code_at(&c.rendezvous_key()))
        .is_some_and(|o| matches!(o.state, CodeState::Declined { .. }))
}

/// The person said yes here to `key` linking as one of their computers (a device code's ask, or a held yes): the
/// circle entries that make it a member here now are kept, with its removal lines this computer last read on the
/// account's list, and each read of the list answers the removals of it those entries outlive and those lines
/// ([`answers`]). The callers note only a yes said while this computer was not out (asked before the yes linked
/// anything, which ends that state): a removed computer's yes answers nothing, then or once it is back in.
pub(crate) fn note_yes(m: &mut Machine, key: KeyId) {
    let adds = (m.social.circle()).map_or(vec![], |c| c.adds_of(&key));
    let Ok(listed) = kept::<Vec<Stamp>>(m, LISTED) else {
        return;
    };
    let read: Vec<Stamp> = listed.into_iter().filter(|s| s.0 == key.to_hex()).collect();
    if adds.is_empty() && read.is_empty() {
        return;
    }
    let Ok(mut keys) = kept::<Vec<Yes>>(m, YES) else {
        return;
    };
    keys.retain(|(x, ..)| *x != key.to_hex());
    keys.push((key.to_hex(), adds, read));
    let over = keys.len().saturating_sub(MAX_REMOVALS);
    keys.drain(..over);
    let _ = m.save(YES, &keys);
}

/// A yes kept here answers removal `r`: this computer read `r` on the list before the yes, or `r` is of this circle (it
/// names entries this circle holds) and an entry the yes made its key a member by still counts here and is not one `r`
/// took out (the yes came after `r`, or beside it, and the circle keeps the computer in). A line it never read and that
/// names no entry of its circle is one it cannot place: never.
fn answers(c: Option<&seq_peer::circle::Circle>, yes: &[Yes], r: &RemovalLine) -> bool {
    let Some(key) = KeyId::from_hex(&r.key) else {
        return false;
    };
    let mine = || yes.iter().filter(|(k, ..)| *k == r.key);
    let read = mine().any(|(.., read)| read.contains(&stamp(r)));
    read || c.is_some_and(|c| {
        let counts = c.adds_of(&key);
        let mut made = mine().flat_map(|(_, a, _)| a);
        r.adds.iter().any(|h| c.holds(h)) && made.any(|a| counts.contains(a) && !r.adds.contains(a))
    })
}

/// One removal this computer wrote on the account's list: the key (hex), when it first wrote it, the circle it removed
/// it from, and what that took out ([`RemovalLine::adds`]).
type Written = (String, i64, Option<String>, Vec<String>);

/// This computer's part in the account's list of removals, before it reads the list for anything else. The keys its
/// person said yes to answer the removals of them made before the yes ([`answers`]), unless this computer is out
/// itself. Each removal it holds is written, the same each time, until it is answered there or the circle it was
/// removed from has the computer again (which only a yes does); then it lets the removal go and takes the line off, as
/// it does its own line for a removal it holds no more (the person linked that computer here again). A removal made
/// again after a link by hand is a new one (it took out a new add), whether or not the list was read between. The
/// newest it holds go first while the list has room; one past [`MAX_REMOVALS`] lines is held here (and in the circle)
/// alone, so the list comes to rest.
fn keep_removals(m: &mut Machine, board: &mut Board, now: i64) -> R<bool> {
    let mut changed = false;
    let me = m.key().to_hex();
    // Out, it answers nothing and writes no removal: its own word counts again once a yes lets it back in.
    if m.rejoin().is_some() || (board.removed.iter()).any(|r| r.key == me && !r.yes) {
        return Ok(false);
    }
    let yes: Vec<Yes> = kept(m, YES)?;
    let was = removals(m)?;
    let circle = m.social.circle();
    for r in board.removed.iter_mut().filter(|r| !r.yes) {
        if answers(circle, &yes, r) {
            r.yes = true;
            changed = true;
        }
    }
    let held: Vec<String> = m.removed_keys().iter().map(|k| k.to_hex()).collect();
    let id = circle.map(|c| c.id().to_string());
    let taken = |k: &str| {
        let adds =
            (circle.zip(KeyId::from_hex(k))).map_or(vec![], |(c, k)| c.taken_by(&m.key(), &k));
        Some(adds)
            .filter(|a| a.len() <= MAX_ADDS)
            .unwrap_or_default()
    };
    // The same removal while this circle names no other removal of it by this computer: one made again (after a link
    // by hand, here or in a circle taken since) took out other entries, so it is a new line no earlier yes answers.
    let same_one = |w: &&Written| {
        let now = taken(&w.0);
        held.contains(&w.0) && (now.is_empty() || now == w.3)
    };
    let mut mine: Vec<Written> = was.iter().filter(same_one).cloned().collect();
    for k in &held {
        if !mine.iter().any(|(x, ..)| x == k) {
            mine.push((k.clone(), now, id.clone(), taken(k)));
        }
    }
    let line = |w: &Written| RemovalLine {
        key: w.0.clone(),
        by: me.clone(),
        at: w.1,
        adds: w.3.clone(),
        yes: false,
    };
    let same = |a: &RemovalLine, r: &RemovalLine| {
        (&a.key, &a.by, a.at, &a.adds) == (&r.key, &r.by, r.at, &r.adds)
    };
    let back = |(k, _, from, _): &Written| {
        circle.is_some_and(|c| Some(c.id()) == from.as_deref())
            && KeyId::from_hex(k).is_some_and(|k| circle.is_some_and(|c| c.is_member(&k)))
    };
    let mut took = vec![];
    for w in mine.iter().rev() {
        match board.removed.iter().find(|r| same(r, &line(w))) {
            Some(r) if r.yes => took.push(w.0.clone()),
            _ if back(w) => took.push(w.0.clone()),
            Some(_) => {}
            None if board.removed.len() < MAX_REMOVALS => {
                board.removed.push(line(w));
                changed = true;
            }
            None => {}
        }
    }
    mine.retain(|(k, ..)| !took.contains(k));
    let n = board.removed.len();
    (board.removed).retain(|r| r.by != me || mine.iter().any(|w| same(r, &line(w))));
    changed |= board.removed.len() != n;
    if mine != was {
        m.save(REMOVALS, &mine)?;
    }
    for k in took.iter().filter_map(|k| KeyId::from_hex(k)) {
        m.let_removal_go(&k)?;
    }
    Ok(changed)
}

/// Where a computer keeps the computers that joined its person's devices (linked here by the account, or heard of in
/// the circle as added on another computer) that its person has not been told of yet.
const JOINED: &str = "account_joined";

/// Where a computer keeps that its launch started it linking by the person's GitHub account and the person has not
/// read the notice that says so ([`Machine::acknowledge_by_account`]).
pub(crate) const ACCOUNT_START: &str = "account_start";

/// Where a computer keeps the Nova Connect host its linked computers' lines name ([`connect_found`]).
pub(crate) const CONNECT_FOUND: &str = "account_connect_found";

/// The host of the Nova Connect another of the person's linked computers uses, as the account's list last said: what
/// `account_url` offers while this computer has none set. Only ever offered: the person says yes, and the app checks
/// the host answers as Nova Connect, before anything is saved.
pub fn connect_found(m: &mut Machine) -> Option<String> {
    kept::<Option<String>>(m, CONNECT_FOUND).ok().flatten()
}

/// Whether this computer's launch started it linking by the account and the person has not read that notice yet. One
/// kept that does not read is set aside and the notice is said once more, until the person reads it.
pub fn account_start_unread(m: &mut Machine) -> bool {
    if m.db.get::<bool>(ACCOUNT_START).is_err() && kept::<bool>(m, ACCOUNT_START).is_ok() {
        let _ = m.save(ACCOUNT_START, &true);
    }
    (m.db.get::<bool>(ACCOUNT_START)).map_or(true, |v| v.unwrap_or(false))
}

/// A computer that joined the person's devices, not yet told: the app says so once, with Remove.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Joined {
    pub key: String,
    pub name: String,
    /// This computer linked it through the person's GitHub account itself. One heard of in the circle may have come
    /// by a code typed on another computer, so only these say the account.
    pub account: bool,
}

fn untold(m: &mut Machine) -> R<Vec<KeyId>> {
    kept(m, JOINED)
}

/// A computer removed before its person was told is not kept: it may link again later by a typed code.
fn prune_joined(m: &mut Machine) -> R<()> {
    let keys = untold(m)?;
    let kept: Vec<KeyId> = (keys.iter().copied())
        .filter(|k| m.is_linked(&k.to_hex()))
        .collect();
    if kept.len() != keys.len() {
        let _ = m.save(JOINED, &kept);
    }
    Ok(())
}

/// `key` joined: the account linked it here, or another computer added it to the circle. Kept until the person is
/// told.
pub(crate) fn note_joined(m: &mut Machine, key: KeyId) {
    let Ok(mut keys) = untold(m) else {
        return;
    };
    if !keys.contains(&key) {
        keys.push(key);
        let _ = m.save(JOINED, &keys);
        m.emit("devices://changed", json!({}));
    }
}

/// What this computer says once of another that joined the person's devices, in the app's notice and at a server's
/// terminal: through the GitHub account only when this computer linked it by the account itself (`account`). One heard
/// of in the circle may have come by a code typed on another computer.
pub fn joined_words(name: &str, account: bool) -> String {
    match account {
        true => format!("{name} linked through your GitHub account"),
        false => format!("{name} joined your devices"),
    }
}

/// The computers that joined that the person has not been told of, while they stay linked.
pub fn joined(m: &Machine) -> Vec<Joined> {
    let rows = m.device_list().devices;
    // Read only to tell the person: the linker's next step sets aside one that does not read.
    let keys: R<Option<Vec<KeyId>>> = m.db.get(JOINED);
    (keys.unwrap_or_default().unwrap_or_default().iter())
        .filter_map(|k| rows.iter().find(|d| !d.this && d.key == k.to_hex()))
        .map(|d| Joined {
            key: d.key.clone(),
            name: d.name.clone(),
            account: d.account,
        })
        .collect()
}

/// The person was told that `key` joined: it is not said again.
pub fn joined_seen(m: &mut Machine, key: &str) -> R<()> {
    let mut keys = untold(m)?;
    keys.retain(|k| k.to_hex() != key);
    m.save(JOINED, &keys)
}

impl crate::Api {
    /// The computers that joined the person's devices that the person has not been told of yet.
    pub fn devices_joined(&self) -> Vec<Joined> {
        (self.peers())
            .and_then(|p| p.with_quiet(|m| Ok(joined(m))))
            .unwrap_or_default()
    }

    /// The person was told that the computer `key` joined.
    pub fn devices_joined_seen(&self, key: String) -> R<()> {
        self.peers()?.with(|m| joined_seen(m, &key))
    }

    /// Whether this computer's launch started it linking by the account and the person has not read that notice yet.
    pub fn devices_account_start(&self) -> bool {
        (self.peers())
            .and_then(|p| p.with_quiet(|m| Ok(account_start_unread(m))))
            .unwrap_or(false)
    }

    /// The person read the notice that this computer now links by the account.
    pub fn devices_account_start_seen(&self) -> R<()> {
        self.peers()?.with(|m| m.save(ACCOUNT_START, &false))
    }
}

/// A redeem on its way: the code, the listed computer that left it, and whether this is the join (else the preview).
struct Pending {
    code: String,
    from: KeyId,
    join: bool,
    ticket: RedeemTicket,
    started: i64,
}

/// This computer's side of linking by account, kept between rounds.
#[derive(Default)]
pub struct Linker {
    redeem: Option<Pending>,
    /// Codes this computer has used (or found not to be what the list said): never redeemed twice.
    used: HashSet<String>,
    /// A yes waits for a list read in its own round: the next round reads the list first.
    reread: bool,
    /// This computer's asks on another's code that wait for that one's yes, until the code's life ends: it leaves no
    /// code of its own for that computer meanwhile.
    asked: HashMap<KeyId, i64>,
    /// The host of the Nova Connect this computer uses ([`crate::account::connect_host`]), put on its line each round.
    pub connect: Option<String>,
}

impl Linker {
    /// One round on the machine with the account's `board` as read: lists this computer, says the yeses for listed
    /// computers, leaves codes for listed computers this one hosts and redeems the codes left for it. `true` when the
    /// board changed and should be written back.
    pub fn step(&mut self, m: &mut Machine, board: &mut Board, now: i64) -> R<bool> {
        self.step_read(m, board, true, now)
    }

    /// [`Linker::step`] on a list read in this round (`fresh`) or kept from an earlier one. On a kept one it says no yes,
    /// takes none and leaves no code, and [`Looper::pass`] does not write it: another computer's line, or a removal, may
    /// have changed since it was read.
    fn step_read(&mut self, m: &mut Machine, board: &mut Board, fresh: bool, now: i64) -> R<bool> {
        prune_joined(m)?;
        if fresh {
            let listed: Vec<Stamp> = board.removed.iter().map(stamp).collect();
            if kept::<Option<Vec<Stamp>>>(m, LISTED)? != Some(listed.clone()) {
                m.save(LISTED, &listed)?;
            }
        }
        let me = m.key();
        let me_hex = me.to_hex();
        let mut changed = keep_removals(m, board, now)?;
        // Removed by another computer while it was off, or in a circle that started after: the list says so, unless a
        // yes linked it again since. A line it read while it was out, before its person asked again (or acted on), or
        // of a removal it heard in the circle ([`HEARD`]), is behind it once it links again. A removal of its circle
        // took out the entries that make it a member, or it is behind them: a yes added it again since. No clock is
        // weighed: the times are two computers'.
        type Seen = (String, i64, Vec<String>);
        let mut seen: Vec<Seen> = kept(m, SEEN_OUT)?;
        let saw = |r: &RemovalLine| (r.by.clone(), r.at, r.adds.clone());
        let own: Vec<RemovalLine> = (board.removed.iter())
            .filter(|r| r.key == me_hex)
            .cloned()
            .collect();
        let (new, act): (Vec<Seen>, _) = if m.rejoin().is_some() {
            // Only while it is out, before its person asks again: a line read then was there before any yes to the
            // ask. One read while the ask waits may be of a removal made after the yes, before this computer took it.
            let out = m.rejoin() == Some(Rejoin::Out);
            let new = own.iter().map(saw).filter(|x| out && !seen.contains(x));
            (new.collect(), None)
        } else {
            let heard: Vec<(String, Vec<String>)> = kept(m, HEARD)?;
            let circle = m.social.circle();
            let counts = circle.map_or(vec![], |c| c.adds_of(&me));
            let behind = |r: &RemovalLine| {
                let ours = circle.is_some_and(|c| r.adds.iter().any(|h| c.holds(h)));
                let since = !counts.is_empty() && !r.adds.iter().any(|h| counts.contains(h));
                let was_heard = heard.contains(&(r.by.clone(), r.adds.clone()));
                seen.contains(&saw(r)) || was_heard || (ours && since)
            };
            // Nothing from a list kept from an earlier read: an answer may be on it since.
            let act = (own.into_iter()).find(|r| fresh && !r.yes && !behind(r));
            (act.iter().map(saw).collect(), act)
        };
        if !new.is_empty() {
            seen.extend(new);
            let over = seen.len().saturating_sub(MAX_REMOVALS);
            seen.drain(..over);
            m.save(SEEN_OUT, &seen)?;
        }
        if let Some(r) = act {
            let by = KeyId::from_hex(&r.by).ok_or("not a key")?;
            let row = (m.device_list().devices.into_iter()).find(|d| d.key == r.by);
            let line = (board.devices.iter()).find(|e| e.key == r.by);
            let name = (row.map(|d| d.name))
                .or(line.map(|e| e.name.clone()))
                .unwrap_or_else(|| by.short());
            m.removed_on_the_list(by, name)?;
        }
        let linked = m.social.devices().len();
        let name = m.device_name();
        let relay = m.net.relay().filter(|r| relay_ok(r));
        let connect = self.connect.clone().filter(|h| connect_ok(h));
        // Removed by another computer, this one links by the account no more until the person at it asks again; then
        // its line says so until it links, it only uses a code, and once that ask is made it only takes the yes.
        if fresh {
            let newer = |from: &str, code: &str| {
                (board.invites.iter()).any(|i| i.from == from && i.to == me_hex && i.code != code)
            };
            end_ask(m, newer, now)?;
        }
        let state = m.rejoin();
        let again = matches!(state, Some(Rejoin::Asking | Rejoin::Asked));
        // The round its line first says so, it uses no code: the line goes out before any ask on it.
        let said = (board.devices.iter()).any(|e| e.key == me_hex && e.again);
        // Removed, here or on another computer by the list: no code for it, none of its codes used, no yes for its ask
        // or to it without the person.
        let listed_out: Vec<String> = (board.removed.iter())
            .filter(|r| !r.yes)
            .map(|r| r.key.clone())
            .collect();
        let out = |m: &Machine, k: &KeyId| removed(m, k) || listed_out.contains(&k.to_hex());
        // "Friends can find me by my GitHub name" is the person's: the newer choice wins on every computer (a tie
        // goes to off).
        let here = m.github_findable()?;
        match board.findable {
            Some(f) if f == here => {}
            Some(f) if (f.at, !f.on) > (here.at, !here.on) => m.set_github_findable(f)?,
            _ => {
                board.findable = Some(here);
                changed = true;
            }
        }
        match board.devices.iter_mut().find(|e| e.key == me_hex) {
            Some(e)
                if e.name == name
                    && e.linked == linked
                    && e.relay == relay
                    && e.connect == connect
                    && e.again == again
                    && now - e.at < REFRESH_MS => {}
            Some(e) => {
                (e.name, e.linked, e.at, e.relay, e.again) = (name, linked, now, relay, again);
                e.connect = connect;
                changed = true;
            }
            None => {
                board.devices.push(Entry {
                    key: me_hex.clone(),
                    name,
                    linked,
                    at: now,
                    relay,
                    connect,
                    again,
                });
                changed = true;
            }
        }
        // The Nova Connect a linked computer of the person's uses (the newest line's), for this one to offer while it
        // has none: never one from a computer this one has not linked, or one the person removed.
        if fresh {
            let found = (board.devices.iter())
                .filter(|e| e.key != me_hex && e.connect.is_some() && m.is_linked(&e.key))
                .filter(|e| KeyId::from_hex(&e.key).is_some_and(|k| !out(m, &k)))
                .max_by_key(|e| e.at)
                .and_then(|e| e.connect.clone());
            if kept::<Option<String>>(m, CONNECT_FOUND)? != found {
                m.save(CONNECT_FOUND, &found)?;
            }
        }
        let listed = board.listed(&me);
        // A linked computer this one knows no relay for (a link made before linked computers kept each other's address,
        // both restarted since) or an old one: its line says where it listens, and the network dials it there.
        for e in &board.devices {
            let (Some(key), Some(relay)) = (KeyId::from_hex(&e.key), e.relay.clone()) else {
                continue;
            };
            if key == me || !m.is_linked(&e.key) {
                continue;
            }
            let known = m.dev.addrs.get(&key);
            if known.and_then(|a| a.relay.as_deref()) != Some(relay.as_str()) {
                let direct = known.map(|a| a.direct.clone()).unwrap_or_default();
                let relay = Some(relay);
                m.learn_addr(key, seq_peer::transport::PeerAddr { relay, direct });
            }
        }
        // The maker's yes for a listed computer's ask on a device code (one removed or blocked here before still
        // waits for its person, as `was_removed` says, and so does one whose line says another computer removed it,
        // which a computer whose circle started after the removal does not know). A yes the machine refuses stays for
        // the person to answer.
        let again_of = |to: &str| (board.devices.iter()).any(|e| e.key == to && e.again);
        let asks: Vec<(String, KeyId)> = (m.book.pending().iter())
            .filter(|_| state.is_none())
            .filter(|r| matches!(r.target, Some(Target::Device { .. })))
            .filter(|r| !r.was_removed && !out(m, &r.key) && listed.contains(&r.key))
            .filter(|r| !again_of(&r.key.to_hex()))
            .map(|r| (r.id.clone(), r.key))
            .collect();
        self.reread = !fresh && !asks.is_empty();
        let asks = asks.into_iter().filter(|_| fresh);
        for (id, key) in asks {
            if m.approve_join_as(&id, true, None, now).is_ok() {
                m.mark_account_link(key);
                note_joined(m, key);
            }
        }
        // The joiner's yes for the listed computer whose yes it holds. One asking to link again takes the yes its
        // person's ask was given there.
        let held: Vec<KeyId> = (m.device_list().confirm.iter())
            .filter(|_| state != Some(Rejoin::Out))
            .filter_map(|c| KeyId::from_hex(&c.request))
            .filter(|k| listed.contains(k) && !out(m, k) && !again_of(&k.to_hex()))
            .collect();
        self.reread |= !fresh && !held.is_empty();
        for key in held.into_iter().filter(|_| fresh) {
            if m.confirm_pairing(&key.to_hex(), true, now).is_ok() {
                m.mark_account_link(key);
                note_joined(m, key);
            }
        }
        // A code for each listed computer this one has no link of its own with yet (one it knows only through the
        // circle, a server admitted it while this one was off, has none), left by the side that hosts the link: the
        // one with more devices linked, else the lower key. A removed computer whose person asked to link again is left
        // a code by every one that knows the removal, and its ask waits for the person's yes there. None while this
        // computer's own ask on that computer's code is under way or waits: the other's line can be older than its
        // links, and a pair with a code each way said yes twice and kept a number to compare on both rows.
        let mine = (board.devices.iter())
            .find(|e| e.key == me_hex)
            .filter(|_| state.is_none())
            .cloned();
        self.asked
            .retain(|k, until| *until > now && !direct(m, &k.to_hex()));
        // None on a list kept from an earlier read: it is not written back.
        for e in board.devices.clone().into_iter().filter(|_| fresh) {
            let Some(mine) = &mine else { break };
            let Some(key) = KeyId::from_hex(&e.key) else {
                continue;
            };
            let asks_again = out(m, &key) && e.again;
            if key == me || direct(m, &e.key) || (out(m, &key) && !asks_again) {
                continue;
            }
            let asking = (self.redeem.as_ref()).is_some_and(|p| p.from == key)
                || self.asked.contains_key(&key);
            if asking {
                continue;
            }
            // With a host, a computer new to the circle joins on the host: the host leaves it the code and no other
            // computer does. Two that are in the circle already link by the rule, the host too.
            let new = !m.social.device_keys().contains(&key);
            let hosts = asks_again
                || match m.device_host().filter(|_| new) {
                    Some(h) => h == me,
                    None => (mine.linked, &e.key) > (e.linked, &mine.key),
                };
            let left = (board.invites.iter()).any(|i| {
                i.from == me_hex
                    && i.to == e.key
                    && i.expires_at > now + MARGIN_MS
                    && !refused_here(m, &i.code)
            });
            if hosts && !left && board.invites.len() < MAX_INVITES {
                let pair = m.device_code(now)?;
                board
                    .invites
                    .retain(|i| !(i.from == me_hex && i.to == e.key));
                board.invites.push(Invite {
                    from: me_hex.clone(),
                    to: e.key.clone(),
                    code: pair.code,
                    expires_at: pair.expires_at,
                });
                changed = true;
            }
        }
        // The code a listed computer left for this one: the preview, then (when its maker is that computer) the join.
        // Only from one that hosts by the rule as this computer reads the lines (one that read this computer's line
        // before it was new may have left a code where this one hosts), and not while its ask on this computer's code
        // waits here.
        let hosts_for = |e: &str| {
            let line = (board.devices.iter()).find(|x| x.key == e);
            (mine.as_ref().zip(line))
                .is_some_and(|(mine, e)| (mine.linked, &e.key) > (e.linked, &mine.key))
        };
        let uses = matches!(state, None | Some(Rejoin::Asking)) && (!again || said);
        if !uses || (self.redeem.as_ref()).is_some_and(|p| out(m, &p.from)) {
            self.redeem = None;
        }
        self.drive(m, now)?;
        if uses && self.redeem.is_none() {
            let next = (board.invites.iter()).find(|i| {
                i.to == me_hex
                    && i.expires_at > now + MARGIN_MS
                    && !self.used.contains(&i.code)
                    && !direct(m, &i.from)
                    && !hosts_for(&i.from)
                    && !(m.book.pending().iter()).any(|r| r.key.to_hex() == i.from)
                    && KeyId::from_hex(&i.from).is_some_and(|k| listed.contains(&k) && !out(m, &k))
            });
            if let Some(i) = next.cloned() {
                let from = KeyId::from_hex(&i.from).ok_or("not a key")?;
                self.begin(m, i.code, from, false, now)?;
            }
        }
        // Codes that ended, and this computer's codes for computers it has linked or the person removed (unless it asks
        // again), leave the list; all of them once another computer removed this one.
        let before = board.invites.len();
        let gone = |to: &str| {
            state.is_some()
                || direct(m, to)
                || KeyId::from_hex(to).is_some_and(|k| out(m, &k) && !again_of(to))
        };
        board
            .invites
            .retain(|i| i.expires_at > now && !(i.from == me_hex && gone(&i.to)));
        changed |= board.invites.len() != before;
        Ok(changed)
    }

    fn begin(&mut self, m: &mut Machine, code: String, from: KeyId, join: bool, now: i64) -> R<()> {
        match m.redeem_start(&code, join, now)? {
            Redeemed::Again(ticket) => {
                self.redeem = Some(Pending {
                    code,
                    from,
                    join,
                    ticket,
                    started: now,
                })
            }
            Redeemed::Done(_) => {
                self.used.insert(code);
            }
        }
        Ok(())
    }

    /// The redeem on its way, one step: its answer when it came (a preview whose maker is the listed computer goes on
    /// to the join), or dropped when none came in [`REDEEM_WAIT_MS`] (a later round tries again).
    fn drive(&mut self, m: &mut Machine, now: i64) -> R<()> {
        let Some(mut p) = self.redeem.take() else {
            return Ok(());
        };
        let Some(reply) = p.ticket.poll() else {
            if now - p.started < REDEEM_WAIT_MS {
                self.redeem = Some(p);
            }
            return Ok(());
        };
        let Pending {
            code,
            from,
            join,
            ticket,
            started,
        } = p;
        match m.redeem_finish(ticket, reply, now)? {
            Redeemed::Again(ticket) => {
                self.redeem = Some(Pending {
                    code,
                    from,
                    join,
                    ticket,
                    started,
                })
            }
            Redeemed::Done(v) => {
                let maker = Code::parse(&code).ok().and_then(|c| m.offered_by(&c));
                if !join && v.get("offer").is_some() && maker == Some(from) {
                    return self.begin(m, code, from, true, now);
                }
                if join && v["reply"] == "pending" {
                    self.asked
                        .insert(from, now + seq_peer::codes::DEVICE_TTL_MS);
                    // The ask of a computer whose person asked to link again is made: it waits for the yes while
                    // the code it was made on is on the list.
                    if m.rejoin() == Some(Rejoin::Asking) {
                        m.save(ASKED, &(from.to_hex(), code.clone(), now))?;
                        m.set_rejoin(Rejoin::Asked)?;
                    }
                }
                self.used.insert(code);
            }
        }
        Ok(())
    }
}

/// The GitHub App session kept in `store`: its live token, renewed when due ([`crate::github_app::token`] with the
/// shipped client id), or `None` when signed out.
pub fn token_in(store: &dyn seq_vault::Store) -> Option<String> {
    use crate::github_app as app;
    let now = app::now_ms();
    app::token(store, &app::Site::here(), &app::client_id(), now)
}

/// The kept GitHub App token for the background round. A round that finds no session it can read (signed out, or
/// refused by the credential store, which on a Mac asks for the password) parks it: later rounds read nothing until
/// this process keeps a session again ([`crate::github_app::kept`]).
fn round_token() -> Box<dyn Fn() -> Option<String> + Send> {
    let parked = sequence_core::sync::Mutex::new(None);
    Box::new(move || {
        token_unless_parked(
            &parked,
            crate::github_app::kept(),
            &*seq_vault::default_store(),
        )
    })
}

/// One round's token from `store`, unless the round is parked at `kept` sessions kept.
fn token_unless_parked(
    parked: &sequence_core::sync::Mutex<Option<u64>>,
    kept: u64,
    store: &dyn seq_vault::Store,
) -> Option<String> {
    use crate::github_app as app;
    let mut at = parked.lock().unwrap_or_else(|e| e.into_inner());
    if *at == Some(kept) {
        return None;
    }
    let Some(s) = app::load(store) else {
        *at = Some(kept);
        return None;
    };
    *at = None;
    app::renewed(
        store,
        s,
        &app::Site::here(),
        &app::client_id(),
        app::now_ms(),
    )
}

/// Runs linking by account in the background while the node runs. Every [`ROUND_MS`] it reads the list with the kept
/// GitHub App token and steps the machine, writing the list back when it changed; while a link involving this computer
/// is under way it steps every [`BUSY_MS`] on the list it read (no call to GitHub, and nothing written: a change there
/// reads the list again first), so the yeses follow each other quickly. Signed out it reads the credential store once,
/// then nothing until a sign-in here ([`round_token`]). Each full round also keeps the person's public friend card
/// (`github_friend`), and puts the host of the Nova Connect `connect` names on this computer's line.
pub fn spawn(peers: Peers, connect: Box<dyn Fn() -> Option<String> + Send>) {
    spawn_with(peers, round_token(), true, connect);
}

/// [`spawn`] with the token from `source` (`seq-node --github` keeps its own sign-in), and the public friend card only
/// when `card` (a server's user name is not the person's name, and nobody is there to say yes to a friend).
pub fn spawn_with(
    peers: Peers,
    source: Box<dyn Fn() -> Option<String> + Send>,
    card: bool,
    connect: Box<dyn Fn() -> Option<String> + Send>,
) {
    let _ = std::thread::Builder::new()
        .name("github-link".into())
        .spawn(move || {
            let mut looper = Looper::default();
            let mut friend = super::github_friend::Publisher::default();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(looper.wait() as u64));
                let Ok(me) = peers.with_quiet(|m| Ok(m.key().to_hex())) else {
                    continue;
                };
                let now = now_ms();
                looper.linker.connect = connect();
                let token = looper.pass(&CurlGh, &*source, &me, now, |l, board, fresh| {
                    peers.with_quiet(|m| l.step_read(m, board, fresh, now))
                });
                if let Some(token) = token.as_ref().filter(|_| card) {
                    let _ = friend.step(&peers, &CurlGh, token, now);
                }
            }
        });
}

/// The background round between passes: the linker, the list it read last and when, and whether a link is under way.
#[derive(Default)]
pub struct Looper {
    pub linker: Linker,
    last: Option<(i64, Remote)>,
    busy: bool,
}

impl Looper {
    /// How long until the next pass.
    pub fn wait(&self) -> i64 {
        if self.busy {
            BUSY_MS
        } else {
            ROUND_MS
        }
    }

    /// One pass at `now` for the computer `me` (hex): the list is read once a round, and in between (a link under way)
    /// stepped as read then; read again at once when a yes, or a change, waits for a read of its own. `step` runs the
    /// linker on the machine. What changed on a list read in this pass is written back. The token, when this pass read
    /// the list and all went well.
    pub fn pass(
        &mut self,
        gh: &dyn GhApi,
        source: &dyn Fn() -> Option<String>,
        me: &str,
        now: i64,
        step: impl FnOnce(&mut Linker, &mut Board, bool) -> R<bool>,
    ) -> Option<String> {
        let (read_at, mut remote, token) = match self.last.take() {
            Some((at, r)) if now - at < ROUND_MS && !self.linker.reread => (at, r, None),
            _ => {
                let Some(token) = source() else {
                    self.busy = false;
                    return None;
                };
                match fetch(gh, &token) {
                    Ok(r) => (now, r, Some(token)),
                    Err(_) => {
                        self.busy = false;
                        return None;
                    }
                }
            }
        };
        let fresh = token.is_some();
        let changed = step(&mut self.linker, &mut remote.board, fresh).ok()?;
        // Only a list read in this pass is written: a write replaces the whole list, and one kept from an earlier read
        // lacks what another computer wrote since (a removal). A change on it waits for a read, next pass.
        self.linker.reread |= changed && !fresh;
        if let Some(token) = token.as_ref().filter(|_| changed) {
            // Another computer's list is the one read: this round's lines are not on it, so read it at once.
            self.linker.reread |= !store(gh, token, &mut remote).ok()?;
        }
        self.busy = self.linker.redeem.is_some()
            || self.linker.reread
            || (remote.board.invites.iter()).any(|i| i.from == me || i.to == me);
        self.last = Some((read_at, remote));
        token
    }
}

/// A GitHub in memory for tests, here and in other crates' (`testing`): tokens to logins, each login's gists, and
/// every call it was asked. An empty token reads public gists only, as anyone may.
#[cfg(any(test, feature = "testing"))]
pub mod fake {
    use super::super::machine::NetFactory;
    use super::super::net::{MemNetwork, Net};
    use super::super::store::PeerDb;
    use super::super::testing::MemVault;
    use super::*;
    use sequence_core::sync::Mutex;
    use std::collections::{BTreeMap, HashMap};

    pub const T0: i64 = 1_792_600_000_000;

    pub struct FakeGist {
        pub id: String,
        pub owner: String,
        pub public: bool,
        pub files: BTreeMap<String, String>,
    }

    /// A new gist's id: past every one there is, so an id taken back is never given again.
    fn next_id(gists: &[FakeGist]) -> String {
        let n = (gists.iter()).filter_map(|g| g.id.strip_prefix('g')?.parse::<usize>().ok());
        format!("g{}", n.max().unwrap_or(0) + 1)
    }

    #[derive(Default)]
    pub struct FakeGitHub {
        pub tokens: HashMap<&'static str, &'static str>,
        /// The name each login gave GitHub (`GET /user`'s `name`).
        pub names: HashMap<&'static str, &'static str>,
        pub gists: Mutex<Vec<FakeGist>>,
        pub calls: Mutex<Vec<String>>,
        pub no_gists: bool,
    }

    impl FakeGitHub {
        pub fn new(tokens: &[(&'static str, &'static str)]) -> FakeGitHub {
            FakeGitHub {
                tokens: tokens.iter().copied().collect(),
                ..FakeGitHub::default()
            }
        }
        pub fn gists_of(&self, login: &str) -> Vec<(bool, String)> {
            self.gists_of_file(login, GIST_FILE)
        }
        /// `login`'s gists holding `file`: whether each is public, and the file.
        pub fn gists_of_file(&self, login: &str, file: &str) -> Vec<(bool, String)> {
            (self.gists.lock().unwrap().iter())
                .filter(|g| g.owner == login && g.files.contains_key(file))
                .map(|g| (g.public, g.files[file].clone()))
                .collect()
        }
        pub fn board_of(&self, login: &str) -> Board {
            let gists = self.gists_of(login);
            assert_eq!(gists.len(), 1, "one gist for {login}");
            serde_json::from_str(&gists[0].1).unwrap()
        }
        /// A public gist of `login`'s holding one file.
        pub fn put_public(&self, login: &str, file: &str, content: &str) {
            let mut gists = self.gists.lock().unwrap();
            let id = next_id(&gists);
            let files = BTreeMap::from([(file.to_string(), content.to_string())]);
            gists.push(FakeGist {
                id,
                owner: login.into(),
                public: true,
                files,
            });
        }
    }

    fn gist_etag(g: &FakeGist) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(g.id.as_bytes());
        for (k, v) in &g.files {
            h.update(k.as_bytes());
            h.update(b"\0");
            h.update(v.as_bytes());
            h.update(b"\0");
        }
        let out = h.finalize();
        let hex: String = out[..8].iter().map(|b| format!("{b:02x}")).collect();
        format!("\"{hex}\"")
    }

    impl GhApi for FakeGitHub {
        fn call(
            &self,
            method: &str,
            path: &str,
            token: &str,
            body: Option<&Value>,
        ) -> Result<(u16, String), String> {
            self.call_with_etag(method, path, token, body, None)
                .map(|(code, body, _)| (code, body))
        }

        fn call_with_etag(
            &self,
            method: &str,
            path: &str,
            token: &str,
            body: Option<&Value>,
            if_match: Option<&str>,
        ) -> Result<(u16, String, Option<String>), String> {
            self.calls.lock().unwrap().push(format!("{method} {path}"));
            let not_found = || Ok((404, r#"{"message":"Not Found"}"#.to_string(), None));
            let login = self.tokens.get(token).copied();
            if login.is_none() && !(token.is_empty() && method == "GET") {
                return Ok((401, r#"{"message":"Bad credentials"}"#.into(), None));
            }
            if path.starts_with("/gists") && self.no_gists && login.is_some() {
                return Ok((
                    403,
                    r#"{"message":"Resource not accessible by integration"}"#.into(),
                    None,
                ));
            }
            let mut gists = self.gists.lock().unwrap();
            let view = |g: &FakeGist, content: bool| {
                let files: serde_json::Map<String, Value> = (g.files.iter())
                    .map(|(n, c)| {
                        let f = if content {
                            json!({ "filename": n, "content": c })
                        } else {
                            json!({ "filename": n })
                        };
                        (n.clone(), f)
                    })
                    .collect();
                let n: u32 =
                    g.id.strip_prefix('g')
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0);
                let made = format!(
                    "2026-01-01T{:02}:{:02}:{:02}Z",
                    n / 3600,
                    n / 60 % 60,
                    n % 60
                );
                json!({ "id": g.id, "public": g.public, "created_at": made, "files": files })
            };
            let files_of = |b: Option<&Value>| -> BTreeMap<String, Option<String>> {
                (b.and_then(|b| b["files"].as_object()).into_iter().flatten())
                    .map(|(n, f)| (n.clone(), f["content"].as_str().map(String::from)))
                    .collect()
            };
            if let Some(rest) = path.strip_prefix("/users/") {
                let who = rest.split('/').next().unwrap_or_default();
                let known =
                    self.tokens.values().any(|l| *l == who) || gists.iter().any(|g| g.owner == who);
                if method != "GET" || !known {
                    return not_found();
                }
                let list: Vec<Value> = (gists.iter())
                    .filter(|g| g.owner == who && g.public)
                    .map(|g| view(g, false))
                    .collect();
                return Ok((200, Value::Array(list).to_string(), None));
            }
            if let (None, Some(id)) = (login, path.strip_prefix("/gists/")) {
                return match gists.iter().find(|g| g.id == id && g.public) {
                    Some(g) => Ok((200, view(g, true).to_string(), Some(gist_etag(g)))),
                    None => not_found(),
                };
            }
            let Some(login) = login else {
                return not_found();
            };
            match (method, path) {
                ("GET", "/user") => Ok((
                    200,
                    json!({ "login": login, "id": 7, "name": self.names.get(login) }).to_string(),
                    None,
                )),
                ("GET", p) if p.starts_with("/gists?") => {
                    // Newest first, as GitHub lists them.
                    let list: Vec<Value> = (gists.iter().rev())
                        .filter(|g| g.owner == login)
                        .map(|g| view(g, false))
                        .collect();
                    Ok((200, Value::Array(list).to_string(), None))
                }
                ("POST", "/gists") => {
                    let id = next_id(&gists);
                    let files = (files_of(body).into_iter())
                        .map(|(n, c)| (n, c.unwrap_or_default()))
                        .collect();
                    let g = FakeGist {
                        id,
                        owner: login.into(),
                        public: body.and_then(|b| b["public"].as_bool()).unwrap_or(true),
                        files,
                    };
                    let v = view(&g, true);
                    let etag = gist_etag(&g);
                    gists.push(g);
                    Ok((201, v.to_string(), Some(etag)))
                }
                (m, p) if p.starts_with("/gists/") => {
                    let id = &p["/gists/".len()..];
                    let Some(at) = gists
                        .iter()
                        .position(|g| g.id == id && (g.owner == login || (m == "GET" && g.public)))
                    else {
                        return not_found();
                    };
                    if m == "DELETE" && gists[at].owner == login {
                        gists.remove(at);
                        return Ok((204, String::new(), None));
                    }
                    let g = &mut gists[at];
                    if m == "PATCH" && g.owner == login {
                        if let Some(want) = if_match {
                            if want != gist_etag(g) {
                                return Ok((
                                    412,
                                    r#"{"message":"Precondition Failed"}"#.into(),
                                    None,
                                ));
                            }
                        }
                        for (n, c) in files_of(body) {
                            match c {
                                Some(c) => {
                                    g.files.insert(n, c);
                                }
                                None => {
                                    g.files.remove(&n);
                                }
                            }
                        }
                    }
                    let etag = gist_etag(g);
                    Ok((200, view(&*g, true).to_string(), Some(etag)))
                }
                _ => not_found(),
            }
        }
    }

    /// A computer on `net` named `name`, its person "Rae", past the notice.
    pub fn machine(net: &MemNetwork, name: &str) -> Machine {
        let mut m = person(net, "Rae");
        m.set_device_name(name);
        m
    }

    /// A person's computer on `net`: `name` is the person's name.
    pub fn person(net: &MemNetwork, name: &str) -> Machine {
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let mut m =
            Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), name, f, T0).unwrap();
        m.acknowledge(T0).unwrap();
        m
    }
}

#[cfg(test)]
mod tests {
    use super::super::net::MemNetwork;
    use super::fake::{machine, FakeGitHub, T0};
    use super::*;
    use crate::peers::devices::DevicePick;

    /// The background round reads the credential store for its token only while a session is there to read: signed
    /// out, or refused (on a Mac, a password prompt each time), one read parks it until this process keeps a session.
    #[test]
    fn a_signed_out_or_refused_round_stops_reading_the_credential_store_until_a_sign_in() {
        #[derive(Default)]
        struct Reads {
            inner: seq_vault::MemStore,
            refuse: std::sync::atomic::AtomicBool,
            n: std::sync::atomic::AtomicUsize,
        }
        impl seq_vault::Store for Reads {
            fn get(&self, n: &seq_vault::Name) -> Result<Option<Vec<u8>>, seq_vault::VaultError> {
                self.n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if self.refuse.load(std::sync::atomic::Ordering::SeqCst) {
                    return Err(seq_vault::VaultError::Denied("denied".into()));
                }
                self.inner.get(n)
            }
            fn put(&self, n: &seq_vault::Name, v: &[u8]) -> Result<(), seq_vault::VaultError> {
                self.inner.put(n, v)
            }
            fn delete(&self, n: &seq_vault::Name) -> Result<(), seq_vault::VaultError> {
                self.inner.delete(n)
            }
        }
        let reads = |s: &Reads| s.n.load(std::sync::atomic::Ordering::SeqCst);
        let store = Reads::default();
        let parked = sequence_core::sync::Mutex::new(None);
        // Signed out: one read, then the rounds read nothing.
        for _ in 0..5 {
            assert_eq!(token_unless_parked(&parked, 0, &store), None);
        }
        assert_eq!(reads(&store), 1);
        // A sign-in here keeps a session: the next round reads it, and so does every round while it is there.
        let debug = crate::github_app::Site::on(&seq_vault::Backend::Profile(std::env::temp_dir()));
        crate::github_app::keep_debug(&store.inner, &debug, "fake_ana").unwrap();
        for _ in 0..3 {
            assert_eq!(
                token_unless_parked(&parked, 1, &store).as_deref(),
                Some("fake_ana")
            );
        }
        assert_eq!(reads(&store), 4);
        // The store refuses: one refused read, then nothing until the next sign-in.
        store
            .refuse
            .store(true, std::sync::atomic::Ordering::SeqCst);
        for _ in 0..5 {
            assert_eq!(token_unless_parked(&parked, 1, &store), None);
        }
        assert_eq!(reads(&store), 5);
        store
            .refuse
            .store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            token_unless_parked(&parked, 2, &store).as_deref(),
            Some("fake_ana")
        );
    }

    /// A GitHub call runs the system's curl by its fixed path, the one a sign-in runs, never a `curl` found on PATH
    /// (a planted one would get the token).
    #[test]
    fn a_github_call_runs_the_system_curl_never_paths() {
        let Some(system) = seq_accounts::oauth::system_curl() else {
            assert_eq!(curl_command().unwrap_err(), seq_accounts::oauth::NO_CURL);
            return;
        };
        let c = curl_command().unwrap();
        let program = std::path::Path::new(c.get_program());
        assert!(program.is_absolute(), "{program:?}");
        assert_eq!(program, system);
    }

    /// Account state saved by a version this one cannot read, one key at a time. A list is set aside under
    /// `<key>.unread` (the planted bytes kept), the status says so, and linking goes on from empty. The removal list is
    /// the exception: the step that weighs removals stops and nothing is written over it. The control: the same calls on
    /// a computer whose state reads write and set nothing aside.
    #[test]
    fn account_state_that_does_not_read_is_set_aside_and_linking_goes_on_but_removals_stop() {
        let net = MemNetwork::new();
        let k = seq_peer::id::Identity::from_seed(&[7; 32]).key();
        let newer = json!({ "from": "a newer version" });
        let calls = |m: &mut Machine| {
            forget_removals(m, &[k]);
            note_heard(m, k, vec!["e1".into()]);
            note_yes(m, k);
            note_joined(m, k);
            let seen = joined_seen(m, &k.to_hex());
            let step = Linker::default().step(m, &mut Board::default(), T0);
            (seen.is_ok(), step.is_ok())
        };
        let planted = |keys: &[&str]| {
            let mut m = machine(&net, "Home");
            for key in keys {
                m.db.write(|t| t.put(key, &newer)).unwrap();
            }
            m
        };
        let aside = |m: &Machine, key: &str| m.db.get::<Value>(&format!("{key}.unread")).unwrap();
        let said = |m: &Machine, key: &str| {
            let error = m.peers_status()["last_error"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            error.contains(&format!("{key}.unread"))
        };
        for key in [HEARD, YES, LISTED, JOINED, SEEN_OUT] {
            let mut m = planted(&[key]);
            assert_eq!(calls(&mut m), (true, true), "{key}: linking goes on");
            assert_eq!(aside(&m, key), Some(newer.clone()), "{key} kept aside");
            assert!(m.db.get::<Value>(key).is_ok(), "{key} reads from then on");
            assert!(said(&m, key), "{key}: the status says so");
        }

        let mut m = planted(&[ASKED]);
        m.set_rejoin(Rejoin::Asked).unwrap();
        end_ask(&mut m, |_, _| false, T0).unwrap();
        assert_eq!(aside(&m, ASKED), Some(newer.clone()), "an ask kept aside");
        assert_eq!(
            m.rejoin(),
            Some(Rejoin::Out),
            "out again, where its person can ask again"
        );

        let mut m = planted(&[ACCOUNT_START]);
        assert!(account_start_unread(&mut m), "the notice is said");
        assert_eq!(aside(&m, ACCOUNT_START), Some(newer.clone()));
        assert!(account_start_unread(&mut m), "until the person reads it");
        m.save(ACCOUNT_START, &false).unwrap();
        assert!(!account_start_unread(&mut m), "then not again");

        let mut m = planted(&["github_findable"]);
        assert_eq!(
            m.github_findable(),
            Ok(Findable { on: false, at: 0 }),
            "never on unread"
        );
        assert_eq!(aside(&m, "github_findable"), Some(newer.clone()));

        let mut m = planted(&[REMOVALS]);
        assert_eq!(
            calls(&mut m),
            (true, false),
            "the step that weighs removals stops"
        );
        assert_eq!(
            m.db.get::<Value>(REMOVALS).unwrap(),
            Some(newer.clone()),
            "nothing written over it"
        );
        assert_eq!(aside(&m, REMOVALS), None, "nor set aside");

        let mut m = planted(&[HEARD, &format!("{HEARD}.unread")]);
        assert_eq!(
            calls(&mut m),
            (true, false),
            "one is set aside there already: it stops"
        );
        assert_eq!(
            m.db.get::<Value>(HEARD).unwrap(),
            Some(newer.clone()),
            "nothing written over it"
        );

        let mut good = machine(&net, "Desk");
        assert_eq!(calls(&mut good), (true, true));
        for key in [
            HEARD,
            YES,
            LISTED,
            JOINED,
            SEEN_OUT,
            ASKED,
            ACCOUNT_START,
            REMOVALS,
            "github_findable",
        ] {
            assert_eq!(aside(&good, key), None, "{key}: nothing set aside");
        }
        assert!(
            good.db.get::<Value>(HEARD).unwrap().is_some(),
            "what it heard is kept"
        );
        assert!(!account_start_unread(&mut good));
        assert!(good.github_findable().unwrap().on, "on by default");
    }

    /// Computers, each with its linker and the token it signed in with (`None`: not signed in), pumped together.
    struct World {
        m: Vec<Machine>,
        l: Vec<Linker>,
        tok: Vec<Option<&'static str>>,
        now: i64,
    }

    impl World {
        fn new(net: &MemNetwork, who: &[(&str, Option<&'static str>)]) -> World {
            World {
                m: who.iter().map(|(n, _)| machine(net, n)).collect(),
                l: who.iter().map(|_| Linker::default()).collect(),
                tok: who.iter().map(|(_, t)| *t).collect(),
                now: T0,
            }
        }
        /// One round: each signed-in computer reads its account's list, steps and writes back; then every machine
        /// pumps. `skip` computers sit this round out.
        fn round(&mut self, gh: &FakeGitHub, skip: &[usize]) {
            self.round_at(gh, skip, &[]);
        }
        /// [`World::round`] with computer `i`'s clock `behind[i]` ms behind the others' (none past the slice's end).
        fn round_at(&mut self, gh: &FakeGitHub, skip: &[usize], behind: &[i64]) {
            self.now += 500;
            let clock = |i: usize, now: i64| now - behind.get(i).copied().unwrap_or(0);
            for i in 0..self.m.len() {
                let Some(tok) = self.tok[i].filter(|_| !skip.contains(&i)) else {
                    continue;
                };
                let mut r = fetch(gh, tok).unwrap();
                if self.l[i]
                    .step(&mut self.m[i], &mut r.board, clock(i, self.now))
                    .unwrap()
                {
                    store(gh, tok, &mut r).unwrap();
                }
            }
            for (i, m) in self.m.iter_mut().enumerate() {
                m.pump(clock(i, self.now)).unwrap();
            }
        }
        /// A round with the `off` computers switched off: they neither read the list nor pump.
        fn round_off(&mut self, gh: &FakeGitHub, off: &[usize]) {
            self.now += 500;
            for i in (0..self.m.len()).filter(|i| !off.contains(i)) {
                let Some(tok) = self.tok[i] else {
                    continue;
                };
                let mut r = fetch(gh, tok).unwrap();
                if self.l[i]
                    .step(&mut self.m[i], &mut r.board, self.now)
                    .unwrap()
                {
                    store(gh, tok, &mut r).unwrap();
                }
            }
            for i in (0..self.m.len()).filter(|i| !off.contains(i)) {
                self.m[i].pump(self.now).unwrap();
            }
        }
        fn linked(&self, a: usize, b: usize) -> bool {
            self.m[a].is_linked(&self.m[b].key().to_hex())
        }
        /// `a` has its own link with `b` (not only the circle's word for it).
        fn direct(&self, a: usize, b: usize) -> bool {
            let k = self.m[b].key();
            self.m[a].social.devices().iter().any(|d| d.key == k)
        }
        /// `a` and `b` each have their own link with the other.
        fn both(&self, a: usize, b: usize) -> bool {
            self.direct(a, b) && self.direct(b, a)
        }
        /// Rounds with `skip` sitting out until `done`, at most `n`: whether it came.
        fn until(
            &mut self,
            gh: &FakeGitHub,
            skip: &[usize],
            n: usize,
            done: impl Fn(&World) -> bool,
        ) -> bool {
            for _ in 0..n {
                if done(self) {
                    return true;
                }
                self.round(gh, skip);
            }
            done(self)
        }
        /// The ask from `from` that waits for the person on computer `at`.
        fn ask_of(&self, at: usize, from: KeyId) -> Option<String> {
            (self.m[at].book.pending().iter())
                .find(|r| r.key == from)
                .map(|r| r.id.clone())
        }
    }

    impl World {
        /// The person at `joiner` types a code of `maker`'s: its ask waits there.
        fn ask_by_hand(&mut self, maker: usize, joiner: usize) {
            let now = self.now;
            let code = self.m[maker].device_code(now).unwrap().code;
            let (lo, hi) = self.m.split_at_mut(maker.max(joiner));
            let (m, j) = match maker < joiner {
                true => (&mut lo[maker], &mut hi[0]),
                false => (&mut hi[0], &mut lo[joiner]),
            };
            let r = (j.redeem_blocking(&code, true, now, || m.pump(now).unwrap())).unwrap();
            assert_eq!(r["reply"], "pending", "{r}");
        }

        /// The person at `maker` links `joiner` by a code typed there and says yes to its ask.
        fn by_hand(&mut self, maker: usize, joiner: usize) {
            self.ask_by_hand(maker, joiner);
            let now = self.now;
            let id = (self.ask_of(maker, self.m[joiner].key())).unwrap_or_default();
            (self.m[maker])
                .approve_join_by_person(&id, true, None, now)
                .unwrap();
        }
    }

    /// The line on the account's list that says `by` removed `key`.
    fn line_on(gh: &FakeGitHub, key: KeyId, by: KeyId) -> Option<RemovalLine> {
        (gh.board_of("octo").removed.into_iter())
            .find(|r| r.key == key.to_hex() && r.by == by.to_hex())
    }

    /// Home PC and Laptop on one account, linked, then Desk PC signed in and linked with both, the three in one circle;
    /// and `more` computers not signed in.
    fn three_linked(net: &MemNetwork, gh: &FakeGitHub, more: &[&str]) -> World {
        let mut who = vec![
            ("Home PC", Some("tok_home")),
            ("Laptop", Some("tok_laptop")),
            ("Desk PC", None),
        ];
        who.extend(more.iter().map(|n| (*n, None)));
        let mut w = World::new(net, &who);
        assert!(w.until(gh, &[], 2000, |w| w.both(0, 1)), "the two link");
        w.tok[2] = Some("tok_desk");
        let one = |w: &World| {
            let id = |i: usize| {
                w.m[i]
                    .social
                    .circle()
                    .map(|c| (c.id().to_string(), c.members().count()))
            };
            id(0).is_some_and(|c| c.1 == 3) && id(0) == id(1) && id(0) == id(2)
        };
        let all = |w: &World| w.both(0, 1) && w.both(0, 2) && w.both(2, 1) && one(w);
        assert!(w.until(gh, &[], 3000, all), "the three link, in one circle");
        w
    }

    /// The laptop is off and the server is on when a new computer signs in: the server links it with nothing typed.
    /// The laptop comes back, learns the new computer through the circle, links with it itself, and runs a turn on it.
    #[test]
    fn a_computer_the_server_linked_while_the_laptop_was_off_runs_the_laptop_s_turns() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_laptop", "octo"),
            ("tok_server", "octo"),
            ("tok_desk", "octo"),
        ]);
        let mut w = World::new(
            &net,
            &[
                ("Rae's laptop", Some("tok_laptop")),
                ("Build Box", Some("tok_server")),
                ("Desk PC", None),
            ],
        );
        // A turn runs on the computer that hosts the link's chat. At one link each the lower key hosts, so the desk
        // is the one of the two with the lower key.
        let (laptop, server, desk) = if w.m[0].key().to_hex() > w.m[2].key().to_hex() {
            (0, 1, 2)
        } else {
            (2, 1, 0)
        };
        w.m[laptop].set_device_name("Rae's laptop");
        w.m[desk].set_device_name("Desk PC");
        (w.tok[laptop], w.tok[desk]) = (Some("tok_laptop"), None);
        let dir = tempfile::tempdir().unwrap();
        w.m[desk].set_runner(true);
        (w.m[desk]).set_device_agents(vec![(
            "claude".into(),
            "Claude Code".into(),
            "claude".into(),
        )]);
        (w.m[desk])
            .choose_device_folder(dir.path().into(), T0)
            .unwrap();
        for _ in 0..2000 {
            if w.linked(laptop, server) && w.linked(server, laptop) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(w.linked(laptop, server) && w.linked(server, laptop));
        w.tok[desk] = Some("tok_desk");
        for _ in 0..4000 {
            if w.direct(server, desk) && w.direct(desk, server) {
                break;
            }
            w.round_off(&gh, &[laptop]);
        }
        assert!(
            w.direct(server, desk) && w.direct(desk, server),
            "the server linked the desk while the laptop was off"
        );
        assert!(!w.linked(laptop, desk), "control: the laptop was off");
        // Back on, the laptop hears the circle from the server before its next read of the list.
        for _ in 0..400 {
            if w.linked(laptop, desk) {
                break;
            }
            w.round(&gh, &[laptop]);
        }
        assert!(
            w.linked(laptop, desk),
            "the laptop knows the desk through the circle"
        );
        let to = w.m[desk].key().to_hex();
        let pick = DevicePick {
            provider: "claude".into(),
            model: None,
            effort: None,
        };
        let mut sent = Err(String::new());
        for _ in 0..4000 {
            sent = (w.m[laptop]).device_ask_with(
                &to,
                "claude",
                "hello",
                sequence_core::approval::Mode::Ask,
                None,
                None,
                Some(&pick),
                w.now,
            );
            if sent.is_ok() {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(sent.is_ok(), "the laptop runs a turn there: {sent:?}");
        let mut ran = false;
        for _ in 0..400 {
            w.round(&gh, &[]);
            if !w.m[desk].take_runs().is_empty() {
                ran = true;
                break;
            }
        }
        assert!(ran, "the turn reached the desk");
    }

    /// Sign in to the GitHub account on a phone, a Mac or another device, and you're in.
    /// Two computers signed in to one GitHub account link with no click on either; a computer signed in to another
    /// account is never listed or linked; the account's list is one secret gist with keys and names, never a token.
    #[test]
    fn two_computers_on_one_github_account_link_with_no_click() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_other", "mallory"),
        ]);
        assert_eq!(whoami(&gh, "tok_home").unwrap().login, "octo");
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Rae's laptop", Some("tok_laptop")),
                ("Other PC", Some("tok_other")),
            ],
        );
        for _ in 0..2000 {
            if w.linked(0, 1) && w.linked(1, 0) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(
            w.linked(0, 1) && w.linked(1, 0),
            "home and the laptop linked"
        );
        assert_eq!(w.m[1].devices()["devices"].as_array().unwrap().len(), 1);
        assert!(
            !w.linked(2, 0) && !w.linked(0, 2) && !w.linked(2, 1),
            "another account's computer never links"
        );
        let (home, laptop, other) = (
            w.m[0].key().to_hex(),
            w.m[1].key().to_hex(),
            w.m[2].key().to_hex(),
        );
        let octo = gh.gists_of("octo");
        assert_eq!(octo.len(), 1, "one gist for the account");
        assert!(!octo[0].0, "the list is a secret gist");
        assert!(!octo[0].1.contains("tok_"), "no token in the list");
        let keys: Vec<String> = gh
            .board_of("octo")
            .devices
            .into_iter()
            .map(|e| e.key)
            .collect();
        assert!(keys.contains(&home) && keys.contains(&laptop) && !keys.contains(&other));
        let theirs: Vec<String> = gh
            .board_of("mallory")
            .devices
            .into_iter()
            .map(|e| e.key)
            .collect();
        assert_eq!(theirs, vec![other]);
        for _ in 0..40 {
            w.round(&gh, &[]);
        }
        assert!(
            gh.board_of("octo").invites.is_empty(),
            "used codes leave the list"
        );
    }

    /// GitHub with each `POST /gists` held until both computers have made theirs: the writes are under way
    /// at once, each list read after them sees both.
    struct AtOnce<'a>(&'a FakeGitHub, std::sync::Barrier);

    impl GhApi for AtOnce<'_> {
        fn call(
            &self,
            m: &str,
            p: &str,
            t: &str,
            b: Option<&Value>,
        ) -> Result<(u16, String), String> {
            let r = self.0.call(m, p, t, b);
            if m == "POST" {
                self.1.wait();
            }
            r
        }
    }

    /// Two computers signing in to one account at once each find no list and each make one. The account keeps one:
    /// the newest, which every computer reads (as every version of the app does); the computer that made the other
    /// takes it back. Both end on that list, linked, and no other gist is left.
    #[test]
    fn two_computers_making_the_account_s_list_at_once_end_on_one_gist() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Rae's laptop", Some("tok_laptop")),
            ],
        );
        let toks = ["tok_home", "tok_laptop"];
        let mut read: Vec<Remote> = toks.iter().map(|t| fetch(&gh, t).unwrap()).collect();
        assert!(read.iter().all(|r| r.gist.is_none()), "no list yet");
        for (i, r) in read.iter_mut().enumerate() {
            assert!(w.l[i].step(&mut w.m[i], &mut r.board, w.now).unwrap());
        }
        let at_once = AtOnce(&gh, std::sync::Barrier::new(2));
        std::thread::scope(|s| {
            for (t, r) in toks.iter().zip(read.iter_mut()) {
                let api = &at_once;
                s.spawn(move || {
                    let _ = store(api, t, r);
                });
            }
        });
        let made = || {
            (gh.gists.lock().unwrap().iter())
                .filter(|g| g.owner == "octo")
                .count()
        };
        assert_eq!(made(), 1, "one list made at once is taken back");
        let deleted: Vec<String> = (gh.calls.lock().unwrap().iter())
            .filter_map(|c| c.strip_prefix("DELETE /gists/").map(String::from))
            .collect();
        let kept: Vec<String> = (gh.gists.lock().unwrap().iter())
            .map(|g| g.id.clone())
            .collect();
        assert_eq!(kept, ["g2"], "the newer list is the one kept");
        assert_eq!(
            deleted,
            ["g1"],
            "only the older list, by the computer that made it, is taken back"
        );
        let on: Vec<Option<String>> = toks.iter().map(|t| fetch(&gh, t).unwrap().gist).collect();
        assert!(
            on[0].is_some() && on[0] == on[1],
            "both read one list: {on:?}"
        );
        assert!(w.until(&gh, &[], 200, |w| w.both(0, 1)), "they link");
        assert_eq!(made(), 1, "one gist for the account");
    }

    /// GitHub with each `POST /gists` held as in [`AtOnce`], and each computer's list read handing back the gist it
    /// made last: an order GitHub does not promise (by update, or two made in one second) seen differently by each.
    struct OwnLast<'a>(
        &'a FakeGitHub,
        std::sync::Barrier,
        sequence_core::sync::Mutex<HashMap<String, String>>,
    );

    impl GhApi for OwnLast<'_> {
        fn call(
            &self,
            m: &str,
            p: &str,
            t: &str,
            b: Option<&Value>,
        ) -> Result<(u16, String), String> {
            let r = self.0.call(m, p, t, b);
            if m == "POST" {
                if let Ok((_, body)) = &r {
                    let id = serde_json::from_str::<Value>(body).unwrap()["id"]
                        .as_str()
                        .unwrap()
                        .to_string();
                    self.2.lock().unwrap().insert(t.to_string(), id);
                }
                self.1.wait();
            }
            match (m, p, &r, self.2.lock().unwrap().get(t)) {
                ("GET", "/gists?per_page=100", Ok((200, body)), Some(mine)) => {
                    let mut list: Vec<Value> = serde_json::from_str(body).unwrap();
                    list.sort_by_key(|g| g["id"] == mine.as_str());
                    Ok((200, Value::Array(list).to_string()))
                }
                _ => r,
            }
        }
    }

    /// Two lists made at once are ranked by when GitHub made them, never by where each computer's list read puts them:
    /// were each to see its own last, both would be taken back and the account left with none.
    #[test]
    fn two_lists_made_at_once_keep_one_whatever_order_each_computer_reads() {
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let own_last = OwnLast(
            &gh,
            std::sync::Barrier::new(2),
            sequence_core::sync::Mutex::new(HashMap::new()),
        );
        std::thread::scope(|s| {
            for t in ["tok_home", "tok_laptop"] {
                let api = &own_last;
                s.spawn(move || {
                    let _ = store(api, t, &mut Remote::default());
                });
            }
        });
        let kept: Vec<String> = (gh.gists.lock().unwrap().iter())
            .map(|g| g.id.clone())
            .collect();
        assert_eq!(kept, ["g2"], "one list stays, the one GitHub made last");
    }

    /// A computer whose list was taken back reads the account's list again at once: its line goes there, not a round
    /// later.
    #[test]
    fn a_computer_whose_list_was_taken_back_reads_the_list_again_at_once() {
        /// Another computer's list made while this one's is under way.
        struct Another<'a>(&'a FakeGitHub);
        impl GhApi for Another<'_> {
            fn call(
                &self,
                m: &str,
                p: &str,
                t: &str,
                b: Option<&Value>,
            ) -> Result<(u16, String), String> {
                let r = self.0.call(m, p, t, b);
                if m == "POST" {
                    let list =
                        json!({ "public": false, "files": { GIST_FILE: { "content": "{}" } } });
                    self.0.call("POST", "/gists", t, Some(&list)).unwrap();
                }
                r
            }
        }
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo")]);
        let mut home = machine(&net, "Home PC");
        let me = home.key().to_hex();
        let mut lp = Looper::default();
        let read = lp.pass(
            &Another(&gh),
            &|| Some("tok_home".into()),
            &me,
            T0,
            |l, b, fresh| l.step_read(&mut home, b, fresh, T0),
        );
        assert!(read.is_some());
        assert_eq!(
            gh.gists_of("octo").len(),
            1,
            "this computer's list is taken back"
        );
        assert_eq!(lp.wait(), BUSY_MS, "it reads the list again at once");
        let now = T0 + lp.wait();
        lp.pass(&gh, &|| Some("tok_home".into()), &me, now, |l, b, fresh| {
            l.step_read(&mut home, b, fresh, now)
        });
        let keys: Vec<String> = gh
            .board_of("octo")
            .devices
            .into_iter()
            .map(|e| e.key)
            .collect();
        assert_eq!(keys, vec![me], "its line is on the account's list");
    }

    /// GitHub's list behind the two new lists: each computer keeps its own. From the next read on both read the newest,
    /// and they link on it.
    #[test]
    fn two_lists_kept_while_github_lags_come_to_the_newest() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Rae's laptop", Some("tok_laptop")),
            ],
        );
        let toks = ["tok_home", "tok_laptop"];
        let mut read: Vec<Remote> = toks.iter().map(|t| fetch(&gh, t).unwrap()).collect();
        for (i, t) in toks.iter().enumerate() {
            assert!(w.l[i].step(&mut w.m[i], &mut read[i].board, w.now).unwrap());
            let _ = store(&gh, t, &mut read[i]);
        }
        assert_eq!(gh.gists_of("octo").len(), 2, "each kept its own");
        let on: Vec<Option<String>> = toks.iter().map(|t| fetch(&gh, t).unwrap().gist).collect();
        assert!(
            on[0] == on[1] && on[0] == read[1].gist,
            "both read the newest"
        );
        assert!(w.until(&gh, &[], 200, |w| w.both(0, 1)), "they link");
    }

    /// Both directions of hosting: a computer that signs in after two others linked joins each of them, though the
    /// side that leaves the code is the one with more devices linked (not the lower key), and every pair ends linked
    /// both ways with no click. Each linked computer's row says the account linked it; one linked by a typed device
    /// code does not.
    #[test]
    fn a_computer_signing_in_later_links_to_every_one_and_its_rows_say_the_account() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_studio", "octo"),
        ]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Rae's laptop", Some("tok_laptop")),
                ("Studio", Some("tok_studio")),
                ("Old PC", None),
            ],
        );
        let pairs = |w: &World, n: usize| {
            (0..n).all(|a| (0..n).all(|b| a == b || (w.linked(a, b) && w.linked(b, a))))
        };
        for _ in 0..2000 {
            if pairs(&w, 2) {
                break;
            }
            w.round(&gh, &[2]);
        }
        assert!(pairs(&w, 2), "the first two linked");
        assert!(
            !w.linked(2, 0) && !w.linked(2, 1),
            "the third had not signed in"
        );
        for _ in 0..4000 {
            if pairs(&w, 3) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(pairs(&w, 3), "the late one linked to both, both ways");
        // The old computer links to the laptop by a code typed by hand: its row is not the account's.
        let now = w.now;
        let code = w.m[1].device_code(now).unwrap().code;
        let (lo, hi) = w.m.split_at_mut(3);
        let (laptop, old) = (&mut lo[1], &mut hi[0]);
        let r = old
            .redeem_blocking(&code, true, now, || laptop.pump(now).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let ask = laptop.book.pending()[0].id.clone();
        laptop.approve_join_as(&ask, true, None, now).unwrap();
        for _ in 0..200 {
            w.round(&gh, &[]);
            let held: Vec<String> = (w.m[3].device_list().confirm.iter())
                .map(|c| c.request.clone())
                .collect();
            for k in held {
                w.m[3].confirm_pairing(&k, true, w.now).unwrap();
            }
            if w.linked(1, 3) && w.linked(3, 1) {
                break;
            }
        }
        assert!(w.linked(1, 3), "the old computer linked by its code");
        let rows = w.m[1].device_list().devices;
        let says = |key: String| (rows.iter()).find(|d| d.key == key).map(|d| d.account);
        for other in [0, 2] {
            assert_eq!(
                says(w.m[other].key().to_hex()),
                Some(true),
                "computer {other} came through the account"
            );
        }
        assert_eq!(
            says(w.m[3].key().to_hex()),
            Some(false),
            "a typed code is not the account"
        );
        assert!(!rows[0].account, "this computer's own row");
    }

    /// A computer the account links is one of the person's own computers like any other: a member of the device circle
    /// on both sides, on the same row a typed device code gives (a computer, not a served client). The New picker and
    /// every list of the person's computers read that circle and those rows.
    #[test]
    fn a_computer_the_account_links_is_a_full_member_of_the_circle() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_other", "mallory"),
        ]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Rae's laptop", Some("tok_laptop")),
                ("Other box", Some("tok_other")),
            ],
        );
        let member = |w: &World, a: usize, b: usize| {
            (w.m[a].social.circle()).is_some_and(|c| c.is_member(&w.m[b].key()))
        };
        for _ in 0..2000 {
            if member(&w, 0, 1) && member(&w, 1, 0) {
                break;
            }
            w.round(&gh, &[]);
        }
        for (a, b) in [(0, 1), (1, 0)] {
            assert!(member(&w, a, b), "{b} is in {a}'s circle");
            let key = w.m[b].key().to_hex();
            let rows = w.m[a].device_list().devices;
            let row = rows.iter().find(|d| d.key == key).expect("listed");
            assert!(
                !row.this && !row.remote && row.account,
                "a computer of the person's: {row:?}"
            );
        }
        assert!(
            !member(&w, 0, 2) && !member(&w, 2, 0) && !member(&w, 1, 2),
            "control: a computer on another account is in no circle of the person's"
        );
    }

    /// Three computers sign in to one account at once: in every order of their keys, and with any one of them reading
    /// the list only every other round (the app reuses a list it read for a while), all three link with nothing typed,
    /// each pair once (one hosts), and every link settles (no number left to compare, no yes held) well within a device
    /// code's life. A computer whose ask on another's code still waited left that one a code too, once it had more
    /// links than the other's line said: each said yes to the other's ask, and each kept a number on the other's row
    /// for the code's whole life (the macOS check, 16 runs of 100, with the home computer's key the highest).
    #[test]
    fn three_computers_signing_in_at_once_link_once_in_every_order_of_their_keys() {
        let mut failed = vec![];
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            for late in [None, Some(0), Some(1), Some(2)] {
                failed.extend(three_at_once(order, late).err());
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// `order[i]`: where computer i's key falls among the three, 0 the lowest. `late`: the computer that reads the
    /// list only every other round.
    fn three_at_once(order: [usize; 3], late: Option<usize>) -> Result<(), String> {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_0", "octo"), ("tok_1", "octo"), ("tok_2", "octo")]);
        let mut by_key: Vec<Option<Machine>> =
            (0..3).map(|_| Some(machine(&net, "Desk PC"))).collect();
        by_key.sort_by_key(|m| m.as_ref().unwrap().key().to_hex());
        let mut m: Vec<Machine> = order.iter().map(|&r| by_key[r].take().unwrap()).collect();
        m[0].set_device_name("Studio");
        let mut w = World {
            m,
            l: (0..3).map(|_| Linker::default()).collect(),
            tok: vec![Some("tok_0"), Some("tok_1"), Some("tok_2")],
            now: T0,
        };
        let calm = |m: &Machine| {
            let l = m.device_list();
            l.confirm.is_empty() && l.devices.iter().all(|d| d.pair_number.is_none())
        };
        let pairs = [(0, 1), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)];
        let mut slow = false;
        // Within a device code's life: a number held until the code ends is a number the person sees for that long.
        while w.now < T0 + seq_peer::codes::DEVICE_TTL_MS {
            if pairs.iter().all(|&(a, b)| w.linked(a, b)) && w.m.iter().all(calm) {
                for (a, b) in pairs {
                    let hosts = |x: usize, y: usize| {
                        let k = w.m[y].key();
                        (w.m[x].social.devices().iter()).any(|d| d.key == k && d.host)
                    };
                    if hosts(a, b) && hosts(b, a) {
                        return Err(format!(
                            "keys {order:?}, late {late:?}: {a} and {b} each host the other"
                        ));
                    }
                }
                return Ok(());
            }
            slow = !slow;
            let skip: Vec<usize> = late.filter(|_| slow).into_iter().collect();
            w.round(&gh, &skip);
        }
        let unlinked: Vec<_> = pairs
            .into_iter()
            .filter(|&(a, b)| !w.linked(a, b))
            .collect();
        let restless: Vec<_> = (0..3).filter(|&i| !calm(&w.m[i])).collect();
        Err(format!(
            "keys {order:?}, late {late:?}: not linked {unlinked:?}, not settled {restless:?}"
        ))
    }

    /// When the account links two computers, each one says so once: the other is listed as joined until its person
    /// has been told, a later round does not list it again, and a removed one is not listed. Nothing is listed before
    /// a link.
    #[test]
    fn each_computer_the_account_links_is_told_once() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Rae's laptop", Some("tok_laptop")),
            ],
        );
        w.round(&gh, &[]);
        assert!(
            joined(&w.m[0]).is_empty() && joined(&w.m[1]).is_empty(),
            "control: nothing before a link"
        );
        for _ in 0..2000 {
            if w.linked(0, 1) && w.linked(1, 0) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(w.linked(0, 1) && w.linked(1, 0), "linked");
        let names = |m: &Machine| joined(m).into_iter().map(|j| j.name).collect::<Vec<_>>();
        assert_eq!(
            names(&w.m[0]),
            ["Rae's laptop"],
            "the home PC says the laptop joined"
        );
        assert_eq!(
            names(&w.m[1]),
            ["Home PC"],
            "and the laptop says the home PC did"
        );
        let laptop = w.m[1].key().to_hex();
        assert_eq!(joined(&w.m[0])[0].key, laptop);
        joined_seen(&mut w.m[0], &laptop).unwrap();
        w.round(&gh, &[]);
        assert!(joined(&w.m[0]).is_empty(), "said once");
        let home = w.m[0].key().to_hex();
        let now = w.now;
        w.m[1].unlink(&home, now).unwrap();
        assert!(
            joined(&w.m[1]).is_empty(),
            "a removed computer is not listed"
        );
        w.round(&gh, &[]);
        assert!(
            untold(&mut w.m[1]).unwrap().is_empty(),
            "nor kept, should it link again by a typed code"
        );
    }

    /// A device code read from the account's list by a computer the account does not list (a leaked gist address)
    /// asks, and the ask waits for its person's yes: the account's list is what says yes on its own.
    /// With a host chosen, a computer new to the account joins on the host: its first link is with the host, not with
    /// the other computer, which would leave it a code by the rule (it hosts the first link). Once in the circle it
    /// links with the others by the rule. Control: the
    /// first two link by the rule, with no host yet.
    #[test]
    fn a_new_computer_links_on_the_host() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_a", "octo"), ("tok_b", "octo"), ("tok_c", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_a")),
                ("Rae's laptop", Some("tok_b")),
                ("Desk", Some("tok_c")),
            ],
        );
        for _ in 0..40 {
            w.round(&gh, &[2]);
        }
        assert!(
            w.linked(0, 1) && w.linked(1, 0),
            "control: the first two link"
        );
        // The host is the one that did not host their link: the other one has the link it hosts and would leave the
        // new computer a code by the rule.
        let k1 = w.m[1].key();
        let zero_hosts = (w.m[0].social.devices().iter()).any(|d| d.key == k1 && d.host);
        let host = if zero_hosts { 1 } else { 0 };
        let hk = w.m[host].key();
        for m in &mut w.m[..2] {
            m.set_device_host(Some(hk));
        }
        let mut first = vec![];
        for _ in 0..40 {
            w.round(&gh, &[]);
            first = (w.m[2].social.devices().iter()).map(|d| d.key).collect();
            if !first.is_empty() {
                break;
            }
        }
        assert_eq!(
            first,
            vec![hk],
            "the new computer's first link is not with the host"
        );
    }

    #[test]
    fn a_key_the_account_does_not_list_still_waits_for_a_yes() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Rae's laptop", Some("tok_laptop")),
                ("Stranger", None),
            ],
        );
        // The lower key hosts. Both list themselves once, then the other one sits out: the host leaves it a code
        // that nobody uses yet.
        let (host, joiner) = if w.m[0].key().to_hex() < w.m[1].key().to_hex() {
            (0, 1)
        } else {
            (1, 0)
        };
        w.round(&gh, &[]);
        for _ in 0..5 {
            w.round(&gh, &[joiner]);
        }
        let invites = gh.board_of("octo").invites;
        assert_eq!(invites.len(), 1, "the host left the other computer a code");
        assert_eq!(invites[0].from, w.m[host].key().to_hex());
        let code = invites[0].code.clone();
        let now = w.now;
        let (lo, hi) = w.m.split_at_mut(2);
        let (maker, stranger) = (&mut lo[host], &mut hi[0]);
        let r = stranger
            .redeem_blocking(&code, true, now, || maker.pump(now).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        for _ in 0..20 {
            w.round(&gh, &[joiner]);
        }
        let stranger = w.m[2].key();
        assert!(
            (w.m[host].book.pending().iter()).any(|r| r.key == stranger),
            "the stranger's ask still waits for a yes"
        );
        assert!(!w.linked(host, 2) && !w.linked(2, host));
    }

    /// A computer another one removed does not link by the account again on its own: not with a computer new to the
    /// account, which knows nothing of the removal, and not after it starts again from its store. Control: the remover,
    /// never removed, links with the new computer with nothing typed. Once the person at the removed computer asks
    /// again, its ask waits for a yes on another computer, and that yes links it. That holds when the new computer
    /// hosts its link with the remover, so the circle they share starts there and does not know the removal.
    #[test]
    fn a_removed_computer_links_by_the_account_again_only_when_the_person_at_it_asks() {
        for desk_hosts in [true, false] {
            removed_asks_again(desk_hosts);
        }
    }

    fn removed_asks_again(desk_hosts: bool) {
        use super::super::machine::NetFactory;
        use super::super::net::Net;
        use super::super::testing::MemVault;
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_desk", "octo"),
        ]);
        let (dir, vault) = (tempfile::tempdir().unwrap(), MemVault::default());
        let open = || {
            let n = net.clone();
            let f: NetFactory =
                Box::new(move |id, _| Ok(Box::new(n.join(id.key())) as Box<dyn Net>));
            let mut m = Machine::open(dir.path(), &vault, "Rae", f, T0).unwrap();
            m.acknowledge(T0).unwrap();
            m.set_device_name("Rae's laptop");
            m
        };
        let mut w = World::new(&net, &[("Home PC", None), ("Desk PC", None)]);
        // Neither has linked anything when they meet, so the lower key hosts their link.
        let (home, desk) = match (w.m[1].key() < w.m[0].key()) == desk_hosts {
            true => (0, 1),
            false => (1, 0),
        };
        w.m[home].set_device_name("Home PC");
        w.m[desk].set_device_name("Desk PC");
        w.tok[home] = Some("tok_home");
        w.m.push(open());
        w.l.push(Linker::default());
        w.tok.push(Some("tok_laptop"));
        let laptop = 2;
        for _ in 0..2000 {
            if w.linked(home, laptop) && w.linked(laptop, home) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(w.linked(home, laptop) && w.linked(laptop, home));
        let gone = w.m[laptop].key();
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        let ended = |w: &World| {
            (w.m[laptop].device_list().ended_there.into_iter())
                .map(|e| e.name)
                .collect::<Vec<_>>()
        };
        for _ in 0..200 {
            if !ended(&w).is_empty() {
                break;
            }
            w.round(&gh, &[]);
        }
        assert_eq!(ended(&w), ["Home PC"], "the laptop heard it was removed");
        // The home PC stops reading the account; the desk signs in, new to it.
        w.tok[home] = None;
        w.tok[desk] = Some("tok_desk");
        let stays_out = |w: &mut World, what: &str| {
            for i in 0..400 {
                w.round(&gh, &[]);
                assert!(
                    !w.linked(laptop, desk) && !w.linked(desk, laptop),
                    "{what}: the removed laptop linked the new desk in round {i}"
                );
            }
        };
        stays_out(&mut w, "removed");
        drop(w.m.remove(laptop));
        w.m.push(open());
        w.l[laptop] = Linker::default();
        assert_eq!(w.m[laptop].key(), gone, "the same computer");
        stays_out(&mut w, "after a restart");
        w.tok[home] = Some("tok_home");
        for _ in 0..4000 {
            if w.linked(home, desk) && w.linked(desk, home) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(
            w.linked(home, desk) && w.linked(desk, home),
            "control: the home PC and the desk link with nothing typed"
        );
        assert!(w.m[laptop].link_by_account_again().unwrap());
        let asked =
            |w: &World| (0..2).find(|&i| (w.m[i].book.pending().iter()).any(|r| r.key == gone));
        for _ in 0..4000 {
            if asked(&w).is_some() {
                break;
            }
            w.round(&gh, &[]);
        }
        let at = asked(&w).expect("the laptop asked one of the person's computers");
        for i in 0..200 {
            w.round(&gh, &[]);
            assert!(
                !w.linked(laptop, home) && !w.linked(laptop, desk),
                "desk hosts: {desk_hosts}, linked with no yes in round {i}"
            );
        }
        assert_eq!(
            (0..2)
                .map(|i| (w.m[i].book.pending().iter())
                    .filter(|r| r.key == gone)
                    .count())
                .sum::<usize>(),
            1,
            "one ask, waiting"
        );
        let id = (w.m[at].book.pending().iter())
            .find(|r| r.key == gone)
            .map(|r| r.id.clone())
            .unwrap();
        let now = w.now;
        w.m[at].approve_join_as(&id, true, None, now).unwrap();
        for _ in 0..4000 {
            if w.linked(laptop, at) && w.linked(at, laptop) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(
            w.linked(laptop, at) && w.linked(at, laptop),
            "the person's yes links it again"
        );
        assert_eq!(w.m[laptop].rejoin(), None);
    }

    /// A removed computer's ask that the person refused can be made again at once: the refusal ends the code it came on,
    /// so the computer that refused leaves a fresh one, and the next ask waits for the person there again. Before, the
    /// refused code stayed on the list for the rest of its ten minutes, and the asker never uses a code twice.
    #[test]
    fn a_refused_ask_to_link_again_can_be_made_again_at_once() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Laptop", Some("tok_laptop")),
            ],
        );
        let (home, laptop) = (0, 1);
        for _ in 0..2000 {
            if w.linked(home, laptop) && w.linked(laptop, home) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(w.linked(home, laptop) && w.linked(laptop, home));
        let gone = w.m[laptop].key();
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        for _ in 0..200 {
            if w.m[laptop].rejoin() == Some(Rejoin::Out) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert_eq!(w.m[laptop].rejoin(), Some(Rejoin::Out));
        let ask = |w: &World| {
            (w.m[home].book.pending().iter())
                .find(|r| r.key == gone)
                .map(|r| r.id.clone())
        };
        for refused in [false, true] {
            assert!(w.m[laptop].link_by_account_again().unwrap());
            // Well inside the refused code's ten minutes.
            for _ in 0..200 {
                if ask(&w).is_some() {
                    break;
                }
                w.round(&gh, &[]);
            }
            let id = ask(&w).unwrap_or_else(|| {
                panic!("refused before: {refused}, the laptop's ask never reached the home PC")
            });
            let now = w.now;
            if !refused {
                w.m[home]
                    .approve_join_by_person(&id, false, None, now)
                    .unwrap();
                w.round(&gh, &[]);
                assert!(!w.linked(laptop, home), "a no links nothing");
                continue;
            }
            w.m[home]
                .approve_join_by_person(&id, true, None, now)
                .unwrap();
        }
        for _ in 0..2000 {
            if w.linked(laptop, home) && w.linked(home, laptop) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(w.linked(laptop, home) && w.linked(home, laptop));
        assert_eq!(w.m[laptop].rejoin(), None);
    }

    /// A removed computer whose clock runs behind the remover's keeps the link its person's yes made, while the account's
    /// list still holds its removal unanswered (the computer that said yes has not read the list since). It read that
    /// line while it was out, so the line is behind it whatever its clock says. Before, it weighed the line's time, on
    /// the remover's clock, against the new link's, on its own, and dropped the link the yes had just made.
    #[test]
    fn a_removed_computer_whose_clock_runs_behind_keeps_the_link_its_person_s_yes_made() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Laptop", Some("tok_laptop")),
            ],
        );
        let (home, laptop) = (0, 1);
        // Five minutes behind: inside the device code's life the links allow a clock to be behind.
        let behind = [0, 5 * 60 * 1000];
        for _ in 0..2000 {
            if w.linked(home, laptop) && w.linked(laptop, home) {
                break;
            }
            w.round_at(&gh, &[], &behind);
        }
        assert!(w.linked(home, laptop) && w.linked(laptop, home));
        let gone = w.m[laptop].key();
        let unanswered = |gh: &FakeGitHub| {
            (fetch(gh, "tok_home").unwrap().board.removed.iter())
                .any(|r| r.key == gone.to_hex() && !r.yes)
        };
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        for _ in 0..200 {
            if w.m[laptop].rejoin() == Some(Rejoin::Out) && unanswered(&gh) {
                break;
            }
            w.round_at(&gh, &[], &behind);
        }
        assert_eq!(w.m[laptop].rejoin(), Some(Rejoin::Out));
        assert!(unanswered(&gh), "the home PC wrote the removal");
        assert!(w.m[laptop].link_by_account_again().unwrap());
        let ask = |w: &World| {
            (w.m[home].book.pending().iter())
                .find(|r| r.key == gone)
                .map(|r| r.id.clone())
        };
        for _ in 0..400 {
            if ask(&w).is_some() {
                break;
            }
            w.round_at(&gh, &[], &behind);
        }
        let id = ask(&w).expect("the laptop asked the home PC");
        let now = w.now;
        (w.m[home])
            .approve_join_by_person(&id, true, None, now)
            .unwrap();
        // The home PC reads the list no more for now, so its yes is not on it yet.
        for _ in 0..400 {
            if w.direct(laptop, home) && w.direct(home, laptop) {
                break;
            }
            w.round_at(&gh, &[home], &behind);
        }
        assert!(
            w.direct(laptop, home) && w.direct(home, laptop),
            "the yes links it"
        );
        for i in 0..100 {
            w.round_at(&gh, &[home], &behind);
            assert!(
                w.direct(laptop, home) && w.m[laptop].rejoin().is_none(),
                "the laptop dropped the link its person's yes made, in round {i}"
            );
        }
        assert!(
            unanswered(&gh),
            "control: the removal is still on the list, unanswered"
        );
        for _ in 0..400 {
            if !unanswered(&gh) {
                break;
            }
            w.round_at(&gh, &[], &behind);
        }
        assert!(!unanswered(&gh), "the home PC's yes answers it there");
        assert!(w.direct(laptop, home) && w.m[laptop].rejoin().is_none());
    }

    /// A yes answers only the removals made before it, whatever the clocks say: the person says yes on the home PC to
    /// the removed laptop's ask, the link is made, and the laptop is removed again inside the device code's life, once
    /// by the home PC and once by the desk. That removal stays on the list unanswered, its remover holds it, and a
    /// computer new to the account holds the laptop out. Before, the home PC kept its yes for ten minutes and answered
    /// every removal of the key in that time, a later one too.
    #[test]
    fn a_yes_answers_no_removal_made_after_it() {
        for by_desk in [false, true] {
            removed_again_after_a_yes(by_desk);
        }
    }

    fn removed_again_after_a_yes(by_desk: bool) {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_desk", "octo"),
            ("tok_new", "octo"),
        ]);
        let mut w = three_linked(&net, &gh, &["Build Box"]);
        let (home, laptop, desk, new) = (0, 1, 2, 3);
        let gone = w.m[laptop].key();
        let home_key = w.m[home].key();
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        let heard = |w: &World| {
            w.m[laptop].rejoin() == Some(Rejoin::Out) && line_on(&gh, gone, home_key).is_some()
        };
        assert!(w.until(&gh, &[], 200, heard), "removed, and on the list");
        // The desk sits the rounds out, so the laptop's ask goes to the home PC.
        assert!(w.m[laptop].link_by_account_again().unwrap());
        assert!(w.until(&gh, &[desk], 400, |w| w.ask_of(home, gone).is_some()));
        let id = w.ask_of(home, gone).unwrap_or_default();
        let yes_at = w.now;
        (w.m[home])
            .approve_join_by_person(&id, true, None, yes_at)
            .unwrap();
        // The desk has it again by the circle's word.
        let back = |w: &World| {
            w.both(home, laptop) && w.linked(desk, laptop) && line_on(&gh, gone, home_key).is_none()
        };
        assert!(w.until(&gh, &[], 600, back), "the yes links it again");
        let remover = if by_desk { desk } else { home };
        let by = w.m[remover].key();
        let now = w.now;
        assert!(
            now - yes_at < seq_peer::codes::DEVICE_TTL_MS,
            "inside the code's life"
        );
        assert!(w.m[remover].unlink(&gone.to_hex(), now).unwrap());
        w.tok[new] = Some("tok_new");
        assert!(w.until(&gh, &[], 20, |_| line_on(&gh, gone, by).is_some()));
        for i in 0..100 {
            w.round(&gh, &[]);
            assert!(
                line_on(&gh, gone, by).is_some_and(|r| !r.yes),
                "by the desk: {by_desk}: the yes answered the later removal in round {i}"
            );
            assert!(
                w.m[remover].removed_keys().contains(&gone),
                "by the desk: {by_desk}: the remover let it go in round {i}"
            );
            assert!(!w.linked(new, laptop), "by the desk: {by_desk}: round {i}");
        }
        assert!(
            w.until(&gh, &[], 400, |w| w.both(new, home)),
            "control: the new computer links with the home PC"
        );
        assert!(!w.linked(new, laptop) && !w.linked(laptop, new));
    }

    /// The home PC links the laptop again by a typed code and removes it again before it next reads the list: that is
    /// a new removal, on the list unanswered, though the desk's yes answered the first one, and so it is with the home
    /// PC's clock set back between the two. Before, the home PC wrote the second with the first's time, the same line
    /// as the first, and the answer the desk kept answered it for good; with the clock set back, the circle named the
    /// first removal as the newer one and the home PC wrote the first's line again.
    #[test]
    fn a_second_removal_before_the_remover_reads_the_list_is_a_new_one() {
        for set_back in [false, true] {
            second_removal(set_back);
        }
    }

    fn second_removal(set_back: bool) {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_desk", "octo"),
        ]);
        let mut w = three_linked(&net, &gh, &[]);
        let (home, laptop, desk) = (0, 1, 2);
        let gone = w.m[laptop].key();
        let home_key = w.m[home].key();
        let first = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), first).unwrap());
        let heard = |w: &World| {
            w.m[laptop].rejoin() == Some(Rejoin::Out) && line_on(&gh, gone, home_key).is_some()
        };
        assert!(w.until(&gh, &[], 200, heard), "removed, and on the list");
        // From here the home PC reads the list no more (it still pumps): the laptop's ask goes to the desk.
        assert!(w.m[laptop].link_by_account_again().unwrap());
        assert!(w.until(&gh, &[home], 400, |w| w.ask_of(desk, gone).is_some()));
        let id = w.ask_of(desk, gone).unwrap_or_default();
        let now = w.now;
        (w.m[desk])
            .approve_join_by_person(&id, true, None, now)
            .unwrap();
        let answered =
            |w: &World| w.both(desk, laptop) && line_on(&gh, gone, home_key).is_some_and(|r| r.yes);
        assert!(
            w.until(&gh, &[home], 600, answered),
            "the desk's yes answers the first"
        );
        // The home PC's person links the laptop again by a code typed there, and removes it again.
        let now = w.now;
        let pair = w.m[home].device_code(now).unwrap();
        let (lo, hi) = w.m.split_at_mut(1);
        let r =
            (hi[0].redeem_blocking(&pair.code, true, now, || lo[0].pump(now).unwrap())).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let id = w.ask_of(home, gone).unwrap_or_default();
        (w.m[home])
            .approve_join_by_person(&id, true, None, now)
            .unwrap();
        assert!(
            w.until(&gh, &[home], 400, |w| w.both(home, laptop)),
            "linked by hand"
        );
        // Past the yeses' ten minutes: only what the desk kept of its answer could answer it.
        w.now += 11 * 60_000;
        let now = if set_back { first - 60_000 } else { w.now };
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        let new = |gh: &FakeGitHub| line_on(gh, gone, home_key).filter(|r| !r.yes);
        assert!(
            w.until(&gh, &[], 20, |_| new(&gh).is_some()),
            "set back: {set_back}: the second removal is on the list"
        );
        for i in 0..100 {
            w.round(&gh, &[]);
            assert!(
                new(&gh).is_some(),
                "set back: {set_back}: the first one's answer answered the second in round {i}"
            );
            assert!(
                w.m[home].removed_keys().contains(&gone),
                "set back: {set_back}: let go in round {i}"
            );
        }
    }

    /// A remover that was off writes its removal when it is back, long after the person's yes on another computer linked
    /// the removed one again: the line is behind that link, and the laptop keeps it whatever the times say. Before, the
    /// line's time (that of the write) was newer than the link, and the laptop dropped the link the yes made.
    #[test]
    fn a_removal_written_long_after_a_yes_leaves_the_link_the_yes_made() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_desk", "octo"),
        ]);
        let mut w = three_linked(&net, &gh, &[]);
        let (home, laptop, desk) = (0, 1, 2);
        let gone = w.m[laptop].key();
        let home_key = w.m[home].key();
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        // The circle tells the others; the home PC goes off before it writes the list.
        let heard = |w: &World| w.m[laptop].rejoin() == Some(Rejoin::Out);
        assert!(w.until(&gh, &[home], 200, heard), "the laptop heard");
        assert!(
            line_on(&gh, gone, home_key).is_none(),
            "not on the list yet"
        );
        assert!(w.m[laptop].link_by_account_again().unwrap());
        for _ in 0..400 {
            if w.ask_of(desk, gone).is_some() {
                break;
            }
            w.round_off(&gh, &[home]);
        }
        let id = w.ask_of(desk, gone).expect("the laptop asked the desk");
        let now = w.now;
        (w.m[desk])
            .approve_join_by_person(&id, true, None, now)
            .unwrap();
        for _ in 0..400 {
            if w.both(desk, laptop) {
                break;
            }
            w.round_off(&gh, &[home]);
        }
        assert!(w.both(desk, laptop), "the yes links it again");
        w.now += 11 * 60_000;
        let mut written = false;
        for i in 0..100 {
            w.round(&gh, &[]);
            written |= line_on(&gh, gone, home_key).is_some();
            assert!(
                w.both(desk, laptop) && w.m[laptop].rejoin().is_none(),
                "the laptop dropped the link the yes made, in round {i}"
            );
        }
        assert!(
            written,
            "control: the home PC wrote its removal when it came back"
        );
    }

    /// Two removed computers linked to each other by a code typed by hand answer neither's removal: a removed computer
    /// answers nothing on the account's list, then or once it is back in. Before, each one's yes to the other answered
    /// the other's removal there, and the home PC let both go; then the yes the desk said while out answered the
    /// laptop's removal once the home PC's person let the desk back in.
    #[test]
    fn two_removed_computers_linked_by_hand_answer_neither_removal() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_desk", "octo"),
        ]);
        let mut w = three_linked(&net, &gh, &[]);
        let (home, laptop, desk) = (0, 1, 2);
        let (gone, desk_key, home_key) = (w.m[laptop].key(), w.m[desk].key(), w.m[home].key());
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        assert!(w.m[home].unlink(&desk_key.to_hex(), now).unwrap());
        let out = |w: &World, i: usize, k: KeyId| {
            w.m[i].rejoin() == Some(Rejoin::Out) && line_on(&gh, k, home_key).is_some()
        };
        let heard = |w: &World| out(w, laptop, gone) && out(w, desk, desk_key);
        assert!(
            w.until(&gh, &[], 300, heard),
            "both removed, and on the list"
        );
        // The desk shows a code, the laptop's person types it, and the person says yes on both.
        let now = w.now;
        let pair = w.m[desk].device_code(now).unwrap();
        let (lo, hi) = w.m.split_at_mut(2);
        let r =
            (lo[1].redeem_blocking(&pair.code, true, now, || hi[0].pump(now).unwrap())).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let id = w.ask_of(desk, gone).unwrap_or_default();
        (w.m[desk])
            .approve_join_by_person(&id, true, None, now)
            .unwrap();
        let held = |w: &World| {
            (w.m[laptop].device_list().confirm.iter()).any(|c| c.request == desk_key.to_hex())
        };
        assert!(
            w.until(&gh, &[], 200, held),
            "the desk's yes waits on the laptop"
        );
        let now = w.now;
        (w.m[laptop])
            .confirm_pairing_by_person(&desk_key.to_hex(), true, now)
            .unwrap();
        assert!(
            w.until(&gh, &[], 200, |w| w.both(desk, laptop)),
            "linked by hand"
        );
        for i in 0..100 {
            w.round(&gh, &[]);
            for k in [gone, desk_key] {
                assert!(
                    line_on(&gh, k, home_key).is_some_and(|r| !r.yes),
                    "a removed computer answered another's removal in round {i}"
                );
                assert!(w.m[home].removed_keys().contains(&k), "let go in round {i}");
            }
        }
        // The home PC's person links the desk again by a code typed there: the desk is back in.
        w.by_hand(home, desk);
        let back = |w: &World| w.both(home, desk) && line_on(&gh, desk_key, home_key).is_none();
        assert!(w.until(&gh, &[], 400, back), "control: the desk is back in");
        for i in 0..100 {
            w.round(&gh, &[]);
            assert!(
                line_on(&gh, gone, home_key).is_some_and(|r| !r.yes),
                "the yes the desk said while out answered the laptop's removal in round {i}"
            );
            assert!(
                w.m[home].removed_keys().contains(&gone),
                "let go in round {i}"
            );
        }
    }

    /// A computer that is out writes no removal on the account's list: the laptop removed the desk while it read no
    /// list, the person's yes on the home PC let the desk back in, and the home PC then removed the laptop. Back on the
    /// list and out, the laptop writes nothing, and the desk stays in. Before, it wrote its old removal of the desk with
    /// no entries, which the desk could place nowhere, and the desk put itself out.
    #[test]
    fn a_computer_that_is_out_writes_no_removal() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_desk", "octo"),
        ]);
        let mut w = three_linked(&net, &gh, &[]);
        let (home, laptop, desk) = (0, 1, 2);
        let (gone, desk_key, laptop_key) = (w.m[laptop].key(), w.m[desk].key(), w.m[laptop].key());
        // From here the laptop reads no list until it is out.
        let now = w.now;
        assert!(w.m[laptop].unlink(&desk_key.to_hex(), now).unwrap());
        let heard = |w: &World| w.m[desk].rejoin() == Some(Rejoin::Out);
        assert!(w.until(&gh, &[laptop], 200, heard), "the desk heard");
        assert!(w.m[desk].link_by_account_again().unwrap());
        let asked = |w: &World| w.ask_of(home, desk_key).is_some();
        assert!(
            w.until(&gh, &[laptop], 400, asked),
            "the desk asked the home PC"
        );
        let id = w.ask_of(home, desk_key).unwrap_or_default();
        let now = w.now;
        (w.m[home])
            .approve_join_by_person(&id, true, None, now)
            .unwrap();
        let back = |w: &World| w.both(home, desk) && w.m[desk].rejoin().is_none();
        assert!(
            w.until(&gh, &[laptop], 400, back),
            "the yes lets the desk back in"
        );
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        let out = |w: &World| w.m[laptop].rejoin() == Some(Rejoin::Out);
        assert!(w.until(&gh, &[laptop], 200, out), "the laptop is out");
        for i in 0..100 {
            w.round(&gh, &[]);
            assert!(
                line_on(&gh, desk_key, laptop_key).is_none(),
                "the laptop, out, wrote its removal of the desk in round {i}"
            );
            assert!(
                w.both(home, desk) && w.m[desk].rejoin().is_none(),
                "the desk put itself out in round {i}"
            );
        }
        let home_key = w.m[home].key();
        assert!(
            line_on(&gh, gone, home_key).is_some(),
            "control: the home PC's removal is on the list"
        );
    }

    /// Remove, ask again, yes, in a row: the home PC's line goes on the list only once the laptop's ask is made, so the
    /// laptop first reads it while the ask waits, and the desk's yes links it. Neither the step on the list kept from
    /// the round that took the yes, nor a fresh read before the desk's answer is on the list and before the circle has
    /// come, puts it out again. Before, either one did. Control: a removal made after the yes still puts it out
    /// ([`a_yes_answers_no_removal_made_after_it`]).
    #[test]
    fn a_computer_a_yes_just_linked_is_not_put_out_by_the_removal_before_it() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_desk", "octo"),
        ]);
        let mut w = three_linked(&net, &gh, &[]);
        let (home, laptop, desk) = (0, 1, 2);
        let (gone, home_key) = (w.m[laptop].key(), w.m[home].key());
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        // The home PC reads no list until the laptop's ask is made.
        let heard = |w: &World| w.m[laptop].rejoin() == Some(Rejoin::Out);
        assert!(w.until(&gh, &[home], 200, heard), "the laptop heard");
        assert!(w.m[laptop].link_by_account_again().unwrap());
        let asked = |w: &World| {
            w.m[laptop].rejoin() == Some(Rejoin::Asked) && w.ask_of(desk, gone).is_some()
        };
        assert!(w.until(&gh, &[home], 400, asked), "asked");
        assert!(
            line_on(&gh, gone, home_key).is_none(),
            "control: not on the list yet"
        );
        let on = |_: &World| line_on(&gh, gone, home_key).is_some();
        assert!(
            w.until(&gh, &[laptop, desk], 4, on),
            "the home PC writes it"
        );
        w.round(&gh, &[]);
        assert_eq!(
            w.m[laptop].rejoin(),
            Some(Rejoin::Asked),
            "read while it asks"
        );
        let id = w.ask_of(desk, gone).unwrap_or_default();
        let now = w.now;
        (w.m[desk])
            .approve_join_by_person(&id, true, None, now)
            .unwrap();
        // From here the home PC and the desk read no list (the line stays as it is), and the laptop runs its own
        // background round.
        let mut lp = Looper {
            linker: std::mem::take(&mut w.l[laptop]),
            ..Looper::default()
        };
        let pass = |w: &mut World, lp: &mut Looper| {
            let now = w.now;
            let m = &mut w.m[laptop];
            let tok = || Some("tok_laptop".to_string());
            lp.pass(&gh, &tok, &gone.to_hex(), now, |l, b, fresh| {
                l.step_read(m, b, fresh, now)
            })
        };
        let mut took = false;
        for _ in 0..400 {
            w.now += BUSY_MS;
            pass(&mut w, &mut lp);
            if w.m[laptop].rejoin().is_none() {
                took = true;
                break;
            }
            w.round(&gh, &[home, laptop, desk]);
        }
        assert!(took && w.direct(laptop, desk), "the yes links it");
        let linked = |w: &World| w.direct(laptop, desk) && w.m[laptop].rejoin().is_none();
        w.now += BUSY_MS;
        assert!(
            pass(&mut w, &mut lp).is_none(),
            "control: a step on the kept list"
        );
        assert!(linked(&w), "the step on the kept list put it out");
        w.now += ROUND_MS;
        assert!(pass(&mut w, &mut lp).is_some(), "control: a fresh read");
        assert!(
            w.m[laptop].social.circle().is_none()
                && line_on(&gh, gone, home_key).is_some_and(|r| !r.yes),
            "control: before the circle and the answer"
        );
        assert!(linked(&w), "a fresh read before the answer put it out");
        w.l[laptop] = std::mem::take(&mut lp.linker);
        for i in 0..100 {
            w.round(&gh, &[]);
            assert!(linked(&w), "put out in round {i}");
        }
        assert!(
            !w.m[home].removed_keys().contains(&gone),
            "the desk's yes answers the removal"
        );
    }

    /// Only the person's yes to a computer link answers a removal: a yes on the desk to the removed laptop's ask to be a
    /// friend, on the home PC to its ask to link as a server over SSH, or on the desk to the server link the laptop
    /// offers (held there, then said again with nothing held) answers none, and the home PC holds it. Before, a yes to
    /// any ask from the key answered it, a server's link let the removal go on the computer that made it, and a confirm
    /// answered whatever it confirmed. An ask to join a chat or a team of the person's own is refused before any yes (the
    /// laptop's person is in it already), so it is not here. Control: the yes on the desk to its ask to link again
    /// answers it.
    #[test]
    fn only_a_yes_to_a_computer_link_answers_a_removal() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_desk", "octo"),
        ]);
        let mut w = three_linked(&net, &gh, &[]);
        let (home, laptop, desk) = (0, 1, 2);
        let (gone, home_key) = (w.m[laptop].key(), w.m[home].key());
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        let heard = |w: &World| {
            w.m[laptop].rejoin() == Some(Rejoin::Out) && line_on(&gh, gone, home_key).is_some()
        };
        assert!(w.until(&gh, &[], 200, heard), "removed, and on the list");
        // Each ask, and the computer whose person says yes to it; the server's last, on the home PC, after the control
        // (that link ends the laptop's own word that it was removed, so it would ask nothing more).
        let says = |w: &mut World, at: usize, kind: &str, into: &Value| {
            let now = w.now;
            let made = (w.m[at].create_invite(kind, Some(into.clone()), false, None, now)).unwrap();
            let code = made["code"].as_str().unwrap_or_default().to_string();
            let (lo, hi) = w.m.split_at_mut(laptop + 1);
            let (h, l) = lo.split_at_mut(laptop);
            let maker = if at == home { &mut h[0] } else { &mut hi[0] };
            let r = (l[0].redeem_blocking(&code, true, now, || maker.pump(now).unwrap())).unwrap();
            assert_eq!(r["reply"], "pending", "{into}: {r}");
            let id = w.ask_of(at, gone).unwrap_or_else(|| gone.to_hex());
            let said = (w.m[at]).approve_join_by_person(&id, true, None, now);
            assert!(said.is_ok(), "{into}: {said:?}");
        };
        let holds = |w: &mut World, into: &Value| {
            for i in 0..50 {
                w.round(&gh, &[]);
                assert!(
                    line_on(&gh, gone, home_key).is_some_and(|r| !r.yes),
                    "{into}: the yes answered the removal in round {i}"
                );
                assert!(
                    w.m[home].removed_keys().contains(&gone),
                    "{into}: let go in round {i}"
                );
            }
        };
        says(&mut w, desk, "friend", &Value::Null);
        holds(&mut w, &Value::Null);
        assert!(w.m[laptop].link_by_account_again().unwrap());
        assert!(w.until(&gh, &[home], 400, |w| w.ask_of(desk, gone).is_some()));
        let id = w.ask_of(desk, gone).unwrap_or_default();
        let now = w.now;
        (w.m[desk])
            .approve_join_by_person(&id, true, None, now)
            .unwrap();
        let let_go = |w: &World| !w.m[home].removed_keys().contains(&gone);
        assert!(
            w.until(&gh, &[], 400, let_go),
            "control: the yes to its link answers it"
        );
        // Removed again, and a yes on the home PC to its ask to link as a server.
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        assert!(
            w.until(&gh, &[], 200, heard),
            "removed again, and on the list"
        );
        let server = json!({ "into": "device", "kind": "remote" });
        says(&mut w, home, "invitation", &server);
        holds(&mut w, &server);
        // The laptop offers a server link; the desk's person types its code, the laptop's says yes, and the desk's
        // person says yes to the link held there, then again with nothing held.
        let now = w.now;
        let made =
            (w.m[laptop].create_invite("invitation", Some(server.clone()), false, None, now))
                .unwrap();
        let code = made["code"].as_str().unwrap_or_default().to_string();
        let (lo, hi) = w.m.split_at_mut(desk);
        let r =
            (hi[0].redeem_blocking(&code, true, now, || lo[laptop].pump(now).unwrap())).unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        let id = w.ask_of(laptop, w.m[desk].key()).unwrap_or_default();
        (w.m[laptop])
            .approve_join_by_person(&id, true, None, now)
            .unwrap();
        let held = |w: &World| {
            (w.m[desk].device_list().confirm.iter()).any(|c| c.request == gone.to_hex())
        };
        assert!(
            w.until(&gh, &[], 200, held),
            "the laptop's yes waits on the desk"
        );
        for again in [false, true] {
            let now = w.now;
            (w.m[desk])
                .confirm_pairing_by_person(&gone.to_hex(), true, now)
                .unwrap();
            holds(&mut w, &json!({ "confirmed": "server", "again": again }));
        }
    }

    /// An ask to link again that ended (the home PC's person said no, or nobody answered in the code's life) is not
    /// said to wait: the laptop is back to removed, where its row offers the ask again, and that ask reaches the home
    /// PC, whose yes links it. Before, it said its ask waited for good, with nothing to press. Control: while the ask
    /// is held, it still says it waits.
    #[test]
    fn an_ask_to_link_again_that_ended_is_offered_again() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Laptop", Some("tok_laptop")),
            ],
        );
        let (home, laptop) = (0, 1);
        assert!(w.until(&gh, &[], 2000, |w| w.both(home, laptop)), "linked");
        let gone = w.m[laptop].key();
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        let out = |w: &World| w.m[laptop].rejoin() == Some(Rejoin::Out);
        assert!(w.until(&gh, &[], 200, out));
        for refused in [true, false] {
            assert!(w.m[laptop].link_by_account_again().unwrap());
            let asked = |w: &World| {
                w.ask_of(home, gone).is_some() && w.m[laptop].rejoin() == Some(Rejoin::Asked)
            };
            assert!(w.until(&gh, &[], 400, asked), "refused: {refused}: asked");
            for i in 0..20 {
                w.round(&gh, &[]);
                let state = w.m[laptop].rejoin();
                assert_eq!(state, Some(Rejoin::Asked), "control: held, round {i}");
            }
            let now = w.now;
            match refused {
                true => {
                    let id = w.ask_of(home, gone).unwrap_or_default();
                    (w.m[home].approve_join_by_person(&id, false, None, now)).unwrap();
                }
                false => w.now += seq_peer::codes::DEVICE_TTL_MS,
            }
            assert!(
                w.until(&gh, &[], 100, out),
                "refused: {refused}: the laptop still says its ask waits"
            );
        }
        // Signed out of GitHub while the ask waits: no list is read, and the code's life ends it all the same.
        assert!(w.m[laptop].link_by_account_again().unwrap());
        let asked = |w: &World| {
            w.ask_of(home, gone).is_some() && w.m[laptop].rejoin() == Some(Rejoin::Asked)
        };
        assert!(w.until(&gh, &[], 400, asked), "signed out: asked");
        w.tok[laptop] = None;
        w.now += seq_peer::codes::DEVICE_TTL_MS;
        assert!(
            w.until(&gh, &[], 4, out),
            "signed out: the laptop still says its ask waits"
        );
        w.tok[laptop] = Some("tok_laptop");
        // What the row's ask does: the ask reaches the home PC, and its yes links.
        assert!(w.m[laptop].link_by_account_again().unwrap());
        assert!(w.until(&gh, &[], 400, |w| w.ask_of(home, gone).is_some()));
        let id = w.ask_of(home, gone).unwrap_or_default();
        let now = w.now;
        (w.m[home])
            .approve_join_by_person(&id, true, None, now)
            .unwrap();
        assert!(
            w.until(&gh, &[], 400, |w| w.both(home, laptop)),
            "the yes links it"
        );
    }

    /// A list kept from an earlier read is never written back: the desk, busy with a code of its own, read the list
    /// before the home PC wrote a removal on it, and its own line changes on the kept list; the removal is still on the
    /// list after the desk's pass, and for 100 rounds with the home PC off. Before, the desk wrote its older copy over
    /// the removal. Control: a change on a list read in the pass is written as before.
    #[test]
    fn a_list_kept_from_an_earlier_read_is_never_written() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_desk", "octo"),
        ]);
        let mut w = three_linked(&net, &gh, &[]);
        let (home, laptop, desk) = (0, 1, 2);
        let (gone, home_key, desk_hex) =
            (w.m[laptop].key(), w.m[home].key(), w.m[desk].key().to_hex());
        let mut lp = Looper {
            linker: std::mem::take(&mut w.l[desk]),
            ..Looper::default()
        };
        // A code of the desk's that ends in a second keeps it busy: it steps on the list it read. Its own line is off
        // the list, so its first pass changes the list.
        let mut r = fetch(&gh, "tok_desk").unwrap();
        r.board.devices.retain(|e| e.key != desk_hex);
        let other = seq_peer::id::Identity::from_seed(&[9; 32]).key().to_hex();
        r.board.invites.push(Invite {
            from: desk_hex.clone(),
            to: other,
            code: "code".into(),
            expires_at: w.now + 1_000,
        });
        store(&gh, "tok_desk", &mut r).unwrap();
        let writes = |gh: &FakeGitHub| {
            (gh.calls.lock().unwrap().iter())
                .filter(|c| c.starts_with("PATCH"))
                .count()
        };
        let pass = |w: &mut World, lp: &mut Looper| {
            let now = w.now;
            let m = &mut w.m[desk];
            let tok = || Some("tok_desk".to_string());
            lp.pass(&gh, &tok, &desk_hex, now, |l, b, fresh| {
                l.step_read(m, b, fresh, now)
            })
        };
        let before = writes(&gh);
        assert!(pass(&mut w, &mut lp).is_some(), "a pass that read the list");
        assert_eq!(
            writes(&gh),
            before + 1,
            "control: its change on a fresh read is written"
        );
        assert!(lp.busy, "busy with its code");
        w.now += 1_000;
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        let mut r = fetch(&gh, "tok_home").unwrap();
        assert!(w.l[home].step(&mut w.m[home], &mut r.board, now).unwrap());
        store(&gh, "tok_home", &mut r).unwrap();
        assert!(
            line_on(&gh, gone, home_key).is_some(),
            "the removal is on the list"
        );
        w.now += 1_000;
        assert!(
            pass(&mut w, &mut lp).is_none(),
            "a pass on the list it kept"
        );
        assert!(
            line_on(&gh, gone, home_key).is_some(),
            "the desk wrote its older copy over the removal"
        );
        let mut due = w.now;
        for i in 0..100 {
            w.round_off(&gh, &[home, desk]);
            if w.now >= due {
                pass(&mut w, &mut lp);
                due = w.now + lp.wait();
            }
            let now = w.now;
            w.m[desk].pump(now).unwrap();
            assert!(line_on(&gh, gone, home_key).is_some(), "lost in round {i}");
        }
    }

    /// A list that is there but does not read is left as it is: the round ends, nothing is written over it and nothing
    /// links on it. Before, it read as an empty list and was written back as one. Control: with no list yet, a round
    /// makes one.
    #[test]
    fn a_list_that_does_not_read_is_left_as_it_is() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_0", "octo"), ("tok_1", "octo"), ("tok_ana", "ana")]);
        let bad = "{\"devices\": [";
        gh.gists.lock().unwrap().push(fake::FakeGist {
            id: "g1".into(),
            owner: "octo".into(),
            public: false,
            files: [(GIST_FILE.to_string(), bad.to_string())].into(),
        });
        let mut m = [machine(&net, "Home PC"), machine(&net, "Desk PC")];
        let mut loops = [Looper::default(), Looper::default()];
        let mut now = T0;
        for _ in 0..30 {
            now += ROUND_MS;
            for (i, tok) in ["tok_0", "tok_1"].into_iter().enumerate() {
                let me = m[i].key().to_hex();
                let mi = &mut m[i];
                let read = loops[i].pass(&gh, &|| Some(tok.into()), &me, now, |l, b, fresh| {
                    l.step_read(mi, b, fresh, now)
                });
                assert!(read.is_none(), "a round on a list that does not read");
            }
            for x in m.iter_mut() {
                x.pump(now).unwrap();
            }
        }
        assert_eq!(
            gh.gists_of("octo"),
            vec![(false, bad.to_string())],
            "written over"
        );
        assert!(m[0].social.devices().is_empty() && m[1].social.devices().is_empty());
        let mut ana = machine(&net, "Studio Mac");
        let me = ana.key().to_hex();
        let read =
            Looper::default().pass(&gh, &|| Some("tok_ana".into()), &me, now, |l, b, fresh| {
                l.step_read(&mut ana, b, fresh, now)
            });
        assert!(read.is_some());
        assert_eq!(
            gh.gists_of("ana").len(),
            1,
            "control: a list is made where there was none"
        );
    }

    /// The account's list of removals is read with at most [`MAX_REMOVALS`] lines, the newest written, and with no line
    /// whose keys are not keys. Control: a list under the cap reads whole.
    #[test]
    fn the_list_of_removals_reads_its_newest_lines_up_to_its_cap() {
        let key = |i: u8| seq_peer::id::Identity::from_seed(&[i; 32]).key().to_hex();
        let line = |i: u8| RemovalLine {
            key: key(i),
            by: key(255),
            at: i64::from(i),
            adds: vec![],
            yes: false,
        };
        let read = |removed: Vec<RemovalLine>| {
            let b = Board {
                removed,
                ..Board::default()
            };
            let s = serde_json::to_string(&b).unwrap();
            (serde_json::from_str::<Board>(&s).unwrap().clean()).removed
        };
        let few: Vec<RemovalLine> = (0..3).map(line).collect();
        assert_eq!(read(few.clone()), few, "control: under the cap");
        let mut many: Vec<RemovalLine> = (0..MAX_REMOVALS as u8 + 6).map(line).collect();
        many.insert(
            9,
            RemovalLine {
                key: "not a key".into(),
                ..line(200)
            },
        );
        let kept = read(many);
        assert_eq!(kept.len(), MAX_REMOVALS);
        assert_eq!(kept.first().map(|r| r.at), Some(6), "the oldest go");
        assert_eq!(kept.last().map(|r| r.at), Some(MAX_REMOVALS as i64 + 5));
        assert!(kept.iter().all(|r| KeyId::from_hex(&r.key).is_some()));
    }

    /// A computer that holds more removals than the list has room for writes up to the cap and then leaves the list
    /// alone: the removals made once the list is full are held here, and in the circle, only. Before, it wrote every
    /// one each round, the read cut the oldest, and the next round wrote them again.
    #[test]
    fn removals_past_the_list_s_cap_are_held_by_their_remover_and_the_list_comes_to_rest() {
        use super::super::machine::NetFactory;
        use super::super::net::Net;
        use super::super::store::PeerDb;
        use super::super::testing::MemVault;
        use seq_peer::id::KeyVault as _;
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo")]);
        let mut w = World::new(&net, &[("Home PC", Some("tok_home"))]);
        let key = |i: u8| seq_peer::id::Identity::from_seed(&[i; 32]).key();
        // Removed while this computer was another build (or its circle carried them): kept in its store.
        let hold = |w: &mut World, keys: Vec<KeyId>| {
            let m = &mut w.m[0];
            m.save("devices_removed", &keys).unwrap();
            let vault = MemVault::default();
            (vault.store(seq_peer::id::MACHINE_KEY_LABEL, &m.id.secret_seed())).unwrap();
            let db = std::mem::replace(&mut m.db, PeerDb::memory().unwrap());
            let n = net.clone();
            let f: NetFactory =
                Box::new(move |id, _| Ok(Box::new(n.join(id.key())) as Box<dyn Net>));
            *m = Machine::with_db(db, &vault, "Rae", f, w.now).unwrap();
            w.l[0] = Linker::default();
        };
        let first: Vec<KeyId> = (1..=MAX_REMOVALS as u8).map(key).collect();
        hold(&mut w, first.clone());
        let listed = |gh: &FakeGitHub| {
            (gh.board_of("octo").removed.into_iter())
                .map(|r| r.key)
                .collect::<Vec<_>>()
        };
        w.round(&gh, &[]);
        assert_eq!(
            listed(&gh).len(),
            MAX_REMOVALS,
            "control: up to the cap, written"
        );
        let later: Vec<KeyId> = (100..106).map(key).collect();
        hold(&mut w, [first.clone(), later.clone()].concat());
        let writes = |gh: &FakeGitHub| {
            (gh.calls.lock().unwrap().iter())
                .filter(|c| c.starts_with("PATCH"))
                .count()
        };
        w.round(&gh, &[]);
        let before = writes(&gh);
        for i in 0..20 {
            w.round(&gh, &[]);
            assert_eq!(writes(&gh), before, "the list was written in round {i}");
        }
        let on = listed(&gh);
        assert_eq!(on.len(), MAX_REMOVALS);
        assert!(
            first.iter().all(|k| on.contains(&k.to_hex())),
            "the first stay"
        );
        assert!(
            later
                .iter()
                .all(|k| !on.contains(&k.to_hex()) && w.m[0].removed_here(k)),
            "the later ones are held here only"
        );
    }

    /// A computer removed while it was off never hears it, and the remover, alone after the removal, takes the circle of
    /// a computer new to the account, which never knew the removal. The removal is on the account's list, so the new
    /// computer holds the removed one out in either host order between them, and across a restart of each computer;
    /// the removed one reads its own key there and says who removed it. Its ask, once its person makes it, waits for a
    /// yes on another computer; that yes links it and takes the key off the list. Control: the remover and the new
    /// computer link with nothing typed.
    #[test]
    fn a_computer_removed_while_it_was_off_stays_out_where_the_circle_never_heard() {
        for laptop_hosts in [true, false] {
            removed_while_off(laptop_hosts, false);
        }
    }

    /// After the desk's yes there (which answers the home PC's removal: the desk read it on the list before), the home
    /// PC's person links the laptop by a code typed there and removes it again before the home PC next reads the list.
    /// The home PC took the desk's circle since its first removal; the second is a new one all the same, on the list
    /// unanswered, and the home PC holds it. Before, it wrote the second with the first's time and stamp, the line the
    /// desk's yes answered.
    #[test]
    fn a_removal_made_again_in_a_circle_taken_since_is_a_new_one() {
        removed_while_off(true, true);
    }

    fn removed_while_off(laptop_hosts: bool, again: bool) {
        use super::super::machine::NetFactory;
        use super::super::net::Net;
        use super::super::testing::MemVault;
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_desk", "octo"),
        ]);
        let stores: Vec<_> = (0..3)
            .map(|_| (tempfile::tempdir().unwrap(), MemVault::default()))
            .collect();
        let open = |i: usize| {
            let n = net.clone();
            let f: NetFactory =
                Box::new(move |id, _| Ok(Box::new(n.join(id.key())) as Box<dyn Net>));
            let mut m = Machine::open(stores[i].0.path(), &stores[i].1, "Rae", f, T0).unwrap();
            m.acknowledge(T0).unwrap();
            m
        };
        let mut m: Vec<Machine> = (0..3).map(open).collect();
        // The new desk has the lower key than the home PC, so it hosts their link and the home PC takes its circle;
        // the laptop's key is below the desk's when the laptop hosts theirs.
        let mut order: Vec<usize> = (0..3).collect();
        order.sort_by_key(|&i| m[i].key());
        let (laptop, desk, home) = match laptop_hosts {
            true => (order[0], order[1], order[2]),
            false => (order[2], order[0], order[1]),
        };
        for (i, name) in [
            (home, "Home PC"),
            (laptop, "Rae's laptop"),
            (desk, "Desk PC"),
        ] {
            m[i].set_device_name(name);
        }
        let mut w = World {
            m,
            l: (0..3).map(|_| Linker::default()).collect(),
            tok: vec![None; 3],
            now: T0,
        };
        w.tok[home] = Some("tok_home");
        w.tok[laptop] = Some("tok_laptop");
        let what = format!("laptop hosts: {laptop_hosts}");
        for _ in 0..2000 {
            if w.direct(home, laptop) && w.direct(laptop, home) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(w.direct(home, laptop) && w.direct(laptop, home), "{what}");
        let gone = w.m[laptop].key();
        // The laptop is off: the home PC removes it, and the desk signs in, new to the account.
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        w.tok[desk] = Some("tok_desk");
        let met = |w: &World| {
            let id = |m: &Machine| m.social.circle().map(|c| c.id().to_string());
            w.direct(home, desk) && w.direct(desk, home) && id(&w.m[home]) == id(&w.m[desk])
        };
        for _ in 0..2000 {
            if met(&w) {
                break;
            }
            w.round_off(&gh, &[laptop]);
        }
        assert!(
            met(&w),
            "{what}: control: the home PC and the desk link with nothing typed"
        );
        let knows = (w.m[desk].social.circle()).is_some_and(|c| c.was_removed(&gone));
        assert!(
            !knows,
            "{what}: the desk's circle never heard of the removal"
        );
        // The laptop comes back from its store; what was sent to it while it was off is gone.
        let restart = |w: &mut World, i: usize| {
            drop(std::mem::replace(&mut w.m[i], machine(&net, "spare")));
            w.m[i] = open(i);
            w.l[i] = Linker::default();
        };
        restart(&mut w, laptop);
        let stays_out = |w: &mut World, when: &str| {
            for i in 0..300 {
                w.round(&gh, &[]);
                assert!(
                    !w.linked(laptop, desk) && !w.linked(desk, laptop) && !w.direct(home, laptop),
                    "{what}, {when}: the removed laptop linked again in round {i}"
                );
            }
        };
        stays_out(&mut w, "back");
        let said = |w: &World| {
            let names = (w.m[laptop].device_list().ended_there.into_iter()).map(|e| e.name);
            (names.collect::<Vec<_>>(), w.m[laptop].rejoin())
        };
        assert_eq!(
            said(&w),
            (vec!["Home PC".to_string()], Some(Rejoin::Out)),
            "{what}: it says so"
        );
        for i in [home, desk, laptop] {
            restart(&mut w, i);
            stays_out(&mut w, "after a restart");
        }
        assert_eq!(
            said(&w).1,
            Some(Rejoin::Out),
            "{what}: kept across its restart"
        );
        let lines = |gh: &FakeGitHub| {
            let b = gh.board_of("octo");
            (b.removed.into_iter())
                .filter(|r| r.key == gone.to_hex())
                .collect::<Vec<_>>()
        };
        let unanswered = |gh: &FakeGitHub| lines(gh).iter().any(|r| !r.yes);
        assert!(
            unanswered(&gh),
            "{what}: the removal is on the account's list"
        );
        // Its person asks again. The home PC sits the ask out, so the desk, whose circle never heard of the removal,
        // is the one asked: the ask waits there for the person's yes.
        assert!(w.m[laptop].link_by_account_again().unwrap());
        let asked = |w: &World| (w.m[desk].book.pending().iter()).any(|r| r.key == gone);
        for _ in 0..4000 {
            if asked(&w) {
                break;
            }
            w.round(&gh, &[home]);
        }
        assert!(asked(&w), "{what}: the laptop asked the desk");
        for i in 0..100 {
            w.round(&gh, &[]);
            assert!(
                !w.direct(desk, laptop) && !w.direct(home, laptop),
                "{what}: linked with no yes in round {i}"
            );
        }
        let id = (w.m[desk].book.pending().iter())
            .find(|r| r.key == gone)
            .map(|r| r.id.clone())
            .unwrap();
        let now = w.now;
        w.m[desk].approve_join(&id, true, now).unwrap();
        // The laptop takes the yes. Then neither it nor the desk reads the list, so the answer is not there yet: the
        // home PC hears of the laptop from its circle, which never heard of the removal, and still holds it out.
        for _ in 0..200 {
            if w.direct(laptop, desk) {
                break;
            }
            w.round(&gh, &[home, desk]);
        }
        assert!(
            w.direct(laptop, desk) && w.direct(desk, laptop),
            "{what}: the yes links it"
        );
        if again {
            w.by_hand(home, laptop);
            let by_hand = w.until(&gh, &[home], 400, |w| w.both(home, laptop));
            assert!(by_hand, "{what}: linked by hand");
            let now = w.now;
            assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
            let by = w.m[home].key();
            let new = |gh: &FakeGitHub| line_on(gh, gone, by).filter(|r| !r.yes);
            for i in 0..100 {
                w.round(&gh, &[]);
                assert!(
                    new(&gh).is_some(),
                    "{what}: the desk's yes answered the removal made after it in round {i}"
                );
                assert!(
                    w.m[home].removed_keys().contains(&gone),
                    "{what}: let go in round {i}"
                );
            }
            return;
        }
        for i in 0..100 {
            w.round(&gh, &[desk, laptop]);
            assert!(
                !w.direct(home, laptop),
                "{what}: the home PC took it back on the circle's word in round {i}"
            );
        }
        assert!(
            w.linked(home, laptop),
            "{what}: control: the circle told the home PC of it"
        );
        assert!(unanswered(&gh), "{what}: control: no answer yet");
        for _ in 0..4000 {
            if w.direct(home, laptop) && w.direct(laptop, home) && lines(&gh).is_empty() {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(
            w.direct(home, laptop) && w.direct(laptop, home),
            "{what}: the answer on the list lets the home PC's removal go, and the account links them"
        );
        assert!(lines(&gh).is_empty(), "{what}: the key is off the list");
        for _ in 0..50 {
            w.round(&gh, &[]);
        }
        assert_eq!(w.m[laptop].rejoin(), None, "{what}: linked, not out again");
        assert!(
            w.m[laptop].device_list().ended_there.is_empty(),
            "{what}: the new link clears its row"
        );
    }

    /// The whole list is one file each computer writes back, so a write from a list read before a removal drops the
    /// removal; the computer that made it writes it again at its next read, the same removal.
    #[test]
    fn a_removal_a_stale_write_dropped_is_back_after_the_remover_s_next_read() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Rae's laptop", Some("tok_laptop")),
            ],
        );
        for _ in 0..2000 {
            if w.direct(0, 1) && w.direct(1, 0) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(w.direct(0, 1) && w.direct(1, 0), "linked");
        let mut before = fetch(&gh, "tok_laptop").unwrap();
        let gone = w.m[1].key().to_hex();
        let now = w.now;
        assert!(w.m[0].unlink(&gone, now).unwrap());
        w.round_off(&gh, &[1]);
        let line =
            |gh: &FakeGitHub| (gh.board_of("octo").removed.into_iter()).find(|r| r.key == gone);
        let written = line(&gh).expect("the removal is on the list");
        assert_eq!(written.by, w.m[0].key().to_hex());
        // Simulate an older client without If-Match overwriting the gist unconditionally.
        before.etag = None;
        store(&gh, "tok_laptop", &mut before).unwrap();
        assert!(
            line(&gh).is_none(),
            "control: the older read's write dropped it"
        );
        w.round_off(&gh, &[1]);
        assert_eq!(line(&gh), Some(written), "written again, the same removal");
    }

    /// A computer new to the account holds a key the list says was removed out both ways, whatever its circle knows,
    /// while the computer that removed it is off: it uses no code that key left (a removed computer on an older build,
    /// still in its old circle with a link, hosts and leaves one), leaves it none, and its ask waits for the person.
    /// Control: the desk hosts their link by the lines (the laptop's says no link, and its key is the higher), and with
    /// the removal off the list it leaves the laptop a code.
    #[test]
    fn a_computer_new_to_the_account_holds_a_listed_removal_out_both_ways() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[
            ("tok_home", "octo"),
            ("tok_laptop", "octo"),
            ("tok_desk", "octo"),
        ]);
        let mut w = World::new(
            &net,
            &[("Home PC", Some("tok_home")), ("", None), ("", None)],
        );
        let home = 0;
        let (laptop, desk) = match w.m[1].key() > w.m[2].key() {
            true => (1, 2),
            false => (2, 1),
        };
        w.m[laptop].set_device_name("Rae's laptop");
        w.m[desk].set_device_name("Desk PC");
        w.tok[laptop] = Some("tok_laptop");
        for _ in 0..2000 {
            if w.direct(home, laptop) && w.direct(laptop, home) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(w.direct(home, laptop) && w.direct(laptop, home), "linked");
        // The laptop is off; the home PC removes it, writes that on the list, and goes off too.
        let gone = w.m[laptop].key();
        let now = w.now;
        assert!(w.m[home].unlink(&gone.to_hex(), now).unwrap());
        w.round_off(&gh, &[laptop]);
        assert!((gh.board_of("octo").removed.iter()).any(|r| r.key == gone.to_hex()));
        // The desk signs in. The laptop comes back on a build that reads no removal on the list (its rounds are not
        // run here): still linked as it thinks, it leaves the desk a code.
        w.tok[desk] = Some("tok_desk");
        w.tok[laptop] = None;
        let desk_key = w.m[desk].key();
        let code = w.m[laptop].device_code(w.now).unwrap();
        let mut r = fetch(&gh, "tok_laptop").unwrap();
        r.board.invites.push(Invite {
            from: gone.to_hex(),
            to: desk_key.to_hex(),
            code: code.code,
            expires_at: code.expires_at,
        });
        for e in r
            .board
            .devices
            .iter_mut()
            .filter(|e| e.key == gone.to_hex())
        {
            e.linked = 0;
        }
        store(&gh, "tok_laptop", &mut r).unwrap();
        for i in 0..300 {
            w.round_off(&gh, &[home]);
            assert!(
                !(w.m[laptop].book.pending().iter()).any(|r| r.key == desk_key),
                "the desk used the removed laptop's code in round {i}"
            );
            assert!(!w.linked(desk, laptop) && !w.linked(laptop, desk));
        }
        assert!(
            !(gh.board_of("octo").invites.iter()).any(|i| i.to == gone.to_hex()),
            "the desk leaves it no code"
        );
        let mut b = gh.board_of("octo");
        b.removed.retain(|r| r.key != gone.to_hex());
        let now = w.now;
        (Linker::default())
            .step(&mut w.m[desk], &mut b, now)
            .unwrap();
        assert!(
            (b.invites.iter()).any(|i| i.from == desk_key.to_hex() && i.to == gone.to_hex()),
            "control: with the removal off the list, the desk leaves the laptop a code"
        );
        // The laptop asks on a code of the desk's anyway: the ask waits for the person.
        w.ask_by_hand(desk, laptop);
        for i in 0..300 {
            w.round_off(&gh, &[home]);
            assert!(
                !w.linked(desk, laptop),
                "the desk said yes with no person in round {i}"
            );
        }
        assert!(
            (w.m[desk].book.pending().iter()).any(|r| r.key == gone),
            "the ask still waits for the person"
        );
    }

    /// The background round reads the account's list once a round and steps on that read in between while a link is
    /// under way. A yes, and a held yes taken, is said only in a round that read the list: another computer's line, or
    /// a removal, may have changed since. The computers still link.
    #[test]
    fn the_background_round_says_yes_only_on_a_list_it_read_that_round() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_0", "octo"), ("tok_1", "octo")]);
        let mut m = [machine(&net, "Home PC"), machine(&net, "Desk PC")];
        let mut loops = [Looper::default(), Looper::default()];
        let toks = ["tok_0", "tok_1"];
        let mut due = [T0, T0 + 700];
        let mut now = T0;
        let mut said = vec![];
        let linked = |m: &[Machine; 2]| {
            let k = |i: usize| m[i].key();
            (m[0].social.devices().iter()).any(|d| d.key == k(1))
                && (m[1].social.devices().iter()).any(|d| d.key == k(0))
        };
        while now < T0 + seq_peer::codes::DEVICE_TTL_MS && !linked(&m) {
            now += 100;
            for i in 0..2 {
                if now < due[i] {
                    continue;
                }
                let me = m[i].key().to_hex();
                let tok = toks[i];
                let mi = &mut m[i];
                let said = &mut said;
                loops[i].pass(
                    &gh,
                    &|| Some(tok.to_string()),
                    &me,
                    now,
                    |l, board, fresh| {
                        let held =
                            |m: &Machine| (m.book.pending().len(), m.device_list().confirm.len());
                        let before = held(mi);
                        let changed = l.step_read(mi, board, fresh, now);
                        let after = held(mi);
                        if after.0 < before.0 || after.1 < before.1 {
                            said.push(fresh);
                        }
                        changed
                    },
                );
                due[i] = now + loops[i].wait();
            }
            for x in m.iter_mut() {
                x.pump(now).unwrap();
            }
        }
        assert!(linked(&m), "control: the two link");
        assert!(!said.is_empty() && said.iter().all(|f| *f), "{said:?}");
    }

    /// A removed computer whose person asks again lists the ask on its line before it uses a code: the round that turns
    /// its line's `again` on uses none, though a code for it is on the list; the next round does.
    #[test]
    fn the_round_that_says_it_asks_again_uses_no_code() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Rae's laptop", Some("tok_laptop")),
            ],
        );
        for _ in 0..2000 {
            if w.direct(0, 1) && w.direct(1, 0) {
                break;
            }
            w.round(&gh, &[]);
        }
        let gone = w.m[1].key().to_hex();
        let now = w.now;
        assert!(w.m[0].unlink(&gone, now).unwrap());
        for _ in 0..200 {
            if w.m[1].rejoin() == Some(Rejoin::Out) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert_eq!(w.m[1].rejoin(), Some(Rejoin::Out), "the laptop heard");
        let code = w.m[0].device_code(w.now).unwrap();
        let mut r = fetch(&gh, "tok_home").unwrap();
        r.board.invites.push(Invite {
            from: w.m[0].key().to_hex(),
            to: gone.clone(),
            code: code.code,
            expires_at: code.expires_at,
        });
        store(&gh, "tok_home", &mut r).unwrap();
        assert!(w.m[1].link_by_account_again().unwrap());
        let step = |w: &mut World| {
            w.now += 500;
            let mut r = fetch(&gh, "tok_laptop").unwrap();
            if w.l[1].step(&mut w.m[1], &mut r.board, w.now).unwrap() {
                store(&gh, "tok_laptop", &mut r).unwrap();
            }
        };
        step(&mut w);
        let line = (gh.board_of("octo").devices.into_iter()).find(|e| e.key == gone);
        assert!(line.is_some_and(|e| e.again), "its line says it asks again");
        assert!(w.l[1].redeem.is_none(), "and that round used no code");
        step(&mut w);
        assert!(w.l[1].redeem.is_some(), "the next one does");
    }

    /// A list an older build wrote has no removals, and reads as before; a list with none writes none, so an older
    /// build reads the same list it wrote.
    #[test]
    fn a_list_with_no_removals_reads_and_writes_as_before() {
        let old = r#"{"devices":[],"invites":[]}"#;
        let b: Board = serde_json::from_str(old).unwrap();
        assert!(b.removed.is_empty());
        assert_eq!(serde_json::to_string(&b).unwrap(), old);
    }

    /// Remove holds while the account still lists the computer. After the person removes a computer the account
    /// linked, no round links it again: the remover leaves it no code and takes none from it, not when the removed
    /// computer leaves a code of its own on the list and claims to host every link, and not after the remover starts
    /// again from its store. Linking it by hand in Devices brings it back and clears the removal.
    #[test]
    fn a_computer_the_person_removed_stays_removed_while_the_account_lists_it() {
        removal_holds(Removal::Plain);
    }

    /// The circle is full, so Remove cannot go in and the person starts again without the computer: the new circle has
    /// no memory of the removal, and Remove still holds while the account lists the computer.
    #[test]
    fn a_computer_removed_by_starting_the_circle_again_stays_removed() {
        removal_holds(Removal::FullCircle);
    }

    /// The app stops after Remove wrote the device list and before it wrote the circle: what the store kept still says
    /// the computer was removed.
    #[test]
    fn a_removal_cut_off_before_the_circle_was_written_still_holds() {
        removal_holds(Removal::CutOff);
    }

    /// How the person removed the computer in [`removal_holds`].
    #[derive(Clone, Copy, Debug)]
    enum Removal {
        Plain,
        FullCircle,
        CutOff,
    }

    fn removal_holds(how: Removal) {
        use super::super::machine::NetFactory;
        use super::super::net::Net;
        use super::super::testing::MemVault;
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let vaults = [MemVault::default(), MemVault::default()];
        let names = ["Home PC", "Rae's laptop"];
        let open = |i: usize| {
            let n = net.clone();
            let f: NetFactory =
                Box::new(move |id, _| Ok(Box::new(n.join(id.key())) as Box<dyn Net>));
            let mut m = Machine::open(dirs[i].path(), &vaults[i], "Rae", f, T0).unwrap();
            m.acknowledge(T0).unwrap();
            m.set_device_name(names[i]);
            m
        };
        let mut w = World {
            m: vec![open(0), open(1)],
            l: vec![Linker::default(), Linker::default()],
            tok: vec![Some("tok_home"), Some("tok_laptop")],
            now: T0,
        };
        for _ in 0..2000 {
            if w.linked(0, 1) && w.linked(1, 0) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(w.linked(0, 1) && w.linked(1, 0), "linked by the account");
        // The remover is the computer that hosts the account's links (the lower key), so it is the one that would leave
        // the other a code.
        let (host, gone) = if w.m[0].key().to_hex() < w.m[1].key().to_hex() {
            (0, 1)
        } else {
            (1, 0)
        };
        let (host_hex, gone_hex) = (w.m[host].key().to_hex(), w.m[gone].key().to_hex());
        let (host_key, gone_key) = (w.m[host].key(), w.m[gone].key());
        let now = w.now;
        let knows = |m: &Machine| (m.social.circle()).is_some_and(|c| c.was_removed(&gone_key));
        match how {
            Removal::Plain => assert!(w.m[host].unlink(&gone_hex, now).unwrap(), "removed"),
            Removal::FullCircle => {
                let len = |m: &Machine| m.social.circle().unwrap().entries().len();
                for i in len(&w.m[host])..seq_peer::circle::MAX_ENTRIES {
                    assert!(w.m[host].sync_bind(&format!("h{i}")));
                }
                assert!(
                    w.m[host].unlink(&gone_hex, now).is_err(),
                    "the full circle cannot take the removal"
                );
                assert!(w.m[host].removal_needs_restart(&gone_hex));
                assert_eq!(w.m[host].restart_without(&gone_hex, now), Ok(true));
                assert!(!knows(&w.m[host]), "control: the new circle has no removal");
            }
            Removal::CutOff => {
                w.m[host].db.test_sql(
                    "CREATE TRIGGER cut BEFORE INSERT ON kv WHEN NEW.key='circle' BEGIN SELECT RAISE(FAIL,'cut'); END;",
                ).unwrap();
                assert!(
                    w.m[host].unlink(&gone_hex, now).is_err(),
                    "the circle was not written"
                );
                w.m[host].db.test_sql("DROP TRIGGER cut;").unwrap();
                let stored: Option<Vec<seq_peer::team::Signed>> =
                    w.m[host].db.get("circle").unwrap().flatten();
                let stored = seq_peer::circle::Circle::from_entries(&stored.unwrap()).unwrap();
                assert!(
                    stored.is_member(&gone_key) && !stored.was_removed(&gone_key),
                    "control: the stored circle has no removal"
                );
                drop(w.m.remove(host));
                w.m.insert(host, open(host));
                w.l[host] = Linker::default();
            }
        }
        // Starting again leaves the removed computer in the old circle, which still names this one, so there only this
        // side's link ends (1020: every other computer pairs again).
        let both = !matches!(how, Removal::FullCircle);
        let unlinked = |w: &World| !w.linked(host, gone) && !(both && w.linked(gone, host));
        for _ in 0..50 {
            if unlinked(&w) {
                break;
            }
            w.now += 500;
            for m in w.m.iter_mut() {
                m.pump(w.now).unwrap();
            }
        }
        assert!(
            unlinked(&w),
            "the removal ended the link (still linked on the remover {}, on the removed {})",
            w.linked(host, gone),
            w.linked(gone, host)
        );
        let leaves_code = |gh: &FakeGitHub| {
            (gh.board_of("octo").invites.iter()).any(|i| i.from == host_hex && i.to == gone_hex)
        };
        // The removed computer leaves the remover a code and claims more links than anyone, so the remover would be
        // the one to take its code; and it asks on a code the remover made (one left for another of the person's
        // computers, read off the list).
        let tempt = |w: &mut World| {
            let now = w.now;
            let code = w.m[gone].device_code(now).unwrap();
            let mut r = fetch(&gh, w.tok[gone].unwrap()).unwrap();
            for e in r.board.devices.iter_mut().filter(|e| e.key == gone_hex) {
                e.linked = 99;
            }
            r.board.invites.retain(|i| i.from != gone_hex);
            r.board.invites.push(Invite {
                from: gone_hex.clone(),
                to: host_hex.clone(),
                code: code.code,
                expires_at: code.expires_at,
            });
            store(&gh, w.tok[gone].unwrap(), &mut r).unwrap();
            let theirs = w.m[host].device_code(now).unwrap().code;
            let (lo, hi) = w.m.split_at_mut(1);
            let (maker, asker) = if host == 0 {
                (&mut lo[0], &mut hi[0])
            } else {
                (&mut hi[0], &mut lo[0])
            };
            let r = asker
                .redeem_blocking(&theirs, true, now, || maker.pump(now).unwrap())
                .unwrap();
            assert_eq!(r["reply"], "pending", "the ask waits: {r}");
        };
        let stays_removed = |w: &mut World, what: &str| {
            for i in 0..300 {
                if i % 50 == 0 {
                    tempt(w);
                }
                w.round(&gh, &[]);
                assert!(unlinked(w), "{what}: linked again in round {i}");
                assert!(
                    !leaves_code(&gh),
                    "{what}: the remover left the removed computer a code in round {i}"
                );
                assert!(
                    !(w.l[host].redeem.as_ref()).is_some_and(|p| p.from == gone_key)
                        && !(w.m[gone].book.pending().iter()).any(|r| r.key == host_key),
                    "{what}: the remover took the removed computer's code in round {i}"
                );
                assert!(
                    !(w.m[host].device_list().confirm.iter()).any(|c| c.request == gone_hex),
                    "{what}: the remover holds the removed computer's yes in round {i}"
                );
            }
        };
        stays_removed(&mut w, "after Remove");
        // The remover starts again from its store: nothing it kept only in memory says the computer was removed.
        drop(w.m.remove(host));
        w.m.insert(host, open(host));
        w.l[host] = Linker::default();
        assert_eq!(w.m[host].key().to_hex(), host_hex, "the same computer");
        stays_removed(&mut w, "after a restart");
        // The asks the removed computer made on the remover's codes waited for the person all along; they say no.
        let asked: Vec<String> = (w.m[host].book.pending().iter())
            .filter(|r| r.key == gone_key)
            .map(|r| r.id.clone())
            .collect();
        assert!(!asked.is_empty(), "control: the removed computer did ask");
        for ask in asked {
            let now = w.now;
            w.m[host].approve_join(&ask, false, now).unwrap();
        }
        // Its own waits on those codes end with the codes' life.
        w.now += 11 * 60_000;
        for _ in 0..10 {
            w.round(&gh, &[]);
        }
        // The remover's person types a code the other computer shows: the other says yes, and the yes waits for this
        // person's own, never the account's.
        let now = w.now;
        let pair = w.m[gone].device_code(now).unwrap();
        let (lo, hi) = w.m.split_at_mut(1);
        let (typer, shower) = if host == 0 {
            (&mut lo[0], &mut hi[0])
        } else {
            (&mut hi[0], &mut lo[0])
        };
        let r = typer
            .redeem_blocking(&pair.code, true, now, || shower.pump(now).unwrap())
            .unwrap();
        assert_eq!(r["reply"], "pending", "{r}");
        for _ in 0..200 {
            w.round(&gh, &[]);
            let asks: Vec<String> = (w.m[gone].book.pending().iter())
                .filter(|r| r.key == host_key)
                .map(|r| r.id.clone())
                .collect();
            for ask in asks {
                let now = w.now;
                w.m[gone].approve_join(&ask, true, now).unwrap();
            }
        }
        let held =
            |w: &World| (w.m[host].device_list().confirm.iter()).any(|c| c.request == gone_hex);
        assert!(held(&w), "the other computer's yes waits for this person's");
        assert!(!w.linked(host, gone), "the account did not say it");
        let now = w.now;
        w.m[host]
            .confirm_pairing_by_person(&gone_hex, true, now)
            .unwrap();
        for _ in 0..50 {
            if w.linked(host, gone) && w.linked(gone, host) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(
            w.linked(host, gone) && w.linked(gone, host),
            "linked again by hand"
        );
        assert!(
            !removed(&w.m[host], &gone_key),
            "and no longer counts as removed"
        );
    }

    /// A refused token reads as signed out, an app without the Gists permission says so, and the curl config carries
    /// the token in a header line (never the command line) and refuses one that could break out of it.
    #[test]
    fn a_refused_token_or_missing_gists_access_says_so_and_the_token_stays_off_the_command_line() {
        let gh = FakeGitHub::new(&[("tok_home", "octo")]);
        assert_eq!(whoami(&gh, "tok_wrong").unwrap_err(), SIGNED_OUT);
        assert_eq!(fetch(&gh, "tok_wrong").unwrap_err(), SIGNED_OUT);
        let no = FakeGitHub {
            no_gists: true,
            ..FakeGitHub::new(&[("tok_home", "octo")])
        };
        assert_eq!(fetch(&no, "tok_home").unwrap_err(), NO_GISTS);
        assert_eq!(whoami(&no, "tok_home").unwrap().login, "octo");
        let c = curl_config(
            "PATCH",
            "/gists/g1",
            "ghu_abc",
            Some(&json!({ "a": "x\"y\\z" })),
        )
        .unwrap();
        assert!(c.contains("url = \"https://api.github.com/gists/g1\"\n"));
        assert!(c.contains("header = \"Authorization: Bearer ghu_abc\"\n"));
        assert!(
            c.contains(r#"data-binary = "{\"a\":\"x\\\"y\\\\z\"}""#),
            "{c}"
        );
        for bad in ["", "ghu \"x", "ghu\nurl = evil", "ghu\\x"] {
            assert_eq!(
                curl_config("GET", "/user", bad, None).unwrap_err(),
                SIGNED_OUT,
                "{bad:?}"
            );
        }
        // Contract change (friends by GitHub name, connected through GitHub like a friend): turning it
        // off removes the public card's gist, so DELETE is allowed on a gist, and only a gist; any other is refused.
        assert!(curl_config("DELETE", "/gists/g1", "ghu_abc", None).is_ok());
        assert!(curl_config("DELETE", "/user", "ghu_abc", None).is_err());
        assert!(curl_config("GET", "https://evil.example/", "ghu_abc", None).is_err());
    }

    /// The gist calls refuse every run the GitHub sign-in refuses (a test profile, debug variables naming no usable
    /// profile, a port alone) and let a normal run through: one rule for both.
    #[test]
    fn the_gist_calls_and_the_sign_in_refuse_the_same_runs() {
        use crate::github_app::Site;
        use seq_vault::{backend_for, Backend};
        use std::ffi::OsStr;
        let abs = std::env::temp_dir();
        let runs = [
            backend_for(None, Some(OsStr::new("4000"))),
            backend_for(Some(abs.as_os_str()), None),
            backend_for(Some(OsStr::new("relative")), None),
            Backend::Os,
        ];
        for b in runs {
            let site = Site::on(&b);
            assert_eq!(
                gh_base(&site, None).is_err(),
                !site.reaches_github(),
                "{b:?}"
            );
        }
        assert_eq!(
            gh_base(&Site::on(&Backend::Os), None).as_deref(),
            Ok(API),
            "control: a normal run reaches the API"
        );
    }

    /// Reading someone's public gists needs no sign-in and sends no Authorization header; anything else signed out is
    /// refused. A test profile reaches only this machine, so it never reads or writes a real gist.
    #[test]
    fn public_reads_go_without_a_token_and_a_test_profile_never_reaches_github() {
        let c = curl_config("GET", "/users/ana/gists?per_page=100", "", None).unwrap();
        assert!(
            c.contains("url = \"https://api.github.com/users/ana/gists?per_page=100\"\n"),
            "{c}"
        );
        assert!(!c.contains("Authorization"), "{c}");
        for (method, path) in [
            ("GET", "/user"),
            ("GET", "/gists?per_page=100"),
            ("POST", "/gists"),
            ("PATCH", "/gists/g1"),
            ("DELETE", "/gists/g1"),
        ] {
            assert_eq!(
                curl_config(method, path, "", None).unwrap_err(),
                SIGNED_OUT,
                "{method} {path}"
            );
        }
        assert_eq!(api_base_in(false, None).unwrap(), API);
        assert_eq!(
            api_base_in(true, Some("http://127.0.0.1:9123/")).unwrap(),
            "http://127.0.0.1:9123"
        );
        assert!(
            api_base_in(true, None).is_err(),
            "a test profile with the real API"
        );
        assert!(api_base_in(true, Some("https://api.github.com.evil.example")).is_err());
        // A normal profile ignores the override whatever it says (only_a_debug_profile_reads_the_api_override...), so
        // a bad one resolves to the real API instead of failing: the token can never be sent where it names.
        assert_eq!(api_base_in(false, Some("file:///etc")).as_deref(), Ok(API));
        let at = config_at("http://127.0.0.1:9123", "GET", "/user", "ghu_abc", None).unwrap();
        assert!(
            at.contains("url = \"http://127.0.0.1:9123/user\"\n"),
            "{at}"
        );
    }

    /// The person's GitHub token goes only to the real API, or in a debug profile only to this machine. A normal
    /// profile ignores SEQUENCE_GITHUB_API whatever it names; a debug profile refuses any host that is not loopback,
    /// however the address dresses one up (a user part, a look-alike name, a bad port).
    #[test]
    fn only_a_debug_profile_reads_the_api_override_and_only_for_this_machine() {
        for over in [
            "https://example.com",
            "http://127.0.0.1:9123",
            "file:///etc",
            "nonsense",
            "",
        ] {
            assert_eq!(api_base_in(false, Some(over)).as_deref(), Ok(API), "{over}");
        }
        let normal = crate::github_app::Site::on(&seq_vault::Backend::Os);
        assert_eq!(
            gh_base(&normal, Some("https://example.com")).as_deref(),
            Ok(API)
        );
        for far in [
            "https://example.com",
            "http://127.0.0.1@evil.example",
            "http://127.0.0.1:80@evil.example/",
            "http://127.evil.example",
            "http://localhost.evil.example",
            "http://[::2]:80",
            "http://[::1",
            "http://127.0.0.1:notaport",
            "ftp://127.0.0.1",
        ] {
            assert!(api_base_in(true, Some(far)).is_err(), "{far}");
        }
        for near in [
            "http://127.0.0.1:9123",
            "https://localhost:4433/",
            "http://[::1]:8080",
            "http://127.0.0.2",
        ] {
            assert!(api_base_in(true, Some(near)).is_ok(), "control: {near}");
        }
    }

    /// "Friends can find me by my GitHub name" is the person's: turned off on one computer, the account's list
    /// carries it to the other; turned on later there, it comes back.
    #[test]
    fn the_findable_choice_travels_through_the_account_list() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Rae's laptop", Some("tok_laptop")),
            ],
        );
        w.round(&gh, &[]);
        assert!(
            w.m[0].github_findable().unwrap().on && w.m[1].github_findable().unwrap().on,
            "on by default"
        );
        w.m[0]
            .set_github_findable(Findable {
                on: false,
                at: w.now,
            })
            .unwrap();
        w.round(&gh, &[]);
        w.round(&gh, &[]);
        assert!(
            !w.m[1].github_findable().unwrap().on,
            "off on the other computer too"
        );
        assert_eq!(gh.board_of("octo").findable.map(|f| f.on), Some(false));
        w.m[1]
            .set_github_findable(Findable {
                on: true,
                at: w.now + 1,
            })
            .unwrap();
        w.round(&gh, &[]);
        w.round(&gh, &[]);
        assert!(w.m[0].github_findable().unwrap().on, "on again everywhere");
    }

    /// The Nova Connect the person set up on one computer reaches their other ones through the account's list, as its
    /// host only: a linked computer with none set can offer it. A line from a computer this one never linked, or one
    /// that is not a host, is never offered.
    #[test]
    fn the_nova_connect_host_travels_through_the_account_list_to_linked_computers_only() {
        const HOST: &str = "nova-connect.home.workers.dev";
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_home", "octo"), ("tok_laptop", "octo")]);
        let mut w = World::new(
            &net,
            &[
                ("Home PC", Some("tok_home")),
                ("Rae's laptop", Some("tok_laptop")),
            ],
        );
        w.l[0].connect = Some(HOST.into());
        assert!(w.until(&gh, &[], 2000, |w| w.both(0, 1)), "the two link");
        w.round(&gh, &[]);
        assert_eq!(
            connect_found(&mut w.m[1]).as_deref(),
            Some(HOST),
            "offered on the laptop"
        );
        assert_eq!(connect_found(&mut w.m[0]), None, "never its own");
        let board = gh.board_of("octo");
        let home = w.m[0].key().to_hex();
        let line = board.devices.iter().find(|e| e.key == home).unwrap();
        assert_eq!(line.connect.as_deref(), Some(HOST));
        let text = &gh.gists_of("octo")[0].1;
        assert!(
            text.contains(&format!("\"connect\": \"{HOST}\"")),
            "the host alone: {text}"
        );
        assert!(!text.contains("tok_"), "no token in the list");

        // A computer of the account this one never linked writes a host, and a line names something that is not one.
        let stranger = seq_peer::id::Identity::from_seed(&[77; 32]).key().to_hex();
        let mut r = fetch(&gh, "tok_home").unwrap();
        r.board.devices.push(Entry {
            key: stranger,
            name: "Look-alike".into(),
            linked: 0,
            at: w.now + 60_000,
            relay: None,
            connect: Some("evil.example.test".into()),
            again: false,
        });
        (r.board.devices.iter_mut())
            .find(|e| e.key == home)
            .unwrap()
            .connect = Some("https://nova-connect.home.workers.dev/v1".into());
        assert!(store(&gh, "tok_home", &mut r).unwrap());
        let read = fetch(&gh, "tok_laptop").unwrap().board;
        let line = read.devices.iter().find(|e| e.key == home).unwrap();
        assert_eq!(line.connect, None, "not a host: dropped as read");
        let mut board = read;
        w.l[1].step(&mut w.m[1], &mut board, w.now).unwrap();
        assert_eq!(
            connect_found(&mut w.m[1]),
            None,
            "the unlinked computer's host is not offered, and the linked one's line names none now"
        );

        // Cleared on the home computer: its line names none, and the laptop offers none.
        w.l[0].connect = None;
        w.round(&gh, &[]);
        w.round(&gh, &[]);
        assert_eq!(
            gh.board_of("octo")
                .devices
                .iter()
                .find(|e| e.key == home)
                .unwrap()
                .connect,
            None
        );
        assert_eq!(connect_found(&mut w.m[1]), None);
        // Set again, it comes back.
        w.l[0].connect = Some(HOST.into());
        w.round(&gh, &[]);
        w.round(&gh, &[]);
        assert_eq!(connect_found(&mut w.m[1]).as_deref(), Some(HOST));
    }

    /// A PC and a Mac linked by one account never connected again: the link was made before linked computers
    /// kept each other's address, both restarted, and with no address neither could dial the other ("Not
    /// connected" for good, so nothing synced). Each computer's line on the account's list says which relay it
    /// listens on (never a direct address), and a linked computer that has none or an old one takes it from there,
    /// and keeps it.
    #[test]
    fn a_linked_computer_that_lost_the_others_address_finds_it_on_the_account_list() {
        let net = MemNetwork::new();
        let gh = FakeGitHub::new(&[("tok_pc", "octo"), ("tok_mac", "octo")]);
        let mut w = World::new(&net, &[("PC", Some("tok_pc")), ("Mac", Some("tok_mac"))]);
        for _ in 0..2000 {
            if w.linked(0, 1) && w.linked(1, 0) {
                break;
            }
            w.round(&gh, &[]);
        }
        assert!(w.linked(0, 1) && w.linked(1, 0));
        let mac = w.m[1].key();
        // The PC restarted knowing no address of the Mac's.
        w.m[0].dev.addrs.clear();
        w.m[0].save_devices().unwrap();
        // The Mac's line says where it listens, as the Mac writes it.
        let relay = "https://use1-1.relay.n0.iroh.link./";
        let mut r = fetch(&gh, "tok_mac").unwrap();
        let line = (r.board.devices.iter_mut())
            .find(|e| e.key == mac.to_hex())
            .unwrap();
        line.relay = Some(relay.into());
        store(&gh, "tok_mac", &mut r).unwrap();
        // The PC's next pass on the list, and no pump: after the restart the two are not connected, so no address
        // comes from the Mac itself (in this world they still are, and its own address could land first).
        let mut r = fetch(&gh, "tok_pc").unwrap();
        w.l[0].step(&mut w.m[0], &mut r.board, w.now + 500).unwrap();
        let known = w.m[0].dev.addrs.get(&mac).cloned();
        assert_eq!(
            known.and_then(|a| a.relay).as_deref(),
            Some(relay),
            "the PC can dial the Mac again"
        );
        let kept: Vec<(KeyId, seq_peer::transport::PeerAddr)> =
            w.m[0].db.get("device_addrs").unwrap().unwrap_or_default();
        assert!(
            kept.iter()
                .any(|(k, a)| *k == mac && a.relay.as_deref() == Some(relay)),
            "kept for the next start: {kept:?}"
        );
        // Only a relay ever goes on the list: no direct address, and nothing that is not https.
        let raw = &gh.gists_of("octo")[0].1;
        assert!(!raw.contains("127.0.0.1"), "{raw}");
        let mut r = fetch(&gh, "tok_mac").unwrap();
        let line = (r.board.devices.iter_mut())
            .find(|e| e.key == mac.to_hex())
            .unwrap();
        line.relay = Some("http://evil.example/".into());
        store(&gh, "tok_mac", &mut r).unwrap();
        let read = fetch(&gh, "tok_pc").unwrap().board;
        let line = (read.devices.iter())
            .find(|e| e.key == mac.to_hex())
            .unwrap();
        assert_eq!(
            line.relay, None,
            "a relay that is not https is dropped as it is read"
        );
    }

    /// An ask to link again that waits ends at its code's life even with no list read: the pump's
    /// deadline names that instant so `end_ask` runs on time (review MUST5).
    #[test]
    fn a_rejoin_ask_ends_at_its_code_life_on_the_pump_deadline() {
        let net = MemNetwork::new();
        let mut m = machine(&net, "Rae");
        m.set_rejoin(crate::peers::devices::Rejoin::Asked).unwrap();
        m.save(ASKED, &("aa".to_string(), "code-1".to_string(), T0))
            .unwrap();
        assert_eq!(
            rejoin_deadline(&m, T0),
            Some(T0 + seq_peer::codes::DEVICE_TTL_MS)
        );
        // While the code lives the ask still waits.
        end_ask(
            &mut m,
            |_, _| false,
            T0 + seq_peer::codes::DEVICE_TTL_MS - 1,
        )
        .unwrap();
        assert_eq!(m.rejoin(), Some(crate::peers::devices::Rejoin::Asked));
        // At the code's life the ask is over, with no list read.
        end_ask(&mut m, |_, _| false, T0 + seq_peer::codes::DEVICE_TTL_MS).unwrap();
        assert_eq!(m.rejoin(), Some(crate::peers::devices::Rejoin::Out));
    }

    /// A yes held from the computer asked keeps the ask waiting past its code's life. The pump's deadline must not
    /// name that passed life then: a deadline in the past made the pump wait 1 ms and spin for up to the hold's ten
    /// minutes (review round 2 MUST-B). The held yes's own end is the next deadline.
    #[test]
    fn a_rejoin_ask_kept_by_a_held_yes_names_no_past_deadline() {
        let net = MemNetwork::new();
        let host = machine(&net, "Host").key();
        let mut m = machine(&net, "Rae");
        m.set_rejoin(crate::peers::devices::Rejoin::Asked).unwrap();
        m.save(ASKED, &(host.to_hex(), "code-1".to_string(), T0))
            .unwrap();
        let held_at = T0 + 9 * 60_000;
        m.hold_link(host, "Host", true, held_at).unwrap();
        let now = T0 + 11 * 60_000;
        end_ask(&mut m, |_, _| false, now).unwrap();
        assert_eq!(
            m.rejoin(),
            Some(crate::peers::devices::Rejoin::Asked),
            "the held yes keeps the ask"
        );
        let next = m.device_next_deadline(now);
        assert!(
            next.is_some_and(|at| at > now),
            "the next deadline is after now, got {next:?} at {now}"
        );
        assert_eq!(next, Some(held_at + seq_peer::codes::DEVICE_TTL_MS));
    }

    /// Concurrent gist writes use ETag / `If-Match`: a stale `PATCH` receives HTTP 412 (`store` returns
    /// `Ok(false)` without clobbering the newer write), and `Looper::pass` marks `reread` + `busy` to retry.
    #[test]
    fn store_returns_false_on_etag_412_conflict_and_looper_retries() {
        let gh = FakeGitHub::new(&[("tok", "rae")]);
        let key_a = seq_peer::id::Identity::from_seed(&[11; 32]).key().to_hex();
        let key_b = seq_peer::id::Identity::from_seed(&[22; 32]).key().to_hex();
        let key_c = seq_peer::id::Identity::from_seed(&[33; 32]).key().to_hex();

        // Seed an initial gist with device A.
        let mut init = fetch(&gh, "tok").unwrap();
        init.board.devices.push(Entry {
            key: key_a.clone(),
            name: "A".into(),
            linked: 0,
            at: T0,
            relay: None,
            connect: None,
            again: false,
        });
        assert!(store(&gh, "tok", &mut init).unwrap());

        // Both B and C read the same version.
        let mut r_b = fetch(&gh, "tok").unwrap();
        let mut r_c = fetch(&gh, "tok").unwrap();

        // B writes first: succeeds.
        r_b.board.devices.push(Entry {
            key: key_b.clone(),
            name: "B".into(),
            linked: 0,
            at: T0 + 1,
            relay: None,
            connect: None,
            again: false,
        });
        assert!(store(&gh, "tok", &mut r_b).unwrap());

        // C writes with stale ETag: must get 412 -> Ok(false) and not clobber B.
        r_c.board.devices.push(Entry {
            key: key_c.clone(),
            name: "C".into(),
            linked: 0,
            at: T0 + 2,
            relay: None,
            connect: None,
            again: false,
        });
        assert!(
            !store(&gh, "tok", &mut r_c).unwrap(),
            "stale PATCH must return Ok(false) on HTTP 412"
        );
        let after = gh.board_of("rae");
        assert!(
            after.devices.iter().any(|d| d.key == key_b),
            "B's write must not be clobbered by stale C"
        );
        assert!(
            !after.devices.iter().any(|d| d.key == key_c),
            "C's stale write must not have landed"
        );

        // Looper::pass: if another writer updates the gist mid-pass, pass schedules immediate reread (busy)
        // and the next pass merges cleanly.
        let mut looper = Looper::default();
        let src = || Some("tok".to_string());
        let _ = looper.pass(&gh, &src, &key_c, T0 + 10, |_l, board, _fresh| {
            // Simulate concurrent write landing after fetch, before store.
            let mut other = fetch(&gh, "tok").unwrap();
            other.board.devices[0].name = "A-updated".into();
            assert!(store(&gh, "tok", &mut other).unwrap());
            board.devices.push(Entry {
                key: key_c.clone(),
                name: "C".into(),
                linked: 0,
                at: T0 + 10,
                relay: None,
                connect: None,
                again: false,
            });
            Ok(true)
        });
        assert_eq!(
            looper.wait(),
            BUSY_MS,
            "412 conflict must schedule busy reread"
        );
        // Retry pass fetches latest ("A-updated" + B) and writes C cleanly.
        let _ = looper.pass(&gh, &src, &key_c, T0 + 10 + BUSY_MS, |_l, board, fresh| {
            assert!(fresh, "retry pass must re-fetch fresh board");
            assert_eq!(board.devices[0].name, "A-updated");
            board.devices.push(Entry {
                key: key_c.clone(),
                name: "C".into(),
                linked: 0,
                at: T0 + 12,
                relay: None,
                connect: None,
                again: false,
            });
            Ok(true)
        });
        let final_board = gh.board_of("rae");
        assert_eq!(final_board.devices[0].name, "A-updated");
        assert!(final_board.devices.iter().any(|d| d.key == key_b));
        assert!(final_board.devices.iter().any(|d| d.key == key_c));

        // Curl config emits If-Match header and split_http_response extracts ETag across 100 Continue.
        let cfg = config_at_with_if_match(
            API,
            "PATCH",
            "/gists/g1",
            "tok_123",
            Some(&json!({"files":{}})),
            Some("\"abc123\""),
        )
        .unwrap();
        assert!(cfg.contains("If-Match: \\\"abc123\\\""), "{cfg}");
        let raw = "HTTP/1.1 100 Continue\r\n\r\nHTTP/2 200\r\netag: \"xyz789\"\r\ncontent-type: application/json\r\n\r\n{\"id\":\"g1\"}";
        let (etag, body) = split_http_response(raw);
        assert_eq!(etag.as_deref(), Some("\"xyz789\""));
        assert_eq!(body, "{\"id\":\"g1\"}");
    }
}
