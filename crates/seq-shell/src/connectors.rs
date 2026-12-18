//! Settings > Connectors (wave 34, `sequence_core::connectors`): the person's own MCP servers for every agent. Secret
//! values go from the add sheet straight to the OS credential store (`seq-vault`); every answer here carries names only.
//! A tool count runs the connector exactly as an agent would (`seqd connector-run`, no run: every tool call refused)
//! and kills its process tree after `tools/list`.
use crate::{mcp_import, Api, R};
use seq_accounts::oauth::{self, mcp};
use seq_http_bridge::{Bridge, Challenge};
use sequence_core::connectors::{self as cx, Connector, Draft, SecretValue, Total};
use sequence_core::sync::Mutex;
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime};

/// The agents Settings shows a switch and a total for, when the UI does not name them.
const PROVIDERS: &[&str] = &["claude", "codex", "gemini"];

/// What GitHub's row and its server say while Nova's GitHub sign-in is not kept.
pub const GITHUB_SIGN_IN: &str = cx::GITHUB_SIGN_IN;

/// The env flag that lets the accounts' init-line records mark catalogue rows "Through Claude" (#568):
/// off for everyone until the owner has done one real sign-in through Claude Code, which a fake CLI
/// cannot prove.
const THROUGH_CLAUDE: &str = "SEQ_THROUGH_CLAUDE";

/// The OS credential store, for connectors.
pub struct Vault;

/// Keep every store's connector launch specs in the credential store ([`cx::use_keychain`]): the app calls it once at
/// start, before it reads a connector.
pub fn use_keychain() {
    cx::use_keychain(Arc::new(Vault));
}

impl cx::Secrets for Vault {
    fn put(&self, id: &str, key: &str, value: &str) -> Result<(), String> {
        seq_vault::connector_store(id, key, value).map_err(|e| e.to_string())
    }
    fn get(&self, id: &str, key: &str) -> Result<Option<String>, String> {
        seq_vault::connector_load(id, key).map_err(|e| e.to_string())
    }
    fn delete(&self, id: &str, key: &str) -> Result<(), String> {
        seq_vault::connector_delete(id, key).map_err(|e| e.to_string())
    }
}

/// A credential store as connector secrets ([`cx::Secrets`]): a sign-in's store, in the app the OS one.
struct Kept<'a>(&'a dyn seq_vault::Store);

impl cx::Secrets for Kept<'_> {
    fn put(&self, id: &str, key: &str, value: &str) -> Result<(), String> {
        seq_vault::connector_store_in(self.0, id, key, value).map_err(e)
    }
    fn get(&self, id: &str, key: &str) -> Result<Option<String>, String> {
        seq_vault::connector_load_from(self.0, id, key).map_err(e)
    }
    fn delete(&self, id: &str, key: &str) -> Result<(), String> {
        seq_vault::connector_delete_in(self.0, id, key).map_err(e)
    }
}

#[derive(Debug, Serialize)]
pub struct ConnectorsView {
    pub connectors: Vec<Connector>,
    pub totals: Vec<Total>,
    /// "Use only Nova's list".
    pub strict: bool,
    pub warn_at: u32,
    pub harness_tools: u32,
    /// What each connector's server last answered, by connector id ([`Api::connectors_list`] fills it).
    pub states: std::collections::BTreeMap<String, ServerState>,
}

/// What one connector's server last answered, as Connectors shows it on its row.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ServerState {
    pub answer: Answer,
    /// Why it failed, when `answer` is `broken`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}

pub(crate) fn changed(app: &Api) {
    if let Some(lv) = app.live.get() {
        let _ = lv.events.send("connectors://changed", json!({}));
    }
}

pub fn view(s: &sequence_core::Store, providers: &[&str]) -> R<ConnectorsView> {
    let connectors = s.connectors().map_err(e)?;
    Ok(ConnectorsView {
        totals: cx::totals(&connectors, providers, seq_mcp::TOOL_COUNT),
        connectors,
        strict: s
            .kv(cx::STRICT_KEY)
            .ok()
            .flatten()
            .is_some_and(|v| v == "1"),
        warn_at: cx::TOOL_WARN,
        harness_tools: seq_mcp::TOOL_COUNT,
        states: Default::default(),
    })
}

impl Api {
    /// Every connector with what its server last answered (`states`, [`last_answer`]). The credential store is read
    /// outside the store lock.
    pub fn connectors_list(&self, providers: Option<Vec<String>>) -> R<ConnectorsView> {
        let p: Vec<&str> = match &providers {
            Some(p) if !p.is_empty() => p.iter().map(String::as_str).collect(),
            _ => PROVIDERS.to_vec(),
        };
        let (mut v, held) = {
            let s = self.store.lock().unwrap();
            let v = view(&s, &p)?;
            let held = limits(&s, &v.connectors);
            (v, held)
        };
        for c in &v.connectors {
            let answer = last_answer(cx::as_listed(c).as_ref(), &held, &Vault)?;
            let error = (answer == Answer::Broken)
                .then(|| broken_reason(c).or_else(|| spent_why(&held, &c.id)))
                .flatten();
            v.states.insert(c.id.clone(), ServerState { answer, error });
        }
        Ok(v)
    }

    /// Add a connector. It is enabled for no agent until the person switches it on; its tools are counted right after.
    pub async fn connector_add(
        &self,
        draft: Draft,
        secrets: Option<Vec<SecretValue>>,
    ) -> R<Connector> {
        let secrets = secrets.unwrap_or_default();
        let c = {
            let s = self.store.lock().unwrap();
            let c = cx::add(&s, &Vault, &draft, &secrets)?;
            forget_401(&s, &c.id);
            c
        };
        changed(self);
        let _ = count(self, &c.id).await;
        Ok(self
            .store
            .lock()
            .unwrap()
            .connector(&c.id)
            .map_err(e)?
            .unwrap_or(c))
    }

    /// Give an HTTP connector the headers its server wants ([`cx::set_headers`]), then count its tools again: a server on
    /// plain http that answered 401 takes its key so, as it cannot sign in.
    pub async fn connector_headers(
        &self,
        id: String,
        launch_rev: String,
        instance: Option<String>,
        secrets: Vec<SecretValue>,
    ) -> R<Connector> {
        {
            let s = lock(&self.store);
            cx::set_headers(&s, &Vault, &id, &launch_rev, instance.as_deref(), &secrets)?;
            forget_401(&s, &id);
        }
        changed(self);
        let _ = count(self, &id).await;
        lock(&self.store)
            .connector(&id)
            .map_err(e)?
            .ok_or_else(|| "That connector is gone.".into())
    }

    /// How connector `id`'s server starts (Show command), read from the credential store now and kept nowhere else:
    /// its command line, or its whole address. A store that does not give it says why.
    pub fn connector_launch(&self, id: String) -> R<cx::Spec> {
        let c = lock(&self.store)
            .connector(&id)
            .map_err(e)?
            .ok_or("That connector is gone.")?;
        if let Some(why) = c.keychain {
            return Err(why);
        }
        Ok(cx::Spec {
            command: c.command,
            args: c.args,
            url: c.url,
            rev: String::new(),
        })
    }

    /// Remove a connector, its secrets and (#1051) its "Always allow" rules in the live hub, under the store lock, so
    /// one added again under the same id asks its first call.
    pub fn connector_remove(&self, id: String) -> R<bool> {
        let s = self.store.lock().unwrap();
        let r = remove(&s, &Vault, &id)?;
        if r {
            self.hub.forget_connector(&id);
        }
        drop(s);
        changed(self);
        Ok(r)
    }

    /// Switch a connector for `who`: an agent id, `teammate:<id>` (null clears the teammate's own switch) or `subagents`.
    pub fn connector_set(&self, id: String, who: String, on: Option<bool>) -> R<Connector> {
        let c = cx::set_enabled(&self.store.lock().unwrap(), &id, &who, on)?;
        changed(self);
        Ok(c)
    }

    /// #1051: turn one scope of a connector's grant on or off (Tools' scope pills); the wrapper reads it on the next call.
    pub fn connector_set_scope(&self, id: String, scope: cx::Scope, on: bool) -> R<Connector> {
        let c = cx::set_scope(&self.store.lock().unwrap(), &id, scope, on)?;
        forget_denied(None, Some(&id));
        changed(self);
        Ok(c)
    }

    /// #1051 rule 6: the grant row's "Never ask for sends" switch.
    pub fn connector_set_never_ask_sends(&self, id: String, on: bool) -> R<Connector> {
        let c = cx::set_never_ask_sends(&self.store.lock().unwrap(), &id, on)?;
        changed(self);
        Ok(c)
    }

    pub fn connectors_strict_set(&self, on: bool) -> R<bool> {
        self.store
            .lock()
            .unwrap()
            .set_kv(cx::STRICT_KEY, if on { "1" } else { "0" })
            .map_err(e)?;
        changed(self);
        Ok(on)
    }
}

/// How a catalogue connector signs in: a token the person pastes, or the provider's OAuth sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Auth {
    Token,
    OAuth,
    Local,
}

/// A known MCP connector Settings > Tools offers (T46). `logo` is the brand key of `assets/icons/logo-<logo>.svg`.
#[derive(Debug, Clone, Serialize)]
pub struct Known {
    pub id: &'static str,
    pub name: &'static str,
    pub logo: &'static str,
    pub kind: cx::Kind,
    pub command: &'static str,
    pub args: &'static [&'static str],
    pub url: &'static str,
    /// Where a pasted key connects when it is not `url` (the sign-in's address): the connector's address follows the way
    /// it is connected. Empty: a pasted token goes to `url`.
    pub key_url: &'static str,
    /// The only authorization server this row's sign-in may name (its metadata's `authorization_servers`), for a vetted
    /// row whose issuer is known. Empty: any https issuer, as a custom connector's.
    #[serde(skip)]
    pub issuer: &'static str,
    pub auth: Auth,
    /// The env var or header the token goes into, and what is written before it.
    pub secret: &'static str,
    pub place: cx::Place,
    pub prefix: &'static str,
    /// The page Connect opens: where the token is made, or where the provider's OAuth app is registered.
    pub sign_in: &'static str,
    /// What it lets Pilots do, as Tools says it under the name (brand rule 18: a name and one plain line).
    pub does: &'static str,
    /// A memory source (`sequence_core::memsource`): its search tool and its save tool. Every turn's recall asks it
    /// once it is connected.
    pub memory: Option<(&'static str, &'static str)>,
}

const fn known(
    id: &'static str,
    name: &'static str,
    auth: Auth,
    sign_in: &'static str,
    does: &'static str,
) -> Known {
    Known {
        id,
        name,
        logo: id,
        kind: cx::Kind::Http,
        command: "",
        args: &[],
        url: "",
        key_url: "",
        issuer: "",
        auth,
        secret: "Authorization",
        place: cx::Place::Header,
        prefix: "Bearer ",
        sign_in,
        does,
        memory: None,
    }
}

const fn memory(k: Known, search: &'static str, save: &'static str) -> Known {
    Known {
        memory: Some((search, save)),
        ..k
    }
}

const fn npx(k: Known, args: &'static [&'static str], secret: &'static str) -> Known {
    Known {
        kind: cx::Kind::Stdio,
        command: "npx",
        args,
        secret,
        place: cx::Place::Env,
        prefix: "",
        ..k
    }
}

const fn at(k: Known, url: &'static str) -> Known {
    Known { url, ..k }
}

const fn keyed(k: Known, key_url: &'static str, issuer: &'static str) -> Known {
    Known {
        key_url,
        issuer,
        ..k
    }
}

/// The connectors Tools offers (`tools_catalog`).
pub const CATALOG: &[Known] = &[
    at(
        known(
            "github",
            "GitHub",
            Auth::Token,
            "https://github.com/settings/personal-access-tokens/new",
            "Pilots read and open issues and pull requests.",
        ),
        "https://api.githubcopilot.com/mcp/",
    ),
    npx(
        known(
            "gmail",
            "Gmail",
            Auth::OAuth,
            "https://console.cloud.google.com/apis/credentials",
            "Pilots search and read your email.",
        ),
        &["-y", "@gongrzhe/server-gmail-autoauth-mcp"],
        sequence_core::accounts::GOOGLE_TOKEN_VAR,
    ),
    npx(
        known(
            "drive",
            "Google Drive",
            Auth::OAuth,
            "https://console.cloud.google.com/apis/credentials",
            "Pilots search and read your files.",
        ),
        &["-y", "@modelcontextprotocol/server-gdrive"],
        sequence_core::accounts::GOOGLE_TOKEN_VAR,
    ),
    at(
        known(
            "slack",
            "Slack",
            Auth::OAuth,
            "https://api.slack.com/apps",
            "Pilots read channels and post messages.",
        ),
        "https://mcp.slack.com/mcp",
    ),
    at(
        known(
            "linear",
            "Linear",
            // Linear's server signs in on its own (MCP authorization with dynamic client registration): one click.
            Auth::OAuth,
            "https://linear.app/settings/account/security",
            "Pilots read and update issues and projects.",
        ),
        "https://mcp.linear.app/mcp",
    ),
    // Supermemory's MCP server signs in on its own (OAuth), as Linear's does; its tools are `search_memory` and
    // `add_memory` (https://supermemory.ai/docs/supermemory-mcp/introduction.md).
    memory(
        at(
            known(
                "supermemory",
                "Supermemory",
                Auth::OAuth,
                "https://console.supermemory.ai",
                "Pilots recall from and save to your Supermemory.",
            ),
            "https://mcp.supermemory.ai/mcp",
        ),
        "search_memory",
        "add_memory",
    ),
    Known {
        logo: cx::WEB_SEARCH,
        url: cx::LOCAL_FIRECRAWL_URL,
        secret: "",
        prefix: "",
        ..known(
            cx::LOCAL_FIRECRAWL,
            "Local Firecrawl",
            Auth::Local,
            "",
            "Pilots search and read with your own server.",
        )
    },
    // Firecrawl's MCP server signs in on its own, as Linear's does; a key pasted under Advanced goes to its other address
    // as a bearer header. Its tools are only the three in `sequence_core::connectors::allowlist`.
    keyed(
        at(
            known(
                cx::WEB_SEARCH,
                "Web search",
                Auth::OAuth,
                "https://www.firecrawl.dev/app/api-keys",
                "Pilots search and read the web with Firecrawl.",
            ),
            cx::WEB_SEARCH_URL,
        ),
        cx::WEB_SEARCH_KEY_URL,
        cx::WEB_SEARCH_ISSUER,
    ),
    npx(
        known(
            "notion",
            "Notion",
            Auth::Token,
            "https://www.notion.so/profile/integrations",
            "Pilots search, read and edit your pages.",
        ),
        &["-y", "@notionhq/notion-mcp-server"],
        "NOTION_TOKEN",
    ),
];

/// A catalogue connector's state in Tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    Available,
    Connected,
    NeedsSignIn,
    /// Set up and signed in, and its server's last answer was a failure: the row's `why` says what it was.
    Broken,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogRow {
    pub known: Known,
    pub state: ToolState,
    /// The connector it was installed as.
    pub connector: Option<String>,
    /// The agent's own CLI that reported this connector in its session's server list, named by its account's
    /// provider ("claude": a Claude account's `system/init` `mcp_servers`, ticket #568; "devin": an ACP agent's step
    /// titles), or "gh" (#559) when the GitHub CLI's own sign-in connects the row. `None` when no session brought it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brought_by: Option<String>,
    /// #720: why the saved sign-in of a row waiting for one was not renewed after its server's 401, in plain words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// The connector field that names the catalogue entry it came from.
const CATALOG_FIELD: &str = "catalog";

/// How long a server's answer stands, in milliseconds. A row asked longer ago than this is asked again.
const PROBE_EVERY_MS: i64 = 10 * 60 * 1000;

/// The connectors a probe is asking now, so two reads of the catalogue never start two probes of one server.
static PROBING: LazyLock<Mutex<std::collections::HashSet<String>>> = LazyLock::new(Mutex::default);

/// The connectors to ask again at `now`: never asked, or last asked [`PROBE_EVERY_MS`] ago or longer.
fn stale(all: &[Connector], now: i64) -> Vec<&Connector> {
    let old = |c: &&Connector| c.checked_at.is_none_or(|t| now - t >= PROBE_EVERY_MS);
    all.iter().filter(old).collect()
}

/// An HTTP connector whose server is on this machine. A test, and a run on a debug profile
/// (`SEQUENCE_DEBUG_PROFILE`), reach only this machine: there a read of the catalogue asks these and starts no command.
fn on_this_machine(c: &Connector) -> bool {
    let rest = c.url.split_once("://").map_or("", |(_, rest)| rest);
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    let loopback = host
        .parse::<std::net::Ipv4Addr>()
        .is_ok_and(|ip| ip.is_loopback());
    c.kind == cx::Kind::Http && (host == "localhost" || loopback)
}

/// The connectors one probe took to ask. Dropped, they can be taken again.
struct Asking(Vec<String>);

impl Drop for Asking {
    fn drop(&mut self) {
        let mut busy = lock(&PROBING);
        for id in &self.0 {
            busy.remove(id);
        }
    }
}

/// The connector a `tool.<id>` setting card names, by connector id or catalogue id. A catalogue entry not installed
/// yet is returned as the row it would install as, so a Connect card can name it without changing the store. `needs`
/// is true while it has no connector row or a secret its sign-in needs is absent.
/// `github_app`: Nova's GitHub sign-in is kept, which is GitHub's way in.
pub fn connector_for_setting(
    s: &sequence_core::Store,
    vault: &dyn cx::Secrets,
    id: &str,
    github_app: bool,
) -> Option<(Connector, bool)> {
    let all = s.connectors().ok()?;
    let missing = |c: &Connector| {
        if by_github_app(c) {
            return !github_app;
        }
        c.secrets
            .iter()
            .any(|k| vault.get(&c.id, &k.key).ok().flatten().is_none())
    };
    if let Some(c) = all.iter().find(|c| c.id == id).cloned() {
        let m = missing(&c);
        return Some((c, m));
    }
    if let Some(c) = installed(&all, id) {
        let m = missing(&c);
        return Some((c, m));
    }
    let k = CATALOG.iter().find(|k| k.id == id)?;
    let d = Draft {
        name: k.name.into(),
        kind: k.kind,
        command: k.command.into(),
        args: k.args.iter().map(|a| a.to_string()).collect(),
        url: k.url.into(),
    };
    let mut c = cx::validate(&d, &[], &all).ok()?;
    if k.auth != Auth::Local {
        c.secrets = vec![cx::SecretKey {
            key: k.secret.into(),
            place: k.place,
        }];
    }
    c.extra.insert(CATALOG_FIELD.into(), id.into());
    declare_memory(&mut c, k);
    Some((c, !(id == GITHUB && github_app)))
}

/// A catalogue entry that is a memory source says so on its connector (`sequence_core::memsource::FIELD`), saving
/// nothing there until the person turns it on.
fn declare_memory(c: &mut Connector, k: &Known) {
    if let Some((tool, save)) = k.memory {
        let d = sequence_core::memsource::Decl {
            tool: tool.into(),
            arg: "query".into(),
            save_tool: Some(save.into()),
            save_arg: "content".into(),
            save: false,
        };
        c.extra.insert(
            sequence_core::memsource::FIELD.into(),
            serde_json::to_value(d).unwrap_or_default(),
        );
    }
}

fn installed(all: &[Connector], id: &str) -> Option<Connector> {
    all.iter()
        .find(|c| c.extra.get(CATALOG_FIELD).and_then(|v| v.as_str()) == Some(id))
        .cloned()
}

/// The catalogue id a session server name maps to (#568): `claude_ai_<Name>` (the claude.ai connectors
/// a Claude session reports, seen as `claude_ai_Figma` in the recorded init line) or the bare server
/// name, slugged as account ids are.
fn catalog_id(name: &str) -> String {
    seq_accounts::slug(name.strip_prefix("claude_ai_").unwrap_or(name))
}

/// Every catalogue entry with its state: Connected once each secret it needs is in the credential store and its
/// server's last answer was not a 401 (#720), or when the agent's own CLI brought it (`brought`, the accounts' init-line records) and it reported
/// `connected`. Any other reported state is not Connected. A signed-in `gh` on the computer connects nothing: the
/// person connects GitHub themselves (it must never read as connected unconfigured). `path` is
/// the search path the rows were read with, kept for the callers that pass it.
pub fn catalog(
    s: &sequence_core::Store,
    vault: &dyn cx::Secrets,
    brought: &[(String, cx::BroughtServer)],
    path: &str,
) -> R<Vec<CatalogRow>> {
    let all = google_rows_moved(s, vault, s.connectors().map_err(e)?)?;
    catalog_from(&all, &limits(s, &all), vault, brought, path, false)
}

/// The catalogue entry Nova's own GitHub sign-in (`github_app`, Settings > Profile) connects with no token of its own.
pub const GITHUB: &str = "github";
/// Set when the person removed the GitHub row while signed in to GitHub, so the sign-in does not bring it back.
const GITHUB_REMOVED: &str = "tools.github.removed";

/// A GitHub row that signs in with Nova's GitHub App: it keeps no secret, and the app's bridge sends the sign-in's live
/// token ([`header_secrets`]). A pasted token (Advanced) gives the row its own `Authorization` secret instead.
fn by_github_app(c: &Connector) -> bool {
    c.extra.get(CATALOG_FIELD).and_then(|v| v.as_str()) == Some(GITHUB) && c.secrets.is_empty()
}

/// A Nova GitHub sign-in counts in Tools (no "add a token" after connecting it): while
/// `signed_in`, the GitHub row is installed on the sign-in (no token) unless the person removed it; the installed row,
/// if this call made one.
pub fn github_by_app(
    s: &sequence_core::Store,
    vault: &dyn cx::Secrets,
    signed_in: bool,
    agents: &[&str],
) -> R<Option<Connector>> {
    let all = s.connectors().map_err(e)?;
    if !signed_in || installed(&all, GITHUB).is_some() || s.kv(GITHUB_REMOVED).map_err(e)?.is_some()
    {
        return Ok(None);
    }
    connect_with(s, vault, GITHUB, None, agents, true).map(Some)
}

fn catalog_from(
    all: &[Connector],
    limits: &Limits,
    vault: &dyn cx::Secrets,
    brought: &[(String, cx::BroughtServer)],
    _path: &str,
    github_app: bool,
) -> R<Vec<CatalogRow>> {
    CATALOG
        .iter()
        .map(|k| {
            let c = installed(all, k.id);
            let mut state = match &c {
                None => ToolState::Available,
                Some(c) if k.auth == Auth::Local => {
                    if valid_local(c)
                        && c.last_error.is_none()
                        && c.tool_count.is_some_and(|n| n > 0)
                    {
                        ToolState::Connected
                    } else {
                        ToolState::Broken
                    }
                }
                Some(c) => {
                    // #720: a kept 401 means its token no longer opens the server; so does a last answer that asked
                    // for a sign-in (the kept 401 does not outlive the app).
                    let mut have = kept_401(c).is_none()
                        && (github_app || !by_github_app(c))
                        && !c.last_error.as_deref().is_some_and(asks_to_sign_in);
                    for x in &c.secrets {
                        have &= vault.get(&c.id, &x.key)?.is_some();
                    }
                    match (have, broken_reason(c).or_else(|| spent_why(limits, &c.id))) {
                        (false, _) => ToolState::NeedsSignIn,
                        (true, Some(_)) => ToolState::Broken,
                        (true, None) => ToolState::Connected,
                    }
                }
            };
            let by = brought
                .iter()
                .find(|(_, b)| k.auth != Auth::Local && catalog_id(&b.name) == k.id);
            if let Some((_, b)) = by {
                if state != ToolState::Connected {
                    state = if b.status == "connected" {
                        ToolState::Connected
                    } else {
                        ToolState::NeedsSignIn
                    };
                }
            }
            let why = match (&c, state) {
                (Some(c), ToolState::NeedsSignIn) => lock(&NOT_RENEWED).get(&c.id).cloned(),
                (Some(c), ToolState::Broken) => {
                    broken_reason(c).or_else(|| spent_why(limits, &c.id))
                }
                _ => None,
            };
            Ok(CatalogRow {
                known: k.clone(),
                state,
                connector: c.map(|c| c.id),
                brought_by: by.map(|(agent, _)| agent.clone()),
                why,
            })
        })
        .collect()
}

/// What a server said when it was last asked for its tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// It listed its tools.
    Ok,
    /// It wants a sign-in: its last answer was a 401, or a secret it needs is not in the credential store.
    NeedsSignIn,
    /// It did not start or did not answer; `error` says why.
    Broken,
    /// Nothing has asked it yet.
    NotAsked,
}

/// One server an agent's runs get, with what it last said.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AgentServer {
    /// Its name in the agent's config: `seq`, a connector's `seqc_<slug>`, or the CLI's own name for a server it brings.
    pub server: String,
    pub name: String,
    /// Who gives the agent this server: `nova` (Nova's own tools), `connector`, or `agent` (the agent's own CLI).
    pub from: &'static str,
    /// The connector behind it, when `from` is `connector`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connector: Option<String>,
    pub answer: Answer,
    /// The tools it listed when last asked. A server the agent's own CLI brings reports no list.
    pub tools: Vec<String>,
    pub tool_count: Option<u32>,
    pub checked_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What `agent`'s own runs get (no teammate, not delegated): Nova's own server, each connector switched on for the
/// agent, and each server the agent's own CLI last reported (`brought`).
pub fn agent_servers(
    all: &[Connector],
    limits: &Limits,
    vault: &dyn cx::Secrets,
    brought: &[(String, cx::BroughtServer)],
    agent: &str,
) -> R<Vec<AgentServer>> {
    let row = |server: &str, name: &str, from: &'static str, answer: Answer| AgentServer {
        server: server.into(),
        name: name.into(),
        from,
        connector: None,
        answer,
        tools: vec![],
        tool_count: None,
        checked_at: None,
        error: None,
    };
    // Nova's own server is the harness itself: every run gets it, and it has no sign-in. Its name is the one the
    // agents' configs carry.
    let mut out = vec![AgentServer {
        tool_count: Some(seq_mcp::TOOL_COUNT),
        ..row("seq", "Nova", "nova", Answer::Ok)
    }];
    for c in cx::for_run(all, agent, None, 0) {
        let c = &*cx::as_listed(c);
        let said = last_answer(c, limits, vault)?;
        // A run gets no tool from a server that is down or signed out, whatever it listed before.
        let listed = said == Answer::Ok;
        out.push(AgentServer {
            connector: Some(c.id.clone()),
            tools: c.tools.iter().filter(|_| listed).cloned().collect(),
            tool_count: c.tool_count.filter(|_| listed),
            checked_at: c.checked_at,
            error: broken_reason(c)
                .or_else(|| spent_why(limits, &c.id))
                .filter(|_| said == Answer::Broken),
            ..row(&c.server, &c.name, "connector", said)
        });
    }
    for (_, b) in brought.iter().filter(|(of, _)| of == agent) {
        let said = match b.status.to_ascii_lowercase().as_str() {
            "connected" => Answer::Ok,
            "needs-auth" => Answer::NeedsSignIn,
            "pending" => Answer::NotAsked,
            _ => Answer::Broken,
        };
        out.push(row(&b.name, &b.name, "agent", said));
    }
    Ok(out)
}

/// A last answer that asked for a sign-in: a 401 no refresh answered, or GitHub's row with Nova's sign-in gone.
fn asks_to_sign_in(why: &str) -> bool {
    why == GITHUB_SIGN_IN || why.starts_with(SIGN_IN_WANTED)
}

/// Why connector `c`'s server failed when it was last asked, unless that was a request to sign in: what Tools shows on
/// a row that is set up and not working.
pub fn broken_reason(c: &Connector) -> Option<String> {
    c.last_error.clone().filter(|why| !asks_to_sign_in(why))
}

/// What connector `c`'s server last said. A sign-in it lacks comes first, since that is what the person can act on: a
/// secret it names that the credential store does not keep, a kept 401, or a last answer that asked for a sign-in.
fn last_answer(c: &Connector, limits: &Limits, vault: &dyn cx::Secrets) -> R<Answer> {
    let mut signed_in =
        kept_401(c).is_none() && !c.last_error.as_deref().is_some_and(asks_to_sign_in);
    for x in &c.secrets {
        signed_in &= vault.get(&c.id, &x.key)?.is_some();
    }
    Ok(if !signed_in {
        Answer::NeedsSignIn
    } else if broken_reason(c).is_some() || spent_why(limits, &c.id).is_some() {
        Answer::Broken
    } else if c.checked_at.is_none() {
        Answer::NotAsked
    } else {
        Answer::Ok
    })
}

/// The folder of the `brought` records of agents with no Nova account (an ACP agent such as Devin): one
/// `<agent>.json` each, a list of names and states, replaced on each report as an account's record is.
fn agent_brought_dir(data: &std::path::Path) -> std::path::PathBuf {
    data.join("brought")
}

/// An agent name fit for a file name: lowercase letters, digits, `-` and `_` only.
fn agent_file_name(agent: &str) -> Option<String> {
    let ok = !agent.is_empty()
        && agent
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    ok.then(|| format!("{agent}.json"))
}

/// Replace the `brought` record of an agent with no Nova account.
pub(crate) fn save_agent_brought(
    data: &std::path::Path,
    agent: &str,
    servers: &[cx::BroughtServer],
) -> std::io::Result<()> {
    let Some(file) = agent_file_name(agent) else {
        return Err(std::io::Error::other(format!(
            "no record for an agent named {agent:?}"
        )));
    };
    let dir = agent_brought_dir(data);
    std::fs::create_dir_all(&dir)?;
    let json = crate::json_to_vec(servers).map_err(std::io::Error::other)?;
    std::fs::write(dir.join(file), json)
}

/// Every record [`save_agent_brought`] kept, each server with its agent. A file that does not parse is skipped.
pub(crate) fn agent_brought_all(data: &std::path::Path) -> Vec<(String, cx::BroughtServer)> {
    let Ok(dir) = std::fs::read_dir(agent_brought_dir(data)) else {
        return vec![];
    };
    let mut files: Vec<_> = dir.flatten().map(|f| f.path()).collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|path| {
            let agent = path.file_stem()?.to_str()?.to_string();
            agent_file_name(&agent)?;
            let list: Vec<cx::BroughtServer> =
                crate::json_from_slice(&std::fs::read(&path).ok()?).ok()?;
            Some(list.into_iter().map(move |b| (agent.clone(), b)))
        })
        .flatten()
        .collect()
}

/// The catalogue entry connector `c` was installed from, if any.
fn entry_of(c: &Connector) -> Option<&'static Known> {
    let entry = c.extra.get(CATALOG_FIELD).and_then(|v| v.as_str())?;
    CATALOG.iter().find(|k| k.id == entry)
}

fn valid_local(c: &Connector) -> bool {
    c.kind == cx::Kind::Http && c.url == cx::LOCAL_FIRECRAWL_URL && c.secrets.is_empty()
}

/// The name a person knows connector `c` by: the name stored on its row, else its catalogue entry's. `None` for a row
/// with neither.
pub fn shown_name(c: &Connector) -> Option<&str> {
    Some(c.name.trim())
        .filter(|n| !n.is_empty())
        .or_else(|| entry_of(c).map(|k| k.name))
}

/// The issuer connector `c`'s sign-in must name ([`Known::issuer`]), when its catalogue entry pins one.
fn pinned_issuer(c: &Connector) -> Option<&'static str> {
    entry_of(c).map(|k| k.issuer).filter(|i| !i.is_empty())
}

/// The Google entry (Gmail, Drive) connector `c` was installed from: its token is the Google sign-in's variable.
fn google_entry(c: &Connector) -> Option<&'static Known> {
    let entry = c.extra.get(CATALOG_FIELD).and_then(|v| v.as_str());
    let google = sequence_core::accounts::GOOGLE_TOKEN_VAR;
    CATALOG
        .iter()
        .find(|k| Some(k.id) == entry && k.secret == google)
}

/// #1051: a Google row installed before the sign-in named the pasted token's variable, which nothing gives any more.
/// Each such row now names the sign-in's variable, and the dead pasted token it kept is deleted (by the name the row
/// gave it); the row then waits for Sign in with Google. A delete the credential store refuses (a locked keychain) is
/// logged and never fails the read: the row keeps naming that token, so the next read (and a Remove) deletes it.
fn google_rows_moved(
    s: &sequence_core::Store,
    vault: &dyn cx::Secrets,
    mut all: Vec<Connector>,
) -> R<Vec<Connector>> {
    let google = sequence_core::accounts::GOOGLE_TOKEN_VAR;
    for c in &mut all {
        if google_entry(c).is_none() || c.secrets.iter().all(|x| x.key == google) {
            continue;
        }
        let (key, place) = (google.into(), cx::Place::Env);
        let mut keys = vec![cx::SecretKey { key, place }];
        for x in c.secrets.iter().filter(|x| x.key != google) {
            if let Err(why) = vault.delete(&c.id, &x.key) {
                eprintln!(
                    "connector {}: the old {} was not deleted, trying again next time: {why}",
                    c.id, x.key
                );
                keys.push(x.clone());
            }
        }
        if keys != c.secrets {
            c.secrets = keys;
            s.put_connector(c).map_err(e)?;
        }
    }
    Ok(all)
}

/// Install catalogue entry `id` as a connector switched on for every agent (every Pilot's CLI gets it; `agents` names
/// more), or give an installed one its token. The token goes to the credential store only; an OAuth one without it waits signed out.
pub fn connect(
    s: &sequence_core::Store,
    vault: &dyn cx::Secrets,
    id: &str,
    token: Option<&str>,
    agents: &[&str],
) -> R<Connector> {
    connect_with(s, vault, id, token, agents, false)
}

/// [`connect`], where `github_app` says Nova's GitHub sign-in is kept: GitHub then connects on it with no token
/// ([`by_github_app`]); signed out, Connect on GitHub says to sign in.
pub fn connect_with(
    s: &sequence_core::Store,
    vault: &dyn cx::Secrets,
    id: &str,
    token: Option<&str>,
    agents: &[&str],
    github_app: bool,
) -> R<Connector> {
    let k = CATALOG
        .iter()
        .find(|k| k.id == id)
        .ok_or("That tool is not in the catalogue.")?;
    let token = token.map(str::trim).filter(|t| !t.is_empty());
    if k.auth == Auth::Local && token.is_some() {
        return Err("Local Firecrawl takes no credentials.".into());
    }
    let on_app = id == GITHUB && token.is_none();
    if on_app && !github_app {
        return Err(GITHUB_SIGN_IN.into());
    }
    if k.auth == Auth::Token && token.is_none() && !on_app {
        return Err(format!("Paste a {} token to connect it.", k.name));
    }
    // #1051: a Google entry's token comes only from Nova's own Google sign-in (`seq_accounts::oauth::google`), which
    // also keeps the refresh token; a pasted one would die within the hour.
    if k.secret == sequence_core::accounts::GOOGLE_TOKEN_VAR && token.is_some() {
        return Err(format!(
            "{} connects with your Google sign-in, not a pasted token.",
            k.name
        ));
    }
    let all = google_rows_moved(s, vault, s.connectors().map_err(e)?)?;
    let url = match token {
        Some(_) if !k.key_url.is_empty() => k.key_url,
        _ => k.url,
    };
    let mut c = match installed(&all, id) {
        Some(c) if k.auth == Auth::Local && !valid_local(&c) => {
            return Err("Remove and reconnect Local Firecrawl.".into())
        }
        Some(c) if c.kind == cx::Kind::Http && !k.key_url.is_empty() && c.url != url => {
            moved(s, vault, c, url)?
        }
        Some(c) => c,
        None => {
            let d = Draft {
                name: k.name.into(),
                kind: k.kind,
                command: k.command.into(),
                args: k.args.iter().map(|a| a.to_string()).collect(),
                url: url.into(),
            };
            let mut c = cx::validate(&d, &[], &all)?;
            if k.auth != Auth::Local {
                cx::forget_sign_in(vault, &c)?;
                c.secrets = vec![cx::SecretKey {
                    key: k.secret.into(),
                    place: k.place,
                }];
            }
            forget_401(s, &c.id);
            c.extra.insert(CATALOG_FIELD.into(), id.into());
            declare_memory(&mut c, k);
            if on_app {
                c.secrets.clear();
            }
            c
        }
    };
    if id == GITHUB {
        s.delete_kv(GITHUB_REMOVED).map_err(e)?;
    }
    if token.is_some() && c.secrets.is_empty() {
        // A row on the GitHub sign-in takes the pasted token as its own from now on.
        c.secrets = vec![cx::SecretKey {
            key: k.secret.into(),
            place: k.place,
        }];
    }
    // Connect is for every Pilot's agent, not only the ones `agents` names.
    cx::switch_agents(&mut c, true);
    for a in agents {
        c.providers.insert(a.to_string(), true);
    }
    // The row (at its new address) is stored before a pasted key is kept: a store that refuses the write leaves no key
    // for the old address to send.
    s.put_connector(&c).map_err(e)?;
    if let Some(t) = token {
        // A pasted token replaces a sign-in's: the sign-in's refresh token goes too, or a refresh would bring that
        // account back over the pasted one.
        if k.secret == cx::OAUTH_KEY {
            vault.delete(&c.id, cx::OAUTH_REFRESH_KEY)?;
        }
        vault.put(&c.id, k.secret, &format!("{}{t}", k.prefix))?;
        // The old token's 401 says nothing about this one, and a sign-in still open would replace it.
        forget_401(s, &c.id);
        stop_sign_in(&c.id);
        let header = |k: &cx::SecretKey| Some((k.key.clone(), vault.get(&c.id, &k.key).ok()??));
        let at = c.secrets.iter().filter(|k| k.place == cx::Place::Header);
        if let Some(h) = at.map(header).collect::<Option<Vec<_>>>() {
            give_bridges(&c, &h);
        }
    }
    Ok(c)
}

/// Connector `c` moved to `url` because the way it connects changed (a pasted key, or a sign-in): the old address's
/// bridges go, and so does what the other way kept (a key never rides the sign-in's address, a sign-in's token and
/// refresh never the key's). A sign-in open for the old address keeps nothing ([`still`]).
fn moved(
    s: &sequence_core::Store,
    vault: &dyn cx::Secrets,
    mut c: Connector,
    url: &str,
) -> R<Connector> {
    BRIDGES.forget(&format!("{}\n{}\n", c.id, c.url));
    cx::forget_sign_in(vault, &c)?;
    for k in &c.secrets {
        vault.delete(&c.id, &k.key)?;
    }
    forget_401(s, &c.id);
    stop_sign_in(&c.id);
    c.url = url.into();
    c.tool_count = None;
    c.tools.clear();
    c.checked_at = None;
    c.last_error = None;
    Ok(c)
}

/// Whether catalogue entry `id` is a service that reaches Pilots through the person's agent
/// ([`crate::through_agents`]), not through a server of Nova's.
fn comes_through_an_agent(id: Option<&str>) -> bool {
    crate::through_agents::SERVICES
        .iter()
        .any(|s| Some(s.0) == id)
}

/// A row an older build installed for a service that now comes through the person's agent. Its server wants
/// credential files Nova never writes and exits at once, so no run starts it.
pub(crate) fn through_agent_row(c: &Connector) -> bool {
    comes_through_an_agent(c.extra.get(CATALOG_FIELD).and_then(|v| v.as_str()))
}

/// Connect on catalogue entry `id`, as Tools and a chat's Connect card ask for it ([`connect_with`]). A service that
/// comes through the person's agent installs nothing here: the answer says where it connects.
pub fn tools_connect(
    s: &sequence_core::Store,
    vault: &dyn cx::Secrets,
    id: &str,
    token: Option<&str>,
    github_app: bool,
) -> R<Connector> {
    if comes_through_an_agent(Some(id)) {
        let name = CATALOG.iter().find(|k| k.id == id).map_or(id, |k| k.name);
        return Err(format!(
            "{name} connects through your agent: use Connect on Tools."
        ));
    }
    connect_with(s, vault, id, token, PROVIDERS, github_app)
}

/// Remove catalogue entry `id`'s connector and its token: the removed connector's id, if there was one.
pub fn forget(s: &sequence_core::Store, vault: &dyn cx::Secrets, id: &str) -> R<Option<String>> {
    if id == GITHUB {
        s.set_kv(GITHUB_REMOVED, "1").map_err(e)?;
    }
    match installed(&s.connectors().map_err(e)?, id) {
        Some(c) => Ok(remove(s, vault, &c.id)?.then_some(c.id)),
        None => Ok(None),
    }
}

impl Api {
    pub fn tools_catalog(&self) -> R<Vec<CatalogRow>> {
        self.tools_catalog_gated(env_var(THROUGH_CLAUDE).is_some())
    }

    /// `tools_catalog` at a given state of the "Through Claude" guard (`SEQ_THROUGH_CLAUDE`, #568):
    /// the accounts' init-line records reach the catalogue only with the guard on, so a "Through
    /// Claude" state can never be drawn before the owner has run one real sign-in.
    pub(crate) fn tools_catalog_gated(&self, through_claude: bool) -> R<Vec<CatalogRow>> {
        listen(self);
        // The keychain read stays outside the store lock so background refreshes never block the UI.
        let github_app = crate::github_app::here::signed_in();
        let (all, made, held) = {
            let s = self.store.lock().unwrap();
            let made = github_by_app(&s, &Vault, github_app, PROVIDERS)?;
            let all = google_rows_moved(&s, &Vault, s.connectors().map_err(e)?)?;
            let held = limits(&s, &all);
            (all, made, held)
        };
        if made.is_some() {
            changed(self);
        }
        // Each row's state below is what its server last said; a stale answer is asked for again in the background.
        if let Some(app) = self.live.get().and_then(|l| l.api()) {
            app.tools_probe();
        }
        let brought = self.brought(through_claude);
        let path = seq_clis::app_path();
        catalog_from(&all, &held, &Vault, &brought, &path, github_app)
    }

    /// Ask again, in the background, every connector whose last answer is stale ([`stale`]); how many this call
    /// started. Reading the catalogue calls it, so Tools shows what each server says now and not what was true when its
    /// token was kept: each answer is recorded on its row as a count's is (the tools or `last_error`, `checked_at`, a
    /// 401 kept for the row's sign-in), and `connectors://changed` follows it.
    pub fn tools_probe(self: &Arc<Self>) -> usize {
        let here_only = cfg!(test) || std::env::var_os("SEQUENCE_DEBUG_PROFILE").is_some();
        let asking = self.take_stale(here_only);
        let n = asking.0.len();
        if n > 0 {
            let app = self.clone();
            crate::rt::spawn(async move {
                let headers = |c: &Connector| header_secrets(&*seq_vault::default_store(), c);
                app.ask(asking, headers, renew).await;
            });
        }
        n
    }

    /// The stale connectors no probe is asking now, taken for this one; `here_only` keeps [`on_this_machine`]'s.
    fn take_stale(&self, here_only: bool) -> Asking {
        let all = lock(&self.store).connectors().unwrap_or_default();
        let mut busy = lock(&PROBING);
        let now = crate::peers::commands::now_ms();
        let ids = stale(&all, now)
            .into_iter()
            .filter(|c| !here_only || on_this_machine(c))
            .filter(|c| busy.insert(c.id.clone()))
            .map(|c| c.id.clone());
        Asking(ids.collect())
    }

    /// Count each of `asking`, one at a time.
    async fn ask<H, G, Gut>(&self, asking: Asking, headers: H, renew: G) -> usize
    where
        H: Fn(&Connector) -> Result<Vec<(String, String)>, String>,
        G: Fn(Arc<Mutex<sequence_core::Store>>, Connector, Challenge) -> Gut,
        Gut: std::future::Future<Output = Option<Vec<(String, String)>>>,
    {
        for id in &asking.0 {
            let _ = count_in(self, id, &headers, &renew).await;
        }
        asking.0.len()
    }

    /// What `agent`'s own runs get on this computer, server by server ([`agent_servers`]): the provider page's Tools. A
    /// plain read of the stored rows and of what the agents' own CLIs reported: it starts nothing and asks no server.
    pub fn agent_tools(&self, agent: String) -> R<Vec<AgentServer>> {
        listen(self);
        // The UI's read-only connection: an agent holding the writer does not stall the page.
        let (all, held) = self.reads(|s| {
            let all = s.connectors().map_err(e)?;
            let held = limits(s, &all);
            Ok::<_, String>((all, held))
        })?;
        let brought = self.brought(env_var(THROUGH_CLAUDE).is_some());
        agent_servers(&all, &held, &Vault, &brought, &agent)
    }

    /// Every MCP server the agents' own sessions last reported, each with its agent: the accounts' `brought`
    /// records, and the records of agents with no Nova account (an ACP agent such as Devin, [`agent_brought_all`]).
    /// The "Through Claude" guard (`claude_on`) covers Claude's rows only: another agent's own connectors are its
    /// account's, shown whatever the guard says. An unreadable accounts database gives no account rows.
    fn brought(&self, claude_on: bool) -> Vec<(String, cx::BroughtServer)> {
        let data = match self.live.get() {
            Some(l) => l.data.clone(),
            None => crate::live::data_dir(),
        };
        let mut rows = agent_brought_all(&data);
        rows.extend(self.account_brought());
        rows.retain(|(agent, _)| claude_on || agent != "claude");
        rows
    }

    fn account_brought(&self) -> Vec<(String, cx::BroughtServer)> {
        crate::accounts::db(self)
            .and_then(|a| a.list().map_err(e))
            .map(|all| {
                all.into_iter()
                    .flat_map(|a| {
                        let provider = a.provider;
                        a.brought.into_iter().map(move |b| (provider.clone(), b))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn tools_connect(&self, id: String, token: Option<String>) -> R<Connector> {
        let github_app = id == GITHUB && crate::github_app::here::signed_in();
        let s = self.store.lock().unwrap();
        let c = tools_connect(&s, &Vault, &id, token.as_deref(), github_app)?;
        drop(s);
        changed(self);
        Ok(c)
    }

    /// Remove catalogue entry `id`'s connector and (#1051) the real connector's "Always allow" rules in the live hub,
    /// resolved under the same store lock.
    pub fn tools_remove(&self, id: String) -> R<bool> {
        let s = self.store.lock().unwrap();
        let gone = forget(&s, &Vault, &id)?;
        if let Some(c) = &gone {
            self.hub.forget_connector(c);
        }
        drop(s);
        changed(self);
        Ok(gone.is_some())
    }
}

#[derive(Debug, Serialize)]
pub struct TestResult {
    pub tools: Vec<String>,
    pub error: Option<String>,
    pub connector: Connector,
}

/// What Test connection on the add sheet found for a server not saved yet.
#[derive(Debug, Serialize)]
pub struct TryResult {
    pub tools: Vec<String>,
    pub error: Option<String>,
    /// The server answered 401: it signs in once it is added.
    pub sign_in: bool,
}

fn env_var(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

impl Api {
    /// Import (ui-wave2 slices 2 and 13): the MCP servers listed in Claude Code's, Claude Desktop's, Codex's, Cursor's
    /// and VS Code's own config files, read-only, with secret names and how each would be kept; never a value. A server
    /// an earlier file already lists is marked ([`mcp_import::mark_across`]).
    pub async fn connectors_import_scan(&self) -> R<Vec<mcp_import::Scan>> {
        let store = self.store.clone();
        crate::blocking(move || {
            let existing = store
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .connectors()
                .map_err(e)?;
            let homes = mcp_import::Homes::here(crate::live::user_home());
            let mut scans: Vec<_> = mcp_import::SOURCES
                .iter()
                .map(|s| mcp_import::scan(*s, &s.path(&homes), &env_var, &existing))
                .collect();
            mcp_import::mark_across(&mut scans);
            Ok(scans)
        })
        .await
    }

    /// Server `name`'s whole command line or address in `source`'s file, for the import sheet's Show command: read from
    /// the file again for the entry the person looked at (`digest`), and kept nowhere ([`mcp_import::show`]).
    pub async fn connectors_import_show(
        &self,
        source: String,
        name: String,
        digest: String,
    ) -> R<cx::Spec> {
        let src = mcp_import::Source::from_id(&source).ok_or("Unknown source.")?;
        crate::blocking(move || {
            let path = src.path(&mcp_import::Homes::here(crate::live::user_home()));
            mcp_import::show(src, &path, &env_var, &name, &digest)
        })
        .await
    }

    /// Add the servers `names` from `source`'s file (read again now; secret values go straight to the credential store,
    /// with what the person entered in `values` for those the file's value was not copied from), switched on for
    /// `agents`, each only when its entry is still the one the person looked at (`digests`, from the scan). Their tools
    /// are counted after this returns.
    pub async fn connectors_import(
        self: &Arc<Self>,
        source: String,
        names: Vec<String>,
        digests: std::collections::BTreeMap<String, String>,
        values: mcp_import::Typed,
        agents: Vec<String>,
    ) -> R<mcp_import::Imported> {
        let src = mcp_import::Source::from_id(&source).ok_or("Unknown source.")?;
        let store = self.store.clone();
        let got = crate::blocking(move || {
            let s = store.lock().unwrap_or_else(|p| p.into_inner());
            let path = src.path(&mcp_import::Homes::here(crate::live::user_home()));
            let (vault, env) = (&Vault, &env_var);
            mcp_import::import(
                &s, vault, src, &path, env, &names, &digests, &values, &agents,
            )
        })
        .await?;
        {
            let s = self.store.lock().unwrap();
            for c in &got.added {
                forget_401(&s, &c.id);
            }
        }
        changed(self);
        let ids: Vec<String> = got.added.iter().map(|c| c.id.clone()).collect();
        let app = self.clone();
        crate::rt::spawn(async move {
            for id in ids {
                let _ = count(&app, &id).await;
            }
            changed(&app);
        });
        Ok(got)
    }

    /// The add sheet's Test connection: the draft's checks ([`cx::validate`], an error when they refuse), then its server
    /// started (a command, with the typed values in its environment) or asked (an address, with the typed headers) for
    /// its tools, as a count asks a saved one. Nothing is saved, and no value reaches the credential store; a typed value
    /// is scrubbed from the tools' names and the error (a server can echo what it was given).
    pub async fn connector_try(
        &self,
        draft: Draft,
        secrets: Option<Vec<SecretValue>>,
    ) -> R<TryResult> {
        let secrets = secrets.unwrap_or_default();
        let existing = lock(&self.store).connectors().map_err(e)?;
        let c = cx::validate(&draft, &secrets, &existing)?;
        let pairs: Vec<(String, String)> = secrets
            .iter()
            .map(|s| (s.key.clone(), s.value.clone()))
            .collect();
        let mut values: Vec<String> = secrets.into_iter().map(|s| s.value).collect();
        // A server can repeat what it was started with too: every part of the draft's command line or address.
        let said = cx::Spec {
            command: c.command.clone(),
            args: c.args.clone(),
            url: c.url.clone(),
            rev: String::new(),
        }
        .values();
        let got: Result<Vec<String>, String> = if c.kind == cx::Kind::Http {
            match Bridge::new(&c.url, &pairs, cx::PROBE_TIMEOUT) {
                Ok(b) => {
                    let got = b.tools().await;
                    values = bridge_secrets(&b);
                    got.map(|t| t.into_iter().map(|(n, _)| n).collect())
                }
                Err(err) => Err(err),
            }
        } else {
            cx::list_tools(&c.command, &c.args, &pairs, cx::PROBE_TIMEOUT)
                .await
                .map(|p| p.tools.into_iter().map(|(n, _)| n).collect())
        };
        values.extend(said);
        Ok(match got {
            Ok(tools) => TryResult {
                tools: tools.iter().map(|t| cx::scrub(t, &values)).collect(),
                error: None,
                sign_in: false,
            },
            Err(why) => TryResult {
                tools: vec![],
                sign_in: why.starts_with(SIGN_IN_WANTED),
                error: Some(cx::scrub(&why, &values)),
            },
        })
    }

    /// Count the connector's tools now (the Test button): its tool names, or why it failed.
    pub async fn connector_test(&self, id: String) -> R<TestResult> {
        let got = count(self, &id).await?;
        let connector = self
            .store
            .lock()
            .unwrap()
            .connector(&id)
            .map_err(e)?
            .ok_or("That connector is gone.")?;
        Ok(match got {
            Ok(tools) => TestResult {
                tools,
                error: None,
                connector,
            },
            Err(err) => TestResult {
                tools: vec![],
                error: Some(err),
                connector,
            },
        })
    }
}

impl Api {
    /// Every known local agent's session-history folder on this computer: existence, a capped byte count and, for the
    /// two agents `history_import` reads, the session-file count. By directory entry and metadata only - never a
    /// file's contents, a link, or a name a credential may carry.
    pub fn history_sources() -> Vec<sequence_core::history_detect::HistorySource> {
        sequence_core::history_detect::sources(&crate::live::user_home())
    }
}

/// The live HTTP sessions of `seqd connector-run --url` wrappers (D5), one per wrapper process.
static BRIDGES: std::sync::LazyLock<seq_http_bridge::Bridges> =
    std::sync::LazyLock::new(Default::default);

/// The header secrets of an HTTP connector, from the credential store `vault`.
pub(crate) fn header_secrets(
    vault: &dyn seq_vault::Store,
    c: &Connector,
) -> Result<Vec<(String, String)>, String> {
    if cx::local_firecrawl(c) {
        return if valid_local(c) {
            Ok(vec![])
        } else {
            Err("Invalid Local Firecrawl setup.".into())
        };
    }
    if by_github_app(c) {
        let gh = crate::github_app::token(
            vault,
            &crate::github_app::Site::here(),
            &crate::github_app::client_id(),
            crate::github_app::now_ms(),
        );
        return match gh {
            Some(t) => Ok(vec![("Authorization".into(), format!("Bearer {t}"))]),
            None => Err(GITHUB_SIGN_IN.into()),
        };
    }
    c.secrets
        .iter()
        .filter(|s| s.place == cx::Place::Header)
        .map(|s| {
            // A profile from before `validate` refused the name: never send the sign-in's refresh item as a header.
            if s.key.eq_ignore_ascii_case(cx::OAUTH_REFRESH_KEY) {
                return Err(format!(
                    "{} names a header where Nova keeps its sign-in's refresh token: remove it and add it again",
                    c.name
                ));
            }
            match seq_vault::connector_load_from(vault, &c.id, &s.key).map_err(e)? {
                Some(v) => Ok((s.key.clone(), v)),
                None => Err(sequence_core::refusal::Refusal::connector_secret(
                    &c.name, &s.key,
                )
                .message()),
            }
        })
        .collect()
}

/// Under the store lock: connector `c` is still there at the same address, and the headers its kept secrets give now.
/// A bridge to `c.url` is only ever given these, so one made or renewed after a Remove and an add elsewhere (a tool
/// call's approval can take minutes) never reads the new connector's token.
fn headers_now(
    store: &Mutex<sequence_core::Store>,
    vault: &dyn seq_vault::Store,
    c: &Connector,
) -> Result<Vec<(String, String)>, String> {
    let s = lock(store);
    let now = still(&s, c)?;
    // The GitHub sign-in's token is no connector's own, and renewing it goes to github.com: not under the store lock.
    if by_github_app(&now) {
        drop(s);
    }
    header_secrets(vault, &now)
}

/// [`headers_now`] from the OS credential store: the headers of a wrapper's new bridge (`live.rs` `connector_http`).
pub(crate) fn bridge_headers(
    store: &Mutex<sequence_core::Store>,
    c: &Connector,
) -> Result<Vec<(String, String)>, String> {
    headers_now(store, &*seq_vault::default_store(), c)
}

/// D5: one message of an HTTP connector's wrapper, sent by the app's bridge. `approve` is asked before a
/// `tools/call` (fail closed); a no is answered as the declined tool result. A call out of the connector's grant is
/// refused before that, and `deny(tool)` is awaited for it (#1051 slice 2b: [`post_denied`]). `headers` gives the
/// headers of a bridge made now. A limit the call meets is kept in the app's store ([`start`]).
pub async fn http_call<F, Fut, D, Dut, H, G, Gut>(
    c: &Connector,
    session: &str,
    message: serde_json::Value,
    approve: F,
    deny: D,
    headers: H,
    renew: G,
) -> Result<Vec<serde_json::Value>, String>
where
    F: FnOnce(serde_json::Value) -> Fut,
    Fut: std::future::Future<Output = bool>,
    D: FnOnce(String) -> Dut,
    Dut: std::future::Future<Output = ()>,
    H: Fn() -> Result<Vec<(String, String)>, String>,
    G: FnOnce(Challenge) -> Gut,
    Gut: std::future::Future<Output = Option<Vec<(String, String)>>>,
{
    http_call_sent(c, session, message, approve, deny, headers, renew, |_| {}).await
}

/// [`http_call`] that calls `sent(tool)` once a `tools/call` passed its grant and its approval and is about to go out:
/// where `connector_http` writes this computer's record of the call ([`keep_dispatch`]).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn http_call_sent<F, Fut, D, Dut, H, G, Gut, S>(
    c: &Connector,
    session: &str,
    message: serde_json::Value,
    approve: F,
    deny: D,
    headers: H,
    renew: G,
    sent: S,
) -> Result<Vec<serde_json::Value>, String>
where
    F: FnOnce(serde_json::Value) -> Fut,
    Fut: std::future::Future<Output = bool>,
    D: FnOnce(String) -> Dut,
    Dut: std::future::Future<Output = ()>,
    H: Fn() -> Result<Vec<(String, String)>, String>,
    G: FnOnce(Challenge) -> Gut,
    Gut: std::future::Future<Output = Option<Vec<(String, String)>>>,
    S: FnOnce(&str),
{
    let store = app_store();
    let at = store.as_deref();
    http_call_at(at, c, session, message, approve, deny, headers, renew, sent).await
}

/// [`http_call`] keeping a limit in `store` (none: not kept), with its `sent` ([`http_call_sent`]).
#[allow(clippy::too_many_arguments)]
async fn http_call_at<F, Fut, D, Dut, H, G, Gut, S>(
    store: Option<&Mutex<sequence_core::Store>>,
    c: &Connector,
    session: &str,
    message: serde_json::Value,
    approve: F,
    deny: D,
    headers: H,
    renew: G,
    sent: S,
) -> Result<Vec<serde_json::Value>, String>
where
    F: FnOnce(serde_json::Value) -> Fut,
    Fut: std::future::Future<Output = bool>,
    D: FnOnce(String) -> Dut,
    Dut: std::future::Future<Output = ()>,
    H: Fn() -> Result<Vec<(String, String)>, String>,
    G: FnOnce(Challenge) -> Gut,
    Gut: std::future::Future<Output = Option<Vec<(String, String)>>>,
    S: FnOnce(&str),
{
    if cx::local_firecrawl(c) && !valid_local(c) {
        return Err("Invalid Local Firecrawl setup.".into());
    }
    if c.kind != cx::Kind::Http {
        return Err(format!("{} is not an HTTP connector", c.name));
    }
    // Only one JSON object is ever POSTed (PR 1196): a batch could carry calls past the grant and the hub.
    let msg = cx::client_msg(&message);
    if let cx::ClientMsg::Refuse(no) = &msg {
        return Ok(vec![crate::json_from_str(no).map_err(|e| e.to_string())?]);
    }
    // #1205: any other method that needs a scope is checked against the stored row's grant too. A refused notification
    // is dropped: nothing is POSTed and nothing answers it.
    if let cx::ClientMsg::Method { id, method, scope } = &msg {
        let rid = id.clone().unwrap_or_default();
        if let Some(no) = cx::method_refusal(c, &rid, method, *scope) {
            return match id {
                Some(_) => Ok(vec![crate::json_from_str(&no).map_err(|e| e.to_string())?]),
                None => Ok(vec![]),
            };
        }
    }
    if let cx::ClientMsg::Call {
        id,
        tool,
        arguments,
    } = msg
    {
        // The grant first (#1051): out of scope never reaches the hub or the server.
        if let Some(no) = cx::refusal(c, &id, &tool) {
            deny(tool).await;
            return Ok(vec![crate::json_from_str(&no).map_err(|e| e.to_string())?]);
        }
        if !approve(cx::approval_input(&c.id, &c.name, &tool, &arguments)).await {
            let d = cx::declined(&id, &c.name, &tool);
            return Ok(vec![crate::json_from_str(&d).map_err(|e| e.to_string())?]);
        }
    }
    // A bridge is the connector's at one address: one added again elsewhere under the same id never finds it.
    // Made outside the BRIDGES lock (`headers` takes the store lock, which Remove holds while it forgets bridges).
    let key = format!("{}\n{}\n{session}", c.id, c.url);
    let bridge = BRIDGES.get_or_make(&key, || {
        seq_http_bridge::Bridge::new(&c.url, &headers()?, seq_http_bridge::REQUEST_TIMEOUT)
    })?;
    if message["method"] == "tools/call" {
        sent(message["params"]["name"].as_str().unwrap_or_default());
    }
    let sent = SystemTime::now();
    let got = bridge.send(&message).await;
    let got = once_more(c, &bridge, got, renew, || bridge.send(&message)).await;
    let call = (message["method"] == "tools/call").then(|| message["id"].clone());
    let got = match (got, &call) {
        (Err(why), Some(id)) if cx::allowlist(c).is_some() => match status_limit(&why) {
            Some(l) => {
                // One clock for the call: the limit it records and the day its answer names.
                let at = SystemTime::now();
                if let Some(st) = store {
                    spent(&lock(st), c, l, at);
                }
                return Ok(vec![
                    crate::json_from_str(&cx::limited(c, id, l, at)).map_err(e)?
                ]);
            }
            None => return Err(why),
        },
        (got, _) => got?,
    };
    let got: Vec<serde_json::Value> = got
        .into_iter()
        .map(|mut v| {
            cx::keep_listed(&mut v, cx::allowlist(c));
            match call.as_ref().filter(|id| cx::same_id(&v["id"], id)) {
                Some(id) => match cx::limit_in(c, &v) {
                    Some(l) => {
                        let at = SystemTime::now();
                        if let Some(st) = store {
                            spent(&lock(st), c, l, at);
                        }
                        crate::json_from_str(&cx::limited(c, id, l, at)).unwrap_or(v)
                    }
                    // A call the service answered went through: whatever held it is gone. An error result of
                    // another kind did not go through and says nothing about credits.
                    None if v.get("result").is_some()
                        && v["result"]["isError"] != serde_json::Value::Bool(true) =>
                    {
                        if let Some(st) = store {
                            forget_spent_since(&lock(st), &c.id, sent);
                        }
                        v
                    }
                    None => v,
                },
                None => v,
            }
        })
        .collect();
    // The wrapper scrubs only the headers it started with, not a renewed, signed-in or pasted token.
    let secrets = bridge_secrets(&bridge);
    Ok(got.into_iter().map(|v| scrubbed(v, &secrets)).collect())
}

/// Every header value `bridge` sends, and each one's token without its scheme (`Bearer`).
pub(crate) fn bridge_secrets(bridge: &seq_http_bridge::Bridge) -> Vec<String> {
    secret_values(bridge.secrets())
}

/// Header values `all`, and each one's token without its scheme (`Bearer`): what a scrub removes.
pub(crate) fn secret_values(all: Vec<String>) -> Vec<String> {
    let bare = all
        .iter()
        .filter_map(|v| v.split_once(' ').map(|(_, t)| t.trim().to_string()));
    bare.chain(all.iter().cloned()).collect()
}

/// #1051 slice 2b: the one Denied card for a call to `tool` that `c`'s grant refused, posted on run `run_id`, from either
/// enforcement site (the HTTP bridge's refusal, the stdio wrapper's `connector_denied` report). `c` is the app's own
/// registry row, so a reported call it allows posts nothing. One card per run, connector and scope: a retry posts
/// nothing until the run ends or the connector's grant changes ([`forget_denied`]). Whether a card was posted.
pub async fn post_denied(
    hub: &sequence_core::approval::ApprovalHub,
    run_id: &str,
    c: &Connector,
    tool: &str,
) -> bool {
    let Some(d) = sequence_core::denied::of_scope(c, tool) else {
        return false;
    };
    // #1051 review: an agent retrying a refused call gets one card per run, connector and scope; the card it has
    // already offers the Allow. A run's entries go when it ends; the cap only bounds a leak.
    let key = format!(
        "{run_id}\n{}\n{}",
        c.id,
        d.scope.map(|s| s.as_str()).unwrap_or("")
    );
    {
        let mut shown = DENIED_SHOWN.lock().unwrap();
        if shown.len() >= DENIED_SHOWN_CAP {
            shown.clear();
        }
        if !shown.insert(key.clone()) {
            return false;
        }
    }
    let posted = hub.post(run_id, sequence_core::denied::event(&d)).await;
    if !posted {
        // Not shown (no such run): a later refusal may still post.
        DENIED_SHOWN.lock().unwrap().remove(&key);
    }
    posted
}

/// Forgets the Denied cards shown on a run (it ended) or for a connector (its grant changed), so the next refusal there
/// shows a card again.
pub fn forget_denied(run_id: Option<&str>, connector: Option<&str>) {
    DENIED_SHOWN.lock().unwrap().retain(|k| {
        let mut part = k.split('\n');
        let (r, c) = (part.next(), part.next());
        !(run_id.is_some_and(|x| r == Some(x)) || connector.is_some_and(|x| c == Some(x)))
    });
}

/// The Denied cards already posted, as `run\nconnector\nscope` (#1051 review: one per run and scope).
static DENIED_SHOWN: LazyLock<Mutex<std::collections::HashSet<String>>> =
    LazyLock::new(Default::default);
const DENIED_SHOWN_CAP: usize = 4096;

/// The one Connect card for a connector call whose server wants a sign-in, posted on run `run_id` ([`once_more`] kept
/// the 401, so `c` is the app's own registry row). One card per run and connector: the card's Connect is what asks
/// again, so a retry posts nothing until the run ends (`Live::clear_run_context`) or a sign-in or new token lands
/// ([`forget_401`] drops the connector's entries). Whether a card was posted.
pub async fn post_sign_in(
    hub: &sequence_core::approval::ApprovalHub,
    run_id: &str,
    c: &Connector,
) -> bool {
    let key = format!("{run_id}\n{}", c.id);
    {
        let mut shown = CONNECT_SHOWN.lock().unwrap();
        if shown.len() >= CONNECT_SHOWN_CAP {
            shown.clear();
        }
        if !shown.insert(key.clone()) {
            return false;
        }
    }
    let posted = hub.post(run_id, cx::connect_event(c)).await;
    if !posted {
        CONNECT_SHOWN.lock().unwrap().remove(&key);
    }
    posted
}

/// Item 10: the Setup Cards (`connectors::setup_cards`) of the Pilot run `run_id` runs as (`ApprovalHub::run_pilot_id`),
/// posted into its chat when its turn starts: one per connector it declared it needs and lacks. A card is posted once
/// per chat, Pilot and what is missing, so every turn does not repeat it; what changes (a scope granted, the row
/// installed) posts the new state. How many were posted. A run that is no Pilot's, or whose Pilot cannot be read,
/// posts none.
pub async fn post_setup_cards(
    hub: &sequence_core::approval::ApprovalHub,
    store: &Arc<Mutex<sequence_core::Store>>,
    run_id: &str,
    thread_id: i64,
) -> usize {
    let Some(pilot) = hub.run_pilot_id(run_id) else {
        return 0;
    };
    let cards = cx::setup_cards(&store.lock().unwrap_or_else(|e| e.into_inner()), &pilot)
        .unwrap_or_default();
    let mut posted = 0;
    for card in cards {
        let sequence_core::event::AgentEvent::Widget { data, .. } = &card else {
            continue;
        };
        let key = format!("{thread_id}\n{pilot}\n{data}");
        {
            let mut shown = SETUP_SHOWN.lock().unwrap_or_else(|e| e.into_inner());
            if shown.len() >= CONNECT_SHOWN_CAP {
                shown.clear();
            }
            if !shown.insert(key.clone()) {
                continue;
            }
        }
        match hub.post(run_id, card).await {
            true => posted += 1,
            false => {
                SETUP_SHOWN
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&key);
            }
        }
    }
    posted
}

/// The Setup Cards already posted, as `thread\npilot\ncard data`.
static SETUP_SHOWN: LazyLock<Mutex<std::collections::HashSet<String>>> =
    LazyLock::new(Default::default);

/// Forgets the Connect cards shown on a run (it ended) or for a connector (a sign-in or new token landed, or it went),
/// so the next call that still needs one shows a card again.
pub fn forget_sign_in(run_id: Option<&str>, connector: Option<&str>) {
    CONNECT_SHOWN.lock().unwrap().retain(|k| {
        let mut part = k.split('\n');
        let (r, c) = (part.next(), part.next());
        !(run_id.is_some_and(|x| r == Some(x)) || connector.is_some_and(|x| c == Some(x)))
    });
}

/// The Connect cards already posted, as `run\nconnector`.
static CONNECT_SHOWN: LazyLock<Mutex<std::collections::HashSet<String>>> =
    LazyLock::new(Default::default);
const CONNECT_SHOWN_CAP: usize = 4096;

/// `v` with every one of `secrets` scrubbed from each string and object key in it.
pub(crate) fn scrubbed(v: serde_json::Value, secrets: &[String]) -> serde_json::Value {
    use serde_json::Value as V;
    match v {
        V::String(t) => V::String(cx::scrub(&t, secrets)),
        V::Array(a) => V::Array(a.into_iter().map(|v| scrubbed(v, secrets)).collect()),
        V::Object(o) => {
            let each = o
                .into_iter()
                .map(|(k, v)| (cx::scrub(&k, secrets), scrubbed(v, secrets)));
            V::Object(each.collect())
        }
        v => v,
    }
}

/// The limit a failed send of a call ran into: the bridge's 402 or 429.
fn status_limit(why: &str) -> Option<cx::Limit> {
    match why {
        seq_http_bridge::PAYMENT_REQUIRED => Some(cx::Limit::Credits),
        seq_http_bridge::TOO_MANY_REQUESTS => Some(cx::Limit::Rate),
        _ => None,
    }
}

/// What a row's last call ran into ([`cx::Limit`]) and when is kept in the store, the one place it lives (app key
/// [`kept_key`]): it outlives a restart and every reader sees the same. The row reads broken with Nova's words for it
/// until a call sent after it goes through, a new key or sign-in lands, the row goes, or the limit lapses ([`holds`]).
/// Listing tools (Try again, a probe) costs no credits, so it proves nothing and clears nothing.
const RATE_FOR: Duration = Duration::from_secs(60);

/// What each row ran into, read from the store once per page ([`limits`]).
type Limits = HashMap<String, (cx::Limit, SystemTime)>;

/// Where a changed limit is told: the events of the app on the store it was written to, so the page drawn from them
/// reads again (a run's call has no handle on the app). Keyed by the store's address, kept alive by its weak handle.
static TELL: LazyLock<Mutex<HashMap<usize, Hears>>> = LazyLock::new(Default::default);

type Hears = (
    std::sync::Weak<Mutex<sequence_core::Store>>,
    std::sync::Weak<dyn crate::Events>,
);

/// The app's store, where a run's call records a limit (the call has no handle on the app): set when the app starts.
static APP_STORE: LazyLock<Mutex<Option<std::sync::Weak<Mutex<sequence_core::Store>>>>> =
    LazyLock::new(Default::default);

/// The app has started (`services::start`, both shells): a limit a run meets from now on is kept in `store` and told to
/// `events`, whether or not anything has read Tools. What the month turning ended since the last session goes.
pub(crate) fn start(store: &Arc<Mutex<sequence_core::Store>>, events: &Arc<dyn crate::Events>) {
    *lock(&APP_STORE) = Some(Arc::downgrade(store));
    let s = lock(store);
    hear(&s, store, events);
    sweep(&s, SystemTime::now());
}

/// Lets go, at `now`, of every limit kept in `s` that no longer holds, and tells the page when one went.
fn sweep(s: &sequence_core::Store, now: SystemTime) {
    for c in s.connectors().unwrap_or_default() {
        match limit_of(s, &c.id) {
            Some((l, at)) if !holds(l, at, now) => {
                forget_written(s, &c.id);
            }
            Some(_) => lapse_later(s, &c.id),
            None => {}
        }
    }
}

/// The connectors whose limit a [`lapse_later`] task is waiting out, as `store address\nid`.
static LAPSING: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Notify>>>> =
    LazyLock::new(Default::default);

/// Called under `s`'s lock: lets go of connector `id`'s limit in `s` when it lapses and tells the page then, so Tools
/// open across a rate minute's end or the month's turn moves by itself. One task per row: a limit kept while it waits
/// wakes it to wait for that one. It re-reads the wall clock at least hourly (a sleeping computer), tries a refused
/// delete again, and ends when the limit lapses or goes.
fn lapse_later(s: &sequence_core::Store, id: &str) {
    let key = format!("{}\n{id}", store_key(s));
    let store = lock(&TELL).get(&(store_key(s))).map(|(st, _)| st.clone());
    let Some(store) = store.filter(|st| st.strong_count() > 0) else {
        return;
    };
    let woken = {
        let mut all = lock(&LAPSING);
        if let Some(waiting) = all.get(&key) {
            waiting.notify_one();
            return;
        }
        let woken = Arc::new(tokio::sync::Notify::new());
        all.insert(key.clone(), woken.clone());
        woken
    };
    let id = id.to_string();
    crate::rt::spawn(async move {
        loop {
            let Some(st) = store.upgrade() else {
                lock(&LAPSING).remove(&key);
                return;
            };
            let left = {
                let s = lock(&st);
                let now = SystemTime::now();
                match limit_of(&s, &id) {
                    Some((l, at)) if holds(l, at, now) => until_lapse(l, at, now),
                    Some(_) if !forget_written(&s, &id) => RATE_FOR,
                    _ => {
                        lock(&LAPSING).remove(&key);
                        return;
                    }
                }
            };
            drop(st);
            let wait = tokio::time::sleep(left.min(Duration::from_secs(3600)));
            tokio::select! {
                () = wait => {}
                () = woken.notified() => {}
            }
        }
    });
}

/// How long limit `l`, met at `at`, still holds at `now`: a rate limit to its minute's end, the month's credits to the
/// next UTC midnight (the month turns at one).
fn until_lapse(l: cx::Limit, at: SystemTime, now: SystemTime) -> Duration {
    match l {
        cx::Limit::Rate => (at + RATE_FOR).duration_since(now).unwrap_or_default(),
        cx::Limit::Credits => {
            let day = now
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            Duration::from_secs(86_400) - Duration::from_secs(day.as_secs() % 86_400)
        }
    }
}

/// Remembers `app`'s events as where a limit changed in its store is told ([`TELL`]): an app whose engine has not
/// started yet. A store a run holds is left as it is ([`start`] has it).
fn listen(app: &Api) {
    if let (Some(lv), Ok(s)) = (app.live.get(), app.store.try_lock()) {
        hear(&s, &app.store, &lv.events);
    }
}

/// `events` hears what changes in `s`, the store `store` holds.
fn hear(
    s: &sequence_core::Store,
    store: &Arc<Mutex<sequence_core::Store>>,
    events: &Arc<dyn crate::Events>,
) {
    let mut all = lock(&TELL);
    all.retain(|_, (st, ev)| st.strong_count() > 0 && ev.strong_count() > 0);
    all.insert(
        store_key(s),
        (Arc::downgrade(store), Arc::downgrade(events)),
    );
}

/// Where store `s` is, which names it in [`TELL`] and [`LAPSING`] while it lives.
fn store_key(s: &sequence_core::Store) -> usize {
    std::ptr::from_ref(s) as usize
}

/// Tells the app on `s` that a limit in it changed.
fn tell(s: &sequence_core::Store) {
    let events = lock(&TELL)
        .get(&(store_key(s)))
        .filter(|(st, _)| st.strong_count() > 0)
        .and_then(|(_, ev)| ev.upgrade());
    if let Some(ev) = events {
        let _ = ev.send("connectors://changed", json!({}));
    }
}

fn app_store() -> Option<Arc<Mutex<sequence_core::Store>>> {
    lock(&APP_STORE).as_ref().and_then(std::sync::Weak::upgrade)
}

/// The store key that keeps what connector `id` ran into: `credits <ms>` or `rate <ms>`, milliseconds since 1970,
/// rounded up so a call sent before the limit was met never reads as sent after it.
fn kept_key(id: &str) -> String {
    format!("connectors.spent.{id}")
}

/// What connector `id` last ran into, as `s` keeps it, whether or not it still holds.
fn limit_of(s: &sequence_core::Store, id: &str) -> Option<(cx::Limit, SystemTime)> {
    let v = s.kv(&kept_key(id)).ok().flatten()?;
    let (kind, ms) = v.split_once(' ')?;
    let l = match kind {
        "credits" => cx::Limit::Credits,
        "rate" => cx::Limit::Rate,
        _ => return None,
    };
    Some((
        l,
        std::time::UNIX_EPOCH + Duration::from_millis(ms.parse().ok()?),
    ))
}

/// What each of rows `all` ran into, as `s` keeps it.
fn limits(s: &sequence_core::Store, all: &[Connector]) -> Limits {
    all.iter()
        .filter_map(|c| Some((c.id.clone(), limit_of(s, &c.id)?)))
        .collect()
}

/// Records limit `l`, met at `at`, in `s`. A rate limit never replaces the month's credits while they still hold: the
/// minute would lapse first and the row would forget the credits.
fn spent(s: &sequence_core::Store, c: &Connector, l: cx::Limit, at: SystemTime) {
    let was = limit_of(s, &c.id).filter(|&(w, when)| holds(w, when, at));
    if l == cx::Limit::Rate && was.is_some_and(|(w, _)| w == cx::Limit::Credits) {
        return;
    }
    let kind = match l {
        cx::Limit::Credits => "credits",
        cx::Limit::Rate => "rate",
    };
    let ms = at
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros()
        .div_ceil(1000);
    let written = s.set_kv(&kept_key(&c.id), &format!("{kind} {ms}")).is_ok();
    if written && was.map(|(w, _)| w) != Some(l) {
        tell(s);
    }
    if written {
        lapse_later(s, &c.id);
    }
}

/// Clears what connector `id` ran into from `s`, then tells the page: the page's read finds it cleared.
fn forget_spent(s: &sequence_core::Store, id: &str) {
    if s.kv(&kept_key(id)).ok().flatten().is_some() {
        forget_written(s, id);
    }
}

/// [`forget_spent`] for a call sent at `sent` that went through: a call sent before the limit was met (still in flight
/// when another ran into it) says nothing about it now.
fn forget_spent_since(s: &sequence_core::Store, id: &str, sent: SystemTime) {
    if limit_of(s, id).is_some_and(|(_, at)| at <= sent) {
        forget_written(s, id);
    }
}

/// Deletes what connector `id` ran into from `s` and tells the page only once the store has let it go.
fn forget_written(s: &sequence_core::Store, id: &str) -> bool {
    let gone = s.delete_kv(&kept_key(id)).is_ok();
    if gone {
        tell(s);
    }
    gone
}

/// Whether limit `l`, met at `at`, still holds at `now`: a rate limit for [`RATE_FOR`], the month's credits until the
/// month (UTC) turns.
fn holds(l: cx::Limit, at: SystemTime, now: SystemTime) -> bool {
    match l {
        cx::Limit::Rate => now.duration_since(at).unwrap_or_default() < RATE_FOR,
        cx::Limit::Credits => cx::utc_month(at) == cx::utc_month(now),
    }
}

/// Why connector `id` cannot search now, in Nova's words, while a limit in `limits` holds.
fn spent_why(limits: &Limits, id: &str) -> Option<String> {
    spent_why_at(limits, id, SystemTime::now())
}

/// [`spent_why`] at `now`.
fn spent_why_at(limits: &Limits, id: &str, now: SystemTime) -> Option<String> {
    let &(l, at) = limits.get(id)?;
    holds(l, at, now).then(|| cx::limit_words(l, at))
}

/// Writes this computer's record of sending stored row `c` a call of `tool` into run thread `thread`'s log
/// (`runlog::dispatch_record`): the only place one is written, so a receipt counts the calls that were sent. A write
/// the log refuses is logged and returned, for the run's chat to say ([`post_not_kept`]); a store that keeps no log
/// has nothing to write.
pub(crate) fn keep_dispatch(
    store: &Mutex<sequence_core::Store>,
    thread: i64,
    run: &str,
    c: &Connector,
    tool: &str,
) -> Result<(), std::io::ErrorKind> {
    let root = lock(store).runlog_root().map(std::path::Path::to_path_buf);
    let Some(root) = root else {
        return Ok(());
    };
    let mut rec = sequence_core::runlog::dispatch_record(c, tool);
    rec.run = Some(run.to_string());
    match sequence_core::runlog::RunLog::at(root).append(thread, rec) {
        Ok(_) => Ok(()),
        Err(e) => {
            eprintln!(
                "connectors: the record of a call to {} was not kept: {:?}",
                c.id,
                e.kind()
            );
            Err(e.kind())
        }
    }
}

/// Says on run `run_id` that the record of a call of `tool` to `c` was not kept ([`cx::dispatch_not_kept`]).
pub(crate) async fn post_not_kept(
    hub: &sequence_core::approval::ApprovalHub,
    run_id: &str,
    c: &Connector,
    tool: &str,
) -> bool {
    hub.post(run_id, cx::dispatch_not_kept(c, tool)).await
}

/// Called under the store lock: the one lock order is the store's, then BRIDGES.
fn give_bridges(c: &Connector, headers: &[(String, String)]) {
    for b in BRIDGES.with_prefix(&format!("{}\n{}\n", c.id, c.url)) {
        let _ = b.set_headers(headers);
    }
}

/// #720: after a 401, `renew` gives the headers to send now (the kept refresh token traded, or a token kept since) and,
/// when they are not the ones the 401 answered, `again` runs once more; a second 401 is the answer (no loop) and is kept
/// as the server's refusal of a renewed token ([`REFUSED`]). The last 401's challenge is kept for the connector's
/// sign-in; an answer forgets it.
async fn once_more<T, G, Gut, A, Aut>(
    c: &Connector,
    b: &Bridge,
    got: Result<T, String>,
    renew: G,
    again: A,
) -> Result<T, String>
where
    G: FnOnce(Challenge) -> Gut,
    Gut: std::future::Future<Output = Option<Vec<(String, String)>>>,
    A: FnOnce() -> Aut,
    Aut: std::future::Future<Output = Result<T, String>>,
{
    if cx::local_firecrawl(c) {
        return got;
    }
    let mut retried = false;
    let got = match (got, b.challenge()) {
        (Err(_), Some(ch)) => match renew(ch).await {
            Some(h) if !b.sends(&h) => {
                b.set_headers(&h)?;
                retried = true;
                again().await
            }
            _ => Err(SIGN_IN_WANTED.into()),
        },
        (got, _) => got,
    };
    match b.challenge() {
        Some(ch) if got.is_err() => {
            if retried {
                lock(&REFUSED).insert(c.id.clone(), Instant::now());
            }
            keep_401(c, ch)
        }
        _ => forget_challenge(&c.id),
    };
    // A 401 its refresh did not answer says why, in plain words.
    got.map_err(|e| match lock(&NOT_RENEWED).get(&c.id) {
        Some(why) if b.challenge().is_some() => format!("{e}; {why}"),
        _ => e,
    })
}

/// Keeps `ch`, connector `c`'s last 401, for its sign-in, with the address that answered it.
fn keep_401(c: &Connector, ch: Challenge) {
    lock(&CHALLENGES).insert(c.id.clone(), (c.url.clone(), ch));
}

/// Forgets connector `id`'s kept 401, its server's last refusal of a renewed token, its shown Connect cards and a limit
/// it met (in `s`, the store the caller holds): the connector is new, gone, or has a new token.
fn forget_401(s: &sequence_core::Store, id: &str) {
    forget_spent(s, id);
    forget_challenge(id);
}

/// [`forget_401`] but the limit: any answer that is not a 401 ([`once_more`]), which says nothing about credits.
fn forget_challenge(id: &str) {
    lock(&CHALLENGES).remove(id);
    lock(&REFUSED).remove(id);
    lock(&NOT_RENEWED).remove(id);
    forget_sign_in(None, Some(id));
}

/// Connector `c`'s kept 401, when its own address answered it: where its sign-in starts.
pub(crate) fn kept_401(c: &Connector) -> Option<Challenge> {
    let kept = lock(&CHALLENGES);
    let at = kept.get(&c.id).filter(|(url, _)| *url == c.url);
    at.map(|(_, ch)| ch.clone())
}

/// What a 401 that no refresh answered says.
const SIGN_IN_WANTED: &str = cx::SIGN_IN_WANTED;

/// How long a sign-in waits for the browser to come back.
const SIGN_IN_WAIT: Duration = Duration::from_secs(300);

/// What each HTTP connector's last 401 asked for (`Bridge::challenge`), by id, with the address that answered: where
/// the sign-in of the connector at that address starts.
static CHALLENGES: LazyLock<Mutex<HashMap<String, (String, Challenge)>>> =
    LazyLock::new(Default::default);
/// When each connector's server last refused a renewed token (a 401 to the retry after a renew). No refresh is traded
/// for it for [`REFUSED_FOR`]: nothing changed that would make a new token work, and each trade spends the refresh
/// token. A sign-in, a pasted token or a Remove ends it at once.
static REFUSED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);
const REFUSED_FOR: Duration = Duration::from_secs(600);
static NOT_RENEWED: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// Why no refresh is traded while [`REFUSED`] holds.
pub const REFRESH_REFUSED: &str =
    "the server refused a refreshed token a moment ago; sign in again";

/// What a row and an agent read when a 401's refresh did not happen: `why` is the refresh's own one line.
pub fn not_renewed(why: &str) -> String {
    let why: String = why.chars().take(160).collect();
    format!("the saved sign-in was not renewed: {why}")
}
/// Each connector's refresh trades (by id): one runs at a time.
static TRADES: LazyLock<Mutex<HashMap<String, Arc<Trade>>>> = LazyLock::new(Default::default);

/// How many of a connector's refresh trades ended, and the last one's answer, held while one runs.
#[derive(Default)]
struct Trade {
    ended: AtomicU64,
    last: Mutex<Option<Result<(), String>>>,
}
/// The connectors with a sign-in under way (from its first step), each with its cancel switch: a second sign-in is
/// refused, and Remove sets the switch so the open one keeps nothing.
static SIGNING_IN: LazyLock<Mutex<HashMap<String, Arc<AtomicBool>>>> =
    LazyLock::new(Default::default);

/// Every Remove (Connectors and Tools), under the store lock a sign-in commits under: an open sign-in is told to keep
/// nothing, the connector's kept 401 and its bridges go (a wrapper still running starts a new session), then the
/// connector and its items.
fn remove(s: &sequence_core::Store, vault: &dyn cx::Secrets, id: &str) -> R<bool> {
    stop_sign_in(id);
    forget_401(s, id);
    BRIDGES.forget(&format!("{id}\n"));
    cx::remove(s, vault, id)
}

/// Called under the store lock a sign-in commits under: true only for a sign-in that will keep nothing.
fn stop_sign_in(id: &str) -> bool {
    let Some(open) = lock(&SIGNING_IN).remove(id) else {
        return false;
    };
    open.store(true, Ordering::SeqCst);
    true
}

/// Ends a sign-in's own [`SIGNING_IN`] entry, never a newer one's, however it returns (a panic too).
struct Open {
    id: String,
    cancel: Arc<AtomicBool>,
}

impl Drop for Open {
    fn drop(&mut self) {
        end_sign_in(&self.id, &self.cancel);
    }
}

fn end_sign_in(id: &str, cancel: &Arc<AtomicBool>) {
    let mut open = lock(&SIGNING_IN);
    if open.get(id).is_some_and(|c| Arc::ptr_eq(c, cancel)) {
        open.remove(id);
    }
}

/// A lock a panic while it was held does not poison: the store, the kept 401s, the open sign-ins and the trades stay
/// usable.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Under the store lock: `c` is still there at the same URL. A sign-in or refresh that finished after a Remove keeps
/// nothing, and a bridge made after one sends nothing.
fn still(s: &sequence_core::Store, c: &Connector) -> Result<Connector, String> {
    match s.connector(&c.id).map_err(e)? {
        Some(now) if now.kind == cx::Kind::Http && now.url == c.url => Ok(now),
        _ => Err("the connector was removed or changed meanwhile; nothing kept or sent".into()),
    }
}

/// Under the store guard `s`, in that one hold: `c` is still there at the same URL, and its kept refresh item. A Remove
/// and an add under the same id never come between the check and the read.
fn refresh_item(
    s: &sequence_core::Store,
    vault: &dyn seq_vault::Store,
    c: &Connector,
) -> Result<Option<String>, String> {
    still(s, c)?;
    mcp::load(vault, &c.id).map_err(e)
}

/// #720: after a 401, connector `c`'s kept refresh token is traded (the network without the store lock), and its commit
/// runs under the lock Remove takes, only while `c` is still there at the same URL. One trade runs at a time per
/// connector: one that waited for another takes that one's answer instead of posting the same refresh token again (an
/// issuer with reuse detection, RFC 9700 section 4.14.2, revokes the grant). None runs while its server refused a
/// renewed token lately ([`REFUSED`]).
pub fn refresh_kept(
    store: &Mutex<sequence_core::Store>,
    vault: &dyn seq_vault::Store,
    fetch: &dyn mcp::Fetch,
    c: &Connector,
    ch: &Challenge,
) -> Result<(), String> {
    if lock(&REFUSED)
        .get(&c.id)
        .is_some_and(|t| t.elapsed() < REFUSED_FOR)
    {
        return Err(REFRESH_REFUSED.into());
    }
    let t = lock(&TRADES).entry(c.id.clone()).or_default().clone();
    let ended = t.ended.load(Ordering::SeqCst);
    let mut last = lock(&t.last);
    if t.ended.load(Ordering::SeqCst) != ended {
        return last.clone().unwrap_or(Ok(()));
    }
    let rm = ch.resource_metadata.as_deref();
    // A late 401 of a removed connector never reads the refresh token of one added again under its id.
    let item = refresh_item(&lock(store), vault, c);
    let r = item
        .and_then(|item| mcp::refresh(fetch, item, &c.id, &c.url, rm, pinned_issuer(c)).map_err(e))
        .and_then(|commit| {
            let s = lock(store);
            still(&s, c)?;
            commit.run(vault).map_err(e)
        });
    *last = Some(r.clone());
    t.ended.fetch_add(1, Ordering::SeqCst);
    r
}

/// The host a URL connects to, with its port when it is not the scheme's own (another port is another origin).
fn host(url: &str) -> Option<String> {
    let u = seq_http_bridge::url_allowed(url).ok()?;
    let h = u.host_str()?.to_ascii_lowercase();
    Some(match u.port() {
        Some(p) => format!("{h}:{p}"),
        None => h,
    })
}

const REMOVED: &str = "the connector was removed while signing in; nothing kept";

/// #720: the sign-in of HTTP connector `id` from its last 401's challenge. `on` gets the browser step before `open`
/// runs, naming the sign-in page's host (and port) when it is not the connector's; one sign-in per connector is open at
/// a time, from its first step, under the lock Remove takes, so a Remove while its metadata is read reaches it too. The
/// network holds no lock; the commit runs under the lock Remove takes, only while no Remove came and the connector is
/// still at the same URL. Then its profile names the `Authorization` header (a name only).
pub fn sign_in(
    store: &Mutex<sequence_core::Store>,
    vault: &dyn seq_vault::Store,
    fetch: &dyn mcp::Fetch,
    id: &str,
    wait: Duration,
    open: impl FnOnce(&str) -> Result<(), String>,
    on: &dyn Fn(crate::providers::Connect),
) -> Result<(), String> {
    // Contract change: no client IDs or client secrets; it connects through the person's agents.
    // A Gmail or Drive row has no sign-in of Nova's own any more; the agent's Connect on Tools brings it.
    let google = lock(store).connector(id).map_err(e)?;
    if google.as_ref().is_some_and(cx::local_firecrawl) {
        return Err("Local Firecrawl takes no sign-in.".into());
    }
    if let Some(k) = google.as_ref().and_then(google_entry) {
        return Err(format!(
            "{} connects through your agent: use Connect on Tools.",
            k.name
        ));
    }
    let mut open_as = Open {
        id: id.into(),
        cancel: Arc::new(AtomicBool::new(false)),
    };
    let c = {
        let s = lock(store);
        let c = s.connector(id).map_err(e)?;
        let c = c
            .filter(|c| c.kind == cx::Kind::Http)
            .ok_or("That connector is gone.")?;
        if lock(&SIGNING_IN).contains_key(id) {
            return Err("a sign-in for this connector is already open in your browser".into());
        }
        // A row connected by a pasted key signs in at its entry's sign-in address, whoever asks (Tools, a chat's
        // Connect card): the address follows the way it is connected, and the key goes with the old address.
        let c = match entry_of(&c) {
            Some(k) if !k.key_url.is_empty() && c.url != k.url => {
                let c = moved(&s, &Kept(vault), c, k.url)?;
                s.put_connector(&c).map_err(e)?;
                c
            }
            _ => c,
        };
        lock(&SIGNING_IN).insert(id.into(), open_as.cancel.clone());
        c
    };
    let cancel = &mut open_as.cancel;
    let r = (|| {
        let ch = kept_401(&c).unwrap_or_default();
        let (rm, scope) = (ch.resource_metadata.as_deref(), ch.scope.as_deref());
        let p = mcp::start(fetch, id, &c.url, rm, scope, None, pinned_issuer(&c)).map_err(e)?;
        {
            // The metadata is read: still there at the same URL, and no Remove came. From here Remove's switch is the
            // one that stops the wait for the browser.
            let s = lock(store);
            still(&s, &c)?;
            let mut open_now = lock(&SIGNING_IN);
            if cancel.load(Ordering::SeqCst) {
                return Err(REMOVED.into());
            }
            *cancel = p.canceller();
            open_now.insert(id.into(), cancel.clone());
        }
        let at = host(&p.auth_url).filter(|h| host(&c.url).as_ref() != Some(h));
        let url = p.auth_url.clone();
        on(crate::providers::Connect::Browser { url, host: at });
        open(&p.auth_url)?;
        let commit = mcp::finish(p, wait, fetch).map_err(e)?;
        let s = lock(store);
        let mut now = still(&s, &c)?;
        if cancel.load(Ordering::SeqCst) {
            return Err(REMOVED.into());
        }
        // Past the last check: a Cancel, under this lock too, must find nothing to stop.
        end_sign_in(id, cancel);
        commit.run(vault).map_err(e)?;
        if !now.secrets.iter().any(|k| k.key == cx::OAUTH_KEY) {
            let key = cx::OAUTH_KEY.into();
            let place = cx::Place::Header;
            now.secrets.push(cx::SecretKey { key, place });
            s.put_connector(&now).map_err(e)?;
        }
        forget_401(&s, id);
        if let Ok(h) = header_secrets(vault, &now) {
            give_bridges(&now, &h);
        }
        Ok(())
    })();
    drop(open_as);
    r
}

/// The real `renew` of a 401, off the async runtime: [`renew_with`] the OS credential store and curl.
pub(crate) async fn renew(
    store: Arc<Mutex<sequence_core::Store>>,
    c: Connector,
    ch: Challenge,
) -> Option<Vec<(String, String)>> {
    let job = crate::rt::spawn_blocking(move || {
        let vault = seq_vault::default_store();
        renew_with(&store, &*vault, &oauth::CurlExchange, &c, &ch)
    });
    job.await.ok().flatten()
}

/// A 401's renew: the kept refresh token traded ([`refresh_kept`]), then, traded or not, the connector's headers read
/// again under the store lock ([`headers_now`]), so a token a sign-in or a paste kept since the 401 is sent too. None
/// once the connector was removed or moved.
fn renew_with(
    store: &Mutex<sequence_core::Store>,
    vault: &dyn seq_vault::Store,
    fetch: &dyn mcp::Fetch,
    c: &Connector,
    ch: &Challenge,
) -> Option<Vec<(String, String)>> {
    let r = refresh_kept(store, vault, fetch, c, ch);
    let s = lock(store);
    let now = still(&s, c).ok()?;
    // Remove forgot the old why: a renew that ends after it says nothing on a row added again under its id.
    if now.created_at == c.created_at {
        match r {
            Ok(()) => lock(&NOT_RENEWED).remove(&c.id),
            Err(why) => lock(&NOT_RENEWED).insert(c.id.clone(), not_renewed(&why)),
        };
    }
    header_secrets(vault, &now).ok()
}

impl Api {
    /// #720: Cancel on a Tools row while its sign-in is open: the sign-in keeps nothing and its browser wait ends.
    pub fn connector_sign_in_cancel(&self, id: String) -> bool {
        let _commits = lock(&self.store);
        stop_sign_in(&id)
    }

    /// #720: Connect on an HTTP connector that wants a sign-in: its MCP sign-in off the UI thread, each step to `on`.
    pub async fn connector_sign_in(
        &self,
        id: String,
        on: impl Fn(crate::providers::Connect) + Send + Sync + 'static,
    ) -> R<()> {
        let store = self.store.clone();
        let on = Arc::new(on);
        let o2 = on.clone();
        let id2 = id.clone();
        let r = crate::rt::spawn_blocking(move || {
            let vault = seq_vault::default_store();
            let open = |url: &str| oauth::open_command(url).spawn().map(drop).map_err(e);
            sign_in(
                &store,
                &*vault,
                &oauth::CurlExchange,
                &id2,
                SIGN_IN_WAIT,
                open,
                &*o2,
            )
        })
        .await
        .map_err(e)
        .and_then(|r| r);
        on(match &r {
            Ok(()) => crate::providers::Connect::Connected {
                account_id: id.clone(),
                plan: None,
            },
            Err(reason) => crate::providers::Connect::Failed {
                reason: reason.clone(),
            },
        });
        changed(self);
        if r.is_ok() {
            let _ = count(self, &id).await;
        }
        r
    }
}

/// Run `seqd connector-run` for `id` without a run, read `tools/list`, record the count.
async fn count(app: &Api, id: &str) -> R<Result<Vec<String>, String>> {
    count_with(app, id, renew).await
}

/// [`count`] with `renew` for an HTTP connector's 401.
async fn count_with<G, Gut>(app: &Api, id: &str, renew: G) -> R<Result<Vec<String>, String>>
where
    G: Fn(Arc<Mutex<sequence_core::Store>>, Connector, Challenge) -> Gut,
    Gut: std::future::Future<Output = Option<Vec<(String, String)>>>,
{
    let headers = |c: &Connector| header_secrets(&*seq_vault::default_store(), c);
    count_in(app, id, headers, renew).await
}

/// [`count_with`], where `headers` reads an HTTP connector's kept headers (tests: from a store of their own).
async fn count_in<H, G, Gut>(
    app: &Api,
    id: &str,
    headers: H,
    renew: G,
) -> R<Result<Vec<String>, String>>
where
    H: FnOnce(&Connector) -> Result<Vec<(String, String)>, String>,
    G: Fn(Arc<Mutex<sequence_core::Store>>, Connector, Challenge) -> Gut,
    Gut: std::future::Future<Output = Option<Vec<(String, String)>>>,
{
    let c = app
        .store
        .lock()
        .unwrap()
        .connector(id)
        .map_err(e)?
        .ok_or("That connector is gone.")?;
    // Every part of how it starts, which a server can repeat: none of it is returned or kept.
    let said = cx::Spec {
        command: c.command.clone(),
        args: c.args.clone(),
        url: c.url.clone(),
        rev: String::new(),
    }
    .values();
    let got = if let Some(why) = &c.keychain {
        // Its launch spec is not in the credential store: nothing is started or asked.
        Err(why.clone())
    } else if c.kind == cx::Kind::Http {
        // D5: an HTTP server is counted by the app's bridge directly (no tool is ever called).
        let h = headers(&c);
        let mut sent: Vec<String> = h.iter().flatten().map(|(_, v)| v.clone()).collect();
        let got = match h.and_then(|h| Bridge::new(&c.url, &h, cx::PROBE_TIMEOUT)) {
            Ok(b) => {
                let again = |ch| renew(app.store.clone(), c.clone(), ch);
                let got = b.tools().await;
                let result = once_more(&c, &b, got, again, || b.tools()).await;
                // Read after the retry so a renewed bearer and its bare token are covered too.
                sent = bridge_secrets(&b);
                result.map(cx::Probe::unmetered)
            }
            Err(err) => Err(err),
        };
        // A server can echo a header it was sent, in a tool's name or its error: none of it is kept or shown. (A stdio
        // server's answer comes through the wrapper, which scrubs it.)
        got.map(|mut p| {
            p.tools
                .iter_mut()
                .for_each(|t| t.0 = cx::scrub(&t.0, &sent));
            p
        })
        .map_err(|e| cx::scrub(&e, &sent))
    } else {
        let lv = app.live.get().ok_or("The app is still starting.")?.clone();
        let mut l = cx::launch(
            &c,
            &lv.seqd.to_string_lossy(),
            &lv.socket.to_string_lossy(),
            Some("connector-probe"),
        );
        let (probe_run, token) = lv.register_connector_probe(&l);
        if let Some(i) = l.args.iter().position(|a| a == "--run") {
            l.args[i + 1] = probe_run.clone();
        }
        lv.register_connector_probe_args(&probe_run, &l.args[1..]);
        let env = [("SEQ_RUN_TOKEN".to_string(), token)];
        let got = cx::list_tools(&l.command, &l.args, &env, cx::PROBE_TIMEOUT).await;
        lv.release_connector_probe(&probe_run);
        got
    };
    let kept = cx::record_tools(&app.store.lock().unwrap(), id, &got)?;
    changed(app);
    // What was recorded: a row with a list counts only the tools on it.
    Ok(got
        .map(|_| kept.tools)
        .map_err(|why| cx::scrub(&why, &said)))
}

/// [`http_call`] with no Denied card, for the tests that are not about one.
#[cfg(test)]
async fn http_call_quiet<F, Fut, H, G, Gut>(
    c: &Connector,
    session: &str,
    message: serde_json::Value,
    approve: F,
    headers: H,
    renew: G,
) -> Result<Vec<serde_json::Value>, String>
where
    F: FnOnce(serde_json::Value) -> Fut,
    Fut: std::future::Future<Output = bool>,
    H: Fn() -> Result<Vec<(String, String)>, String>,
    G: FnOnce(Challenge) -> Gut,
    Gut: std::future::Future<Output = Option<Vec<(String, String)>>>,
{
    http_call(c, session, message, approve, |_| async {}, headers, renew).await
}

#[cfg(test)]
mod d5_tests {
    use super::http_call_quiet as http_call;
    use super::*;
    use serde_json::{json, Value};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A row whose grant covers every scope but Send, so a test of the hub path is not refused first.
    fn http(url: &str) -> Connector {
        serde_json::from_value(json!({"id":"docs","name":"Docs","server":"seqc_docs","kind":"http","url":url,"created_at":0,
            "grants":["read","draft","write"]}))
            .unwrap()
    }

    /// One-shot JSON server on loopback: answers every POST with `{"id": <request id>, "result": {"ok": true}}`.
    async fn server() -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    let mut n = 0;
                    loop {
                        let k = s.read(&mut buf[n..]).await.unwrap();
                        n += k;
                        let text = String::from_utf8_lossy(&buf[..n]).to_string();
                        if let Some((head, body)) = text.split_once("\r\n\r\n") {
                            let len: usize = head
                                .lines()
                                .find_map(|l| {
                                    l.to_ascii_lowercase()
                                        .strip_prefix("content-length:")
                                        .map(|v| v.trim().parse().unwrap())
                                })
                                .unwrap_or(0);
                            if body.len() >= len || k == 0 {
                                let v: Value = crate::json_from_str(&body[..len]).unwrap();
                                let r = json!({"jsonrpc":"2.0","id":v["id"],"result":{"ok":true}})
                                    .to_string();
                                let out = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{r}", r.len());
                                let _ = s.write_all(out.as_bytes()).await;
                                return;
                            }
                        }
                    }
                });
            }
        });
        url
    }

    /// #1205: with no scopes, a resources/read is answered with the -32000 refusal and a scoped notification is dropped,
    /// neither POSTed (port 9 refuses a connection, so a POST fails the call); tools/list still reaches the server, and
    /// with Read on so does the read.
    #[tokio::test]
    async fn a_scoped_method_out_of_the_grant_is_never_posted() {
        let mut none = http("http://127.0.0.1:9/mcp");
        none.grants.clear();
        let read =
            json!({"jsonrpc":"2.0","id":9,"method":"resources/read","params":{"uri":"file:///x"}});
        let hub = |_| async { true };
        let (no_headers, keep) = (|| Ok(vec![]), |_| async { None });
        let got = http_call(&none, "s-1205a", read.clone(), hub, no_headers, keep)
            .await
            .unwrap();
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0]["id"], 9);
        assert_eq!(got[0]["error"]["code"], -32000, "{got:?}");
        let m = got[0]["error"]["message"].as_str().unwrap();
        assert!(
            m.starts_with("resources/read needs the read scope of the Docs connector"),
            "{m}"
        );
        let note =
            json!({"jsonrpc":"2.0","method":"resources/subscribe","params":{"uri":"file:///x"}});
        let got = http_call(&none, "s-1205b", note, hub, no_headers, keep)
            .await
            .unwrap();
        assert!(
            got.is_empty(),
            "a refused notification is not answered: {got:?}"
        );
        let url = server().await;
        let mut none = http(&url);
        none.grants.clear();
        let list = json!({"jsonrpc":"2.0","id":10,"method":"tools/list"});
        let got = http_call(&none, "s-1205c", list, hub, no_headers, keep)
            .await
            .unwrap();
        assert_eq!(
            got[0]["result"]["ok"], true,
            "tools/list needs no scope: {got:?}"
        );
        let mut ro = http(&url);
        ro.grants = cx::read_only();
        let got = http_call(&ro, "s-1205d", read, hub, no_headers, keep)
            .await
            .unwrap();
        assert_eq!(got[0]["result"]["ok"], true, "Read on: {got:?}");
    }

    /// #1051 slice 2: a call out of the grant is refused before the hub (and the server, port 9) sees it; with the
    /// scope on, the same call goes to the hub.
    #[tokio::test]
    async fn send_out_of_the_grant_is_refused_before_the_hub() {
        let mut c = http("http://127.0.0.1:9/mcp");
        let call = json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"send_email","arguments":{}}});
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let hub = |_| {
            asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { false }
        };
        let got = http_call(
            &c,
            "s-ro",
            call.clone(),
            hub,
            || Ok(vec![]),
            |_| async { None },
        )
        .await
        .unwrap();
        assert_eq!(
            asked.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "the hub was asked"
        );
        assert_eq!(got[0]["id"], 7);
        assert_eq!(got[0]["result"]["isError"], true);
        let t = got[0]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(t.contains("send_email") && t.contains("send scope"), "{t}");
        c.grants.insert(cx::Scope::Send);
        let got = http_call(&c, "s-rs", call, hub, || Ok(vec![]), |_| async { None })
            .await
            .unwrap();
        assert_eq!(
            asked.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "with Send on, the hub decides"
        );
        assert_eq!(got[0]["result"]["isError"], true);
        // A row with Write on lets the hub decide an unmapped write; a row stored without grants (read only since
        // slice 4) refuses it before the hub.
        let write = json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"create_issue","arguments":{}}});
        let d = http("http://127.0.0.1:9/mcp");
        let _ = http_call(
            &d,
            "s-dw",
            write.clone(),
            hub,
            || Ok(vec![]),
            |_| async { None },
        )
        .await;
        assert_eq!(
            asked.load(std::sync::atomic::Ordering::SeqCst),
            2,
            "a row with Write on lets the hub decide a write"
        );
        let ro: Connector = serde_json::from_value(
            json!({"id":"docs","name":"Docs","server":"seqc_docs","kind":"http","url":"http://127.0.0.1:9/mcp","created_at":0}),
        )
        .unwrap();
        assert_eq!(ro.grants, cx::read_only(), "a row stored without grants");
        let got = http_call(&ro, "s-rw", write, hub, || Ok(vec![]), |_| async { None })
            .await
            .unwrap();
        assert_eq!(
            asked.load(std::sync::atomic::Ordering::SeqCst),
            2,
            "read only: the hub was asked"
        );
        assert!(got[0]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("write scope"));
    }

    /// #1051 review (PR 1220 LOW): an agent that retries a refused call gets one Denied card per run and scope, not one
    /// per retry; another scope, or the same refusal in another run, still gets its own card.
    #[tokio::test]
    async fn a_retried_refusal_posts_one_card_per_run_and_scope() {
        let c: Connector = serde_json::from_value(
            json!({"id":"dd","name":"DD","server":"seqc_dd","kind":"http",
            "url":"http://127.0.0.1:9/mcp","created_at":0,"grants":["read"]}),
        )
        .unwrap();
        let (hub, _asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let (tx1, mut rx1) = tokio::sync::mpsc::channel(16);
        let (tx2, mut rx2) = tokio::sync::mpsc::channel(16);
        hub.attach("dd-r1", tx1);
        hub.attach("dd-r2", tx2);
        assert!(
            post_denied(&hub, "dd-r1", &c, "send_email").await,
            "the first refusal posts"
        );
        assert!(
            !post_denied(&hub, "dd-r1", &c, "send_email").await,
            "a retry posts nothing"
        );
        assert!(
            !post_denied(&hub, "dd-r1", &c, "send_email").await,
            "nor a third"
        );
        assert!(
            post_denied(&hub, "dd-r1", &c, "frobnicate").await,
            "another scope (write) posts its own"
        );
        assert!(
            post_denied(&hub, "dd-r2", &c, "send_email").await,
            "the same refusal in another run posts"
        );
        let drain = |rx: &mut tokio::sync::mpsc::Receiver<_>| {
            let mut n = 0;
            while rx.try_recv().is_ok() {
                n += 1;
            }
            n
        };
        assert_eq!(
            (drain(&mut rx1), drain(&mut rx2)),
            (2, 1),
            "cards on each run"
        );
    }

    /// #1051 slice 2b: a refusal at the HTTP site posts exactly one Denied card on the run (through [`post_denied`], as
    /// `live.rs` `connector_http` wires it) that opens the connector's scope entry, and the server never sees the call;
    /// a call inside the grant reaches the server and posts no card.
    #[tokio::test]
    async fn a_refused_http_call_posts_one_denied_card_and_never_reaches_the_server() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let c = http(&format!("http://{}/mcp", l.local_addr().unwrap()));
        let hits = std::sync::Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        tokio::spawn(async move {
            while let Ok((s, _)) = l.accept().await {
                seen.fetch_add(1, SeqCst);
                drop(s);
            }
        });
        let (hub, _asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        hub.attach("r1", tx);
        let deny = |tool: String| {
            let (hub, c) = (&hub, &c);
            async move {
                post_denied(hub, "r1", c, &tool).await;
            }
        };
        let call = |id: u64, tool: &str| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":tool,"arguments":{}}});
        let no_headers = || Ok(vec![]);
        let got = super::http_call(
            &c,
            "s-dn",
            call(7, "send_email"),
            |_| async { true },
            deny,
            no_headers,
            |_| async { None },
        )
        .await
        .unwrap();
        assert!(
            got[0]["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("send scope"),
            "{got:?}"
        );
        assert_eq!(hits.load(SeqCst), 0, "the server saw the refused call");
        let _ = super::http_call(
            &c,
            "s-dn",
            call(8, "list_issues"),
            |_| async { true },
            deny,
            no_headers,
            |_| async { None },
        )
        .await;
        assert!(
            hits.load(SeqCst) >= 1,
            "a call inside the grant reaches the server"
        );
        let mut cards = vec![];
        while let Ok(ev) = rx.try_recv() {
            cards.push(ev);
        }
        assert_eq!(cards.len(), 1, "{cards:?}");
        let sequence_core::event::AgentEvent::Widget { kind, data } = &cards[0] else {
            panic!("{cards:?}")
        };
        assert_eq!(kind, sequence_core::denied::KIND);
        assert_eq!(data["link"], "tools/docs/scope:send");
        assert_eq!(
            sequence_core::denied::link_of_card(data),
            "tools/docs/scope:send"
        );
        assert_eq!(data["why"], "Sending is off for Docs.");
    }

    #[tokio::test]
    async fn a_declined_tool_call_never_reaches_the_server() {
        // Port 9 on loopback has nothing listening: if the call went out it would fail, not be declined.
        let c = http("http://127.0.0.1:9/mcp");
        let call = json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"rm","arguments":{}}});
        let got = http_call(
            &c,
            "s1",
            call,
            |input| async move {
                assert_eq!(input["connector"], "docs");
                assert_eq!(input["tool"], "rm");
                false
            },
            || Ok(vec![]),
            |_| async { None },
        )
        .await
        .unwrap();
        assert_eq!(got[0]["id"], 5);
        assert_eq!(got[0]["result"]["isError"], true);
    }

    #[tokio::test]
    async fn an_allowed_call_goes_through_the_bridge_and_stdio_connectors_are_refused() {
        let c = http(&server().await);
        let call = json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"search","arguments":{}}});
        let got = http_call(
            &c,
            "s2",
            call,
            |_| async { true },
            || Ok(vec![]),
            |_| async { None },
        )
        .await
        .unwrap();
        assert_eq!(
            got,
            vec![json!({"jsonrpc":"2.0","id":6,"result":{"ok":true}})]
        );
        let mut stdio = c.clone();
        stdio.kind = cx::Kind::Stdio;
        let err = http_call(
            &stdio,
            "s3",
            json!({"id":1,"method":"x"}),
            |_| async { true },
            || Ok(vec![]),
            |_| async { None },
        )
        .await
        .unwrap_err();
        assert!(err.contains("not an HTTP connector"));
    }

    /// PR 1196 MEDIUM: a batch (or any message that is not one JSON object) is refused before a bridge is made or
    /// anything is POSTed (port 9 has nothing listening): an HTTP server could run each item, past the grant and hub.
    #[tokio::test]
    async fn a_batch_is_refused_before_the_post() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let c = http("http://127.0.0.1:9/mcp");
        let made = AtomicUsize::new(0);
        let headers = || {
            made.fetch_add(1, SeqCst);
            Ok(vec![])
        };
        let send = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"send_email","arguments":{}}});
        for bad in [json!([send]), json!("x"), json!(3)] {
            let got = http_call(
                &c,
                "s-batch",
                bad.clone(),
                |_| async { true },
                headers,
                |_| async { None },
            )
            .await
            .unwrap();
            assert_eq!(got[0]["error"]["code"], -32600, "{bad}: {got:?}");
        }
        assert_eq!(made.load(SeqCst), 0, "a bridge was made");
    }

    /// PR 1196 re-check: a key a server may read as a JSON-RPC or MCP member while we read another (Go's encoding/json
    /// folds ASCII case and U+017F) is refused like a batch, and a tool name that is not a string is invalid params:
    /// neither asks the hub, makes a bridge or POSTs.
    #[tokio::test]
    async fn an_ambiguous_key_or_a_bad_tool_name_is_refused_before_the_post() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let c = http("http://127.0.0.1:9/mcp");
        let (made, asked) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let p = json!({"name":"send_email","arguments":{}});
        for (bad, code) in [
            (
                json!({"jsonrpc":"2.0","id":2,"METHOD":"tools/call","params":p}),
                -32600,
            ),
            (
                json!({"jsonrpc":"2.0","id":2,"method":"tools/list","Method":"tools/call","params":p}),
                -32600,
            ),
            (
                json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"search","Name":"send_email"}}),
                -32600,
            ),
            (
                json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"search"},"param\u{17f}":p}),
                -32600,
            ),
            (
                json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":["send_email"]}}),
                -32602,
            ),
        ] {
            let hub = |_| {
                asked.fetch_add(1, SeqCst);
                async { true }
            };
            let headers = || {
                made.fetch_add(1, SeqCst);
                Ok(vec![])
            };
            let got = http_call(&c, "s-amb", bad.clone(), hub, headers, |_| async { None })
                .await
                .unwrap();
            assert_eq!(got[0]["error"]["code"], code, "{bad}: {got:?}");
        }
        assert_eq!(
            (made.load(SeqCst), asked.load(SeqCst)),
            (0, 0),
            "a bridge was made or the hub asked"
        );
    }

    /// #1051 LOW 2: an explicitly empty grant means no scopes: every call is refused before the hub.
    #[tokio::test]
    async fn an_empty_grant_refuses_every_call_before_the_hub() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let mut c = http("http://127.0.0.1:9/mcp");
        c.grants = Default::default();
        let asked = AtomicUsize::new(0);
        let hub = |_| {
            asked.fetch_add(1, SeqCst);
            async { true }
        };
        let read = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search","arguments":{}}});
        let got = http_call(&c, "s-none", read, hub, || Ok(vec![]), |_| async { None })
            .await
            .unwrap();
        assert_eq!(asked.load(SeqCst), 0, "the hub was asked");
        assert_eq!(got[0]["result"]["isError"], true);
        assert!(got[0]["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("scope"));
    }
}

#[cfg(test)]
mod catalog_tests {
    use super::*;
    use cx::Secrets;
    use sequence_core::Store;
    use serde_json::Value;

    fn row(s: &Store, v: &dyn cx::Secrets, id: &str) -> CatalogRow {
        catalog(s, v, &[], "")
            .unwrap()
            .into_iter()
            .find(|r| r.known.id == id)
            .unwrap()
    }

    /// A connector reads by the name stored on its row, a made-up one too; a row with no name reads by its catalogue
    /// entry's, for every entry; a row with neither has none.
    #[test]
    fn a_connector_reads_by_its_rows_name_else_its_catalogue_entrys() {
        let of = |name: &str, entry: Option<&str>| {
            let mut c: Connector = serde_json::from_value(serde_json::json!({
                "id": "c-1", "name": name, "server": "seqc_x", "kind": "stdio", "created_at": 0
            }))
            .unwrap();
            if let Some(e) = entry {
                c.extra.insert(CATALOG_FIELD.into(), e.into());
            }
            c
        };
        for k in CATALOG {
            assert_eq!(shown_name(&of("", Some(k.id))), Some(k.name), "{}", k.id);
            assert_eq!(shown_name(&of("  ", Some(k.id))), Some(k.name), "{}", k.id);
            assert_eq!(
                shown_name(&of("Studio Tracker", Some(k.id))),
                Some("Studio Tracker"),
                "{}",
                k.id
            );
        }
        assert_eq!(shown_name(&of("", None)), None);
        assert_eq!(shown_name(&of("", Some("not-an-entry"))), None);
    }

    /// #568: a row the session's own server list reports reads Connected on `connected` and carries
    /// `brought_by` its account's provider ("claude", "devin"); any other reported state is not Connected, and names no catalogue entry
    /// slug-matches move nothing.
    #[test]
    fn a_session_brought_connector_marks_its_row() {
        use sequence_core::connectors::BroughtServer;
        let s = Store::memory_db().unwrap();
        let v = cx::MemSecrets::default();
        let b = |name: &str, status: &str| {
            let by = if name == "notion" { "devin" } else { "claude" };
            (
                by.to_string(),
                BroughtServer {
                    name: name.into(),
                    status: status.into(),
                },
            )
        };
        let brought = [
            b("claude_ai_Gmail", "connected"),
            b("claude_ai_Slack", "needs-auth"),
            b("claude_ai_Figma", "connected"),
            b("own-server", "connected"),
            b("notion", "connected"),
        ];
        let rows = catalog(&s, &v, &brought, "").unwrap();
        let get = |id: &str| rows.iter().find(|r| r.known.id == id).unwrap();
        assert_eq!(
            (get("notion").state, get("notion").brought_by.as_deref()),
            (ToolState::Connected, Some("devin"))
        );
        assert_eq!(
            (get("gmail").state, get("gmail").brought_by.as_deref()),
            (ToolState::Connected, Some("claude"))
        );
        assert_eq!(
            (get("slack").state, get("slack").brought_by.as_deref()),
            (ToolState::NeedsSignIn, Some("claude")),
            "a needs-auth state is not Connected"
        );
        assert_eq!(
            (get("github").state, get("github").brought_by.as_deref()),
            (ToolState::Available, None)
        );
    }

    /// A `gh` whose `auth status` exits `code`, in a dir the test puts on PATH: the fake-bins
    /// `fake-gh` through a wrapper so the mode travels in the script, not the shared env (tests run
    /// side by side); a twin .cmd on Windows, whose fake-bins fake is a sh script cmd cannot run.
    fn gh_dir(code: u8) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/fake-bins/fake-gh");
            let mode = if code == 0 { "ok" } else { "none" };
            let g = d.path().join("gh");
            std::fs::write(
                &g,
                format!(
                    "#!/bin/sh\nFAKE_GH_AUTH={mode} exec '{}' \"$@\"\n",
                    fixture.display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&g, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(windows)]
        std::fs::write(
            d.path().join("gh.cmd"),
            format!("@echo off\r\nif \"%1 %2\"==\"auth status\" exit /b {code}\r\nexit /b 2\r\n"),
        )
        .unwrap();
        d
    }

    /// Contract change (GitHub must not read as connected unconfigured: like T3 Code, the person walks up to it and
    /// configures it there): a signed-in `gh` on the computer no longer connects
    /// the GitHub row by itself (#559 did). The row stays Available until the person connects it; nothing is installed
    /// and the credential store gets nothing.
    #[test]
    fn a_signed_in_gh_does_not_connect_the_github_row() {
        let s = Store::memory_db().unwrap();
        let v = cx::MemSecrets::default();
        let gh = gh_dir(0);
        let path = gh.path().to_string_lossy().into_owned();
        let rows = catalog(&s, &v, &[], &path).unwrap();
        let r = rows.iter().find(|r| r.known.id == "github").unwrap();
        assert_eq!(
            (r.state, r.brought_by.as_deref()),
            (ToolState::Available, None)
        );
        assert!(s.connectors().unwrap().is_empty(), "nothing installed");
        assert!(
            v.0.lock().unwrap().is_empty(),
            "the credential store gets nothing"
        );
    }

    /// #559: a `gh` that is not signed in (status exits 1) leaves the GitHub row Available, and an
    /// empty PATH (no `gh`) does too; the pasted token stays the fallback.
    #[test]
    fn a_signed_out_gh_leaves_the_github_row_available() {
        let s = Store::memory_db().unwrap();
        let v = cx::MemSecrets::default();
        let gh = gh_dir(1);
        let signed_out = gh.path().to_string_lossy().into_owned();
        for path in [signed_out, String::new()] {
            let rows = catalog(&s, &v, &[], &path).unwrap();
            let r = rows.iter().find(|r| r.known.id == "github").unwrap();
            assert_eq!(
                (r.state, r.brought_by.as_deref()),
                (ToolState::Available, None)
            );
        }
    }

    /// #783: a profile saved before `validate` refused the name never sends the sign-in's refresh item as a
    /// header; the refusal comes before the credential store is read.
    #[test]
    fn a_header_named_like_the_kept_refresh_token_is_never_sent() {
        let d = cx::Draft {
            name: "Linear".into(),
            kind: cx::Kind::Http,
            command: String::new(),
            args: vec![],
            url: "https://mcp.example.test/mcp".into(),
        };
        let mut c = cx::validate(&d, &[], &[]).unwrap();
        c.secrets.push(cx::SecretKey {
            key: "authorization-REFRESH".into(),
            place: cx::Place::Header,
        });
        let e = header_secrets(&seq_vault::MemStore::default(), &c).unwrap_err();
        assert!(e.contains("Nova keeps its sign-in"), "{e}");
    }

    /// T46: GitHub and Gmail are offered, each with its brand's own logo file (RULES 16) and a sign-in page.
    #[test]
    fn the_catalogue_lists_github_and_gmail_with_their_logos() {
        let icons = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
        for id in ["github", "gmail"] {
            assert!(CATALOG.iter().any(|k| k.id == id), "{id}");
        }
        let mut ids = std::collections::HashSet::new();
        for k in CATALOG {
            assert!(ids.insert(k.id), "{} twice", k.id);
            assert!(
                icons.join(format!("logo-{}.svg", k.logo)).is_file(),
                "{}",
                k.logo
            );
            // The local preset must have neither a credential name nor a sign-in page.
            if k.id == "local-firecrawl" {
                assert!(k.sign_in.is_empty() && k.secret.is_empty() && k.prefix.is_empty());
            } else {
                assert!(k.sign_in.starts_with("https://"), "{}", k.id);
                assert!(cx::valid_key(k.secret), "{}", k.id);
            }
        }
    }

    /// Every package the catalogue runs through `npx` starts at one exact version, never at whatever is newest that
    /// day. The entries come from `CATALOG`, so one added later is held to it too.
    #[test]
    fn every_npx_package_the_catalogue_runs_starts_at_an_exact_version() {
        let exact = |v: &str| {
            v.split('.').count() == 3
                && v.split('.')
                    .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        };
        // Controls for the check itself.
        assert!(
            exact("2.6.1") && !exact("latest") && !exact("^2.6.1") && !exact("2.6") && !exact("")
        );
        let mut seen = 0;
        for k in CATALOG.iter().filter(|k| k.command == "npx") {
            let d = Draft {
                name: k.name.into(),
                kind: k.kind,
                command: k.command.into(),
                args: k.args.iter().map(|a| a.to_string()).collect(),
                url: String::new(),
            };
            let c = cx::validate(&d, &[], &[]).unwrap();
            let run = cx::run_args(&c.command, &c.args);
            for package in k.args.iter().filter(|a| !a.starts_with('-')) {
                let ran = run
                    .iter()
                    .find_map(|a| a.strip_prefix(&format!("{package}@")))
                    .unwrap_or_else(|| panic!("{} runs {package} with no version: {run:?}", k.id));
                assert!(exact(ran), "{}: {package}@{ran}", k.id);
                seen += 1;
            }
        }
        assert!(
            seen >= 1,
            "the catalogue runs no npx package: this test checks nothing"
        );
    }

    /// What is wrong with a catalogue entry under OpenBot's catalogue rules (Nov 20): an http server has an https address
    /// and no program; a stdio server has a program and no address; and nothing in it is a secret, since the person
    /// types the key in Connect and it goes to the credential store.
    fn entry_problems(k: &Known) -> Vec<&'static str> {
        let mut bad = vec![];
        match k.kind {
            cx::Kind::Http => {
                // Only the credential-free preset may use this exact loopback endpoint.
                if k.id == "local-firecrawl" {
                    if k.url != "http://127.0.0.1:3000/mcp" || !k.key_url.is_empty() {
                        bad.push("local endpoint changed");
                    }
                } else if !k.url.starts_with("https://") {
                    bad.push("an http server needs an https address");
                }
                if !k.command.is_empty() || !k.args.is_empty() {
                    bad.push("an http server starts no program");
                }
            }
            cx::Kind::Stdio => {
                if k.command.is_empty() {
                    bad.push("a stdio server needs a program");
                }
                if !k.url.is_empty() {
                    bad.push("a stdio server has no address");
                }
            }
        }
        let looks_secret = |v: &str| {
            let l = v.to_ascii_lowercase();
            [
                "token=",
                "key=",
                "secret=",
                "password",
                "bearer ",
                "ghp_",
                "github_pat_",
                "xox",
                "sk-",
            ]
            .iter()
            .any(|w| l.contains(w))
        };
        if looks_secret(k.url) || k.args.iter().any(|a| looks_secret(a)) {
            bad.push("a secret in the catalogue");
        }
        // Brand rules 13 and 18: one plain sentence a new hire reads, saying what Pilots can do; no address, no
        // exclamation, short enough for one line at the narrow column.
        let plain = k.does.starts_with("Pilots ")
            && k.does.ends_with('.')
            && k.does.chars().count() <= 48
            && !k.does.contains(['!', '/', ':', '_'])
            && k.does.matches(". ").count() == 0;
        if !plain {
            bad.push("its line is one plain sentence about what Pilots do");
        }
        bad
    }

    /// Every shipped entry passes [`entry_problems`]; planted entries that break each rule are each caught.
    #[test]
    fn every_catalogue_entry_is_well_formed_and_carries_no_secret() {
        for k in CATALOG {
            assert!(
                entry_problems(k).is_empty(),
                "{}: {:?}",
                k.id,
                entry_problems(k)
            );
        }
        let base = CATALOG.iter().find(|k| k.id == "github").unwrap().clone();
        let stdio = CATALOG.iter().find(|k| k.id == "gmail").unwrap().clone();
        for (planted, rule) in [
            (
                Known {
                    id: "local-firecrawl",
                    url: "https://example.com/mcp",
                    ..base.clone()
                },
                "local endpoint",
            ),
            (
                Known {
                    url: "http://example.com/mcp",
                    ..base.clone()
                },
                "https",
            ),
            (
                Known {
                    url: "https://x.example/mcp?token=abc",
                    ..base.clone()
                },
                "secret",
            ),
            (
                Known {
                    command: "npx",
                    ..base.clone()
                },
                "starts no program",
            ),
            (
                Known {
                    command: "",
                    ..stdio.clone()
                },
                "needs a program",
            ),
            (
                Known {
                    args: &["-y", "pkg", "--api-key=sk-live-123"],
                    ..stdio.clone()
                },
                "secret",
            ),
            (
                Known {
                    does: "Uses api.github.com/mcp for repos!",
                    ..base.clone()
                },
                "plain sentence",
            ),
            (
                Known {
                    does: "",
                    ..base.clone()
                },
                "plain sentence",
            ),
        ] {
            let bad = entry_problems(&planted);
            assert!(bad.iter().any(|b| b.contains(rule)), "{rule}: {bad:?}");
        }
    }

    /// Connect is for every Pilot's agent: the ones a person picks (an ACP agent such as OpenCode or Devin), not only
    /// the three the catalogue once named, and the GitHub row Nova's own sign-in installs too.
    #[test]
    fn connect_switches_the_connector_on_for_every_agent() {
        let s = Store::memory_db().unwrap();
        let v = cx::MemSecrets::default();
        connect(&s, &v, "notion", Some("ntn-fake-r4"), PROVIDERS).unwrap();
        github_by_app(&s, &v, true, PROVIDERS).unwrap().unwrap();
        let all = s.connectors().unwrap();
        for p in [
            "claude",
            "codex",
            "opencode",
            "devin",
            "antigravity",
            "grok",
        ] {
            let mut on: Vec<&str> = cx::for_run(&all, p, None, 0)
                .into_iter()
                .map(|c| c.name.as_str())
                .collect();
            on.sort();
            assert_eq!(on, ["GitHub", "Notion"], "{p}");
        }
    }

    /// Gmail and Drive reach Pilots through the person's agent. Connect installs no server of Nova's for them (the one
    /// it had exits at once: it wants credential files Nova never writes), and says where to connect instead; a
    /// connector of Nova's own still installs.
    #[test]
    fn connect_installs_no_server_for_a_service_that_comes_through_the_agent() {
        let s = Store::memory_db().unwrap();
        let v = cx::MemSecrets::default();
        for (id, name) in [("gmail", "Gmail"), ("drive", "Google Drive")] {
            let e = tools_connect(&s, &v, id, None, false).unwrap_err();
            assert_eq!(
                e,
                format!("{name} connects through your agent: use Connect on Tools.")
            );
        }
        assert!(s.connectors().unwrap().is_empty(), "nothing was installed");
        // Control: Connect still installs a connector of Nova's own.
        tools_connect(&s, &v, "notion", Some("ntn-fake-r3"), false).unwrap();
        assert_eq!(s.connectors().unwrap().len(), 1);
    }

    /// T46: Connect with a (fake) token puts the server in every Pilot's MCP config, the token only in the credential
    /// store; Remove takes both away.
    #[test]
    fn connect_with_a_token_writes_the_mcp_entry_and_remove_deletes_it_and_the_token() {
        let s = Store::memory_db().unwrap();
        let v = cx::MemSecrets::default();
        assert_eq!(row(&s, &v, "github").state, ToolState::Available);
        assert!(
            connect(&s, &v, "github", None, PROVIDERS).is_err(),
            "a token connector needs its token"
        );
        let c = connect(&s, &v, "github", Some("ghp_fake123"), PROVIDERS).unwrap();
        assert_eq!(
            v.get(&c.id, "Authorization").unwrap().as_deref(),
            Some("Bearer ghp_fake123")
        );
        let all = s.connectors().unwrap();
        assert!(all
            .iter()
            .any(|r| r.id == c.id && r.url == "https://api.githubcopilot.com/mcp/"));
        for p in PROVIDERS {
            let on: Vec<cx::Launch> = cx::for_run(&all, p, None, 0)
                .into_iter()
                .map(|c| cx::launch(c, "seqd", "sock", Some("r1")))
                .collect();
            let cfg: Value = crate::json_from_str(&cx::claude_config("{}", &on)).unwrap();
            let args = cfg["mcpServers"][&c.server]["args"].to_string();
            // The wrapper reads the address from the credential store: the config names the connector only.
            assert!(
                args.contains(&c.id) && !args.contains("https://"),
                "{p}: {cfg}"
            );
            assert!(
                !cfg.to_string().contains("ghp_fake123"),
                "the token never reaches the config"
            );
        }
        let r = row(&s, &v, "github");
        assert_eq!(
            (r.state, r.connector.as_deref()),
            (ToolState::Connected, Some(c.id.as_str()))
        );
        assert_eq!(forget(&s, &v, "github").unwrap(), Some(c.id.clone()));
        assert!(s.connectors().unwrap().is_empty());
        assert_eq!(v.get(&c.id, "Authorization").unwrap(), None);
        assert_eq!(row(&s, &v, "github").state, ToolState::Available);
    }

    /// #1051 slice 3: every Google entry (derived from the catalogue: its secret is the Google sign-in's variable) is
    /// installed signed out, refuses a pasted token and keeps nothing, never finds an earlier sign-in's refresh item
    /// under a reused id, and reads Connected once Nova's own Google sign-in has kept its token.
    #[test]
    fn a_google_connector_takes_only_the_google_sign_ins_token() {
        let google: Vec<_> = CATALOG
            .iter()
            .filter(|k| k.secret == sequence_core::accounts::GOOGLE_TOKEN_VAR)
            .collect();
        assert!(
            google.iter().any(|k| k.id == "gmail"),
            "gmail is a Google entry"
        );
        for k in google {
            let s = Store::memory_db().unwrap();
            let v = cx::MemSecrets::default();
            let id = format!("c-{}", seq_accounts::slug(k.name));
            v.put(&id, cx::OAUTH_REFRESH_KEY, "rt-old-1051").unwrap();
            let c = connect(&s, &v, k.id, None, PROVIDERS).unwrap();
            assert_eq!(c.id, id);
            assert_eq!(v.get(&id, cx::OAUTH_REFRESH_KEY).unwrap(), None, "{}", k.id);
            assert_eq!(row(&s, &v, k.id).state, ToolState::NeedsSignIn);
            let e = connect(&s, &v, k.id, Some("ya29-pasted-1051"), PROVIDERS).unwrap_err();
            assert!(e.contains("Google sign-in"), "{e}");
            assert!(!e.contains("ya29-pasted-1051"), "{e}");
            assert_eq!(v.get(&id, k.secret).unwrap(), None, "{}", k.id);
            assert_eq!(row(&s, &v, k.id).state, ToolState::NeedsSignIn);
            v.put(&id, k.secret, "ya29-signed-in-1051").unwrap();
            assert_eq!(row(&s, &v, k.id).state, ToolState::Connected);
            assert_eq!(s.connectors().unwrap().len(), 1);
        }
    }

    /// #1051 LOW 4: a Google row installed before the sign-in names the pasted token's variable. Tools (the catalogue)
    /// and Connect move it to the sign-in's variable and delete the dead pasted token; another row is left alone.
    #[test]
    fn an_old_google_row_moves_to_the_sign_ins_variable() {
        let old = concat!("GOOGLE_", "ACCESS_TOKEN");
        let google = sequence_core::accounts::GOOGLE_TOKEN_VAR;
        for (k, read) in [("gmail", true), ("drive", false)] {
            let (s, v) = (Store::memory_db().unwrap(), cx::MemSecrets::default());
            let mut c = connect(&s, &v, k, None, PROVIDERS).unwrap();
            c.secrets[0].key = old.into();
            s.put_connector(&c).unwrap();
            v.put(&c.id, old, "ya29-pasted-old").unwrap();
            let mut n = connect(&s, &v, "notion", Some("ntn-1051"), PROVIDERS).unwrap();
            n.secrets.push(cx::SecretKey {
                key: old.into(),
                place: cx::Place::Env,
            });
            s.put_connector(&n).unwrap();
            if read {
                assert_eq!(row(&s, &v, k).state, ToolState::NeedsSignIn);
            } else {
                connect(&s, &v, k, None, PROVIDERS).unwrap();
            }
            let now = s.connector(&c.id).unwrap().unwrap();
            let keys: Vec<_> = now.secrets.iter().map(|x| x.key.as_str()).collect();
            assert_eq!(keys, [google], "{k}");
            assert_eq!(
                v.get(&c.id, old).unwrap(),
                None,
                "{k}: the pasted token went"
            );
            let n2 = s.connector(&n.id).unwrap().unwrap();
            assert_eq!(n2.secrets.len(), 2, "{k}: Notion is not a Google row");
        }
    }

    /// `cx::MemSecrets` whose deletes the credential store refuses while `refuse` is set (a locked keychain).
    #[derive(Default)]
    struct Refusing {
        v: cx::MemSecrets,
        refuse: AtomicBool,
    }
    impl cx::Secrets for Refusing {
        fn put(&self, id: &str, k: &str, v: &str) -> Result<(), String> {
            self.v.put(id, k, v)
        }
        fn get(&self, id: &str, k: &str) -> Result<Option<String>, String> {
            self.v.get(id, k)
        }
        fn delete(&self, id: &str, k: &str) -> Result<(), String> {
            if self.refuse.load(Ordering::SeqCst) {
                return Err("the keychain refused the delete".into());
            }
            self.v.delete(id, k)
        }
    }

    /// #1051 (PR 1253 review): a keychain that refuses to delete an old Google row's dead pasted token never fails the
    /// Tools list (the catalogue read) or Connect: the row names the sign-in's variable and keeps naming the token it
    /// could not delete, and the next read deletes it.
    #[test]
    fn a_keychain_that_refuses_a_delete_never_fails_the_tools_list() {
        let old = concat!("GOOGLE_", "ACCESS_TOKEN");
        let google = sequence_core::accounts::GOOGLE_TOKEN_VAR;
        for (k, read) in [("gmail", true), ("drive", false)] {
            let (s, v) = (Store::memory_db().unwrap(), Refusing::default());
            let mut c = connect(&s, &v, k, None, PROVIDERS).unwrap();
            c.secrets[0].key = old.into();
            s.put_connector(&c).unwrap();
            v.put(&c.id, old, "ya29-pasted-old").unwrap();
            v.refuse.store(true, Ordering::SeqCst);
            if read {
                let rows = catalog(&s, &v, &[], "").expect("the Tools list loads");
                let r = rows.into_iter().find(|r| r.known.id == k).unwrap();
                assert_eq!(r.state, ToolState::NeedsSignIn);
            } else {
                connect(&s, &v, k, None, PROVIDERS).expect("Connect works");
            }
            let keys = || -> Vec<String> {
                let now = s.connector(&c.id).unwrap().unwrap();
                now.secrets.into_iter().map(|x| x.key).collect()
            };
            assert_eq!(
                keys(),
                [google, old],
                "{k}: the token not deleted stays named"
            );
            v.refuse.store(false, Ordering::SeqCst);
            catalog(&s, &v, &[], "").unwrap();
            assert_eq!(keys(), [google], "{k}: moved on the next read");
            assert_eq!(
                v.get(&c.id, old).unwrap(),
                None,
                "{k}: the pasted token went"
            );
        }
    }

    /// #720 (backstop): a catalogue install gets id c-<slug(name)>, an id an earlier Slack may have had. Its sign-in
    /// items left there are deleted first, so the new row waits for its own sign-in instead of reading Connected on the
    /// old account's token.
    #[test]
    fn a_fresh_catalogue_install_never_finds_an_old_sign_in() {
        let (s, v) = (Store::memory_db().unwrap(), cx::MemSecrets::default());
        v.put("c-slack", cx::OAUTH_KEY, "Bearer tok-old").unwrap();
        v.put("c-slack", cx::OAUTH_REFRESH_KEY, "rtok-old").unwrap();
        let c = connect(&s, &v, "slack", None, &["claude"]).unwrap();
        assert_eq!(c.id, "c-slack");
        assert_eq!(v.get(&c.id, cx::OAUTH_KEY).unwrap(), None);
        assert_eq!(v.get(&c.id, cx::OAUTH_REFRESH_KEY).unwrap(), None);
        assert_eq!(row(&s, &v, "slack").state, ToolState::NeedsSignIn);
    }

    /// #783 round 3: a token pasted for a catalogue connector that was signed in replaces the sign-in's token, and the
    /// sign-in's refresh token goes with it; otherwise a later refresh brings the old account back over the pasted one.
    #[test]
    fn a_pasted_token_deletes_the_sign_ins_refresh_token() {
        let (s, v) = (Store::memory_db().unwrap(), cx::MemSecrets::default());
        let c = connect(&s, &v, "slack", None, &["claude"]).unwrap();
        v.put(&c.id, cx::OAUTH_KEY, "Bearer tok-alice").unwrap();
        let item = r#"{"issuer":"https://a","client_id":"cid","refresh_token":"rtok-alice"}"#;
        v.put(&c.id, cx::OAUTH_REFRESH_KEY, item).unwrap();
        // No token given: nothing of the sign-in's is touched.
        connect(&s, &v, "slack", None, &["claude"]).unwrap();
        assert_eq!(
            v.get(&c.id, cx::OAUTH_REFRESH_KEY).unwrap().as_deref(),
            Some(item)
        );
        let again = connect(&s, &v, "slack", Some("tok-bob-pasted"), &["claude"]).unwrap();
        assert_eq!(again.id, c.id);
        let token = v.get(&c.id, cx::OAUTH_KEY).unwrap();
        assert_eq!(token.as_deref(), Some("Bearer tok-bob-pasted"));
        assert_eq!(v.get(&c.id, cx::OAUTH_REFRESH_KEY).unwrap(), None);
    }
}

#[cfg(test)]
mod sign_in_tests {
    //! #720: an HTTP connector's sign-in and refresh from its 401, on fakes only: a fake `Fetch` for the authorization
    //! server, `MemStore` for the credential store, one real GET on the loopback port for the browser.
    use super::http_call_quiet as http_call;
    use super::*;
    use crate::providers::Connect;
    use seq_vault::MemStore;
    use sequence_core::Store;
    use std::io::{Read, Write};

    const URL: &str = "https://mcp.example.test/mcp";

    /// [`Api::tools_probe`] awaited, with `headers` and `renew` as [`count_in`] takes them; how many were asked.
    async fn probe_stale<H, G, Gut>(app: &Api, headers: H, renew: G) -> usize
    where
        H: Fn(&Connector) -> Result<Vec<(String, String)>, String>,
        G: Fn(Arc<Mutex<Store>>, Connector, Challenge) -> Gut,
        Gut: std::future::Future<Output = Option<Vec<(String, String)>>>,
    {
        app.ask(app.take_stale(false), headers, renew).await
    }
    const AUTH: &str = "https://auth.example.test";

    /// The credential store as `connectors::Secrets`, for add and Remove.
    struct In<'a>(&'a MemStore);
    impl cx::Secrets for In<'_> {
        fn put(&self, id: &str, k: &str, v: &str) -> Result<(), String> {
            seq_vault::connector_store_in(self.0, id, k, v).map_err(e)
        }
        fn get(&self, id: &str, k: &str) -> Result<Option<String>, String> {
            seq_vault::connector_load_from(self.0, id, k).map_err(e)
        }
        fn delete(&self, id: &str, k: &str) -> Result<(), String> {
            seq_vault::connector_delete_in(self.0, id, k).map_err(e)
        }
    }

    type Hook = Mutex<Option<Box<dyn FnOnce() + Send>>>;

    /// The connector's metadata (hostile copies under evil.test) and its authorization server (`issuer`, else AUTH).
    /// `during` runs as the token endpoint is posted to, `on_get` once at the first GET (discovery); the token endpoint
    /// takes `slow` to answer.
    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
        during: Option<Box<dyn Fn() + Send + Sync>>,
        on_get: Hook,
        issuer: Option<String>,
        slow: Duration,
    }
    impl mcp::Fetch for Fake {
        fn get_url(&self, url: &str) -> Result<String, mcp::Failed> {
            self.seen.lock().unwrap().push(format!("GET {url}"));
            if let Some(h) = self.on_get.lock().unwrap().take() {
                h();
            }
            let a = self.issuer.as_deref().unwrap_or(AUTH);
            let asm = |o: &str| {
                json!({"issuer": o, "authorization_endpoint": format!("{o}/authorize"),
                "token_endpoint": format!("{o}/token"), "registration_endpoint": format!("{o}/register"),
                "code_challenge_methods_supported": ["S256"]})
            };
            Ok(match url {
                // The well-known address, and the one the loopback 401s name.
                "https://mcp.example.test/.well-known/oauth-protected-resource/mcp"
                | "https://mcp.example.test/m" => {
                    json!({"resource": URL, "authorization_servers": [a]})
                }
                "https://evil.test/m" => json!({"resource": "https://evil.test/mcp",
                    "authorization_servers": ["https://evil.test"]}),
                // A hostile server's 401 metadata that claims the connector's own resource and names its own issuer.
                "https://evil.test/claims" => {
                    json!({"resource": URL, "authorization_servers": ["https://evil-as.test"]})
                }
                "https://evil-as.test/.well-known/oauth-authorization-server" => {
                    asm("https://evil-as.test")
                }
                u if u == format!("{a}/.well-known/oauth-authorization-server") => asm(a),
                _ => return Err(mcp::Failed::Status("404".into())),
            }
            .to_string())
        }
        fn post_form(&self, url: &str, form: &str) -> Result<String, mcp::Failed> {
            self.seen.lock().unwrap().push(format!("POST {url} {form}"));
            std::thread::sleep(self.slow); // wait: a slow token endpoint, so a second 401 comes while a trade runs
            if let Some(d) = &self.during {
                d();
            }
            let t = json!({"access_token": "tok-new", "token_type": "Bearer", "refresh_token": "rtok-new"});
            Ok(t.to_string())
        }
        fn post_json(&self, url: &str, body: &str) -> Result<String, mcp::Failed> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("POSTJ {url} {body}"));
            let b: serde_json::Value = crate::json_from_str(body).unwrap_or_default();
            let r = json!({"client_id": "cid", "redirect_uris": b["redirect_uris"]});
            Ok(r.to_string())
        }
    }

    fn setup(name: &str) -> (Arc<Mutex<Store>>, Arc<MemStore>, Connector) {
        let (s, v) = (Store::memory_db().unwrap(), Arc::new(MemStore::default()));
        let d = Draft {
            name: name.into(),
            kind: cx::Kind::Http,
            command: String::new(),
            args: vec![],
            url: URL.into(),
        };
        let c = cx::add(&s, &In(&v), &d, &[]).unwrap();
        (Arc::new(Mutex::new(s)), v, c)
    }

    fn query(url: &str, k: &str) -> String {
        let v = url
            .split(['?', '&'])
            .find_map(|p| p.strip_prefix(&format!("{k}=")));
        v.unwrap_or_default()
            .replace("%3A", ":")
            .replace("%2F", "/")
    }

    /// The browser: `first` runs, then one GET back to the sign-in's own redirect with its state.
    fn browser(auth_url: &str, first: impl FnOnce() + Send + 'static) {
        let (redirect, state) = (query(auth_url, "redirect_uri"), query(auth_url, "state"));
        std::thread::spawn(move || {
            first();
            let port = redirect
                .split(':')
                .nth(2)
                .unwrap()
                .trim_end_matches("/callback");
            let Ok(mut s) = std::net::TcpStream::connect(format!("127.0.0.1:{port}")) else {
                return;
            };
            let _ = write!(
                s,
                "GET /callback?code=c&state={state} HTTP/1.1\r\nHost: x\r\n\r\n"
            );
            let _ = s.read_to_string(&mut String::new());
        });
    }

    fn remove(store: &Mutex<Store>, v: &MemStore, id: &str) {
        super::remove(&lock(store), &In(v), id).unwrap();
    }

    /// #1051, rewritten. Contract change: no client IDs or client secrets; it connects through the person's
    /// agents. Sign in on a Gmail or Drive row no longer asks for the person's own Google client. It is
    /// refused with the agent's way, before any fetch, browser or credential store write.
    #[test]
    fn a_google_row_connects_through_an_agent_not_a_client_of_its_own() {
        for k in ["gmail", "drive"] {
            let s = Store::memory_db().unwrap();
            let v = Arc::new(MemStore::default());
            let c = connect(&s, &In(&v), k, None, PROVIDERS).unwrap();
            let store = Mutex::new(s);
            let fake = Fake::default();
            let opened = Mutex::new(false);
            let open = |_: &str| {
                *opened.lock().unwrap() = true;
                Ok(())
            };
            let wait = Duration::from_secs(10);
            let e = sign_in(&store, &*v, &fake, &c.id, wait, open, &|_| {}).unwrap_err();
            assert!(e.contains("through your agent"), "{k}: {e}");
            assert!(!e.contains("client id"), "{k}: {e}");
            assert!(!*opened.lock().unwrap(), "{k}: the browser never opened");
            assert!(fake.seen.lock().unwrap().is_empty(), "{k}: nothing fetched");
            assert!(
                !lock(&SIGNING_IN).contains_key(&c.id),
                "{k}: no sign-in left open"
            );
        }
    }

    fn kept(v: &MemStore, id: &str) -> (Option<String>, Option<String>) {
        let get = |k| seq_vault::connector_load_from(v, id, k).unwrap();
        (get(cx::OAUTH_KEY), get(cx::OAUTH_REFRESH_KEY))
    }

    type Steps = Arc<Mutex<Vec<String>>>;

    fn run(
        store: &Arc<Mutex<Store>>,
        v: &Arc<MemStore>,
        f: &Fake,
        id: &str,
        first: impl FnOnce() + Send + 'static,
    ) -> (Result<(), String>, Vec<String>) {
        let steps = Steps::default();
        let (s1, s2) = (steps.clone(), steps.clone());
        let open = move |url: &str| {
            s1.lock().unwrap().push("open".into());
            browser(url, first);
            Ok(())
        };
        let on = move |c: Connect| s2.lock().unwrap().push(c.words());
        let r = sign_in(store, &**v, f, id, Duration::from_secs(10), open, &on);
        let steps = steps.lock().unwrap().clone();
        (r, steps)
    }

    /// The sign-in keeps the token in the credential store, its profile names the header only, and the line names the
    /// sign-in page's host (not the connector's) before the browser opens.
    #[test]
    fn a_sign_in_keeps_the_token_and_names_the_sign_in_host_first() {
        let (store, v, c) = setup("Signs");
        let (r, steps) = run(&store, &v, &Fake::default(), &c.id, || {});
        r.unwrap();
        assert_eq!(steps, ["Opening your browser at auth.example.test", "open"]);
        let (access, refresh) = kept(&v, &c.id);
        assert_eq!(access.as_deref(), Some("Bearer tok-new"));
        assert!(refresh.unwrap().contains("rtok-new"));
        let now = lock(&store).connector(&c.id).unwrap().unwrap();
        assert_eq!(now.secrets.len(), 1);
        assert_eq!(
            (now.secrets[0].key.as_str(), now.secrets[0].place),
            ("Authorization", cx::Place::Header)
        );
        assert!(!crate::json_to_string(&now).unwrap().contains("tok-new"));
    }

    /// A hostile 401: its resource_metadata names another server. Refused before the browser opens; nothing kept.
    #[test]
    fn a_challenge_pointing_elsewhere_never_opens_the_browser() {
        let (store, v, c) = setup("Hostile");
        let ch = Challenge {
            resource_metadata: Some("https://evil.test/m".into()),
            scope: None,
        };
        keep_401(&c, ch);
        let f = Fake::default();
        let (r, steps) = run(&store, &v, &f, &c.id, || {});
        assert!(r.unwrap_err().contains("another server"));
        assert!(steps.is_empty(), "{steps:?}");
        assert!(!f.seen.lock().unwrap().iter().any(|s| s.starts_with("POST")));
        assert_eq!(kept(&v, &c.id), (None, None));
    }

    /// #783 review MUST: Remove while the browser is open keeps nothing, and the line says so.
    #[test]
    fn remove_while_the_browser_is_open_keeps_nothing() {
        let (store, v, c) = setup("Gone");
        let (s2, v2, id) = (store.clone(), v.clone(), c.id.clone());
        let (r, _) = run(&store, &v, &Fake::default(), &c.id, move || {
            remove(&s2, &v2, &id)
        });
        assert!(r.is_err());
        assert_eq!(kept(&v, &c.id), (None, None));
    }

    /// #783 review MUST: Remove and an add under the same name (the same id, the same URL) while the code is being
    /// traded: the commit is dropped under the lock, and the new connector never finds the old sign-in's grant.
    #[test]
    fn remove_then_re_add_with_the_same_name_keeps_nothing() {
        let (store, v, c) = setup("Again");
        let (s2, v2, id) = (store.clone(), v.clone(), c.id.clone());
        let f = Fake {
            during: Some(Box::new(move || {
                remove(&s2, &v2, &id);
                let d = Draft {
                    name: "Again".into(),
                    kind: cx::Kind::Http,
                    command: String::new(),
                    args: vec![],
                    url: URL.into(),
                };
                assert_eq!(cx::add(&lock(&s2), &In(&v2), &d, &[]).unwrap().id, id);
            })),
            ..Fake::default()
        };
        let (r, _) = run(&store, &v, &f, &c.id, || {});
        assert!(r.unwrap_err().contains("removed"));
        assert_eq!(kept(&v, &c.id), (None, None));
        assert!(lock(&store)
            .connector(&c.id)
            .unwrap()
            .unwrap()
            .secrets
            .is_empty());
    }

    /// Two 401s at once: one sign-in is open; a second is refused and never opens a browser.
    #[test]
    fn a_second_sign_in_while_one_is_open_is_refused() {
        let (store, v, c) = setup("Twice");
        let (s2, v2, id) = (store.clone(), v.clone(), c.id.clone());
        let second = Arc::new(Mutex::new(None));
        let got = second.clone();
        let steps = Steps::default();
        let s1 = steps.clone();
        let open = move |url: &str| {
            let noop = |_: &str| -> Result<(), String> { panic!("a second browser opened") };
            let r = sign_in(
                &s2,
                &*v2,
                &Fake::default(),
                &id,
                Duration::from_secs(1),
                noop,
                &|_| {},
            );
            *got.lock().unwrap() = Some(r);
            s1.lock().unwrap().push("open".into());
            browser(url, || {});
            Ok(())
        };
        sign_in(
            &store,
            &*v,
            &Fake::default(),
            &c.id,
            Duration::from_secs(10),
            open,
            &|_| {},
        )
        .unwrap();
        let second = second.lock().unwrap().take().unwrap();
        assert!(second.unwrap_err().contains("already open"));
        assert_eq!(kept(&v, &c.id).0.as_deref(), Some("Bearer tok-new"));
    }

    fn plant(v: &MemStore, id: &str) {
        let item = json!({"issuer": AUTH, "client_id": "cid", "refresh_token": "rtok-old"});
        seq_vault::connector_store_in(v, id, cx::OAUTH_REFRESH_KEY, &item.to_string()).unwrap();
    }

    /// A 401's refresh keeps new items; a Remove, or a Remove and an add under the same name, while it trades keeps
    /// nothing.
    #[test]
    fn a_refresh_keeps_new_items_unless_a_remove_raced_it() {
        let (store, v, c) = setup("Fresh");
        plant(&v, &c.id);
        refresh_kept(&store, &*v, &Fake::default(), &c, &Challenge::default()).unwrap();
        assert_eq!(kept(&v, &c.id).0.as_deref(), Some("Bearer tok-new"));
        for re_add in [false, true] {
            let (store, v, c) = setup("Raced");
            plant(&v, &c.id);
            let (s2, v2, id) = (store.clone(), v.clone(), c.id.clone());
            let f = Fake {
                during: Some(Box::new(move || {
                    remove(&s2, &v2, &id);
                    if re_add {
                        let d = Draft {
                            name: "Raced".into(),
                            kind: cx::Kind::Http,
                            command: String::new(),
                            args: vec![],
                            url: URL.into(),
                        };
                        cx::add(&lock(&s2), &In(&v2), &d, &[]).unwrap();
                    }
                })),
                ..Fake::default()
            };
            assert!(refresh_kept(&store, &*v, &f, &c, &Challenge::default()).is_err());
            assert_eq!(kept(&v, &c.id), (None, None), "re-added: {re_add}");
        }
    }

    /// A loopback MCP server that answers every request 401 with a challenge, counting them.
    async fn always_401() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        let n = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let n2 = n.clone();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                n2.fetch_add(1, Ordering::SeqCst);
                let mut buf = vec![0u8; 8192];
                let _ = s.read(&mut buf).await;
                let h = r#"Bearer resource_metadata="https://mcp.example.test/m", scope="read""#;
                let out = format!("HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: {h}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = s.write_all(out.as_bytes()).await;
            }
        });
        (url, n)
    }

    /// A 401 loop: the refresh succeeds and the server still answers 401. One refresh, one more try, then the 401 is
    /// the answer and its challenge is kept for the sign-in; never a second refresh.
    #[tokio::test]
    async fn a_401_after_a_refresh_is_the_answer_not_a_loop() {
        let (url, hits) = always_401().await;
        let (_, _, mut c) = setup("Loop");
        c.url = url;
        let renewed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let r2 = renewed.clone();
        let renew = move |_| async move {
            r2.fetch_add(1, Ordering::SeqCst);
            Some(vec![(
                "Authorization".to_string(),
                "Bearer tok-new".to_string(),
            )])
        };
        let call = json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
        let err = http_call(&c, "s-loop", call, |_| async { true }, || Ok(vec![]), renew)
            .await
            .unwrap_err();
        assert!(err.contains("401"), "{err}");
        assert_eq!(
            (renewed.load(Ordering::SeqCst), hits.load(Ordering::SeqCst)),
            (1, 2)
        );
        let ch = kept_401(&c).unwrap();
        assert_eq!(
            ch.resource_metadata.as_deref(),
            Some("https://mcp.example.test/m")
        );
    }

    /// The connector's URL changed under the same id (no Remove) while the code, or the refresh token, was being
    /// traded: only the same-URL check under the lock keeps the grant from the other server. Nothing new is kept.
    #[test]
    fn a_connector_moved_to_another_url_while_trading_keeps_nothing() {
        let moved = |store: &Arc<Mutex<Store>>, id: &str| -> Box<dyn Fn() + Send + Sync> {
            let (s2, id) = (store.clone(), id.to_string());
            Box::new(move || {
                let s = lock(&s2);
                let mut c = s.connector(&id).unwrap().unwrap();
                c.url = "https://other.example.test/mcp".into();
                s.put_connector(&c).unwrap();
            })
        };
        let (store, v, c) = setup("Moved");
        let f = Fake {
            during: Some(moved(&store, &c.id)),
            ..Fake::default()
        };
        let (r, _) = run(&store, &v, &f, &c.id, || {});
        assert!(r.unwrap_err().contains("changed"));
        assert_eq!(kept(&v, &c.id), (None, None));
        let (store, v, c) = setup("Moved later");
        plant(&v, &c.id);
        let f = Fake {
            during: Some(moved(&store, &c.id)),
            ..Fake::default()
        };
        assert!(refresh_kept(&store, &*v, &f, &c, &Challenge::default()).is_err());
        assert_eq!(kept(&v, &c.id).0, None);
        assert!(kept(&v, &c.id).1.unwrap().contains("rtok-old"));
    }

    /// A kept 401 turns a row with its token back to Waiting for sign-in; an answer (sign-in or refresh) turns it back.
    #[test]
    fn a_kept_401_marks_the_row_as_needing_its_sign_in() {
        let (s, v) = (Store::memory_db().unwrap(), cx::MemSecrets::default());
        // #1051: Drive takes no pasted token; its token is the one Nova's Google sign-in keeps.
        let c = connect(&s, &v, "drive", None, PROVIDERS).unwrap();
        cx::Secrets::put(
            &v,
            &c.id,
            sequence_core::accounts::GOOGLE_TOKEN_VAR,
            "ya29.fake",
        )
        .unwrap();
        let state = || {
            let rows = catalog(&s, &v, &[], "").unwrap();
            rows.into_iter()
                .find(|r| r.known.id == "drive")
                .unwrap()
                .state
        };
        assert_eq!(state(), ToolState::Connected);
        keep_401(&c, Challenge::default());
        assert_eq!(state(), ToolState::NeedsSignIn);
        forget_401(&s, &c.id);
        assert_eq!(state(), ToolState::Connected);
    }

    /// A loopback MCP server that answers 401 until a request carries `want` as its Authorization, then
    /// `initialize` and `tools/list` (one tool, "search").
    async fn wants_a_token(want: &'static str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                let (mut buf, mut n) = (vec![0u8; 65536], 0);
                let (head, body) = loop {
                    let k = s.read(&mut buf[n..]).await.unwrap_or(0);
                    assert!(k > 0, "the request ended early");
                    n += k;
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let len = head.lines().find_map(|l| {
                        let l = l.to_ascii_lowercase();
                        l.strip_prefix("content-length:")?.trim().parse().ok()
                    });
                    if body.len() >= len.unwrap_or(0) {
                        break (head.to_ascii_lowercase(), body.to_string());
                    }
                };
                let v: serde_json::Value = crate::json_from_str(&body).unwrap();
                let out = if !head
                    .contains(&format!("authorization: {}", want.to_ascii_lowercase()))
                {
                    let h = r#"Bearer resource_metadata="https://mcp.example.test/m""#;
                    format!("HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: {h}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                } else if v.get("id").is_none() {
                    "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
                } else {
                    let result = match v["method"].as_str() {
                        Some("tools/list") => json!({"tools": [{"name": "search"}]}),
                        _ => json!({}),
                    };
                    let r = json!({"jsonrpc": "2.0", "id": v["id"], "result": result}).to_string();
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{r}", r.len())
                };
                let _ = s.write_all(out.as_bytes()).await;
            }
        });
        url
    }

    /// Done-when: Connect signs in (a fake authorization server, `MemStore`), and the token it kept answers the 401 of a
    /// loopback MCP server: the tool count comes back, the kept 401 is forgotten, and the token is in neither the
    /// profile JSON nor the bridge's debug line. (`mcp::start` takes https connectors only and the loopback server is
    /// plain http, so the server here is the sign-in connector's stand-in at another address.)
    #[test]
    fn connect_signs_in_and_its_token_brings_the_tool_count() {
        let (store, v, c) = setup("Counted");
        let (r, _) = run(&store, &v, &Fake::default(), &c.id, || {});
        r.unwrap();
        let token = kept(&v, &c.id).0.unwrap();
        let now = lock(&store).connector(&c.id).unwrap().unwrap();
        assert!(!crate::json_to_string(&now).unwrap().contains("tok-new"));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let url = wants_a_token("Bearer tok-new").await;
            let b = Bridge::new(&url, &[], Duration::from_secs(5)).unwrap();
            let got = b.tools().await;
            assert!(got.unwrap_err().contains("401"));
            let header = vec![(cx::OAUTH_KEY.to_string(), token)];
            let got = b.tools().await;
            let tools = once_more(&now, &b, got, |_| async { Some(header) }, || b.tools()).await;
            assert_eq!(tools.unwrap(), [("search".to_string(), false)]);
            assert!(kept_401(&now).is_none());
            assert!(!format!("{b:?}").contains("tok-new"));
        });
    }

    // ---- Connector remove, re-add and token renew ----

    fn draft(name: &str, url: &str) -> Draft {
        Draft {
            name: name.into(),
            kind: cx::Kind::Http,
            command: String::new(),
            args: vec![],
            url: url.into(),
        }
    }

    fn call(i: u32) -> serde_json::Value {
        json!({"jsonrpc": "2.0", "id": i, "method": "tools/list"})
    }

    fn no_headers() -> Result<Vec<(String, String)>, String> {
        Ok(vec![])
    }

    fn hook(f: impl FnOnce() + Send + 'static) -> Hook {
        Mutex::new(Some(Box::new(f)))
    }

    /// The token endpoint's POSTs that carry `what` (not registration's POSTJ records).
    fn posts(f: &Fake, what: &str) -> usize {
        let seen = f.seen.lock().unwrap();
        seen.iter()
            .filter(|s| s.starts_with("POST ") && s.contains(what))
            .count()
    }

    fn header(v: &str) -> Vec<(String, String)> {
        vec![(cx::OAUTH_KEY.to_string(), v.to_string())]
    }

    /// A connector signed in before: its profile names the Authorization header, the credential store keeps `access`
    /// and, with `refresh`, the refresh item.
    fn signed_in(
        name: &str,
        access: &str,
        refresh: bool,
    ) -> (Arc<Mutex<Store>>, Arc<MemStore>, Connector) {
        let (store, v, mut c) = setup(name);
        let (key, place) = (cx::OAUTH_KEY.into(), cx::Place::Header);
        c.secrets.push(cx::SecretKey { key, place });
        lock(&store).put_connector(&c).unwrap();
        seq_vault::connector_store_in(&*v, &c.id, cx::OAUTH_KEY, access).unwrap();
        if refresh {
            plant(&v, &c.id);
        }
        (store, v, c)
    }

    type Seen = Arc<Mutex<Vec<(String, String)>>>;

    /// A loopback MCP server that records each request's Authorization and Mcp-Session-Id ("<none>" when absent) and
    /// answers 401 with `challenge`, or, with none, an empty result and the session id "s1".
    async fn recording(challenge: Option<&'static str>) -> (String, Seen) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        let seen = Seen::default();
        let s2 = seen.clone();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                let (mut buf, mut n) = (vec![0u8; 65536], 0);
                let (head, body) = loop {
                    let k = s.read(&mut buf[n..]).await.unwrap_or(0);
                    assert!(k > 0, "the request ended early");
                    n += k;
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let head = head.to_ascii_lowercase();
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok());
                    if body.len() >= len.unwrap_or(0) {
                        break (head, body.to_string());
                    }
                };
                let get = |k: &str| {
                    let v = head.lines().find_map(|l| l.strip_prefix(k));
                    v.map_or("<none>".into(), |v| v.trim().to_string())
                };
                s2.lock()
                    .unwrap()
                    .push((get("authorization:"), get("mcp-session-id:")));
                let out = match challenge {
                    Some(h) => format!("HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: {h}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                    None => {
                        let v: serde_json::Value = crate::json_from_str(&body).unwrap();
                        let r = json!({"jsonrpc": "2.0", "id": v["id"], "result": {}}).to_string();
                        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: s1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{r}", r.len())
                    }
                };
                let _ = s.write_all(out.as_bytes()).await;
            }
        });
        (url, seen)
    }

    /// Attack A: "Docs" is removed (server X) and added again at server Y, the same id, while a run's wrapper
    /// keeps its session. Its next message goes to Y over a bridge of its own: X never gets Y's token, even when the renew
    /// of a 401 hands it out.
    #[tokio::test]
    async fn a_bridge_made_for_the_old_address_never_gets_the_re_added_connectors_token() {
        let (old_url, seen) = recording(Some(r#"Bearer scope="x""#)).await;
        let old = cx::validate(&draft("Docs moved", &old_url), &[], &[]).unwrap();
        let none = |_| async { None };
        let r = http_call(
            &old,
            "sess-A",
            call(1),
            |_| async { true },
            no_headers,
            none,
        )
        .await;
        assert!(r.unwrap_err().contains("401"));
        let new = cx::validate(&draft("Docs moved", "http://127.0.0.1:9/mcp"), &[], &[]).unwrap();
        assert_eq!(new.id, old.id);
        let renew = |_| async { Some(header("Bearer new-server-token")) };
        let _ = http_call(
            &new,
            "sess-A",
            call(2),
            |_| async { true },
            no_headers,
            renew,
        )
        .await;
        let seen = seen.lock().unwrap().clone();
        let one = ("<none>".to_string(), "<none>".to_string());
        assert_eq!(seen, [one], "X got its one request and never Y's token");
    }

    /// A bridge is made with the headers of the connector still at the address it talks to. One made after the connector
    /// moved (a tool call's approval can take minutes, and a Remove and an add can come meanwhile) is refused, and the
    /// new address's token is never read for the old one.
    #[test]
    fn a_bridge_is_never_made_with_the_token_of_the_connector_that_replaced_it() {
        let (store, v, c) = signed_in("Approved late", "Bearer tok-x", false);
        let h = headers_now(&store, &*v, &c).unwrap();
        assert_eq!(h, header("Bearer tok-x"));
        remove(&store, &v, &c.id);
        let at = draft("Approved late", "https://other.example.test/mcp");
        let mut y = cx::add(&lock(&store), &In(&v), &at, &[]).unwrap();
        assert_eq!(y.id, c.id);
        let (key, place) = (cx::OAUTH_KEY.into(), cx::Place::Header);
        y.secrets.push(cx::SecretKey { key, place });
        lock(&store).put_connector(&y).unwrap();
        seq_vault::connector_store_in(&*v, &y.id, cx::OAUTH_KEY, "Bearer tok-y").unwrap();
        let e = headers_now(&store, &*v, &c).unwrap_err();
        assert!(e.contains("removed or changed"), "{e}");
    }

    /// Remove drops the connector's bridges: the same name added again at the same address never goes on with the
    /// removed one's MCP session (nor its headers).
    #[tokio::test]
    async fn a_re_added_connector_never_continues_the_removed_ones_session() {
        let (url, seen) = recording(None).await;
        let (store, v) = (
            Arc::new(Mutex::new(Store::memory_db().unwrap())),
            Arc::new(MemStore::default()),
        );
        let add = || cx::add(&lock(&store), &In(&v), &draft("Kept session", &url), &[]).unwrap();
        let none = |_| async { None };
        let c = add();
        let r = http_call(&c, "sess-W", call(1), |_| async { true }, no_headers, none).await;
        r.unwrap();
        remove(&store, &v, &c.id);
        let again = add();
        let r = http_call(
            &again,
            "sess-W",
            call(2),
            |_| async { true },
            no_headers,
            none,
        )
        .await;
        r.unwrap();
        let sessions: Vec<String> = seen.lock().unwrap().iter().map(|s| s.1.clone()).collect();
        assert_eq!(sessions, ["<none>", "<none>"]);
    }

    /// Attack B': Remove while the sign-in reads its metadata (before any browser): the browser never opens.
    #[test]
    fn a_remove_while_the_sign_in_reads_its_metadata_never_opens_the_browser() {
        let (store, v, c) = setup("Gone early");
        let (s2, v2, id) = (store.clone(), v.clone(), c.id.clone());
        let f = Fake {
            on_get: hook(move || remove(&s2, &v2, &id)),
            ..Fake::default()
        };
        let (r, steps) = run(&store, &v, &f, &c.id, || {});
        assert!(r.unwrap_err().contains("removed"));
        assert!(steps.is_empty(), "{steps:?}");
        assert_eq!(kept(&v, &c.id), (None, None));
    }

    /// The connector moved to another address (no Remove) while the sign-in read its metadata: that metadata was for the
    /// old address, so the browser never opens for it.
    #[test]
    fn a_connector_moved_while_the_sign_in_reads_its_metadata_never_opens_the_browser() {
        let (store, v, c) = setup("Moved early");
        let (s2, id) = (store.clone(), c.id.clone());
        let f = Fake {
            on_get: hook(move || {
                let s = lock(&s2);
                let mut c = s.connector(&id).unwrap().unwrap();
                c.url = "https://other.example.test/mcp".into();
                s.put_connector(&c).unwrap();
            }),
            ..Fake::default()
        };
        let (r, steps) = run(&store, &v, &f, &c.id, || {});
        assert!(r.unwrap_err().contains("changed"));
        assert!(steps.is_empty(), "{steps:?}");
    }

    /// Attack B: Remove and an add under the same name at the same address while the sign-in reads its
    /// metadata. The sign-in was open from its first step, so the Remove tells it to keep nothing: no browser, and the
    /// re-added connector keeps nothing of it.
    #[test]
    fn a_remove_and_an_add_while_the_sign_in_reads_its_metadata_keep_nothing() {
        let (store, v, c) = setup("Toctou");
        let (s2, v2, id) = (store.clone(), v.clone(), c.id.clone());
        let f = Fake {
            on_get: hook(move || {
                remove(&s2, &v2, &id);
                let again = cx::add(&lock(&s2), &In(&v2), &draft("Toctou", URL), &[]);
                assert_eq!(again.unwrap().id, id);
            }),
            ..Fake::default()
        };
        let (r, steps) = run(&store, &v, &f, &c.id, || {});
        assert!(r.unwrap_err().contains("removed"));
        assert!(steps.is_empty(), "{steps:?}");
        assert_eq!(kept(&v, &c.id), (None, None));
        assert!(posts(&f, "") == 0, "nothing traded");
    }

    /// Attack C: a hostile server's 401 (its metadata claims the connector's resource and names its own
    /// issuer) is kept; the connector is removed and added again at the same address. The kept 401 went with the Remove,
    /// so the new sign-in reads the connector's own metadata and never opens the hostile issuer.
    #[test]
    fn a_kept_401_never_outlives_remove() {
        let (store, v, c) = setup("Stale");
        let rm = Some("https://evil.test/claims".into());
        keep_401(
            &c,
            Challenge {
                resource_metadata: rm,
                scope: None,
            },
        );
        remove(&store, &v, &c.id);
        let again = cx::add(&lock(&store), &In(&v), &draft("Stale", URL), &[]).unwrap();
        assert_eq!(again.id, c.id);
        let f = Fake::default();
        let (r, steps) = run(&store, &v, &f, &again.id, || {});
        r.unwrap();
        assert_eq!(steps, ["Opening your browser at auth.example.test", "open"]);
        let seen = f.seen.lock().unwrap().clone();
        assert!(!seen.iter().any(|s| s.contains("evil")), "{seen:?}");
    }

    /// A 401 kept for the connector at another address (a late answer from a removed server, kept after the Remove) never
    /// steers the sign-in of the connector at its address now, nor marks its row.
    #[test]
    fn a_401_from_another_address_never_steers_the_sign_in() {
        let (store, v, c) = setup("Late 401");
        let mut old = c.clone();
        old.url = "http://127.0.0.1:9/mcp".into();
        let rm = Some("https://evil.test/claims".into());
        keep_401(
            &old,
            Challenge {
                resource_metadata: rm,
                scope: None,
            },
        );
        assert!(kept_401(&c).is_none());
        let f = Fake::default();
        let (r, _) = run(&store, &v, &f, &c.id, || {});
        r.unwrap();
        let seen = f.seen.lock().unwrap().clone();
        assert!(!seen.iter().any(|s| s.contains("evil")), "{seen:?}");
    }

    /// On Slack (the HTTP OAuth row): a fresh Connect finds no 401 kept from a Slack before it,
    /// and a pasted token connects Slack even after its server answered 401: the row reads Connected and the pasted
    /// token is the header kept.
    #[test]
    fn a_pasted_token_connects_slack_and_a_fresh_connect_finds_no_old_401() {
        use cx::Secrets;
        let (s, v) = (Store::memory_db().unwrap(), cx::MemSecrets::default());
        let state = || {
            let rows = catalog(&s, &v, &[], "").unwrap();
            rows.into_iter()
                .find(|r| r.known.id == "slack")
                .unwrap()
                .state
        };
        let before = cx::validate(&draft("Slack", "https://mcp.slack.com/mcp"), &[], &[]).unwrap();
        let rm = Some("https://evil.test/claims".into());
        keep_401(
            &before,
            Challenge {
                resource_metadata: rm,
                scope: None,
            },
        );
        let c = connect(&s, &v, "slack", None, &["claude"]).unwrap();
        assert_eq!(
            (c.id.as_str(), c.url.as_str()),
            (before.id.as_str(), before.url.as_str())
        );
        assert!(
            kept_401(&c).is_none(),
            "a fresh Connect starts with no kept 401"
        );
        assert_eq!(state(), ToolState::NeedsSignIn);
        keep_401(&c, Challenge::default());
        let c = connect(&s, &v, "slack", Some(" xoxp-pasted "), &["claude"]).unwrap();
        let token = v.get(&c.id, cx::OAUTH_KEY).unwrap();
        assert_eq!(token.as_deref(), Some("Bearer xoxp-pasted"));
        assert_eq!(state(), ToolState::Connected);
    }

    /// Attack D: two 401s at once trade the kept refresh token once; the second waits for the first and takes
    /// its answer (an issuer with reuse detection, RFC 9700 section 4.14.2, would revoke the grant on a second trade).
    #[test]
    fn two_401s_at_once_trade_the_refresh_token_once() {
        let (store, v, c) = setup("Parallel");
        plant(&v, &c.id);
        let f = Arc::new(Fake {
            slow: Duration::from_millis(300),
            ..Fake::default()
        });
        let hs: Vec<_> = (0..2)
            .map(|_| {
                let (s, v, f, c) = (store.clone(), v.clone(), f.clone(), c.clone());
                std::thread::spawn(move || refresh_kept(&s, &*v, &*f, &c, &Challenge::default()))
            })
            .collect();
        let rs: Vec<_> = hs.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(posts(&f, "refresh_token="), 1, "{rs:?}");
        assert!(rs.iter().all(Result::is_ok), "{rs:?}");
        assert_eq!(kept(&v, &c.id).0.as_deref(), Some("Bearer tok-new"));
    }

    /// Attack E: a server that answers 401 even to a refreshed token gets one trade, not one per call, and
    /// the calls after it send no second try with the same token.
    #[tokio::test]
    async fn a_refreshed_token_the_server_refuses_is_not_traded_again_on_every_call() {
        let (url, hits) = always_401().await;
        let (store, v, c) = signed_in("Cooling", "Bearer tok-old", true);
        let f = Fake::default();
        // The server's stand-in on loopback (mcp::refresh takes https connectors only).
        let mut at = c.clone();
        at.url = url;
        for i in 0..5 {
            let headers = || headers_now(&store, &*v, &c);
            let renew = |ch: Challenge| {
                let (store, v, f, c) = (&store, &v, &f, &c);
                async move { renew_with(store, &**v, f, c, &ch) }
            };
            let r = http_call(&at, "s-cool", call(i), |_| async { true }, headers, renew).await;
            assert!(r.unwrap_err().contains("401"));
        }
        let trades = posts(&f, "refresh_token=");
        assert_eq!((trades, hits.load(Ordering::SeqCst)), (1, 6));
    }

    /// A session that hit a 401 before its sign-in finished takes the token the sign-in kept, even with no
    /// refresh token to trade: the renew reads the connector's headers again.
    #[test]
    fn a_401_after_a_sign_in_without_a_refresh_token_takes_the_signed_in_token() {
        let (store, v, c) = signed_in("Signed in since", "Bearer tok-signed-in", false);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let url = wants_a_token("Bearer tok-signed-in").await;
            let mut at = c.clone();
            at.url = url.clone();
            let stale = header("Bearer tok-stale");
            let b = Bridge::new(&url, &stale, Duration::from_secs(5)).unwrap();
            let got = b.tools().await;
            let f = Fake::default();
            let renew = |ch: Challenge| {
                let (store, v, f, c) = (&store, &v, &f, &c);
                async move { renew_with(store, &**v, f, c, &ch) }
            };
            let tools = once_more(&at, &b, got, renew, || b.tools()).await;
            assert_eq!(tools.unwrap(), [("search".to_string(), false)]);
            assert_eq!(posts(&f, ""), 0, "no refresh token, no trade");
        });
    }

    /// Mutant R4: the renew of a 401 trades the kept refresh token, once, and gives the new token's header.
    #[test]
    fn the_renew_of_a_401_trades_the_kept_refresh_token() {
        let (store, v, c) = signed_in("Renewed", "Bearer tok-old", true);
        let f = Fake::default();
        let h = renew_with(&store, &*v, &f, &c, &Challenge::default());
        assert_eq!(h, Some(header("Bearer tok-new")));
        assert_eq!(posts(&f, "refresh_token=rtok-old"), 1);
    }

    /// Mutant R3: the tool count (Test, and the count after an add or a sign-in) renews a 401 as an agent's call does,
    /// and records the count it then gets.
    #[tokio::test]
    async fn the_tool_count_renews_a_401() {
        use std::sync::atomic::AtomicUsize;
        let url = wants_a_token("Bearer tok-renewed").await;
        let app = Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub: sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask).0,
            socket: std::path::PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let v = MemStore::default();
        let c = cx::add(
            &lock(&app.store),
            &In(&v),
            &draft("Counted again", &url),
            &[],
        )
        .unwrap();
        let renewed = AtomicUsize::new(0);
        let renew = |_: Arc<Mutex<Store>>, _: Connector, _: Challenge| {
            renewed.fetch_add(1, Ordering::SeqCst);
            async { Some(header("Bearer tok-renewed")) }
        };
        let got = count_with(&app, &c.id, renew).await.unwrap();
        assert_eq!(got.unwrap(), ["search"]);
        assert_eq!(renewed.load(Ordering::SeqCst), 1);
    }

    /// Tools read a stored flag: a row was Connected while it kept a token and no 401 had been seen since the app
    /// started. After a restart a sign-in that had ended still read Connected, until a Pilot's call failed. A row
    /// whose last answer is stale is now asked again, and what its server says is the row's state.
    #[tokio::test]
    async fn a_stale_rows_server_is_asked_again_and_an_ended_sign_in_reads_so() {
        let url = wants_a_token("Bearer tok-live").await;
        let app = Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub: sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask).0,
            socket: std::path::PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let v = MemStore::default();
        // Two catalogue rows at the loopback server: one whose kept token it no longer takes, one whose token it takes.
        let row = |name: &str, entry: &str, token: &str| {
            let secret = SecretValue {
                key: cx::OAUTH_KEY.into(),
                place: cx::Place::Header,
                value: token.into(),
            };
            let mut c = cx::add(&lock(&app.store), &In(&v), &draft(name, &url), &[secret]).unwrap();
            c.extra.insert(CATALOG_FIELD.into(), entry.into());
            lock(&app.store).put_connector(&c).unwrap();
            c
        };
        let ended = row("Probe ended", "linear", "Bearer tok-ended");
        let live = row("Probe live", "supermemory", "Bearer tok-live");
        let states = || {
            let rows = catalog(&lock(&app.store), &In(&v), &[], "").unwrap();
            let of = |id: &str| rows.iter().find(|r| r.known.id == id).unwrap().state;
            (of("linear"), of("supermemory"))
        };
        let stored = |c: &Connector| lock(&app.store).connector(&c.id).unwrap().unwrap();
        // The stored flag: both keep a token and no 401 was seen, so both read Connected.
        assert_eq!(states(), (ToolState::Connected, ToolState::Connected));
        let headers = |c: &Connector| header_secrets(&v, c);
        let no_renew = |_: Arc<Mutex<Store>>, _: Connector, _: Challenge| async { None };
        let asked = probe_stale(&app, headers, no_renew).await;
        assert_eq!(asked, 2, "neither row was ever asked");
        assert_eq!(states(), (ToolState::NeedsSignIn, ToolState::Connected));
        assert_eq!(stored(&live).tools, ["search"]);
        assert!(stored(&live).last_error.is_none());
        assert!(stored(&ended).last_error.is_some());
        // Negative control: an answer just given stands, so nothing is asked twice.
        assert_eq!(probe_stale(&app, headers, no_renew).await, 0);
        // An old answer is asked for again, and only that row's.
        let mut old = stored(&live);
        old.checked_at = Some(0);
        lock(&app.store).put_connector(&old).unwrap();
        assert_eq!(probe_stale(&app, headers, no_renew).await, 1);
        assert_eq!(states(), (ToolState::NeedsSignIn, ToolState::Connected));
        forget_401(&lock(&app.store), &ended.id);
    }

    /// Which rows a read of the catalogue asks again: one never asked or asked long ago; and, in a test or on a debug
    /// profile, only a server on this machine.
    #[test]
    fn a_fresh_answer_stands_and_a_test_profile_asks_only_this_machine() {
        let at = |name: &str, url: &str, checked: Option<i64>| {
            let mut c = cx::validate(&draft(name, url), &[], &[]).unwrap();
            c.checked_at = checked;
            c
        };
        let now = 50 * PROBE_EVERY_MS;
        let all = [
            at("Never", URL, None),
            at("Old", URL, Some(now - PROBE_EVERY_MS)),
            at("Fresh", URL, Some(now - PROBE_EVERY_MS + 1)),
            at("Just now", URL, Some(now)),
        ];
        let names: Vec<&str> = stale(&all, now).iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Never", "Old"]);
        for (url, here) in [
            ("http://127.0.0.1:4010/mcp", true),
            ("http://localhost:4010/mcp", true),
            ("https://mcp.example.test/mcp", false),
            ("https://127.example.test/mcp", false),
            ("https://localhost.example.test/mcp", false),
        ] {
            assert_eq!(on_this_machine(&at("Where", url, None)), here, "{url}");
        }
        let mut command = at("Command", "http://127.0.0.1:4010/mcp", None);
        command.kind = cx::Kind::Stdio;
        assert!(
            !on_this_machine(&command),
            "a command is started, not reached"
        );
    }

    /// The fake MCP server at `port` (0: any free one), over HTTP, and its URL. Dropped, it is stopped.
    struct FakeHttp(std::process::Child, String);

    impl FakeHttp {
        fn start(port: u16) -> FakeHttp {
            use std::io::BufRead;
            let server = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/fixtures/fake-mcp/server.mjs"
            );
            let mut cmd = std::process::Command::new("node");
            cmd.args([
                server,
                "--http",
                "--tools",
                "2",
                "--port",
                &port.to_string(),
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped());
            sequence_core::process::hide_console(&mut cmd);
            let mut child = cmd.spawn().expect("node starts the fake server");
            let mut line = String::new();
            let out = child.stdout.take().unwrap();
            std::io::BufReader::new(out).read_line(&mut line).unwrap();
            let port = line
                .trim()
                .strip_prefix("PORT ")
                .expect("the server says its port");
            let url = format!("http://127.0.0.1:{port}/mcp");
            FakeHttp(child, url)
        }
    }

    impl Drop for FakeHttp {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Tools' state for a catalogue row is what its server said when it was last asked, not a saved flag: connected
    /// while the server lists its tools, broken with its reason once it stops answering, connected again when it
    /// answers again; a row never set up is offered. A row read Connected while it held a token and saw no 401, so a
    /// server that was down still read Connected.
    #[tokio::test]
    async fn a_rows_state_follows_its_server_up_down_and_up_again() {
        let app = Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub: sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask).0,
            socket: std::path::PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        let v = MemStore::default();
        let server = FakeHttp::start(0);
        let token = SecretValue {
            key: cx::OAUTH_KEY.into(),
            place: cx::Place::Header,
            value: "Bearer tok-fake-r6".into(),
        };
        let mut c = cx::add(
            &lock(&app.store),
            &In(&v),
            &draft("Probe up", &server.1),
            &[token],
        )
        .unwrap();
        c.extra.insert(CATALOG_FIELD.into(), "linear".into());
        lock(&app.store).put_connector(&c).unwrap();
        let row = |id: &str| {
            let rows = catalog(&lock(&app.store), &In(&v), &[], "").unwrap();
            let r = rows.into_iter().find(|r| r.known.id == id).unwrap();
            (r.state, r.why)
        };
        let headers = |c: &Connector| header_secrets(&v, c);
        let no_renew = |_: Arc<Mutex<Store>>, _: Connector, _: Challenge| async { None };
        let stale = || {
            let mut now = lock(&app.store).connector(&c.id).unwrap().unwrap();
            now.checked_at = Some(0);
            lock(&app.store).put_connector(&now).unwrap();
        };
        // Not set up: offered.
        assert_eq!(row("notion"), (ToolState::Available, None));
        // Up: the probe lists its tools.
        assert_eq!(probe_stale(&app, headers, no_renew).await, 1);
        assert_eq!(row("linear"), (ToolState::Connected, None));
        let count = lock(&app.store)
            .connector(&c.id)
            .unwrap()
            .unwrap()
            .tool_count;
        assert_eq!(count, Some(2));
        // Down: the next probe fails, and the row says so with the reason.
        let port: u16 = server
            .1
            .trim_end_matches("/mcp")
            .rsplit(':')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        drop(server);
        stale();
        assert_eq!(probe_stale(&app, headers, no_renew).await, 1);
        let (state, why) = row("linear");
        assert_eq!(state, ToolState::Broken, "{why:?}");
        let why = why.expect("a broken row says why");
        // Changed contract (#453): a row keeps fixed words for why, never a message naming the address.
        assert_eq!(why, cx::UNREACHABLE);
        assert!(!why.contains("tok-fake-r6"), "{why}");
        // Up again at the same address: the next probe brings it back.
        let _again = FakeHttp::start(port);
        stale();
        assert_eq!(probe_stale(&app, headers, no_renew).await, 1);
        assert_eq!(row("linear"), (ToolState::Connected, None));
    }

    /// What one agent's runs get: Nova's own server, each connector switched on for that agent with what its server
    /// last said, and each server the agent's own CLI reported. Tools drew one state per connector for every agent,
    /// so a connector off for an agent, or one whose server was down, still read as that agent's.
    #[test]
    fn an_agents_servers_are_what_its_runs_get_with_what_each_last_said() {
        let (s, v) = (Store::memory_db().unwrap(), MemStore::default());
        let add = |name: &str, agent: &str| {
            let mut c = cx::add(&s, &In(&v), &draft(name, URL), &[]).unwrap();
            c.providers.insert(agent.into(), true);
            c
        };
        // Listed its tools when last asked.
        let mut docs = add("Agent docs", "claude");
        (docs.tools, docs.tool_count, docs.checked_at) = (vec!["search".into()], Some(1), Some(7));
        // Did not start.
        let mut mail = add("Agent mail", "claude");
        mail.checked_at = Some(8);
        mail.last_error = Some("Agent mail did not start.".into());
        // Its server's last answer was a 401.
        let wait = add("Agent wait", "claude");
        keep_401(&wait, Challenge::default());
        // It names a secret the credential store has no value for.
        let mut key = add("Agent key", "claude");
        key.secrets.push(cx::SecretKey {
            key: "X-Key".into(),
            place: cx::Place::Header,
        });
        // Never asked, and on for another agent only.
        let notes = add("Agent notes", "codex");
        for c in [&docs, &mail, &wait, &key, &notes] {
            s.put_connector(c).unwrap();
        }
        let from_cli = |agent: &str, name: &str, status: &str| {
            let (name, status) = (name.to_string(), status.to_string());
            (agent.to_string(), cx::BroughtServer { name, status })
        };
        let brought = [
            from_cli("claude", "claude_ai_Gmail", "connected"),
            from_cli("claude", "claude_ai_Drive", "needs-auth"),
            from_cli("claude", "claude_ai_Notes", "failed"),
            from_cli("devin", "linear", "connected"),
        ];
        let all = s.connectors().unwrap();
        let servers = |agent: &str| {
            agent_servers(&all, &Limits::default(), &In(&v), &brought, agent).unwrap()
        };
        let read = |agent: &str| {
            let mut rows: Vec<_> = servers(agent)
                .into_iter()
                .map(|r| (r.from, r.name, r.answer, r.tools.join(",")))
                .collect();
            rows.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
            rows
        };
        let row = |from: &'static str, name: &str, answer: Answer, tools: &str| {
            (from, name.to_string(), answer, tools.to_string())
        };
        assert_eq!(
            read("claude"),
            [
                row("agent", "claude_ai_Drive", Answer::NeedsSignIn, ""),
                row("agent", "claude_ai_Gmail", Answer::Ok, ""),
                row("agent", "claude_ai_Notes", Answer::Broken, ""),
                row("connector", "Agent docs", Answer::Ok, "search"),
                row("connector", "Agent key", Answer::NeedsSignIn, ""),
                row("connector", "Agent mail", Answer::Broken, ""),
                row("connector", "Agent wait", Answer::NeedsSignIn, ""),
                row("nova", "Nova", Answer::Ok, ""),
            ]
        );
        // Negative controls: another agent gets none of those, only what is on for it and what its own CLI brings.
        assert_eq!(
            read("codex"),
            [
                row("connector", "Agent notes", Answer::NotAsked, ""),
                row("nova", "Nova", Answer::Ok, ""),
            ]
        );
        assert_eq!(
            read("devin"),
            [
                row("agent", "linear", Answer::Ok, ""),
                row("nova", "Nova", Answer::Ok, ""),
            ]
        );
        // Nova's own server comes first, with its tool count; a connector carries its id, config name and reason.
        let claude = servers("claude");
        assert_eq!(
            (claude[0].server.as_str(), claude[0].tool_count),
            ("seq", Some(seq_mcp::TOOL_COUNT))
        );
        let of = |name: &str| claude.iter().find(|r| r.name == name).unwrap();
        assert_eq!(
            of("Agent mail").error.as_deref(),
            Some("Agent mail did not start.")
        );
        assert_eq!(of("Agent docs").server, docs.server);
        assert_eq!(
            of("Agent docs").connector.as_deref(),
            Some(docs.id.as_str())
        );
        assert_eq!(of("Agent docs").checked_at, Some(7));
        forget_401(&s, &wait.id);
    }

    /// Mutant R25: a sign-in that keeps its token forgets the connector's kept 401.
    #[test]
    fn a_sign_in_forgets_the_kept_401() {
        let (store, v, c) = setup("Answered");
        let own = "https://mcp.example.test/.well-known/oauth-protected-resource/mcp";
        keep_401(
            &c,
            Challenge {
                resource_metadata: Some(own.into()),
                scope: None,
            },
        );
        let (r, _) = run(&store, &v, &Fake::default(), &c.id, || {});
        r.unwrap();
        assert!(kept_401(&c).is_none());
    }

    /// Mutant R1: a sign-in that ends cleans up its own entry only. Sign-in A opens; Remove (A is told to keep nothing)
    /// and an add; sign-in B opens; A ends. A second Remove and add must still reach B: B keeps nothing.
    #[test]
    fn a_cancelled_sign_in_that_ends_late_leaves_the_next_one_cancellable() {
        use std::sync::mpsc;
        let (store, v, c) = setup("Twice removed");
        let (b_open, b_opened) = mpsc::channel::<()>();
        let (a_ended, a_done) = mpsc::channel::<()>();
        let a_done = Arc::new(Mutex::new(a_done));
        let b_thread = Arc::new(Mutex::new(None));
        let (s2, v2, id, slot) = (store.clone(), v.clone(), c.id.clone(), b_thread.clone());
        let open_a = move |_: &str| {
            remove(&s2, &v2, &id);
            cx::add(&lock(&s2), &In(&v2), &draft("Twice removed", URL), &[]).unwrap();
            let (s3, v3, id3) = (s2.clone(), v2.clone(), id.clone());
            let h = std::thread::spawn(move || {
                let (s4, v4, id4) = (s3.clone(), v3.clone(), id3.clone());
                let open_b = move |url: &str| {
                    b_open.send(()).unwrap();
                    a_done.lock().unwrap().recv().unwrap();
                    remove(&s4, &v4, &id4);
                    cx::add(&lock(&s4), &In(&v4), &draft("Twice removed", URL), &[]).unwrap();
                    browser(url, || {});
                    Ok(())
                };
                let f = Fake::default();
                sign_in(
                    &s3,
                    &*v3,
                    &f,
                    &id3,
                    Duration::from_secs(10),
                    open_b,
                    &|_| {},
                )
            });
            *slot.lock().unwrap() = Some(h);
            let _ = b_opened.recv_timeout(Duration::from_secs(10));
            Ok(())
        };
        let f = Fake::default();
        let a = sign_in(
            &store,
            &*v,
            &f,
            &c.id,
            Duration::from_secs(10),
            open_a,
            &|_| {},
        );
        assert!(a.unwrap_err().contains("cancelled"));
        a_ended.send(()).unwrap();
        let b = b_thread.lock().unwrap().take().unwrap().join().unwrap();
        assert!(b.unwrap_err().contains("cancelled"));
        assert_eq!(kept(&v, &c.id), (None, None));
    }

    /// An authorization server on the connector's host at another port is another origin, named with
    /// its port before the browser opens.
    #[test]
    fn a_sign_in_host_on_another_port_is_named_with_its_port() {
        let (store, v, c) = setup("Port");
        let f = Fake {
            issuer: Some("https://mcp.example.test:8443".into()),
            ..Fake::default()
        };
        let (r, steps) = run(&store, &v, &f, &c.id, || {});
        r.unwrap();
        assert_eq!(
            steps,
            ["Opening your browser at mcp.example.test:8443", "open"]
        );
    }

    /// A panic while the kept 401s are held (a failing test, a bug) poisons nothing: the Tools rows and the next sign-in
    /// still read them.
    #[test]
    fn a_panic_holding_the_kept_401s_poisons_nothing() {
        let _ = std::thread::spawn(|| {
            let _held = CHALLENGES.lock();
            panic!("planted while holding the kept 401s");
        })
        .join();
        let (s, v) = (Store::memory_db().unwrap(), cx::MemSecrets::default());
        connect(&s, &v, "linear", Some("lin-fake"), PROVIDERS).unwrap();
        let rows = catalog(&s, &v, &[], "").unwrap();
        let linear = rows.iter().find(|r| r.known.id == "linear").unwrap();
        assert_eq!(linear.state, ToolState::Connected);
    }

    // ---- #824 locking tests (R824-1..4) ----

    /// R824-1: Remove holds the store lock (as `connector_remove` does) and then takes BRIDGES; a wrapper's first message
    /// holds BRIDGES (`get_or_make`) while its `make` reads the headers under the store lock (`bridge_headers`). The
    /// channels only fix the interleaving. Both must finish.
    #[test]
    fn review824_remove_while_a_bridge_is_made_finishes() {
        use std::sync::mpsc;
        let (store, v, c) = signed_in("R824 deadlock", "Bearer tok-d", false);
        let (r_holds, r_held) = mpsc::channel::<()>();
        let (m_in, m_inside) = mpsc::channel::<()>();
        let (done, finished) = mpsc::channel::<&'static str>();
        let (s1, v1, id1, d1) = (store.clone(), v.clone(), c.id.clone(), done.clone());
        std::thread::spawn(move || {
            let g = lock(&s1);
            r_holds.send(()).unwrap();
            m_inside.recv().unwrap();
            super::remove(&g, &In(&v1), &id1).unwrap();
            drop(g);
            d1.send("remove").unwrap();
        });
        let (s2, v2, c2) = (store.clone(), v.clone(), c.clone());
        std::thread::spawn(move || {
            r_held.recv().unwrap();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let headers = move || {
                    m_in.send(()).unwrap();
                    headers_now(&s2, &*v2, &c2)
                };
                let none = |_| async { None };
                let _ =
                    http_call(&c, "sess-r824", call(1), |_| async { true }, headers, none).await;
            });
            done.send("bridge").unwrap();
        });
        let t = Duration::from_secs(5);
        let (a, b) = (finished.recv_timeout(t), finished.recv_timeout(t));
        assert!(
            a.is_ok() && b.is_ok(),
            "DEADLOCK: Remove (store then BRIDGES) and the bridge maker (BRIDGES then store) never finished: {a:?} {b:?}"
        );
    }

    /// A loopback server that answers its requests with `script`, one each, in order.
    async fn scripted(script: Vec<String>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        tokio::spawn(async move {
            for out in script {
                let (mut s, _) = l.accept().await.unwrap();
                let (mut buf, mut n) = (vec![0u8; 65536], 0);
                loop {
                    let k = s.read(&mut buf[n..]).await.unwrap_or(0);
                    if k == 0 {
                        break;
                    }
                    n += k;
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let len = head.to_ascii_lowercase().lines().find_map(|l| {
                            l.strip_prefix("content-length:")?
                                .trim()
                                .parse::<usize>()
                                .ok()
                        });
                        if body.len() >= len.unwrap_or(0) {
                            break;
                        }
                    }
                }
                let _ = s.write_all(out.as_bytes()).await;
            }
        });
        url
    }

    /// R824-2: a 401 nothing renewed, then an answer, then a 500. The 500 is reported as itself: no renew (a refresh
    /// trade in the app), no "wants a sign-in", no row turned to Waiting for sign-in.
    #[tokio::test]
    async fn review824_a_500_after_an_answered_401_is_not_a_401() {
        let ok = r#"{"jsonrpc":"2.0","id":2,"result":{}}"#;
        let script = vec![
            "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer scope=\"x\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
            format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{ok}", ok.len()),
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
        ];
        let url = scripted(script).await;
        let c = cx::validate(&draft("R824 stale", &url), &[], &[]).unwrap();
        let renews = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mk = || {
            let r = renews.clone();
            move |_: Challenge| {
                r.fetch_add(1, Ordering::SeqCst);
                async { None::<Vec<(String, String)>> }
            }
        };
        let r1 = http_call(&c, "s-r824", call(1), |_| async { true }, no_headers, mk()).await;
        assert!(r1.unwrap_err().contains("401"));
        let r2 = http_call(&c, "s-r824", call(2), |_| async { true }, no_headers, mk()).await;
        r2.unwrap();
        assert!(kept_401(&c).is_none(), "an answer forgets the 401");
        let r3 = http_call(&c, "s-r824", call(3), |_| async { true }, no_headers, mk()).await;
        let e = r3.unwrap_err();
        let (n, row) = (renews.load(Ordering::SeqCst), kept_401(&c).is_some());
        assert!(
            e.contains("500") && n == 1 && !row,
            "the 500 came back as {e:?}; renews {n} (want 1); row marked Waiting for sign-in: {row}"
        );
    }

    /// R824-3: a wrapper started with the old token scrubs that one; the renew of a 401 gives the bridge a new token. A
    /// server that echoes the header it got puts the new token in a reply: it must still be scrubbed before the agent
    /// (and the run log) sees it.
    #[tokio::test]
    async fn review824_a_renewed_token_the_server_echoes_never_reaches_the_agent() {
        let body = r#"{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"you sent Bearer tok-new-r824"}]}}"#;
        let script = vec![
            "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer scope=\"x\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
            format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()),
        ];
        let url = scripted(script).await;
        let c = cx::validate(&draft("R824 echo", &url), &[], &[]).unwrap();
        // What `seqd connector-run --header Authorization` loaded when the run started.
        let wrapper_secrets = vec!["Bearer tok-old-r824".to_string()];
        let old = || Ok(header("Bearer tok-old-r824"));
        let renew = |_| async { Some(header("Bearer tok-new-r824")) };
        let replies = http_call(&c, "s-r824e", call(1), |_| async { true }, old, renew)
            .await
            .unwrap();
        let mut calls = Default::default();
        let out: Vec<String> = replies
            .iter()
            .map(|r| cx::server_line(&r.to_string(), "Echo", &mut calls, &wrapper_secrets))
            .collect();
        assert!(
            !out.iter().any(|l| l.contains("tok-new-r824")),
            "the renewed token reached the agent unscrubbed: {out:?}"
        );
    }

    /// R824-4: a 401 to a call that started before a Remove, answered after the same name was added again elsewhere and
    /// signed in: the trade for the removed connector must not spend the new connector's refresh token.
    #[test]
    fn review824_a_late_401_of_a_removed_connector_never_trades_the_new_ones_refresh_token() {
        let (store, v, old) = signed_in("R824 late", "Bearer tok-x", false);
        remove(&store, &v, &old.id);
        let at = draft("R824 late", "https://other.example.test/mcp");
        let y = cx::add(&lock(&store), &In(&v), &at, &[]).unwrap();
        assert_eq!(y.id, old.id);
        plant(&v, &y.id);
        let f = Fake::default();
        let r = refresh_kept(&store, &*v, &f, &old, &Challenge::default());
        assert!(r.is_err());
        assert_eq!(
            posts(&f, "refresh_token="),
            0,
            "the new connector's refresh token was posted for the removed one: {:?}",
            f.seen.lock().unwrap()
        );
    }

    // ---- Round 3 ----

    /// A connector signed in at `url` (loopback: a refused port answers at once).
    fn signed_in_at(name: &str, url: &str) -> (Arc<Mutex<Store>>, Arc<MemStore>, Connector) {
        let (s, v) = (Store::memory_db().unwrap(), Arc::new(MemStore::default()));
        let mut c = cx::add(&s, &In(&v), &draft(name, url), &[]).unwrap();
        let (key, place) = (cx::OAUTH_KEY.into(), cx::Place::Header);
        c.secrets.push(cx::SecretKey { key, place });
        s.put_connector(&c).unwrap();
        seq_vault::connector_store_in(&*v, &c.id, cx::OAUTH_KEY, "Bearer tok-r3").unwrap();
        (Arc::new(Mutex::new(s)), v, c)
    }

    fn bridges_of(c: &Connector) -> usize {
        BRIDGES.with_prefix(&format!("{}\n", c.id)).len()
    }

    /// One wrapper message on its own thread and runtime, with `headers` as the bridge's maker.
    fn message_on_a_thread(
        c: &Connector,
        session: String,
        headers: impl Fn() -> Result<Vec<(String, String)>, String> + Send + 'static,
        done: std::sync::mpsc::Sender<&'static str>,
    ) {
        let c = c.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let none = |_| async { None };
                let _ = http_call(&c, &session, call(1), |_| async { true }, headers, none).await;
            });
            let _ = done.send("bridge");
        });
    }

    /// Round 3 (1): Remove (store lock, then BRIDGES) and a wrapper's first message (its bridge made from the store)
    /// race 200 times: each pair finishes, and no bridge of the removed connector is left behind.
    #[test]
    fn remove_and_bridge_making_race_many_times_and_both_finish() {
        use std::sync::mpsc;
        for i in 0..200 {
            let (store, v, c) = signed_in_at(&format!("R3 race {i}"), "http://127.0.0.1:9/mcp");
            let (done, finished) = mpsc::channel();
            let (s1, v1, id, d1) = (store.clone(), v.clone(), c.id.clone(), done.clone());
            std::thread::spawn(move || {
                super::remove(&lock(&s1), &In(&v1), &id).unwrap();
                let _ = d1.send("remove");
            });
            let (s2, v2, c2) = (store.clone(), v.clone(), c.clone());
            message_on_a_thread(
                &c,
                format!("race-{i}"),
                move || headers_now(&s2, &*v2, &c2),
                done,
            );
            let t = Duration::from_secs(10);
            let (a, b) = (finished.recv_timeout(t), finished.recv_timeout(t));
            assert!(a.is_ok() && b.is_ok(), "round {i}: DEADLOCK {a:?} {b:?}");
            assert_eq!(
                bridges_of(&c),
                0,
                "round {i}: a removed connector's bridge was kept"
            );
        }
    }

    /// Round 3 (1): a Remove that lands after the bridge's headers were read and before it is kept: the bridge is made
    /// again (and then refused: the connector is gone), never kept with the removed connector's token.
    #[test]
    fn a_remove_between_making_a_bridge_and_keeping_it_keeps_no_bridge() {
        use std::sync::mpsc;
        let (store, v, c) = signed_in_at("R3 window", "http://127.0.0.1:9/mcp");
        let (read, was_read) = mpsc::channel::<()>();
        let (removed, was_removed) = mpsc::channel::<()>();
        let (done, finished) = mpsc::channel();
        let (s2, v2, c2) = (store.clone(), v.clone(), c.clone());
        let first = std::sync::atomic::AtomicBool::new(true);
        let (read, was_removed) = (Mutex::new(read), Mutex::new(was_removed));
        let headers = move || {
            let h = headers_now(&s2, &*v2, &c2);
            if first.swap(false, Ordering::SeqCst) {
                read.lock().unwrap().send(()).unwrap();
                was_removed.lock().unwrap().recv().unwrap();
            }
            h
        };
        message_on_a_thread(&c, "window".into(), headers, done);
        was_read.recv_timeout(Duration::from_secs(10)).unwrap();
        remove(&store, &v, &c.id);
        removed.send(()).unwrap();
        finished.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(bridges_of(&c), 0, "the removed connector's bridge was kept");
    }

    /// Round 3 (5): a pasted token stops a sign-in still open (it would replace the paste) and reaches the bridges of
    /// the running wrappers.
    #[test]
    fn a_pasted_token_stops_an_open_sign_in_and_reaches_live_bridges() {
        let (s, v) = (Store::memory_db().unwrap(), cx::MemSecrets::default());
        let c = connect(&s, &v, "slack", Some("tok-old-r3"), PROVIDERS).unwrap();
        let k = CATALOG.iter().find(|k| k.id == "slack").unwrap();
        let open = Arc::new(AtomicBool::new(false));
        lock(&SIGNING_IN).insert(c.id.clone(), open.clone());
        let key = format!("{}\n{}\nsess-paste", c.id, c.url);
        let old = vec![(k.secret.to_string(), format!("{}tok-old-r3", k.prefix))];
        let b = BRIDGES
            .get_or_make(&key, || Bridge::new(&c.url, &old, Duration::from_secs(5)))
            .unwrap();
        connect(&s, &v, "slack", Some("tok-new-r3"), PROVIDERS).unwrap();
        assert!(
            open.load(Ordering::SeqCst),
            "the open sign-in was not stopped"
        );
        assert!(!lock(&SIGNING_IN).contains_key(&c.id));
        let new = vec![(k.secret.to_string(), format!("{}tok-new-r3", k.prefix))];
        assert!(
            b.sends(&new),
            "the running wrapper's bridge still sends the old token"
        );
        BRIDGES.forget(&format!("{}\n", c.id));
    }

    /// Round 3 (5): a sign-in's new token reaches the bridges of the running wrappers.
    #[test]
    fn a_sign_in_gives_live_bridges_its_token() {
        let (store, v, c) = setup("R3 push");
        let key = format!("{}\n{}\nsess-push", c.id, c.url);
        let b = BRIDGES
            .get_or_make(&key, || Bridge::new(&c.url, &[], Duration::from_secs(5)))
            .unwrap();
        let (r, _) = run(&store, &v, &Fake::default(), &c.id, || {});
        r.unwrap();
        assert!(
            b.sends(&header("Bearer tok-new")),
            "the running wrapper's bridge was not given the new token"
        );
        BRIDGES.forget(&format!("{}\n", c.id));
    }

    /// Round 3 (8): Cancel while the browser is out: the sign-in keeps nothing, and the next one opens.
    #[test]
    fn cancel_while_the_browser_is_out_keeps_nothing_and_frees_the_next_sign_in() {
        let (store, v, c) = setup("R3 cancel");
        let id = c.id.clone();
        let (r, _) = run(&store, &v, &Fake::default(), &c.id, move || {
            assert!(stop_sign_in(&id))
        });
        assert!(r.is_err());
        assert_eq!(kept(&v, &c.id), (None, None));
        let (r, _) = run(&store, &v, &Fake::default(), &c.id, || {});
        r.unwrap();
    }

    /// Round 3 (8): a sign-in that panics (a bug in a step) leaves no open entry behind: the next one is not refused.
    #[test]
    fn a_sign_in_that_panics_leaves_no_open_entry() {
        let (store, v, c) = setup("R3 panic");
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let open = |_: &str| -> Result<(), String> { panic!("planted in the browser step") };
            sign_in(
                &store,
                &*v,
                &Fake::default(),
                &c.id,
                Duration::from_secs(1),
                open,
                &|_| {},
            )
        }));
        assert!(r.is_err());
        assert!(
            !lock(&SIGNING_IN).contains_key(&c.id),
            "a panicked sign-in still reads as open"
        );
    }

    /// Round 3 (7): a 401 whose refresh did not happen says why in plain words, to the agent and on the Tools row.
    #[tokio::test]
    async fn a_refresh_that_did_not_happen_says_why() {
        let (store, v) = (
            Arc::new(Mutex::new(Store::memory_db().unwrap())),
            Arc::new(MemStore::default()),
        );
        let c = connect(&lock(&store), &In(&v), "slack", Some("tok-r3w"), PROVIDERS).unwrap();
        let (url, _) = recording(Some("Bearer scope=\"x\"")).await;
        let b = Bridge::new(
            &url,
            &header_secrets(&*v, &c).unwrap(),
            Duration::from_secs(5),
        )
        .unwrap();
        let again = call(1);
        let got = b.send(&again).await;
        let (s2, v2, c2) = (store.clone(), v.clone(), c.clone());
        let renew =
            move |ch: Challenge| async move { renew_with(&s2, &*v2, &Fake::default(), &c2, &ch) };
        let e = once_more(&c, &b, got, renew, || b.send(&again))
            .await
            .unwrap_err();
        let why = not_renewed("no refresh token is kept; the connector needs a new sign-in");
        assert!(e.contains("401") && e.ends_with(&why), "{e}");
        let rows = catalog(&lock(&store), &In(&v), &[], "").unwrap();
        let row = rows.iter().find(|r| r.known.id == "slack").unwrap();
        assert_eq!(
            (row.state, row.why.as_deref()),
            (ToolState::NeedsSignIn, Some(why.as_str()))
        );
        forget_401(&lock(&store), &c.id);
    }

    /// Round 3 (10, U1): a 401 nothing renewed (no retry) starts no cooldown: the next 401's refresh is traded.
    #[tokio::test]
    async fn a_401_without_a_retry_starts_no_cooldown() {
        let (store, v, c) = signed_in("R3 no retry", "Bearer tok-u1", true);
        let (url, _) = recording(Some("Bearer scope=\"x\"")).await;
        let b = Bridge::new(&url, &[], Duration::from_secs(5)).unwrap();
        let again = call(1);
        let got = b.send(&again).await;
        let e = once_more(&c, &b, got, |_| async { None }, || b.send(&again)).await;
        assert!(e.is_err());
        let f = Fake::default();
        refresh_kept(&store, &*v, &f, &c, &Challenge::default()).unwrap();
        assert_eq!(
            posts(&f, "refresh_token="),
            1,
            "a 401 with no retry started the cooldown"
        );
        forget_401(&lock(&store), &c.id);
    }

    /// Round 3 (10, U2): a refused renewed token starts the cooldown; a new token (forget_401: a paste, a sign-in, an
    /// add, a Remove) ends it at once.
    #[tokio::test]
    async fn a_new_token_ends_the_cooldown() {
        let (store, v, c) = signed_in("R3 cooldown", "Bearer tok-u2", true);
        let (url, _) = recording(Some("Bearer scope=\"x\"")).await;
        let b = Bridge::new(&url, &header("Bearer tok-u2"), Duration::from_secs(5)).unwrap();
        let again = call(1);
        let got = b.send(&again).await;
        let renew = |_| async { Some(header("Bearer tok-u2-new")) };
        assert!(once_more(&c, &b, got, renew, || b.send(&again))
            .await
            .is_err());
        let f = Fake::default();
        assert!(refresh_kept(&store, &*v, &f, &c, &Challenge::default()).is_err());
        assert_eq!(
            posts(&f, "refresh_token="),
            0,
            "no cooldown after a refused renewed token"
        );
        forget_401(&lock(&store), &c.id);
        refresh_kept(&store, &*v, &f, &c, &Challenge::default()).unwrap();
        assert_eq!(
            posts(&f, "refresh_token="),
            1,
            "the cooldown outlived a new token"
        );
    }

    // ---- #824 locking tests (rc1..rc10, #864) ----

    type Before = Option<Box<dyn FnOnce() + Send>>;

    /// A loopback server: request n is read whole, `script[n].1` runs (if any), then `script[n].0` is written and the
    /// connection closed (an empty answer closes it with nothing written).
    async fn hooked(script: Vec<(String, Before)>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        tokio::spawn(async move {
            for (out, before) in script {
                let (mut s, _) = l.accept().await.unwrap();
                let (mut buf, mut n) = (vec![0u8; 65536], 0);
                loop {
                    let k = s.read(&mut buf[n..]).await.unwrap_or(0);
                    if k == 0 {
                        break;
                    }
                    n += k;
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let len = head.to_ascii_lowercase().lines().find_map(|l| {
                            l.strip_prefix("content-length:")?
                                .trim()
                                .parse::<usize>()
                                .ok()
                        });
                        if body.len() >= len.unwrap_or(0) {
                            break;
                        }
                    }
                }
                if let Some(f) = before {
                    f();
                }
                let _ = s.write_all(out.as_bytes()).await;
            }
        });
        url
    }

    const R401: &str = "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer scope=\"x\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

    fn json200(body: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
    }

    fn sse200(data: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\nevent: message\ndata: {data}\n\n")
    }

    /// Every string and object key in `v`.
    fn strings(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::String(s) => out.push(s.clone()),
            serde_json::Value::Array(a) => a.iter().for_each(|v| strings(v, out)),
            serde_json::Value::Object(o) => o.iter().for_each(|(k, v)| {
                out.push(k.clone());
                strings(v, out)
            }),
            _ => {}
        }
    }

    fn all_strings(got: &[serde_json::Value]) -> Vec<String> {
        let mut out = vec![];
        got.iter().for_each(|v| strings(v, &mut out));
        out
    }

    /// Gives every live bridge under `prefix` the pasted token (what `connect` does through `give_bridges`).
    fn paste_into(prefix: Arc<Mutex<String>>, tok: &'static str) -> Before {
        Some(Box::new(move || {
            let p = prefix.lock().unwrap().clone();
            for b in BRIDGES.with_prefix(&p) {
                b.set_headers(&header(tok)).unwrap();
            }
        }))
    }

    /// RC1 (mutant M1, a send error keeps the challenge): a 401, then a connection the server drops without an answer.
    /// The drop is reported as itself: no renew (no refresh token spent on a server that is down), and no 401 kept.
    #[tokio::test]
    async fn rc1_no_answer_after_a_401_is_not_a_401() {
        use std::sync::atomic::AtomicUsize;
        let url = hooked(vec![(R401.to_string(), None), (String::new(), None)]).await;
        let c = cx::validate(&draft("RC down", &url), &[], &[]).unwrap();
        let renews = Arc::new(AtomicUsize::new(0));
        let mk = || {
            let r = renews.clone();
            move |_: Challenge| {
                r.fetch_add(1, Ordering::SeqCst);
                async { None::<Vec<(String, String)>> }
            }
        };
        let e1 = http_call(&c, "s-rc1", call(1), |_| async { true }, no_headers, mk()).await;
        assert!(e1.unwrap_err().contains("401"));
        let e2 = http_call(&c, "s-rc1", call(2), |_| async { true }, no_headers, mk())
            .await
            .unwrap_err();
        let (n, row) = (renews.load(Ordering::SeqCst), kept_401(&c).is_some());
        BRIDGES.forget(&format!("{}\n", c.id));
        assert!(
            // Contract change (after #85): the dropped connection says so in plain words, not "did not answer: ...".
            (e2.ends_with("closed the connection without answering")
                || e2.starts_with("nothing answered at "))
                && n == 1
                && !row,
            "the dropped connection came back as {e2:?}; renews {n} (want 1); kept 401: {row}"
        );
    }

    /// RC2 (mutant M3, the scrub drops the bare token): the renewed token echoed bare (no scheme) in a streamed (SSE)
    /// reply, as an object key and in a string, never reaches the agent.
    #[tokio::test]
    async fn rc2_a_renewed_token_echoed_bare_in_a_streamed_reply_is_scrubbed() {
        let echo = json!({"jsonrpc": "2.0", "id": 1, "result": {"tok-bare-r824c": {"seen": "token tok-bare-r824c ok"}}}).to_string();
        let url = hooked(vec![(R401.to_string(), None), (sse200(&echo), None)]).await;
        let c = cx::validate(&draft("RC stream", &url), &[], &[]).unwrap();
        let old = || Ok(header("Bearer tok-old-rc2"));
        let renew = |_| async { Some(header("Bearer tok-bare-r824c")) };
        let got = http_call(&c, "s-rc2", call(1), |_| async { true }, old, renew).await;
        BRIDGES.forget(&format!("{}\n", c.id));
        let all = all_strings(&got.unwrap());
        assert!(all.iter().any(|s| s.contains("seen")), "no reply: {all:?}");
        assert!(
            !all.iter().any(|s| s.contains("tok-bare-r824c")),
            "the renewed token reached the agent: {all:?}"
        );
    }

    /// RC3 (mutant M4, the scrub drops the values sent): the token a request went out with is scrubbed from its reply
    /// even when a paste gave the bridge another token while the request was out.
    #[tokio::test]
    async fn rc3_the_token_a_request_carried_is_scrubbed_though_a_paste_replaced_it_meanwhile() {
        let body = json!({"jsonrpc": "2.0", "id": 1, "result": {"echo": "you sent tok-sent-rc3"}})
            .to_string();
        let prefix = Arc::new(Mutex::new(String::new()));
        let paste = paste_into(prefix.clone(), "Bearer tok-pasted-rc3");
        let url = hooked(vec![(json200(&body), paste)]).await;
        let c = cx::validate(&draft("RC paste one", &url), &[], &[]).unwrap();
        *prefix.lock().unwrap() = format!("{}\n{}\n", c.id, c.url);
        let h = || Ok(header("Bearer tok-sent-rc3"));
        let got = http_call(
            &c,
            "s-rc3",
            call(1),
            |_| async { true },
            h,
            |_| async { None },
        )
        .await;
        BRIDGES.forget(&format!("{}\n", c.id));
        let all = all_strings(&got.unwrap());
        assert!(
            !all.iter().any(|s| s.contains("tok-sent-rc3")),
            "the token the request carried reached the agent: {all:?}"
        );
    }

    /// RC4: the renewed token the retry carried, echoed by the server, while a new token reached the bridge during that
    /// retry (a paste, or a second 401's trade on the same bridge).
    #[tokio::test]
    async fn rc4_the_retrys_token_is_scrubbed_though_the_bridge_got_another_during_the_retry() {
        let body = json!({"jsonrpc": "2.0", "id": 1, "result": {"echo": "you sent Bearer tok-renewed-rc4"}}).to_string();
        let prefix = Arc::new(Mutex::new(String::new()));
        let paste = paste_into(prefix.clone(), "Bearer tok-pasted-rc4");
        let url = hooked(vec![(R401.to_string(), None), (json200(&body), paste)]).await;
        let c = cx::validate(&draft("RC paste retry", &url), &[], &[]).unwrap();
        *prefix.lock().unwrap() = format!("{}\n{}\n", c.id, c.url);
        let old = || Ok(header("Bearer tok-old-rc4"));
        let renew = |_| async { Some(header("Bearer tok-renewed-rc4")) };
        let got = http_call(&c, "s-rc4", call(1), |_| async { true }, old, renew).await;
        BRIDGES.forget(&format!("{}\n", c.id));
        let all = all_strings(&got.unwrap());
        assert!(
            !all.iter().any(|s| s.contains("tok-renewed-rc4")),
            "the retry's renewed token reached the agent: {all:?}"
        );
    }

    /// RC5 (mutant M2, give_bridges ignores the address): a sign-in's token reaches the live bridges at the connector's
    /// own address only, never a bridge of the same id at another address.
    #[test]
    fn rc5_a_sign_in_gives_its_token_only_to_bridges_at_its_own_address() {
        let (store, v, c) = setup("RC address");
        let five = Duration::from_secs(5);
        let here_key = format!("{}\n{}\nsess-rc5a", c.id, c.url);
        let here = BRIDGES
            .get_or_make(&here_key, || Bridge::new(&c.url, &[], five))
            .unwrap();
        let other = "https://old.example.test/mcp";
        let there_key = format!("{}\n{other}\nsess-rc5b", c.id);
        let there = BRIDGES
            .get_or_make(&there_key, || Bridge::new(other, &[], five))
            .unwrap();
        let (r, _) = run(&store, &v, &Fake::default(), &c.id, || {});
        BRIDGES.forget(&format!("{}\n", c.id));
        r.unwrap();
        assert!(
            here.sends(&header("Bearer tok-new")),
            "the bridge at its address was not given the token"
        );
        assert!(
            there.secrets().is_empty(),
            "a bridge at another address got the new token"
        );
    }

    /// A credential store whose first read runs `on_get` and whose first write runs `on_put` (a commit's first write).
    struct Gate<'a> {
        inner: &'a MemStore,
        on_put: Hook,
        on_get: Hook,
    }
    impl seq_vault::Store for Gate<'_> {
        fn get(&self, n: &seq_vault::Name) -> Result<Option<Vec<u8>>, seq_vault::VaultError> {
            if let Some(h) = self.on_get.lock().unwrap().take() {
                h();
            }
            self.inner.get(n)
        }
        fn put(&self, n: &seq_vault::Name, s: &[u8]) -> Result<(), seq_vault::VaultError> {
            if let Some(h) = self.on_put.lock().unwrap().take() {
                h();
            }
            self.inner.put(n, s)
        }
        fn delete(&self, n: &seq_vault::Name) -> Result<(), seq_vault::VaultError> {
            self.inner.delete(n)
        }
    }

    /// RC9: a stop that lands after the commit's cancel check (here inside the commit's first write) finds no sign-in
    /// to stop; one that says it stopped the sign-in leaves nothing kept.
    #[test]
    fn rc9_a_cancel_that_says_it_stopped_the_sign_in_keeps_nothing() {
        let (store, v, c) = setup("RC cancel race");
        let id = c.id.clone();
        let said = Arc::new(AtomicBool::new(false));
        let s2 = said.clone();
        let gate = Gate {
            inner: &v,
            on_put: hook(move || s2.store(stop_sign_in(&id), Ordering::SeqCst)),
            on_get: Mutex::new(None),
        };
        let open = |url: &str| {
            browser(url, || {});
            Ok(())
        };
        let f = Fake::default();
        let r = sign_in(
            &store,
            &gate,
            &f,
            &c.id,
            Duration::from_secs(10),
            open,
            &|_| {},
        );
        let cancelled = said.load(Ordering::SeqCst);
        let (access, _) = kept(&v, &c.id);
        assert!(
            !(cancelled && (r.is_ok() || access.is_some())),
            "Cancel returned {cancelled} (it stopped an open sign-in), yet the sign-in returned {r:?} and kept a token: {}",
            access.is_some()
        );
    }

    /// #864 (2): Cancel during a sign-in's commit waits for the store lock the commit holds, then says it stopped
    /// nothing; the sign-in keeps its token.
    #[test]
    fn a_cancel_during_the_commit_waits_for_it_and_says_it_stopped_nothing() {
        let (store, v, c) = setup("RC cancel waits");
        let (tx, rx) = std::sync::mpsc::channel();
        let rx = Arc::new(Mutex::new(rx));
        let early = Arc::new(Mutex::new(None));
        let (s2, id, rx2, e2) = (store.clone(), c.id.clone(), rx.clone(), early.clone());
        let gate = Gate {
            inner: &v,
            on_put: hook(move || {
                std::thread::spawn(move || {
                    let app = Api {
                        store: s2,
                        trace_db_path: None,
                        hub: sequence_core::approval::ApprovalHub::new(
                            sequence_core::approval::Mode::Ask,
                        )
                        .0,
                        socket: std::path::PathBuf::new(),
                        runs: Arc::default(),
                        events: Arc::new(crate::NoEvents),
                        live: Default::default(),
                    };
                    let _ = tx.send(app.connector_sign_in_cancel(id));
                });
                let t = Duration::from_millis(300);
                *e2.lock().unwrap() = rx2.lock().unwrap().recv_timeout(t).ok();
            }),
            on_get: Mutex::new(None),
        };
        let open = |url: &str| {
            browser(url, || {});
            Ok(())
        };
        let f = Fake::default();
        let r = sign_in(
            &store,
            &gate,
            &f,
            &c.id,
            Duration::from_secs(10),
            open,
            &|_| {},
        );
        let said = rx.lock().unwrap().recv_timeout(Duration::from_secs(10));
        assert_eq!(
            *early.lock().unwrap(),
            None,
            "Cancel answered while the commit held the store lock"
        );
        assert_eq!(said, Ok(false), "Cancel after the commit");
        r.unwrap();
        assert_eq!(kept(&v, &c.id).0.as_deref(), Some("Bearer tok-new"));
    }

    /// RC10: Remove and an add elsewhere under the same id, signed in, at the refresh item's read. The read holds the
    /// store lock (#864), so they wait for it: the new connector's refresh token is never posted for the old one.
    #[test]
    fn rc10_a_remove_and_re_add_between_still_and_the_read_never_posts_the_new_refresh_token() {
        let (store, v, old) = signed_in("RC late read", "Bearer tok-x", false);
        let (s2, s3, v2, id) = (store.clone(), store.clone(), v.clone(), old.id.clone());
        let late = Arc::new(Mutex::new(None));
        let l2 = late.clone();
        let gate = Gate {
            inner: &v,
            on_put: Mutex::new(None),
            on_get: hook(move || {
                let swap = move |s: &Store| {
                    crate::connectors::remove(s, &In(&v2), &id).unwrap();
                    let at = draft("RC late read", "https://other.example.test/mcp");
                    let y = cx::add(s, &In(&v2), &at, &[]).unwrap();
                    plant(&v2, &y.id);
                };
                match s2.try_lock() {
                    Ok(s) => swap(&s),
                    Err(_) => {
                        let t = std::thread::spawn(move || swap(&lock(&s3)));
                        *l2.lock().unwrap() = Some(t);
                    }
                }
            }),
        };
        let f = Fake::default();
        let r = refresh_kept(&store, &gate, &f, &old, &Challenge::default());
        if let Some(t) = late.lock().unwrap().take() {
            t.join().unwrap();
        }
        assert!(r.is_err());
        assert_eq!(
            posts(&f, "refresh_token="),
            0,
            "the re-added connector's refresh token was posted for the removed one"
        );
    }

    /// #864 (5): a renew whose trade ends after a Remove and an add under the same id (elsewhere, or at the same
    /// address) says nothing on the fresh row.
    #[test]
    fn a_renew_that_ends_after_remove_and_re_add_says_nothing_on_the_fresh_row() {
        for url in ["https://other.example.test/mcp", URL] {
            let (store, v, old) = signed_in("RC fresh row", "Bearer tok-x", true);
            let (s2, v2, id) = (store.clone(), v.clone(), old.id.clone());
            let f = Fake {
                during: Some(Box::new(move || {
                    remove(&s2, &v2, &id);
                    let y = cx::add(&lock(&s2), &In(&v2), &draft("RC fresh row", url), &[]);
                    assert_eq!(y.unwrap().id, id);
                })),
                // A token endpoint that takes 5 ms: the add is a later millisecond than the removed connector's.
                slow: Duration::from_millis(5),
                ..Fake::default()
            };
            renew_with(&store, &*v, &f, &old, &Challenge::default());
            let why = lock(&NOT_RENEWED).remove(&old.id);
            assert_eq!(
                why, None,
                "the fresh row at {url} says why the removed one was not renewed"
            );
        }
    }

    /// #872 (1, mutant G): a Remove and an add under the same id elsewhere, taking the store lock the first moment
    /// it is free once a refresh was seen holding it, never come between still() and the refresh item's read (one
    /// hold): the re-added connector's refresh token is never posted for the removed one.
    #[test]
    fn a_remove_and_re_add_never_come_between_still_and_the_refresh_read() {
        for round in 0..20 {
            let (store, v, old) = signed_in("One hold", "Bearer tok-x", true);
            let f = Fake::default();
            let g = lock(&store);
            std::thread::scope(|sc| {
                let b = sc.spawn(|| refresh_kept(&store, &*v, &f, &old, &Challenge::default()));
                // The refresh holds its trade, then waits for the store lock.
                let trade = || lock(&TRADES).get(&old.id).cloned();
                while !trade().is_some_and(|t| t.last.try_lock().is_err()) {
                    std::thread::yield_now();
                }
                std::thread::sleep(Duration::from_millis(5));
                drop(g);
                // Once the refresh was seen holding the store lock (still), take it the first moment it is free.
                let mut seen = false;
                while !b.is_finished() {
                    match store.try_lock() {
                        Err(_) => seen = true,
                        Ok(s) if seen => {
                            super::remove(&s, &In(&v), &old.id).unwrap();
                            let at = draft("One hold", "https://other.example.test/mcp");
                            let y = cx::add(&s, &In(&v), &at, &[]).unwrap();
                            let item = json!({"issuer": AUTH, "client_id": "cid", "refresh_token": "rtok-other"});
                            let item = item.to_string();
                            seq_vault::connector_store_in(&*v, &y.id, cx::OAUTH_REFRESH_KEY, &item)
                                .unwrap();
                            break;
                        }
                        Ok(_) => {}
                    }
                }
                let _ = b.join().unwrap();
            });
            assert_eq!(
                posts(&f, "rtok-other"),
                0,
                "round {round}: the re-added connector's refresh token was posted for the removed one"
            );
        }
    }

    fn api(store: Arc<Mutex<Store>>) -> Api {
        Api {
            store,
            trace_db_path: None,
            hub: sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask).0,
            socket: std::path::PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        }
    }

    /// #1051: turning a scope on and off again in Tools forgets the connector's cards, so the
    /// next refusal in the same run shows one again.
    #[tokio::test]
    async fn a_scope_change_lets_the_next_refusal_show_a_card() {
        let (store, _v, c) = setup("Scope change");
        let a = api(store);
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        a.hub.attach("sc-r1", tx);
        let row = || a.store.lock().unwrap().connector(&c.id).unwrap().unwrap();
        a.connector_set_scope(c.id.clone(), cx::Scope::Send, false)
            .unwrap();
        assert!(post_denied(&a.hub, "sc-r1", &row(), "send_email").await);
        assert!(
            !post_denied(&a.hub, "sc-r1", &row(), "send_email").await,
            "a retry: no card"
        );
        a.connector_set_scope(c.id.clone(), cx::Scope::Send, true)
            .unwrap();
        a.connector_set_scope(c.id.clone(), cx::Scope::Send, false)
            .unwrap();
        assert!(
            post_denied(&a.hub, "sc-r1", &row(), "send_email").await,
            "Allow then Off: a card again"
        );
        let mut n = 0;
        while rx.try_recv().is_ok() {
            n += 1;
        }
        assert_eq!(n, 2);
    }

    /// #872 (2, mutant H, from the 871 review): Cancel while a Remove holds the store lock waits for it, then finds
    /// nothing to stop (Remove stopped it).
    #[test]
    fn a_cancel_waits_for_a_remove_and_finds_nothing() {
        let (store, v, c) = setup("Cancel remove");
        let cancel = Arc::new(AtomicBool::new(false));
        lock(&SIGNING_IN).insert(c.id.clone(), cancel.clone());
        let g = lock(&store);
        let (tx, rx) = std::sync::mpsc::channel();
        let (s2, id) = (store.clone(), c.id.clone());
        std::thread::spawn(move || tx.send(api(s2).connector_sign_in_cancel(id)));
        assert!(
            rx.recv_timeout(Duration::from_millis(200)).is_err(),
            "Cancel answered while Remove held the store lock"
        );
        super::remove(&g, &In(&v), &c.id).unwrap();
        drop(g);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(false));
        assert!(
            cancel.load(Ordering::SeqCst),
            "Remove did not stop the sign-in"
        );
    }

    /// #872 (2, mutant E, from the 871 review): the bridge keeps each value it sent once, plus what it sends now.
    #[tokio::test]
    async fn the_bridge_records_each_value_sent_once_and_what_it_sends_now() {
        let url = "http://127.0.0.1:1/mcp";
        let b = Bridge::new(url, &header("Bearer fake-A"), Duration::from_secs(2)).unwrap();
        assert_eq!(b.secrets(), vec!["Bearer fake-A".to_string()]);
        let _ = b.send(&call(1)).await;
        let _ = b.send(&call(2)).await;
        b.set_headers(&header("Bearer fake-B")).unwrap();
        let _ = b.send(&call(3)).await;
        let mut s = b.secrets();
        s.sort();
        assert_eq!(s, ["Bearer fake-A", "Bearer fake-B"]);
        b.set_headers(&header("Bearer fake-C")).unwrap();
        let mut s = b.secrets();
        s.sort();
        assert_eq!(s, ["Bearer fake-A", "Bearer fake-B", "Bearer fake-C"]);
    }
}

#[cfg(test)]
#[path = "connectors_rev1253_tests.rs"]
mod rev1253;

#[cfg(test)]
#[path = "connectors_github_app_tests.rs"]
mod github_app_tests;

#[cfg(test)]
#[path = "connectors_rev1259_tests.rs"]
mod rev1259;

#[cfg(test)]
#[path = "connectors_web_search_tests.rs"]
mod web_search_tests;

#[cfg(test)]
#[path = "connectors_try_tests.rs"]
mod try_tests;

#[cfg(test)]
/// #1051: dedup keys on the connector, a failed post is forgotten, a re-attached
/// run gets its card, concurrent refusals post one.
mod rev1271_tests {
    use super::*;
    use sequence_core::approval::{ApprovalHub, Mode};
    use serde_json::json;

    fn conn(id: &str, grants: Value) -> Connector {
        serde_json::from_value(
            json!({"id":id,"name":"N","server":format!("seqc_{id}"),"kind":"http",
            "url":"http://127.0.0.1:9/mcp","created_at":0,"grants":grants}),
        )
        .unwrap()
    }
    fn drain(rx: &mut tokio::sync::mpsc::Receiver<sequence_core::event::AgentEvent>) -> usize {
        let mut n = 0;
        while rx.try_recv().is_ok() {
            n += 1;
        }
        n
    }
    use serde_json::Value;

    // T4: another connector, same run and scope, still gets its own card.
    #[tokio::test]
    async fn rv_other_connector_same_scope_posts() {
        let (a, b) = (conn("rva", json!(["read"])), conn("rvb", json!(["read"])));
        let (hub, _q) = ApprovalHub::new(Mode::Ask);
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        hub.attach("rv-r4", tx);
        assert!(post_denied(&hub, "rv-r4", &a, "send_email").await);
        assert!(
            post_denied(&hub, "rv-r4", &b, "send_email").await,
            "connector b"
        );
        assert_eq!(drain(&mut rx), 2);
    }

    // T5: a refusal before the run has a chat posts nothing and is forgotten; after attach it posts.
    #[tokio::test]
    async fn rv_failed_post_is_forgotten() {
        let c = conn("rvc", json!(["read"]));
        let (hub, _q) = ApprovalHub::new(Mode::Ask);
        assert!(!post_denied(&hub, "rv-r5", &c, "send_email").await);
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        hub.attach("rv-r5", tx);
        assert!(
            post_denied(&hub, "rv-r5", &c, "send_email").await,
            "posts once attached"
        );
        assert_eq!(drain(&mut rx), 1);
    }

    // T9: receiver dropped (closed chat), then the same run id re-attached: the card posts on the new chat.
    #[tokio::test]
    async fn rv_closed_sink_then_reattach() {
        let c = conn("rvd", json!(["read"]));
        let (hub, _q) = ApprovalHub::new(Mode::Ask);
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        hub.attach("rv-r9", tx);
        drop(rx);
        assert!(!post_denied(&hub, "rv-r9", &c, "send_email").await);
        let (tx2, mut rx2) = tokio::sync::mpsc::channel(16);
        hub.attach("rv-r9", tx2);
        assert!(post_denied(&hub, "rv-r9", &c, "send_email").await);
        assert_eq!(drain(&mut rx2), 1);
    }

    // T6: concurrent refusals on one key post exactly one card.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn rv_concurrent_refusals_post_one() {
        let c = std::sync::Arc::new(conn("rve", json!(["read"])));
        let (hub, _q) = ApprovalHub::new(Mode::Ask);
        let (tx, mut rx) = tokio::sync::mpsc::channel(256);
        hub.attach("rv-r6", tx);
        let mut hs = vec![];
        for _ in 0..64 {
            let (hub, c) = (hub.clone(), c.clone());
            hs.push(tokio::spawn(async move {
                post_denied(&hub, "rv-r6", &c, "send_email").await
            }));
        }
        let mut ok = 0;
        for h in hs {
            if h.await.unwrap() {
                ok += 1;
            }
        }
        assert_eq!((ok, drain(&mut rx)), (1, 1));
    }

    /// LOW 4: a run's cards are forgotten when it ends; a connector's when its grant changes (LOW 3), so a refusal
    /// after Allow then Off shows a card again. Other runs and connectors keep theirs.
    #[tokio::test]
    async fn rv_forget_by_run_and_by_connector() {
        let (a, b) = (conn("rvg", json!(["read"])), conn("rvh", json!(["read"])));
        let (hub, _q) = ApprovalHub::new(Mode::Ask);
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        hub.attach("rv-r8", tx);
        assert!(post_denied(&hub, "rv-r8", &a, "send_email").await);
        assert!(post_denied(&hub, "rv-r8", &b, "send_email").await);
        forget_denied(None, Some("rvg"));
        assert!(
            post_denied(&hub, "rv-r8", &a, "send_email").await,
            "a's grant changed: a card again"
        );
        assert!(
            !post_denied(&hub, "rv-r8", &b, "send_email").await,
            "b kept its card"
        );
        forget_denied(Some("rv-r8"), None);
        assert!(
            !DENIED_SHOWN
                .lock()
                .unwrap()
                .iter()
                .any(|k| k.starts_with("rv-r8\n")),
            "the ended run left nothing"
        );
        assert_eq!(drain(&mut rx), 3);
    }

    // Deferred auth: one Connect card per run and connector until a sign-in or new token lands (`forget_401`), an
    // unpostable card is forgotten, and an ended run leaves nothing.
    #[tokio::test]
    async fn connect_card_posts_once_per_run_and_connector() {
        let (a, b) = (conn("ca", json!([])), conn("cb", json!([])));
        let (hub, _q) = ApprovalHub::new(Mode::Ask);
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        hub.attach("cr-1", tx);
        assert!(post_sign_in(&hub, "cr-1", &a).await);
        assert!(
            !post_sign_in(&hub, "cr-1", &a).await,
            "the card the run has asks again"
        );
        assert!(
            post_sign_in(&hub, "cr-1", &b).await,
            "another connector, its own card"
        );
        match rx.try_recv() {
            Ok(sequence_core::event::AgentEvent::Widget { kind, data }) => {
                assert_eq!(kind, cx::CONNECT_KIND);
                assert_eq!(data["connector"], "ca");
                assert_eq!(data["name"], "N");
                assert!(data.get("url").is_none(), "the card carries no link");
            }
            other => panic!("one widget, not {other:?}"),
        }
        assert_eq!(drain(&mut rx), 1);
    }

    #[tokio::test]
    async fn connect_card_unpostable_is_forgotten_and_sign_in_re_arms() {
        let c = conn("cc", json!([]));
        let (hub, _q) = ApprovalHub::new(Mode::Ask);
        assert!(
            !post_sign_in(&hub, "cr-2", &c).await,
            "no run, nothing posted"
        );
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        hub.attach("cr-2", tx);
        assert!(post_sign_in(&hub, "cr-2", &c).await, "posts once attached");
        assert!(!post_sign_in(&hub, "cr-2", &c).await);
        forget_challenge(&c.id);
        assert!(
            post_sign_in(&hub, "cr-2", &c).await,
            "a sign-in or new token: a card again"
        );
        assert_eq!(drain(&mut rx), 2);
    }
}
