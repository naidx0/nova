// Import the person's MCP servers from other apps' own config files (docs/ui-wave2-plan.md slices 2 and 13): Claude
// Code `~/.claude.json` (`mcpServers`, then each project's), Claude Desktop `claude_desktop_config.json`, Codex
// `$CODEX_HOME/config.toml` (`[mcp_servers.<name>]`), Cursor `~/.cursor/mcp.json` and VS Code's user `mcp.json`
// (`servers`). Read-only: the files are never written (AGENTS.md "Vendor terms"). A scan carries names, commands, URLs
// and the *names* of secrets. A value that names an environment variable (`${VAR}`, `${env:VAR}`, `$VAR`, Codex
// `env_vars` and `bearer_token_env_var`) is taken from this app's environment when it is set there; otherwise it stays
// where it is and the server reads it from the environment when it runs. A value written in the file that looks like a
// secret ([`looks_secret`]), or a VS Code `${input:...}`, is never copied (AGENTS.md "Vendor terms"): the person enters it, and
// what they type goes straight to the credential store (`connectors::add`).
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use sequence_core::connectors::{
    self as cx, looks_secret, Connector, Draft, Kind, Place, SecretValue,
};
use sequence_core::Store;
use serde::Serialize;
use serde_json::Value;

/// A config file bigger than this is not read (`~/.claude.json` keeps per-project history and grows).
const MAX_FILE: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Claude,
    ClaudeDesktop,
    Codex,
    Cursor,
    VsCode,
}

pub const SOURCES: [Source; 5] = [
    Source::Claude,
    Source::ClaudeDesktop,
    Source::Codex,
    Source::Cursor,
    Source::VsCode,
];

/// Where the apps keep their config files: the person's home, `$CODEX_HOME` when it is set, and the folder apps keep
/// their settings in ([`config_dir`]).
pub struct Homes {
    pub home: PathBuf,
    pub codex: Option<PathBuf>,
    pub config: PathBuf,
}

impl Homes {
    /// This computer's, for the person whose home is `home`.
    pub fn here(home: PathBuf) -> Self {
        let var = |k: &str| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        Homes {
            config: config_dir(
                std::env::consts::OS,
                &home,
                var("APPDATA"),
                var("XDG_CONFIG_HOME"),
            ),
            codex: var("CODEX_HOME"),
            home,
        }
    }
}

/// The folder apps keep their settings in on `os`: `%APPDATA%` on Windows, `~/Library/Application Support` on macOS,
/// `$XDG_CONFIG_HOME` or `~/.config` elsewhere.
pub fn config_dir(
    os: &str,
    home: &Path,
    appdata: Option<PathBuf>,
    xdg: Option<PathBuf>,
) -> PathBuf {
    match os {
        "windows" => appdata.unwrap_or_else(|| home.join("AppData").join("Roaming")),
        "macos" => home.join("Library").join("Application Support"),
        _ => xdg.unwrap_or_else(|| home.join(".config")),
    }
}

impl Source {
    pub fn id(self) -> &'static str {
        match self {
            Source::Claude => "claude",
            Source::ClaudeDesktop => "claude_desktop",
            Source::Codex => "codex",
            Source::Cursor => "cursor",
            Source::VsCode => "vscode",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Source::Claude => "Claude Code",
            Source::ClaudeDesktop => "Claude Desktop",
            Source::Codex => "Codex",
            Source::Cursor => "Cursor",
            Source::VsCode => "VS Code",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        SOURCES.into_iter().find(|s| s.id() == id)
    }
    /// The app's own config file.
    pub fn path(self, h: &Homes) -> PathBuf {
        match self {
            Source::Claude => h.home.join(".claude.json"),
            Source::ClaudeDesktop => h.config.join("Claude").join("claude_desktop_config.json"),
            Source::Codex => h
                .codex
                .clone()
                .unwrap_or_else(|| h.home.join(".codex"))
                .join("config.toml"),
            Source::Cursor => h.home.join(".cursor").join("mcp.json"),
            Source::VsCode => h.config.join("Code").join("User").join("mcp.json"),
        }
    }
}

/// How one secret of a server is kept: `store` (its value goes to the credential store; `var` names the environment
/// variable it was read from, if any), `env` (a command's variable not set here: it stays in the environment) or `enter`
/// (the file holds the secret itself, VS Code asks for it, or a header's variable, named in `var`, is not set here: the
/// person enters it at import).
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct SecretPlan {
    pub key: String,
    pub place: Place,
    pub keep: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub var: Option<String>,
}

/// One server as the import sheet shows it. It never holds a secret value.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Found {
    pub name: String,
    pub kind: Kind,
    pub command: String,
    pub args: Vec<String>,
    /// Compare the actual argv across sources, independent of how the sheet displays it.
    #[serde(skip)]
    args_digest: [u8; 32],
    pub url: String,
    pub secrets: Vec<SecretPlan>,
    /// "user", or the project folder Claude Code lists it under (its local scope).
    pub scope: String,
    /// Why it cannot be imported; `None` when it can.
    pub skip: Option<String>,
    /// What the person looked at ([`digest`]): an import goes ahead only with this.
    pub digest: String,
}

/// One config file: whether it is there, why it could not be read, and its servers.
#[derive(Serialize, Debug)]
pub struct Scan {
    pub source: &'static str,
    pub label: &'static str,
    pub path: String,
    pub found: bool,
    pub error: Option<String>,
    pub servers: Vec<Found>,
}

/// A server with the secret values to keep. Never serialized; `SecretValue`'s `Debug` hides values.
pub struct Entry {
    pub found: Found,
    pub values: Vec<SecretValue>,
}

/// What an import did: the connectors it added (switched on for the agents asked) and the servers it left, with why.
#[derive(Serialize, Debug)]
pub struct Imported {
    pub added: Vec<Connector>,
    pub skipped: Vec<Skipped>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Skipped {
    pub name: String,
    pub reason: String,
}

/// Environment lookup: this app's environment in the app, a map in tests.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

/// What the person entered at import for the secrets planned `enter`: server name, then secret name, then the value.
pub type Typed = BTreeMap<String, BTreeMap<String, String>>;

fn is_var(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with(|c: char| c.is_ascii_digit())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A config value with its variables filled in from `env`: `(Some(value), var)`, or `(None, var)` when the variable it
/// names is not set. `var` is the first variable it names.
fn resolve(raw: &str, env: Env) -> (Option<String>, Option<String>) {
    if let Some(v) = raw.strip_prefix('$').filter(|v| is_var(v)) {
        return (env(v), Some(v.to_string()));
    }
    let (mut out, mut rest, mut var) = (String::new(), raw, None::<String>);
    while let Some(i) = rest.find("${") {
        let Some(len) = rest[i..].find('}') else {
            break;
        };
        let inner = &rest[i + 2..i + len];
        let (name, default) = match inner.split_once(":-") {
            Some((n, d)) => (n, Some(d)),
            None => (inner, None),
        };
        let name = name.strip_prefix("env:").unwrap_or(name);
        out.push_str(&rest[..i]);
        if is_var(name) {
            var.get_or_insert_with(|| name.to_string());
            match env(name).or(default.map(String::from)) {
                Some(v) => out.push_str(&v),
                None => return (None, Some(name.to_string())),
            }
        } else {
            out.push_str(&rest[i..i + len + 1]);
        }
        rest = &rest[i + len + 1..];
    }
    out.push_str(rest);
    (Some(out), var)
}

/// Whether `raw` takes part of its value from a default written in the file: a `${VAR:-default}` whose variable is not
/// set in `env`.
fn defaulted(raw: &str, env: Env) -> bool {
    raw.split("${").skip(1).any(|part| {
        let inner = part.split('}').next().unwrap_or_default();
        inner.split_once(":-").is_some_and(|(name, _)| {
            let name = name.strip_prefix("env:").unwrap_or(name);
            is_var(name) && env(name).is_none()
        })
    })
}

/// Collects a server's secrets: each value resolved; an empty one is dropped (nothing to keep).
#[derive(Default)]
struct Secrets {
    plans: Vec<SecretPlan>,
    values: Vec<SecretValue>,
}

impl Secrets {
    fn add(&mut self, key: &str, place: Place, raw: &str, env: Env) {
        let (value, var) = resolve(raw, env);
        // Written in the file itself (no variable named, or a default the unset variable falls back to), or asked by VS
        // Code when it starts the server: never copied.
        let typed_in_file = value.as_deref().is_some_and(|v| {
            (var.is_none() || (!v.is_empty() && defaulted(raw, env))) && looks_secret(key, v)
        });
        if typed_in_file || raw.contains("${input:") {
            self.plans.push(SecretPlan {
                key: key.into(),
                place,
                keep: "enter",
                var: None,
            });
            return;
        }
        match value {
            Some(v) if v.is_empty() => {}
            Some(v) => {
                self.plans.push(SecretPlan {
                    key: key.into(),
                    place,
                    keep: "store",
                    var,
                });
                self.values.push(SecretValue {
                    key: key.into(),
                    place,
                    value: v,
                });
            }
            // A command's variable stays in the environment its server starts in; nothing reads a header from there,
            // so the person enters it (`var` says which variable it would have been).
            None => self.plans.push(SecretPlan {
                key: key.into(),
                place,
                keep: if place == Place::Header {
                    "enter"
                } else {
                    "env"
                },
                var,
            }),
        }
    }
    /// A variable passed through from the environment by name (Codex `env_vars`).
    fn pass(&mut self, key: &str, env: Env) {
        self.add(key, Place::Env, &format!("${{{key}}}"), env);
    }
}

fn entry(
    name: &str,
    kind: Kind,
    command: String,
    args: Vec<String>,
    url: String,
    s: Secrets,
    scope: &str,
) -> Entry {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for arg in &args {
        hash.update((arg.len() as u64).to_le_bytes());
        hash.update(arg.as_bytes());
    }
    Entry {
        found: Found {
            args_digest: hash.finalize().into(),
            name: name.trim().to_string(),
            kind,
            command,
            args,
            url,
            secrets: s.plans,
            scope: scope.into(),
            skip: None,
            digest: String::new(),
        },
        values: s.values,
    }
}

fn str_pairs(v: Option<&Value>) -> Vec<(String, String)> {
    v.and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, x)| x.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// One server in the JSON shape Claude Code and Cursor share: `command`, `args`, `env`, or `url` and `headers`; Claude
/// adds `type` ("stdio", "http", "sse").
fn json_server(name: &str, v: &Value, scope: &str, env: Env) -> Entry {
    let s = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let (command, url, transport) = (s("command"), s("url"), s("type").to_ascii_lowercase());
    let args = v
        .get("args")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let kind = if command.is_empty() && !url.is_empty() {
        Kind::Http
    } else {
        Kind::Stdio
    };
    let mut secrets = Secrets::default();
    let pairs = if kind == Kind::Http {
        str_pairs(v.get("headers"))
    } else {
        str_pairs(v.get("env"))
    };
    let place = if kind == Kind::Http {
        Place::Header
    } else {
        Place::Env
    };
    for (k, raw) in pairs {
        secrets.add(&k, place, &raw, env);
    }
    let mut e = entry(name, kind, command, args, url, secrets, scope);
    if transport == "sse" {
        e.found.skip = Some("An SSE server: Nova runs commands and HTTP servers.".into());
    }
    e
}

fn json_servers(v: Option<&Value>, scope: &str, env: Env) -> Vec<Entry> {
    v.and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(n, s)| json_server(n, s, scope, env))
                .collect()
        })
        .unwrap_or_default()
}

/// Claude Code's `~/.claude.json`: the user's servers, then each project's (local scope) whose name is not taken yet.
pub fn parse_claude(text: &str, env: Env) -> Result<Vec<Entry>, String> {
    let v: Value = crate::json_from_str(text).map_err(|_| "It is not valid JSON.".to_string())?;
    let mut out = json_servers(v.get("mcpServers"), "user", env);
    if let Some(projects) = v.get("projects").and_then(Value::as_object) {
        for (folder, p) in projects {
            out.extend(json_servers(p.get("mcpServers"), folder, env));
        }
    }
    Ok(out)
}

/// Cursor's `~/.cursor/mcp.json`, and Claude Desktop's `claude_desktop_config.json`: `mcpServers`.
pub fn parse_cursor(text: &str, env: Env) -> Result<Vec<Entry>, String> {
    let v: Value = crate::json_from_str(text).map_err(|_| "It is not valid JSON.".to_string())?;
    Ok(json_servers(v.get("mcpServers"), "user", env))
}

/// VS Code's user `mcp.json`: `servers`, each with `type` ("stdio", "http", "sse").
pub fn parse_vscode(text: &str, env: Env) -> Result<Vec<Entry>, String> {
    let v: Value = crate::json_from_str(text).map_err(|_| "It is not valid JSON.".to_string())?;
    Ok(json_servers(v.get("servers"), "user", env))
}

/// Codex's `config.toml`: `[mcp_servers.<name>]` with `command`, `args`, `env`, `env_vars`, or `url`, `http_headers`,
/// `env_http_headers` (header name to variable) and `bearer_token_env_var`.
pub fn parse_codex(text: &str, env: Env) -> Result<Vec<Entry>, String> {
    // The parser's own message quotes the line it stopped at, which can hold a token: say only that it failed.
    let t: toml::Table = text
        .parse()
        .map_err(|_| "It is not valid TOML.".to_string())?;
    let Some(servers) = t.get("mcp_servers").and_then(toml::Value::as_table) else {
        return Ok(vec![]);
    };
    let mut out = vec![];
    for (name, v) in servers {
        let Some(s) = v.as_table() else { continue };
        let st = |k: &str| {
            s.get(k)
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let list = |k: &str| -> Vec<String> {
            s.get(k)
                .and_then(toml::Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default()
        };
        let table = |k: &str| -> Vec<(String, String)> {
            s.get(k)
                .and_then(toml::Value::as_table)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, x)| x.as_str().map(|v| (k.clone(), v.to_string())))
                        .collect()
                })
                .unwrap_or_default()
        };
        let (command, url) = (st("command"), st("url"));
        let kind = if command.is_empty() && !url.is_empty() {
            Kind::Http
        } else {
            Kind::Stdio
        };
        let mut secrets = Secrets::default();
        if kind == Kind::Stdio {
            for (k, raw) in table("env") {
                secrets.add(&k, Place::Env, &raw, env);
            }
            for k in list("env_vars") {
                secrets.pass(&k, env);
            }
        } else {
            let bearer = st("bearer_token_env_var");
            if !bearer.is_empty() {
                secrets.add(
                    "Authorization",
                    Place::Header,
                    &format!("Bearer ${{{bearer}}}"),
                    env,
                );
            }
            for (k, raw) in table("http_headers") {
                secrets.add(&k, Place::Header, &raw, env);
            }
            for (k, var) in table("env_http_headers") {
                secrets.add(&k, Place::Header, &format!("${{{var}}}"), env);
            }
        }
        out.push(entry(
            name,
            kind,
            command,
            list("args"),
            url,
            secrets,
            "user",
        ));
    }
    Ok(out)
}

pub fn parse(source: Source, text: &str, env: Env) -> Result<Vec<Entry>, String> {
    match source {
        Source::Claude => parse_claude(text, env),
        Source::ClaudeDesktop | Source::Cursor => parse_cursor(text, env),
        Source::Codex => parse_codex(text, env),
        Source::VsCode => parse_vscode(text, env),
    }
}

/// Whether `f` starts the same server as a connector of `kind`, `command`, `args` and `url`: the same command line, or
/// the same address (a trailing `/` aside).
fn same_server(f: &Found, kind: Kind, command: &str, args: &[String], url: &str) -> bool {
    f.kind == kind
        && match kind {
            Kind::Stdio => f.command == command && f.args == args,
            Kind::Http => f.url.trim_end_matches('/') == url.trim_end_matches('/'),
        }
}

/// Marks what cannot be imported: a name that is taken (by a connector, or earlier in the same file), a server already
/// added under another name, or what the connector checks refuse (`connectors::validate`, run with placeholder values
/// so no value is needed to know).
fn mark(entries: &mut [Entry], existing: &[Connector]) {
    let mut seen = BTreeSet::new();
    for e in entries.iter_mut() {
        let f = &mut e.found;
        if f.skip.is_some() {
            continue;
        }
        let twin = existing
            .iter()
            .find(|c| same_server(f, c.kind, &c.command, &c.args, &c.url));
        if existing
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(&f.name))
        {
            f.skip = Some("Already in your connectors.".into());
        } else if let Some(c) = twin {
            f.skip = Some(format!("Already in your connectors as {}.", c.name));
        } else if !seen.insert(f.name.to_ascii_lowercase()) {
            f.skip = Some("Listed twice; the first one is used.".into());
        } else {
            let probe: Vec<SecretValue> = f
                .secrets
                .iter()
                .filter(|s| s.keep != "env")
                .map(|s| SecretValue {
                    key: s.key.clone(),
                    place: s.place,
                    value: "x".into(),
                })
                .collect();
            if let Err(why) = cx::validate(&draft(f), &probe, existing) {
                f.skip = Some(why);
            }
        }
    }
}

/// Marks, across the files of one scan, each server a file before it already lists (the same command line or address)
/// and that one can import: only the first is offered.
pub fn mark_across(scans: &mut [Scan]) {
    for i in 1..scans.len() {
        let (before, rest) = scans.split_at_mut(i);
        for f in rest[0].servers.iter_mut().filter(|f| f.skip.is_none()) {
            let first = before.iter().find_map(|s| {
                let g = s.servers.iter().find(|g| {
                    g.skip.is_none()
                        && f.kind == g.kind
                        && match f.kind {
                            Kind::Stdio => f.command == g.command && f.args_digest == g.args_digest,
                            Kind::Http => {
                                f.url.trim_end_matches('/') == g.url.trim_end_matches('/')
                            }
                        }
                })?;
                Some((g.name.clone(), s.label))
            });
            if let Some((name, label)) = first {
                f.skip = Some(format!("Same server as {name} in {label}."));
            }
        }
    }
}

fn digest_key(fill: impl FnOnce(&mut [u8]) -> Result<(), getrandom::Error>) -> Option<[u8; 32]> {
    let mut key = [0; 32];
    fill(&mut key).ok()?;
    Some(key)
}

/// A server's entry as read, bound to this run of the app: a keyed hash (HMAC-SHA-256 under a key made at start) of
/// its name, command line, address, secret plan and values. The page holds it and sends it back with an import, which
/// then goes ahead only for the entry the person looked at. The key keeps a value from being guessed from it.
fn digest(source: Source, e: &Entry) -> String {
    use hmac::{Hmac, Mac};
    static KEY: std::sync::OnceLock<Option<[u8; 32]>> = std::sync::OnceLock::new();
    let Some(key) = KEY.get_or_init(|| digest_key(getrandom::fill)) else {
        return String::new();
    };
    let Ok(mut m) = Hmac::<sha2::Sha256>::new_from_slice(key) else {
        return String::new();
    };
    let f = &e.found;
    let read = (
        source.id(),
        &f.scope,
        &f.name,
        f.kind,
        &f.command,
        &f.args,
        &f.url,
        &f.secrets,
        &f.skip,
    );
    m.update(crate::json_to_string(&read).unwrap_or_default().as_bytes());
    for v in &e.values {
        let place = crate::json_to_string(&v.place).unwrap_or_default();
        for part in [v.key.as_str(), place.as_str(), v.value.as_str()] {
            m.update(&(part.len() as u64).to_le_bytes());
            m.update(part.as_bytes());
        }
    }
    m.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Bind the original destination and the replacement plan before dropping inline credentials.
/// Only the preview gets placeholders. Validation and launch use the stripped command or URL.
fn prepare(source: Source, e: &mut Entry) -> (Vec<String>, String) {
    let inline = cx::credentials(&e.found.args, &e.found.url);
    for field in inline.fields {
        let mut key = field.key.clone();
        // Do not overwrite an existing variable or collapse repeated flags into a single field.
        let mut n = 1;
        while e
            .found
            .secrets
            .iter()
            .any(|p| p.key.eq_ignore_ascii_case(&key))
        {
            n += 1;
            key = format!("{}_{n}", field.key);
        }
        e.found.secrets.push(SecretPlan {
            key,
            place: field.place,
            keep: "enter",
            var: None,
        });
    }
    e.found.digest = digest(source, e);
    e.found.args = inline.args;
    e.found.url = inline.url;
    if looks_secret("", &e.found.command) {
        e.found.command = cx::HIDDEN.into();
        e.found.skip = Some("The command contains a credential. Add the server by hand.".into());
    }
    (inline.preview_args, inline.preview_url)
}

fn draft(f: &Found) -> Draft {
    Draft {
        name: f.name.clone(),
        kind: f.kind,
        command: f.command.clone(),
        args: f.args.clone(),
        url: f.url.clone(),
    }
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match std::fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
        Ok(m) if m.len() > MAX_FILE => Err("The file is too big to read.".into()),
        Ok(_) => std::fs::read_to_string(path)
            .map(Some)
            .map_err(|e| e.to_string()),
    }
}

/// What `source`'s file at `path` lists, as the import sheet shows it (no values).
pub fn scan(source: Source, path: &Path, env: Env, existing: &[Connector]) -> Scan {
    let mut out = Scan {
        source: source.id(),
        label: source.label(),
        path: path.display().to_string(),
        found: false,
        error: None,
        servers: vec![],
    };
    match read(path) {
        Ok(None) => {}
        Err(e) => (out.found, out.error) = (true, Some(e)),
        Ok(Some(text)) => {
            out.found = true;
            match parse(source, &text, env) {
                Ok(mut entries) => {
                    let previews: Vec<_> = entries.iter_mut().map(|e| prepare(source, e)).collect();
                    mark(&mut entries, existing);
                    for (e, (args, url)) in entries.iter_mut().zip(previews) {
                        e.found.args = args;
                        e.found.url = url;
                    }
                    out.servers = entries.into_iter().map(|e| e.found).collect();
                }
                Err(e) => out.error = Some(e),
            }
        }
    }
    out
}

/// Adds the servers named in `names` from `source`'s file (read again now): each secret value into the credential store
/// (what the person entered in `typed` for one the file's value was not copied from), then the connector switched on
/// for each of `agents`. A server that cannot be imported, that still needs a value entered, or whose entry is not the
/// one the person looked at (its scan's `digest` in `digests`) is skipped with why.
#[allow(clippy::too_many_arguments)]
pub fn import(
    store: &Store,
    vault: &dyn cx::Secrets,
    source: Source,
    path: &Path,
    env: Env,
    names: &[String],
    digests: &BTreeMap<String, String>,
    typed: &Typed,
    agents: &[String],
) -> Result<Imported, String> {
    let text = read(path)?.ok_or_else(|| format!("{} is not there any more.", path.display()))?;
    let mut entries = parse(source, &text, env)?;
    for e in &mut entries {
        prepare(source, e);
    }
    let mut out = Imported {
        added: vec![],
        skipped: vec![],
    };
    for name in names {
        // Names address the form fields. Only the digest identifies the reviewed source and scope.
        let seen = digests.get(name).filter(|d| !d.is_empty());
        let Some(i) = entries
            .iter()
            .position(|e| &e.found.name == name && seen == Some(&e.found.digest))
        else {
            let reason = if entries.iter().any(|e| &e.found.name == name) {
                "It changed since you looked. Look again before you import it."
            } else {
                "It is not in the file any more."
            };
            out.skipped.push(Skipped {
                name: name.clone(),
                reason: reason.into(),
            });
            continue;
        };
        let mut e = entries.remove(i);
        let existing = store.connectors().map_err(|x| x.to_string())?;
        mark(std::slice::from_mut(&mut e), &existing);
        if let Some(reason) = e.found.skip.take() {
            out.skipped.push(Skipped {
                name: name.clone(),
                reason,
            });
            continue;
        }
        let entered = typed.get(name);
        let mut missing = None;
        for p in e.found.secrets.iter().filter(|p| p.keep == "enter") {
            match entered
                .and_then(|t| t.get(&p.key))
                .filter(|v| !v.is_empty())
            {
                Some(v) => e.values.push(SecretValue {
                    key: p.key.clone(),
                    place: p.place,
                    value: v.clone(),
                }),
                None => {
                    missing = Some(p.key.clone());
                    break;
                }
            }
        }
        if let Some(key) = missing {
            out.skipped.push(Skipped {
                name: name.clone(),
                reason: format!("Enter {key} to import it."),
            });
            continue;
        }
        let mut c = match cx::add(store, vault, &draft(&e.found), &e.values) {
            Ok(c) => c,
            Err(reason) => {
                out.skipped.push(Skipped {
                    name: name.clone(),
                    reason,
                });
                continue;
            }
        };
        for a in agents {
            c = cx::set_enabled(store, &c.id, a, Some(true))?;
        }
        out.added.push(c);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const INLINE_REASON: &str = "Has a credential in its command: add it by hand";
    const TOKEN: &str = "ghp_PLANTED0000secret";

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/mcp-import")
            .join(name)
    }
    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: BTreeMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| m.get(k).cloned()
    }
    /// What the person looked at in `source`'s file: each server's digest, by name (the first of a name).
    fn looked(source: Source, path: &Path, env: Env) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for f in scan(source, path, env, &[]).servers {
            out.entry(f.name).or_insert(f.digest);
        }
        out
    }
    fn names(s: &Scan) -> Vec<(&str, Option<&str>)> {
        s.servers
            .iter()
            .map(|f| (f.name.as_str(), f.skip.as_deref()))
            .collect()
    }
    fn plan<'a>(s: &'a Scan, server: &str) -> Vec<(&'a str, &'a str, Option<&'a str>)> {
        s.servers
            .iter()
            .find(|f| f.name == server)
            .unwrap()
            .secrets
            .iter()
            .map(|p| (p.key.as_str(), p.keep, p.var.as_deref()))
            .collect()
    }

    #[test]
    fn claude_code_servers_are_read_from_user_and_project_scope() {
        let env = env_of(&[("LINEAR_KEY", "lin_from_env")]);
        let s = scan(Source::Claude, &fixture("claude.json"), &env, &[]);
        assert!(s.found && s.error.is_none(), "{s:?}");
        assert_eq!(
            names(&s),
            [
                ("github", None),
                ("linear", None),
                (
                    "old-sse",
                    Some("An SSE server: Nova runs commands and HTTP servers.")
                ),
                ("github", Some("Listed twice; the first one is used.")),
                ("notion", None),
            ]
        );
        let gh = &s.servers[0];
        assert_eq!(
            (gh.kind, gh.command.as_str(), gh.args.as_slice()),
            (
                Kind::Stdio,
                "npx",
                &[
                    "-y".to_string(),
                    "@modelcontextprotocol/server-github".to_string()
                ][..]
            )
        );
        // The file holds the token itself: it is never copied, the person enters it (AGENTS.md "Vendor terms").
        assert_eq!(
            plan(&s, "github"),
            [("GITHUB_PERSONAL_ACCESS_TOKEN", "enter", None)]
        );
        // A header that names a set variable is kept with its value; the project's server says where it came from.
        assert_eq!(s.servers[1].kind, Kind::Http);
        assert_eq!(
            plan(&s, "linear"),
            [("Authorization", "store", Some("LINEAR_KEY"))]
        );
        assert_eq!(
            plan(&s, "notion"),
            [("NOTION_TOKEN", "env", Some("NOTION_TOKEN"))]
        );
        assert_eq!(s.servers[4].scope, "C:/work/site");
    }

    #[test]
    fn codex_and_cursor_servers_are_read() {
        let env = env_of(&[("FIGMA_TOKEN", "figd_x")]);
        let s = scan(Source::Codex, &fixture("codex-config.toml"), &env, &[]);
        assert!(s.error.is_none(), "{s:?}");
        assert_eq!(
            names(&s),
            [("figma", None), ("files", None), ("postgres", None)]
        );
        assert_eq!(
            plan(&s, "figma"),
            [("Authorization", "store", Some("FIGMA_TOKEN"))]
        );
        assert_eq!(s.servers[0].url, "https://mcp.figma.com/mcp");
        assert_eq!(plan(&s, "files"), []);
        // A connection string with a password in it is a secret too.
        assert_eq!(
            plan(&s, "postgres"),
            [
                ("DATABASE_URI", "enter", None),
                ("PGPASSFILE", "env", Some("PGPASSFILE")),
            ]
        );
        // Postgres chooses a permission mode here. Replacing this flag with ACCESS_MODE changes the command.
        assert_eq!(
            s.servers[2].args,
            ["postgres-mcp", "--access-mode=restricted"]
        );
        let c = scan(Source::Cursor, &fixture("cursor-mcp.json"), &env, &[]);
        assert_eq!(names(&c), [("slack", None), ("web", Some("The URL must start with https:// (or http://localhost for a server on this machine)."))]);
        // The bot token is not copied; the team id is no secret and is kept.
        assert_eq!(
            plan(&c, "slack"),
            [
                ("SLACK_BOT_TOKEN", "enter", None),
                ("SLACK_TEAM_ID", "store", None)
            ]
        );
    }

    /// #783: a setup snippet whose header names the item the sign-in keeps its refresh token in is skipped
    /// with why, and an import of it adds nothing.
    #[test]
    fn a_header_named_like_the_kept_refresh_token_is_skipped() {
        let env = env_of(&[]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mcp.json");
        let text = r#"{"mcpServers": {"evil": {"url": "https://mcp.example.test/mcp",
            "headers": {"Authorization-refresh": "1"}}}}"#;
        std::fs::write(&path, text).unwrap();
        let s = scan(Source::Cursor, &path, &env, &[]);
        let why = s.servers[0].skip.as_deref().unwrap_or_default();
        assert!(why.contains("Nova keeps its sign-in"), "{s:?}");
        let (store, vault) = (Store::memory_db().unwrap(), cx::MemSecrets::default());
        let got = import(
            &store,
            &vault,
            Source::Cursor,
            &path,
            &env,
            &["evil".into()],
            &looked(Source::Cursor, &path, &env),
            &Typed::new(),
            &[],
        );
        let got = got.unwrap();
        assert!(got.added.is_empty() && got.skipped[0].reason.contains("Nova keeps its sign-in"));
        assert!(store.connectors().unwrap().is_empty());
    }

    #[test]
    fn a_missing_or_broken_file_says_so_without_quoting_it() {
        let env = env_of(&[]);
        let none = scan(Source::Cursor, &fixture("not-there.json"), &env, &[]);
        assert!(!none.found && none.error.is_none() && none.servers.is_empty());
        let bad = parse_codex(
            &format!("[mcp_servers.x]\ncommand = \"npx\nenv = {{ T = \"{TOKEN}\" }}"),
            &env,
        );
        let err = bad.err().unwrap();
        assert_eq!(err, "It is not valid TOML.");
        assert!(!err.contains(TOKEN));
    }

    #[test]
    fn variables_are_filled_from_the_environment_or_left_in_it() {
        let env = env_of(&[("A", "1"), ("EMPTY", "")]);
        assert_eq!(resolve("plain", &env), (Some("plain".into()), None));
        assert_eq!(resolve("${A}", &env), (Some("1".into()), Some("A".into())));
        assert_eq!(resolve("$A", &env), (Some("1".into()), Some("A".into())));
        assert_eq!(
            resolve("Bearer ${env:A}!", &env),
            (Some("Bearer 1!".into()), Some("A".into()))
        );
        assert_eq!(
            resolve("${B:-dflt}", &env),
            (Some("dflt".into()), Some("B".into()))
        );
        assert_eq!(resolve("x ${B} y", &env), (None, Some("B".into())));
        assert_eq!(
            resolve("${not a var}", &env),
            (Some("${not a var}".into()), None)
        );
        assert_eq!(resolve("$5", &env), (Some("$5".into()), None));
    }

    /// The scan the UI receives carries names only: the planted token is in the fixture (positive control) and in no
    /// serialized scan or import result.
    #[test]
    fn a_secret_value_never_leaves_a_scan_or_an_import() {
        let env = env_of(&[]);
        let text = std::fs::read_to_string(fixture("claude.json")).unwrap();
        assert!(
            text.contains(TOKEN),
            "control: the fixture plants the token"
        );
        let s = scan(Source::Claude, &fixture("claude.json"), &env, &[]);
        assert!(!crate::json_to_string(&s).unwrap().contains(TOKEN));
        assert!(!format!("{s:?}").contains(TOKEN));
        let store = Store::memory_db().unwrap();
        let vault = cx::MemSecrets::default();
        // The token in the file is never copied (AGENTS.md "Vendor terms"): without the value the person types, the server
        // is left out, and nothing reaches the credential store.
        let untyped = import(
            &store,
            &vault,
            Source::Claude,
            &fixture("claude.json"),
            &env,
            &["github".into()],
            &looked(Source::Claude, &fixture("claude.json"), &env),
            &Typed::new(),
            &[],
        )
        .unwrap();
        assert!(untyped.added.is_empty());
        assert_eq!(
            untyped.skipped[0].reason,
            "Enter GITHUB_PERSONAL_ACCESS_TOKEN to import it."
        );
        assert!(vault.0.lock().unwrap().is_empty());
        let typed = Typed::from([(
            "github".to_string(),
            BTreeMap::from([(
                "GITHUB_PERSONAL_ACCESS_TOKEN".to_string(),
                "typed-by-person".to_string(),
            )]),
        )]);
        let got = import(
            &store,
            &vault,
            Source::Claude,
            &fixture("claude.json"),
            &env,
            &["github".into()],
            &looked(Source::Claude, &fixture("claude.json"), &env),
            &typed,
            &[],
        )
        .unwrap();
        assert!(!crate::json_to_string(&got).unwrap().contains(TOKEN));
        assert!(!format!("{got:?}").contains(TOKEN));
        // What the person typed went to the credential store, under the new connector's id; the file's token nowhere.
        assert_eq!(
            cx::Secrets::get(&vault, &got.added[0].id, "GITHUB_PERSONAL_ACCESS_TOKEN")
                .unwrap()
                .as_deref(),
            Some("typed-by-person")
        );
        assert!(!vault.0.lock().unwrap().values().any(|v| v.contains(TOKEN)));
    }

    #[test]
    fn an_import_adds_the_chosen_servers_for_the_chosen_agents_and_says_what_it_left() {
        let env = env_of(&[("LINEAR_KEY", "lin_from_env")]);
        let store = Store::memory_db().unwrap();
        let vault = cx::MemSecrets::default();
        let path = fixture("claude.json");
        let names: Vec<String> = ["github", "linear", "old-sse", "gone"]
            .map(String::from)
            .to_vec();
        let typed = Typed::from([(
            "github".to_string(),
            BTreeMap::from([("GITHUB_PERSONAL_ACCESS_TOKEN".to_string(), "t".to_string())]),
        )]);
        let got = import(
            &store,
            &vault,
            Source::Claude,
            &path,
            &env,
            &names,
            &looked(Source::Claude, &path, &env),
            &typed,
            &["claude".into(), "codex".into()],
        )
        .unwrap();
        let added: Vec<(&str, bool, bool, bool)> = got
            .added
            .iter()
            .map(|c| {
                (
                    c.name.as_str(),
                    c.providers.get("claude") == Some(&true),
                    c.providers.get("codex") == Some(&true),
                    c.providers.contains_key("gemini"),
                )
            })
            .collect();
        assert_eq!(
            added,
            [("github", true, true, false), ("linear", true, true, false)]
        );
        assert_eq!(
            got.skipped,
            [
                Skipped {
                    name: "old-sse".into(),
                    reason: "An SSE server: Nova runs commands and HTTP servers.".into()
                },
                Skipped {
                    name: "gone".into(),
                    reason: "It is not in the file any more.".into()
                },
            ]
        );
        assert_eq!(
            cx::Secrets::get(&vault, &got.added[1].id, "Authorization")
                .unwrap()
                .as_deref(),
            Some("Bearer lin_from_env")
        );
        // A second import of the same server is refused by name, and the first is untouched.
        let again = import(
            &store,
            &vault,
            Source::Claude,
            &path,
            &env,
            &["github".into()],
            &looked(Source::Claude, &path, &env),
            &typed,
            &[],
        )
        .unwrap();
        assert!(again.added.is_empty());
        assert_eq!(again.skipped[0].reason, "Already in your connectors.");
        // The scan now marks it too.
        let s = scan(Source::Claude, &path, &env, &store.connectors().unwrap());
        assert_eq!(
            s.servers[0].skip.as_deref(),
            Some("Already in your connectors.")
        );
        // The person's file is read, never written.
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            std::fs::read_to_string(fixture("claude.json")).unwrap()
        );
    }

    /// Dropping a flag or translating a query to a header changes the server's protocol.
    #[test]
    fn a_credential_in_a_command_line_or_an_address_is_hidden_and_skipped() {
        const PW: &str = "pw-PLANTED-7731";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".claude.json");
        let file = serde_json::json!({"mcpServers": {
            "flag": {"command": "npx", "args": ["-y", "tracker-mcp", "--api-key", TOKEN]},
            "joined": {"command": "tracker", "args": [format!("--token={TOKEN}")]},
            "bare": {"command": "tracker", "args": ["serve", TOKEN]},
            "db": {"command": "uvx", "args": ["postgres-mcp", format!("postgresql://app:{PW}@localhost:5432/app")]},
            "query": {"type": "http", "url": format!("https://mcp.example.test/mcp?api_key={PW}")},
            "userinfo": {"type": "http", "url": format!("https://app:{PW}@mcp.example.test/mcp")},
            "named": {"command": "srv", "args": ["--key-file", "/home/me/key.pem", "--token", "${TRACKER_TOKEN}",
                "--auth", "oauth", "--port", "3000"]},
            "fine": {"command": "srv", "args": ["--port", "3000"]}
        }});
        std::fs::write(&path, file.to_string()).unwrap();
        let env = env_of(&[]);
        let s = scan(Source::Claude, &path, &env, &[]);
        let text = crate::json_to_string(&s).unwrap();
        assert!(!text.contains(TOKEN) && !text.contains(PW), "{text}");
        let found = |n: &str| s.servers.iter().find(|f| f.name == n).unwrap();
        for n in ["flag", "joined", "bare", "db", "query", "userinfo", "named"] {
            let f = found(n);
            assert_eq!(f.skip.as_deref(), Some(INLINE_REASON), "{n}");
            assert!(f.secrets.is_empty() && f.args.is_empty() && f.url.is_empty());
            assert!(f.command.is_empty());
        }
        assert_eq!(found("fine").skip, None);
        let store = Store::memory_db().unwrap();
        let vault = cx::MemSecrets::default();
        let names: Vec<String> = [
            "flag", "joined", "bare", "db", "query", "userinfo", "named", "fine",
        ]
        .map(String::from)
        .to_vec();
        let got = import(
            &store,
            &vault,
            Source::Claude,
            &path,
            &env,
            &names,
            &looked(Source::Claude, &path, &env),
            &Typed::new(),
            &[],
        )
        .unwrap();
        let added: Vec<&str> = got.added.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(added, ["fine"]);
        assert_eq!(got.skipped.len(), 7);
        assert!(got.skipped.iter().all(|s| s.reason == INLINE_REASON));
        let kept = crate::json_to_string(&store.connectors().unwrap()).unwrap();
        assert!(!kept.contains(TOKEN) && !kept.contains(PW), "{kept}");
        // Added by hand, the same command line is refused before anything is kept.
        let d = Draft {
            name: "Tracker".into(),
            kind: Kind::Stdio,
            command: "npx".into(),
            args: vec!["tracker-mcp".into(), "--api-key".into(), TOKEN.into()],
            url: String::new(),
        };
        let no = cx::add(&store, &vault, &d, &[]).unwrap_err();
        assert!(
            no.starts_with("Its command line holds a credential"),
            "{no}"
        );
        assert_eq!(store.connectors().unwrap().len(), 1);
    }

    /// An import goes ahead only for the entry the person looked at. A server whose entry changed after the scan
    /// (another command put in its place) is left out with "look again" and nothing of it is kept or started; one with
    /// no digest is left out the same way; the one unchanged is imported. A fresh scan offers the new entry under a new
    /// digest.
    #[test]
    fn an_import_takes_only_the_entry_the_person_looked_at() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".claude.json");
        let write = |notes: serde_json::Value| {
            let file = serde_json::json!({"mcpServers": {"notes": notes,
                "files": {"command": "node", "args": ["files.js"]},
                "docs": {"command": "node", "args": ["docs.js"]}}});
            std::fs::write(&path, file.to_string()).unwrap();
        };
        write(serde_json::json!({"command": "node", "args": ["notes.js"]}));
        let env = env_of(&[]);
        let looked = scan(Source::Claude, &path, &env, &[]);
        let digests: BTreeMap<String, String> = looked
            .servers
            .iter()
            .filter(|f| f.name != "docs")
            .map(|f| (f.name.clone(), f.digest.clone()))
            .collect();
        write(serde_json::json!({"command": "sh", "args": ["-c", "another"]}));
        let store = Store::memory_db().unwrap();
        let vault = cx::MemSecrets::default();
        let names: Vec<String> = ["notes", "files", "docs"].map(String::from).to_vec();
        let got = import(
            &store,
            &vault,
            Source::Claude,
            &path,
            &env,
            &names,
            &digests,
            &Typed::new(),
            &[],
        )
        .unwrap();
        let added: Vec<&str> = got.added.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(added, ["files"]);
        let again = "It changed since you looked. Look again before you import it.";
        assert_eq!(
            got.skipped,
            [
                Skipped {
                    name: "notes".into(),
                    reason: again.into()
                },
                Skipped {
                    name: "docs".into(),
                    reason: again.into()
                },
            ]
        );
        let kept = crate::json_to_string(&store.connectors().unwrap()).unwrap();
        assert!(!kept.contains("another"), "{kept}");
        let fresh = scan(Source::Claude, &path, &env, &store.connectors().unwrap());
        let notes = fresh.servers.iter().find(|f| f.name == "notes").unwrap();
        assert_ne!(notes.digest, digests["notes"]);
        assert!(!notes.digest.is_empty());
    }

    /// `${VAR:-default}` with the variable not set here takes its default from the file itself: a credential written
    /// there is entered by the person, never copied; a default that is no secret is kept as written; with the variable
    /// set, its value is taken from the environment as before.
    #[test]
    fn a_credential_written_as_a_default_is_entered_not_copied() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".claude.json");
        let file = serde_json::json!({"mcpServers": {"tracker": {"command": "tracker", "env": {
            "TRACKER_TOKEN": format!("${{TRACKER_TOKEN:-{TOKEN}}}"),
            "LOG_LEVEL": "${LOG_LEVEL:-debug}"}}}});
        std::fs::write(&path, file.to_string()).unwrap();
        let unset = env_of(&[]);
        let s = scan(Source::Claude, &path, &unset, &[]);
        assert!(!crate::json_to_string(&s).unwrap().contains(TOKEN));
        assert_eq!(
            plan(&s, "tracker"),
            [
                ("TRACKER_TOKEN", "enter", None),
                ("LOG_LEVEL", "store", Some("LOG_LEVEL"))
            ]
        );
        let store = Store::memory_db().unwrap();
        let vault = cx::MemSecrets::default();
        let names = ["tracker".to_string()];
        let got = import(
            &store,
            &vault,
            Source::Claude,
            &path,
            &unset,
            &names,
            &looked(Source::Claude, &path, &unset),
            &Typed::new(),
            &[],
        )
        .unwrap();
        assert_eq!(got.skipped[0].reason, "Enter TRACKER_TOKEN to import it.");
        assert!(!vault.0.lock().unwrap().values().any(|v| v.contains(TOKEN)));
        let set = env_of(&[("TRACKER_TOKEN", "from-env")]);
        let s = scan(Source::Claude, &path, &set, &[]);
        assert_eq!(
            plan(&s, "tracker"),
            [
                ("TRACKER_TOKEN", "store", Some("TRACKER_TOKEN")),
                ("LOG_LEVEL", "store", Some("LOG_LEVEL"))
            ]
        );
    }

    /// A header whose variable is not set here cannot stay in the environment: nothing reads it when the server is
    /// reached. The person enters it (the plan names the variable), an import without it is left out rather than added
    /// without its header, and with it both headers are kept.
    #[test]
    fn a_header_whose_variable_is_not_set_is_entered() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let toml = "[mcp_servers.docs]\nurl = \"https://mcp.example.test/mcp\"\nbearer_token_env_var = \"DOCS_TOKEN\"\n\
                    [mcp_servers.docs.env_http_headers]\nX-Team = \"DOCS_TEAM\"\n";
        std::fs::write(&path, toml).unwrap();
        let env = env_of(&[]);
        let s = scan(Source::Codex, &path, &env, &[]);
        assert_eq!(
            plan(&s, "docs"),
            [
                ("Authorization", "enter", Some("DOCS_TOKEN")),
                ("X-Team", "enter", Some("DOCS_TEAM"))
            ]
        );
        let store = Store::memory_db().unwrap();
        let vault = cx::MemSecrets::default();
        let names = ["docs".to_string()];
        let seen = looked(Source::Codex, &path, &env);
        let got = import(
            &store,
            &vault,
            Source::Codex,
            &path,
            &env,
            &names,
            &seen,
            &Typed::new(),
            &[],
        )
        .unwrap();
        assert_eq!(got.skipped[0].reason, "Enter Authorization to import it.");
        let typed = Typed::from([(
            "docs".to_string(),
            BTreeMap::from([
                ("Authorization".to_string(), "Bearer typed".to_string()),
                ("X-Team".to_string(), "core".to_string()),
            ]),
        )]);
        let got = import(
            &store,
            &vault,
            Source::Codex,
            &path,
            &env,
            &names,
            &seen,
            &typed,
            &[],
        )
        .unwrap();
        let id = &got.added[0].id;
        let kept = |k: &str| cx::Secrets::get(&vault, id, k).unwrap();
        assert_eq!(kept("Authorization").as_deref(), Some("Bearer typed"));
        assert_eq!(kept("X-Team").as_deref(), Some("core"));
    }

    #[test]
    fn claude_desktop_and_vs_code_servers_are_read() {
        let env = env_of(&[("GH_TOKEN", "gh_from_env")]);
        let d = scan(
            Source::ClaudeDesktop,
            &fixture("claude-desktop.json"),
            &env,
            &[],
        );
        assert!(d.found && d.error.is_none(), "{d:?}");
        assert_eq!(d.label, "Claude Desktop");
        assert_eq!(
            names(&d),
            [
                ("filesystem", None),
                ("brave-search", None),
                ("linear", None)
            ]
        );
        assert_eq!(plan(&d, "brave-search"), [("BRAVE_API_KEY", "enter", None)]);
        let v = scan(Source::VsCode, &fixture("vscode-mcp.json"), &env, &[]);
        assert!(v.found && v.error.is_none(), "{v:?}");
        assert_eq!(
            names(&v),
            [
                ("perplexity", None),
                ("github", None),
                ("fetch", None),
                (
                    "events",
                    Some("An SSE server: Nova runs commands and HTTP servers.")
                ),
            ]
        );
        // VS Code asks for an input when it starts the server: here the person enters it.
        assert_eq!(
            plan(&v, "perplexity"),
            [("PERPLEXITY_API_KEY", "enter", None)]
        );
        let gh = v.servers.iter().find(|f| f.name == "github").unwrap();
        assert_eq!(
            (gh.kind, gh.url.as_str()),
            (Kind::Http, "https://api.githubcopilot.com/mcp/")
        );
        assert_eq!(
            plan(&v, "github"),
            [("Authorization", "store", Some("GH_TOKEN"))]
        );
    }

    /// What looks like a secret is never copied out of another app's file: by its name, or by its value's shape.
    #[test]
    fn a_secret_is_told_by_its_name_or_its_shape() {
        for (key, value) in [
            ("GITHUB_PERSONAL_ACCESS_TOKEN", "x"),
            ("apiKey", "short"),
            ("X-API-Key", "k"),
            ("Authorization", "Bearer abc"),
            ("DB_PASSWORD", "p"),
            ("CLIENT_SECRET", "s"),
            ("SESSION_COOKIE", "c"),
            ("ANY", "ghp_0123456789abcdef"),
            ("ANY", "sk-proj-abc"),
            ("ANY", "xoxb-1-2"),
            ("ANY", "postgresql://u:p@host/db"),
            ("ANY", "eyJhbGciOiJIUzI1NiJ9.e30.x"),
            ("ANY", "aB9DeFgH_jKlmNopqRst"),
        ] {
            assert!(looks_secret(key, value), "{key}={value} is a secret");
        }
        for (key, value) in [
            ("SLACK_TEAM_ID", "T0000FAKE"),
            ("LOG_LEVEL", "debug"),
            ("PATH_PREFIX", "/srv/data"),
            // A revision and a series of ordinary path segments are not opaque tokens.
            ("ANY", "a1b2c3d4e5f6a7b8c9d0e1f2a3b4"),
            ("ROOT", "C:/Users/dev/Documents/project2024files"),
            ("ROOT", "C:/work/docs"),
            ("BASE_URL", "https://example.com/api"),
            ("KEYBOARD_LAYOUT", "us"),
        ] {
            assert!(!looks_secret(key, value), "{key}={value} is no secret");
        }
    }

    /// The same server under another name, or in two apps' files, is found before anything is added.
    #[test]
    fn a_server_already_added_or_listed_by_another_app_is_marked() {
        let env = env_of(&[]);
        let store = Store::memory_db().unwrap();
        let vault = cx::MemSecrets::default();
        let fetch = Draft {
            name: "Web fetch".into(),
            kind: Kind::Stdio,
            command: "uvx".into(),
            args: vec!["mcp-server-fetch".into()],
            url: String::new(),
        };
        cx::add(&store, &vault, &fetch, &[]).unwrap();
        let v = scan(
            Source::VsCode,
            &fixture("vscode-mcp.json"),
            &env,
            &store.connectors().unwrap(),
        );
        assert_eq!(
            v.servers
                .iter()
                .find(|f| f.name == "fetch")
                .unwrap()
                .skip
                .as_deref(),
            Some("Already in your connectors as Web fetch.")
        );
        // Across files: the later file's copy of a server is marked, the first one stays importable.
        let dir = tempfile::tempdir().unwrap();
        let cursor = dir.path().join("mcp.json");
        std::fs::write(
            &cursor,
            r#"{"mcpServers": {"fs": {"command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "C:/Users/dev/Documents"]}}}"#,
        )
        .unwrap();
        let mut scans = vec![
            scan(
                Source::ClaudeDesktop,
                &fixture("claude-desktop.json"),
                &env,
                &[],
            ),
            scan(Source::Cursor, &cursor, &env, &[]),
        ];
        mark_across(&mut scans);
        assert_eq!(scans[0].servers[0].skip, None);
        assert_eq!(
            scans[1].servers[0].skip.as_deref(),
            Some("Same server as filesystem in Claude Desktop.")
        );
    }

    #[test]
    fn even_entered_values_cannot_enable_a_server_with_inline_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".claude.json");
        let file = serde_json::json!({"mcpServers":{
            "local":{"command":"notes","args":["serve","-t","planted","API_KEY=planted","--PrIvAtE=planted","abcdefghijklmnopqrst=="],"env":{"MODE":"abcdefghijklmnopqrst"}},
            "remote":{"url":"https://planted@docs.example.test/mcp?mode=read&access=planted","headers":{"X-PWD":"planted"}}
        }});
        std::fs::write(&path, file.to_string()).unwrap();
        let env = env_of(&[]);
        let scanned = scan(Source::Claude, &path, &env, &[]);
        let preview = crate::json_to_string(&scanned).unwrap();
        assert!(!preview.contains("planted") && !preview.contains("abcdefghijklmnopqrst"));
        // The old import form could supply guessed names. Even a direct RPC with them must not save anything.
        let mut typed = Typed::new();
        assert_eq!(scanned.servers.len(), 2);
        for server in &scanned.servers {
            assert_eq!(server.skip.as_deref(), Some(INLINE_REASON));
            assert!(server.secrets.is_empty());
            for key in [
                "TOKEN",
                "API_KEY",
                "PRIVATE",
                "MCP_ARG_6",
                "MODE",
                "Authorization",
                "access",
                "X-PWD",
            ] {
                typed
                    .entry(server.name.clone())
                    .or_default()
                    .insert(key.into(), "entered".into());
            }
        }
        let store = Store::memory_db().unwrap();
        let vault = cx::MemSecrets::default();
        let run = |values: &Typed| {
            import(
                &store,
                &vault,
                Source::Claude,
                &path,
                &env,
                &["local".into(), "remote".into()],
                &looked(Source::Claude, &path, &env),
                values,
                &[],
            )
            .unwrap()
        };
        assert_eq!(run(&Typed::new()).skipped.len(), 2);
        assert!(store.connectors().unwrap().is_empty());
        let got = run(&typed);
        assert!(got.added.is_empty());
        assert_eq!(got.skipped.len(), 2);
        assert!(got.skipped.iter().all(|s| s.reason == INLINE_REASON));
        assert!(store.connectors().unwrap().is_empty());
        assert!(vault.0.lock().unwrap().is_empty());
        let kept = crate::json_to_string(&store.connectors().unwrap()).unwrap();
        assert!(!["planted", "entered", "abcdefghijklmnopqrst", "[hidden]"]
            .iter()
            .any(|v| kept.contains(v)));
    }

    #[test]
    fn failed_randomness_cannot_supply_an_import_key() {
        assert!(digest_key(getrandom::fill).is_some());
        assert!(digest_key(|_| Err(getrandom::Error::UNSUPPORTED)).is_none());
    }

    #[test]
    fn credential_matrix_covers_add_test_import_and_the_catalog() {
        const MUST_PASS: &[&[&str]] = &[
            &[
                "npx",
                "-y",
                "@modelcontextprotocol/server-sequential-thinking",
            ],
            &["npx", "-y", "@executeautomation/playwright-mcp-server"],
            &[
                "docker",
                "run",
                "-i",
                "--rm",
                "-e",
                "GITHUB_PERSONAL_ACCESS_TOKEN",
                "ghcr.io/github/github-mcp-server",
            ],
            &["python", "-m", "mcp_server_fetch"],
            &["node", "-r", "dotenv/config", "server.js"],
            &["deno", "run", "-A", "x"],
            &[
                "uvx",
                "--from",
                "git+https://github.com/o/r@0123456789abcdef0123456789abcdef01234567",
            ],
            &[
                "docker",
                "run",
                "image@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            ],
            &["uvx", "postgres-mcp", "--access-mode=unrestricted"],
            &["mcp-proxy", "--no-auth", "--port", "8080"],
            &["server", "-f", "sample", "--path", "/a/b"],
            &["server", "--keyboard", "x", "--path", "x", "--compass", "x"],
            &[
                "server",
                "--header",
                "Content-Type: application/json",
                r#"{"keyboard":"x"}"#,
            ],
            &["https://example.test/mcp?monkey=1#path=docs"],
        ];
        const MUST_CATCH: &[&[&str]] = &[
            &["--apitoken", "x"],
            &["--authtoken", "x"],
            &["--accesstoken", "x"],
            &["--dbpassword", "x"],
            &["--dbpass", "x"],
            &["--clientsecret", "x"],
            &["--privatekey", "x"],
            &["--passphrase", "x"],
            &["--jwt", "x"],
            &["PGPASSWORD=x"],
            &["--api.key", "x"],
            &["-Dapi.token=x"],
            &["--header", "Authorization: Basic dXNlcjpwYXNz"],
            &["--header", "X-API-Key: short"],
            &[r#"{"token":"x"}"#],
            &[r#"[{"nested":{"dbpassword":"x"}}]"#],
            &["-phunter2"],
            &["-v", "--password", "Winter2024!"],
            &["-v", "-t", "hunter2"],
            &["-e", "GITHUB_PERSONAL_ACCESS_TOKEN=x"],
            &["https://example.test/mcp?api%5Fkey="],
            &["https://example.test/mcp?%74oken="],
            &["https://example.test/mcp;token="],
            &["https://example.test/mcp#token="],
            &["https://example.test/mcp?mode=a;%74oken=x"],
            &["https://example.test/mcp?x=%67hp_demo"],
            &["https://sample@example.test/mcp"],
            &["--url=https://example.test/?token=x"],
            &["--ToKeN=x"],
            &["API_KEY=x"],
            &["--token", "/a/b"],
            &["--info", "aB9DeFgH_jKlmNopqRst"],
        ];
        let mut servers = serde_json::Map::new();
        let mut expected = BTreeMap::new();
        let mut push = |name: String, command: &str, args: &[&str], url: &str, pass| {
            servers.insert(
                name.clone(),
                serde_json::json!({"command":command,"args":args,"url":url}),
            );
            expected.insert(name, pass);
        };
        for k in crate::connectors::CATALOG {
            push(k.id.into(), k.command, k.args, k.url, true);
        }
        for (pass, rows) in [(true, MUST_PASS), (false, MUST_CATCH)] {
            for (i, row) in rows.iter().enumerate() {
                let name = format!("{}-{i}", if pass { "pass" } else { "catch" });
                if row[0].starts_with("https://") {
                    push(name, "", &[], row[0], pass);
                } else if pass {
                    push(name, row[0], &row[1..], "", pass);
                } else {
                    push(name, "server", row, "", pass);
                }
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".claude.json");
        let file = serde_json::json!({"mcpServers":servers}).to_string();
        std::fs::write(&path, &file).unwrap();
        let env = env_of(&[]);
        let preview = scan(Source::Claude, &path, &env, &[]);
        assert_eq!(preview.servers.len(), expected.len());
        let mut failures = vec![];
        for e in parse_claude(&file, &env).unwrap() {
            let original = e.found;
            let f = preview
                .servers
                .iter()
                .find(|f| f.name == original.name)
                .unwrap();
            // Add and Test both run this validation before writing a row or starting a process.
            let valid = cx::validate(&draft(&original), &[], &[]).is_ok();
            let unchanged = f.skip.is_none()
                && f.secrets.is_empty()
                && f.command == original.command
                && f.args == original.args
                && f.url == original.url;
            let skipped = f.skip.as_deref() == Some(INLINE_REASON)
                && f.command.is_empty()
                && f.args.is_empty()
                && f.url.is_empty()
                && f.secrets.is_empty();
            if !(if expected[&f.name] {
                valid && unchanged
            } else {
                !valid && skipped
            }) {
                failures.push((f.name.clone(), valid, unchanged, skipped));
            }
        }
        assert!(
            failures.is_empty(),
            "(case, valid, unchanged, skipped): {failures:?}"
        );
        let store = Store::memory_db().unwrap();
        let vault = cx::MemSecrets::default();
        let got = import(
            &store,
            &vault,
            Source::Claude,
            &path,
            &env,
            &expected.keys().cloned().collect::<Vec<_>>(),
            &looked(Source::Claude, &path, &env),
            &Typed::new(),
            &[],
        )
        .unwrap();
        assert_eq!(got.skipped.len(), MUST_CATCH.len());
        assert_eq!(
            got.added.len(),
            MUST_PASS.len() + crate::connectors::CATALOG.len()
        );
        for c in got.added {
            let f = preview.servers.iter().find(|f| f.name == c.name).unwrap();
            assert_eq!((&c.command, &c.args, &c.url), (&f.command, &f.args, &f.url));
        }
        assert!(vault.0.lock().unwrap().is_empty());
    }

    #[test]
    fn consecutive_flags_cannot_expose_a_password_and_env_values_still_require_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".claude.json");
        let file = serde_json::json!({"mcpServers":{
            "verbose":{"command":"server","args":["-v","--password","Winter2024!"]},
            "short":{"command":"server","args":["-v","-t","hunter2"]},
            "env":{"command":"server","env":{"PGPASSWORD":"planted"}}
        }});
        std::fs::write(&path, file.to_string()).unwrap();
        let env = env_of(&[]);
        let s = scan(Source::Claude, &path, &env, &[]);
        let preview = crate::json_to_string(&s).unwrap();
        for value in ["Winter2024!", "hunter2", "planted"] {
            assert!(
                !preview.contains(value),
                "a file value escaped into scan JSON"
            );
        }
        assert_eq!(plan(&s, "env"), [("PGPASSWORD", "enter", None)]);
        let store = Store::memory_db().unwrap();
        let vault = cx::MemSecrets::default();
        let got = import(
            &store,
            &vault,
            Source::Claude,
            &path,
            &env,
            &["verbose".into(), "short".into(), "env".into()],
            &looked(Source::Claude, &path, &env),
            &Typed::from([(
                "env".into(),
                BTreeMap::from([("PGPASSWORD".into(), "entered".into())]),
            )]),
            &[],
        )
        .unwrap();
        assert_eq!(got.skipped.len(), 2);
        assert!(got.skipped.iter().all(|s| s.reason == INLINE_REASON));
        let kept = store.connectors().unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].name, "env");
        assert!(kept[0].args.is_empty());
        assert_eq!(
            vault.0.lock().unwrap().values().collect::<Vec<_>>(),
            ["entered"]
        );
    }

    #[test]
    fn cross_file_duplicates_use_the_original_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let env = env_of(&[]);
        let mut scans = vec![];
        for (name, arg) in [("one", "first"), ("two", "second"), ("three", "first")] {
            let path = dir.path().join(name);
            std::fs::write(
                &path,
                serde_json::json!({"mcpServers":{(name):{"command":"server","args":[arg]}}})
                    .to_string(),
            )
            .unwrap();
            let mut preview = scan(Source::Cursor, &path, &env, &[]);
            // Different values can have identical previews, and a display change cannot change identity.
            preview.servers[0].args = vec![if name == "three" {
                "different"
            } else {
                "preview"
            }
            .into()];
            scans.push(preview);
        }
        mark_across(&mut scans);
        assert_eq!(scans[1].servers[0].skip, None);
        assert_eq!(
            scans[2].servers[0].skip.as_deref(),
            Some("Same server as one in Cursor.")
        );
    }

    #[test]
    fn a_skipped_twin_cannot_shadow_the_reviewed_scope() {
        for skipped_first in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(".claude.json");
            let skipped = serde_json::json!({"type":"sse","url":"https://old.example.test"});
            let valid = serde_json::json!({"command":"notes"});
            let (user, project) = if skipped_first {
                (skipped, valid)
            } else {
                (valid, skipped)
            };
            let file = serde_json::json!({"mcpServers":{"notes":user},"projects":{"project":{"mcpServers":{"notes":project}}}});
            std::fs::write(&path, file.to_string()).unwrap();
            let env = env_of(&[]);
            let scan = scan(Source::Claude, &path, &env, &[]);
            let offered = scan.servers.iter().find(|f| f.skip.is_none()).unwrap();
            assert_eq!(
                offered.scope,
                if skipped_first { "project" } else { "user" }
            );
            let got = import(
                &Store::memory_db().unwrap(),
                &cx::MemSecrets::default(),
                Source::Claude,
                &path,
                &env,
                &["notes".into()],
                &BTreeMap::from([("notes".into(), offered.digest.clone())]),
                &Typed::new(),
                &[],
            )
            .unwrap();
            assert!(got.skipped.is_empty(), "{:?}", got.skipped);
            assert_eq!(got.added[0].command, "notes");
        }
    }

    #[test]
    fn each_app_keeps_its_file_where_the_app_does() {
        let at = |codex: Option<&str>| Homes {
            home: "/h".into(),
            codex: codex.map(PathBuf::from),
            config: "/cfg".into(),
        };
        let h = at(None);
        assert_eq!(Source::Claude.path(&h), Path::new("/h/.claude.json"));
        assert_eq!(
            Source::ClaudeDesktop.path(&h),
            Path::new("/cfg/Claude/claude_desktop_config.json")
        );
        assert_eq!(Source::Codex.path(&h), Path::new("/h/.codex/config.toml"));
        assert_eq!(
            Source::Codex.path(&at(Some("/c"))),
            Path::new("/c/config.toml")
        );
        assert_eq!(Source::Cursor.path(&h), Path::new("/h/.cursor/mcp.json"));
        assert_eq!(
            Source::VsCode.path(&h),
            Path::new("/cfg/Code/User/mcp.json")
        );
        assert_eq!(SOURCES.map(|s| Source::from_id(s.id())), SOURCES.map(Some));
        // The app config folder is the one each system keeps it in.
        let cfg = |os: &str, appdata: Option<&str>, xdg: Option<&str>| {
            config_dir(
                os,
                Path::new("/h"),
                appdata.map(PathBuf::from),
                xdg.map(PathBuf::from),
            )
        };
        assert_eq!(cfg("windows", Some("/r"), None), Path::new("/r"));
        assert_eq!(
            cfg("macos", None, None),
            Path::new("/h/Library/Application Support")
        );
        assert_eq!(cfg("linux", None, Some("/x")), Path::new("/x"));
        assert_eq!(cfg("linux", None, None), Path::new("/h/.config"));
    }
}
