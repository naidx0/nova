//! Installing a plugin from a folder (plugins plan P1) and moving it between versions (P2). A plugin is a `plugin.json`
//! ([`PluginManifest`]) beside the files it lists. Install checks every listed file against its sha256, copies only those
//! files, and `plugin.json` itself, under `<data>/plugins/<id>/<version>/`, and registers the entry as a stdio connector, so
//! approval, scopes, scrubbing and tool counts are the connector path's, unchanged. Upgrade keeps the version it leaves so
//! [`rollback`] can return to it. Nothing here fetches anything: the folder is already on the machine.
use crate::{PluginKind, PluginManifest};
use sequence_core::connectors::{
    self, Connector, Draft, Kind, Place, SecretKey, SecretValue, Secrets,
};
use sequence_core::corpus::{self, CorpusStore};
use sequence_core::Store;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn plugin_dir(data: &Path, id: &str) -> PathBuf {
    data.join("plugins").join(id)
}

fn plain(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\']) && name != "." && name != ".."
}

/// The plugin an installed connector came from, when it came from one.
fn plugin_id(c: &Connector) -> Option<&str> {
    c.extra.get("plugin")?.get("id")?.as_str()
}

fn plugin_field<'a>(c: &'a Connector, field: &str) -> Option<&'a str> {
    c.extra.get("plugin")?.get(field)?.as_str()
}

fn installed(store: &Store, id: &str) -> Result<Option<Connector>, String> {
    let all = store.connectors().map_err(|e| e.to_string())?;
    Ok(all.into_iter().find(|c| plugin_id(c) == Some(id)))
}

/// Read one listed file from `src`: a regular file (never a symlink), whose hash matches.
fn verified(src: &Path, rel: &str, sha256: &str) -> Result<Vec<u8>, String> {
    let path = src.join(rel);
    let meta = fs::symlink_metadata(&path).map_err(|e| format!("{rel}: {e}"))?;
    if !meta.file_type().is_file() {
        return Err(format!("{rel}: not a regular file"));
    }
    let bytes = fs::read(&path).map_err(|e| format!("{rel}: {e}"))?;
    let got: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if got != sha256 {
        return Err(format!("{rel}: the file does not match its sha256"));
    }
    Ok(bytes)
}

/// Before a plugin's connector runs: when `command` sits in a staged `<data>/plugins/<id>/<version>/` folder, that
/// folder's manifest and every file it lists must still match their hashes. A command anywhere else is not a staged
/// plugin and passes.
pub fn verify_staged_entry(command: &str) -> Result<(), String> {
    for dir in Path::new(command).ancestors().skip(1) {
        let staged = dir.join("plugin.json").is_file()
            && dir
                .parent()
                .and_then(Path::parent)
                .and_then(Path::file_name)
                .is_some_and(|n| n == "plugins");
        if staged {
            return read_folder(dir).map(|_| ());
        }
    }
    Ok(())
}

/// The connector rows a sync or events pull may spawn: a staged plugin whose files no longer match its manifest is
/// left out (its source then fails as unregistered), as [`verify_staged_entry`] stops it on the tool path.
pub fn runnable(rows: Vec<Connector>) -> Vec<Connector> {
    rows.into_iter()
        .filter(|c| verify_staged_entry(&c.command).is_ok())
        .collect()
}

/// Read and check the manifest in `src`, and every file it lists. Returns the manifest, its text and the file contents.
#[allow(clippy::type_complexity)]
fn read_folder(src: &Path) -> Result<(PluginManifest, String, Vec<(String, Vec<u8>)>), String> {
    let text =
        fs::read_to_string(src.join("plugin.json")).map_err(|e| format!("plugin.json: {e}"))?;
    let m = PluginManifest::parse(&text)?;
    if !plain(&m.id) || !plain(&m.version) {
        return Err("id and version must be plain names".into());
    }
    let mut blobs = Vec::new();
    for f in &m.files {
        blobs.push((f.path.clone(), verified(src, &f.path, &f.sha256)?));
    }
    Ok((m, text, blobs))
}

/// Copy a version into `<data>/plugins/<id>/<version>/`; returns the entry's path.
fn stage(
    data: &Path,
    m: &PluginManifest,
    text: &str,
    blobs: &[(String, Vec<u8>)],
) -> Result<PathBuf, String> {
    let version_dir = plugin_dir(data, &m.id).join(&m.version);
    for (rel, bytes) in blobs {
        let to = version_dir.join(rel);
        fs::create_dir_all(to.parent().ok_or("bad path")?).map_err(|e| e.to_string())?;
        fs::write(&to, bytes).map_err(|e| format!("{rel}: {e}"))?;
    }
    fs::write(version_dir.join("plugin.json"), text).map_err(|e| e.to_string())?;
    let entry = version_dir.join(&m.entry);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&entry, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    Ok(entry)
}

/// The secret names an installed version declared, from the manifest copy kept with it.
fn secret_names(data: &Path, id: &str, version: &str) -> BTreeSet<String> {
    let path = plugin_dir(data, id).join(version).join("plugin.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|t| PluginManifest::parse(&t).ok())
        .map(|m| m.secrets.into_iter().collect())
        .unwrap_or_default()
}

/// The corpus row a `kind: "sync"` or `"events"` plugin installs under its name: one source pulling the declared
/// read tool (`{"connector","tool","args","map"?}` — ConnectorSource resolves it live), as a `"connector"` source
/// for a corpus sync or `"events"` for the feed the app's poll owns (`seqd corpus sync` leaves a feed alone).
/// Re-registering updates the pull and keeps the cursor; when `m`'s kind no longer pulls, the row goes. Call only
/// when the active or previous kind pulled — a plain tool plugin must not create a corpus db it has no use for.
fn set_pull_source(data_dir: &Path, m: &PluginManifest, c: &Connector) -> Result<(), String> {
    let mut corpus = CorpusStore::open(corpus::db_path(data_dir)).map_err(|e| e.to_string())?;
    let kind = match m.kind {
        PluginKind::Sync => "connector",
        PluginKind::Events => "events",
        PluginKind::Tool => {
            return corpus
                .remove_source(&m.id)
                .map(|_| ())
                .map_err(|e| e.to_string());
        }
    };
    let sync = m.sync.as_ref().ok_or("the plugin needs a sync block")?;
    let mut config = json!({"connector": c.id, "tool": sync.tool, "args": sync.args});
    if !sync.map.is_empty() {
        config["map"] = Value::Object(sync.map.clone());
    }
    corpus
        .source(kind, &m.id, &config.to_string(), "")
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Whether a plugin kind pulls a source: `sync` and `events` do; `tool` registers none.
fn pulls(m: &PluginManifest) -> bool {
    m.kind != PluginKind::Tool
}

/// Whether `c`'s installed plugin pulled a source — a sync or a feed row uninstall reconciles.
fn pulled(c: &Connector) -> bool {
    matches!(plugin_field(c, "kind"), Some("sync" | "events"))
}

fn check_secrets(wanted: &BTreeSet<&str>, given: &BTreeSet<&str>) -> Result<(), String> {
    if let Some(k) = wanted.difference(given).next() {
        return Err(format!("the plugin needs the secret {k}"));
    }
    if let Some(k) = given.difference(wanted).next() {
        return Err(format!("the plugin does not use the secret {k}"));
    }
    Ok(())
}

/// The scope each tool of `m` declared; a tool with none is left out and stays `write`.
fn declared_scopes(m: &PluginManifest) -> std::collections::BTreeMap<String, connectors::Scope> {
    m.tools
        .iter()
        .filter_map(|t| t.scope.map(|s| (t.name.clone(), s)))
        .collect()
}

/// What a plugin folder says it will do, read before anything is installed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Preview {
    pub id: String,
    pub name: String,
    pub version: String,
    /// What the install registers as: a tool connector, a corpus source, or an event feed.
    pub kind: crate::PluginKind,
    /// The secret names the install will ask for.
    pub secrets: Vec<String>,
    pub tools: Vec<PreviewTool>,
}

/// One tool and the scope it will run with: the one it declared, or `write` when it declared none.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PreviewTool {
    pub name: String,
    pub description: String,
    pub scope: connectors::Scope,
    /// True when the manifest named no scope, so `scope` is the fail-closed default.
    pub undeclared: bool,
}

/// Read the plugin in `src` and report its tools and scopes without installing it. The folder is
/// checked as for [`install`] (manifest, listed files, hashes), so a preview of a folder that
/// would not install is an error, not a promise. The error is refusal-shaped: what went wrong,
/// then what to fix.
pub fn preview(src: &Path) -> Result<Preview, String> {
    let (m, _, _) = read_folder(src).map_err(|e| {
        let mut why = e.as_str();
        if why.len() > 120 {
            let mut end = 120;
            while !why.is_char_boundary(end) {
                end -= 1;
            }
            why = why[..end].trim_end();
        }
        format!(
            "The plugin folder did not check out: {why}. Fix plugin.json and the files it lists, then preview again."
        )
    })?;
    Ok(Preview {
        id: m.id,
        name: m.name,
        version: m.version,
        kind: m.kind,
        secrets: m.secrets,
        tools: m
            .tools
            .into_iter()
            .map(|t| PreviewTool {
                undeclared: t.scope.is_none(),
                scope: t.scope.unwrap_or(connectors::Scope::Write),
                name: t.name,
                description: t.description,
            })
            .collect(),
    })
}

pub fn install(
    src: &Path,
    data_dir: &Path,
    store: &Store,
    vault: &dyn Secrets,
    secrets: &[SecretValue],
) -> Result<Connector, String> {
    let (m, text, blobs) = read_folder(src)?;
    if installed(store, &m.id)?.is_some() || plugin_dir(data_dir, &m.id).exists() {
        return Err(format!("{} is already installed", m.id));
    }
    let wanted: BTreeSet<&str> = m.secrets.iter().map(String::as_str).collect();
    let given: BTreeSet<&str> = secrets.iter().map(|s| s.key.as_str()).collect();
    check_secrets(&wanted, &given)?;
    let result = (|| {
        let entry = stage(data_dir, &m, &text, &blobs)?;
        let draft = Draft {
            name: m.name.clone(),
            kind: Kind::Stdio,
            command: entry.to_string_lossy().into_owned(),
            args: vec![],
            url: String::new(),
        };
        let mut c = connectors::add(store, vault, &draft, secrets)?;
        c.extra.insert(
            "plugin".into(),
            json!({"id": m.id, "version": m.version, "kind": m.kind}),
        );
        c.tool_scopes = declared_scopes(&m);
        let register = (|| -> Result<(), String> {
            store.put_connector(&c).map_err(|e| e.to_string())?;
            if pulls(&m) {
                set_pull_source(data_dir, &m, &c)?;
            }
            Ok(())
        })();
        if let Err(e) = register {
            let _ = connectors::remove(store, vault, &c.id);
            if pulls(&m) {
                if let Ok(mut corpus) = CorpusStore::open(corpus::db_path(data_dir)) {
                    let _ = corpus.remove_source(&m.id);
                }
            }
            return Err(e);
        }
        Ok(c)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(plugin_dir(data_dir, &m.id));
    }
    result
}

/// Move an installed plugin to the version in `src`. The version it leaves stays for [`rollback`]; the one before that
/// goes, with any secret only it used. Secrets the plugin already has are kept; `secrets` gives values for the names the
/// new version adds, and nothing else.
pub fn upgrade(
    src: &Path,
    data_dir: &Path,
    store: &Store,
    vault: &dyn Secrets,
    secrets: &[SecretValue],
) -> Result<Connector, String> {
    let (m, text, blobs) = read_folder(src)?;
    let Some(mut c) = installed(store, &m.id)? else {
        return Err(format!("{} is not installed", m.id));
    };
    let current = plugin_field(&c, "version").unwrap_or_default().to_string();
    if current == m.version {
        return Err(format!("{} is already at version {current}", m.id));
    }
    let had: BTreeSet<String> = c.secrets.iter().map(|s| s.key.clone()).collect();
    let wanted: BTreeSet<&str> = m.secrets.iter().map(String::as_str).collect();
    let new_names: BTreeSet<&str> = wanted
        .iter()
        .copied()
        .filter(|k| !had.contains(*k))
        .collect();
    let given: BTreeSet<&str> = secrets.iter().map(|s| s.key.as_str()).collect();
    check_secrets(&new_names, &given)?;
    let fresh = !plugin_dir(data_dir, &m.id).join(&m.version).exists();
    if !fresh {
        return Err(format!("version {} is already on disk", m.version));
    }
    let staged = stage(data_dir, &m, &text, &blobs);
    let entry = match staged {
        Ok(e) => e,
        Err(e) => {
            let _ = fs::remove_dir_all(plugin_dir(data_dir, &m.id).join(&m.version));
            return Err(e);
        }
    };
    let mut put: Vec<String> = Vec::new();
    for s in secrets {
        if let Err(e) = vault.put(&c.id, &s.key, &s.value) {
            for k in &put {
                let _ = vault.delete(&c.id, k);
            }
            let _ = fs::remove_dir_all(plugin_dir(data_dir, &m.id).join(&m.version));
            return Err(format!("The credential store did not keep {}: {e}", s.key));
        }
        put.push(s.key.clone());
    }
    let before = c.clone();
    let dropped = plugin_field(&c, "previous").map(str::to_string);
    c.command = entry.to_string_lossy().into_owned();
    c.secrets = m
        .secrets
        .iter()
        .map(|k| SecretKey {
            key: k.clone(),
            place: Place::Env,
        })
        .collect();
    c.extra.insert(
        "plugin".into(),
        json!({"id": m.id, "version": m.version, "previous": current, "kind": m.kind}),
    );
    c.tool_scopes = declared_scopes(&m);
    let update = (|| -> Result<(), String> {
        store.put_connector(&c).map_err(|e| e.to_string())?;
        if pulls(&m) || pulled(&before) {
            set_pull_source(data_dir, &m, &c)?;
        }
        Ok(())
    })();
    if let Err(e) = update {
        for k in &put {
            let _ = vault.delete(&c.id, k);
        }
        let _ = store.put_connector(&before);
        let _ = fs::remove_dir_all(plugin_dir(data_dir, &m.id).join(&m.version));
        return Err(e);
    }
    // The version before the previous one can no longer come back: its files and the secrets only it used go.
    if let Some(old) = dropped.filter(|o| plain(o) && *o != m.version) {
        let keep: BTreeSet<String> = secret_names(data_dir, &m.id, &m.version)
            .union(&secret_names(data_dir, &m.id, &current))
            .cloned()
            .collect();
        for k in secret_names(data_dir, &m.id, &old).difference(&keep) {
            let _ = vault.delete(&c.id, k);
        }
        let _ = fs::remove_dir_all(plugin_dir(data_dir, &m.id).join(&old));
    }
    Ok(c)
}

/// Return an upgraded plugin to the version it left. The version it was on is dropped, with any secret only it used.
pub fn rollback(
    id: &str,
    data_dir: &Path,
    store: &Store,
    vault: &dyn Secrets,
) -> Result<Connector, String> {
    let Some(mut c) = installed(store, id)? else {
        return Err(format!("{id} is not installed"));
    };
    let Some(prev) = plugin_field(&c, "previous")
        .map(str::to_string)
        .filter(|p| plain(p))
    else {
        return Err(format!("{id} has no earlier version to return to"));
    };
    let current = plugin_field(&c, "version").unwrap_or_default().to_string();
    let path = plugin_dir(data_dir, id).join(&prev).join("plugin.json");
    read_folder(&plugin_dir(data_dir, id).join(&prev))?;
    let text = fs::read_to_string(&path).map_err(|e| format!("version {prev}: {e}"))?;
    let m = PluginManifest::parse(&text)?;
    for k in &m.secrets {
        if vault.get(&c.id, k)?.is_none() {
            return Err(format!(
                "version {prev} needs the secret {k}, which is gone"
            ));
        }
    }
    let was = c.clone();
    c.command = plugin_dir(data_dir, id)
        .join(&prev)
        .join(&m.entry)
        .to_string_lossy()
        .into_owned();
    c.secrets = m
        .secrets
        .iter()
        .map(|k| SecretKey {
            key: k.clone(),
            place: Place::Env,
        })
        .collect();
    c.extra.insert(
        "plugin".into(),
        json!({"id": id, "version": prev, "kind": m.kind}),
    );
    c.tool_scopes = declared_scopes(&m);
    let update = (|| -> Result<(), String> {
        store.put_connector(&c).map_err(|e| e.to_string())?;
        if pulls(&m) || pulled(&was) {
            set_pull_source(data_dir, &m, &c)?;
        }
        Ok(())
    })();
    if let Err(e) = update {
        let _ = store.put_connector(&was);
        return Err(e);
    }
    let keep: BTreeSet<String> = m.secrets.iter().cloned().collect();
    for k in secret_names(data_dir, id, &current).difference(&keep) {
        let _ = vault.delete(&c.id, k);
    }
    if plain(&current) {
        let _ = fs::remove_dir_all(plugin_dir(data_dir, id).join(&current));
    }
    Ok(c)
}

/// Remove an installed plugin: its connector, its secrets (those of the version kept for rollback too), its files. False
/// when it is not installed.
pub fn uninstall(
    id: &str,
    data_dir: &Path,
    store: &Store,
    vault: &dyn Secrets,
) -> Result<bool, String> {
    Ok(uninstall_reporting(id, data_dir, store, vault)?.removed)
}

/// What an uninstall did: whether the plugin was there, and the names of any secrets the credential store would not
/// delete (the plugin and its files are gone either way).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Uninstalled {
    pub removed: bool,
    pub unremoved_secrets: Vec<String>,
}

pub fn uninstall_reporting(
    id: &str,
    data_dir: &Path,
    store: &Store,
    vault: &dyn Secrets,
) -> Result<Uninstalled, String> {
    let Some(c) = installed(store, id)? else {
        return Ok(Uninstalled {
            removed: false,
            unremoved_secrets: vec![],
        });
    };
    let mut left = vec![];
    if let Some(prev) = plugin_field(&c, "previous").filter(|p| plain(p)) {
        for k in secret_names(data_dir, id, prev) {
            if vault.delete(&c.id, &k).is_err() {
                left.push(k);
            }
        }
    }
    if let Some(more) = connectors::remove_reporting(store, vault, &c.id)? {
        left.extend(more);
    }
    if pulled(&c) {
        // The corpus row goes with the plugin; a corpus db that will not open cannot hold it either.
        if let Ok(mut corpus) = CorpusStore::open(corpus::db_path(data_dir)) {
            let _ = corpus.remove_source(id);
        }
    }
    if plain(id) {
        let _ = fs::remove_dir_all(plugin_dir(data_dir, id));
    }
    left.sort();
    left.dedup();
    Ok(Uninstalled {
        removed: true,
        unremoved_secrets: left,
    })
}

/// The installed plugins and their versions, as `(id, version, previous)`.
pub fn list(store: &Store) -> Result<Vec<(String, String, Option<String>)>, String> {
    let all = store.connectors().map_err(|e| e.to_string())?;
    Ok(all
        .iter()
        .filter_map(|c| {
            let p: &Value = c.extra.get("plugin")?;
            Some((
                p.get("id")?.as_str()?.to_string(),
                p.get("version")?.as_str()?.to_string(),
                p.get("previous")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
            ))
        })
        .collect())
}
