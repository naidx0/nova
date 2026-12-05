//! App settings for the Pilots redesign (docs/redesign/GAPS.md 2.9; Settings 601, 604, 604b, 620): one JSON document
//! per workspace in `app_kv`. Main (`workspace` absent) holds the global defaults; a workspace keeps only the keys it
//! overrides, and the two map keys merge entry by entry, so one tool can differ from Main while the rest follow it.
use crate::changes::Change;
use crate::chatapi::ApiError;
use crate::store::Store;
use serde::Serialize;
use serde_json::{json, Map, Value};

/// Every key with what it takes; a value outside it is refused (fail closed) and nothing is written.
pub const KEYS: [(&str, &str); 25] = [
    ("theme", "light, dark or system"),
    ("accent", "blue, green, purple, orange or black"),
    ("text_size", "small, default or large"),
    ("compact_sidebar", "true or false"),
    ("show_marks", "true or false"),
    ("restore_last", "true or false"),
    ("language", "a language tag such as en or pt-BR"),
    (
        "shortcuts",
        "an object of action to keys, such as { \"search\": \"Cmd+Shift+K\" }",
    ),
    ("default_pilot", "a pilot id of 1 to 64 characters"),
    ("default_model", "{ provider, model } that Sequence can run"),
    ("sandbox", "a sandbox id of 1 to 64 characters"),
    (
        "permission",
        "act_then_tell, ask_first, read_only or full_autonomy",
    ),
    (
        "daily_spend_limit",
        "a positive number of dollars, or null for none",
    ),
    ("tools_enabled", "an object of tool id to true or false"),
    (
        "source_control_hosts",
        "an object of host to true or false, such as { \"github.com\": false }",
    ),
    (
        "commit_writing",
        "off, repository, conventional or custom: how a model writes the commit message and pull request",
    ),
    (
        "writing_instructions",
        "up to 2000 characters of how to write them, or null for none",
    ),
    (
        "source_control_extra_hosts",
        "a list of GitHub hosts to sign in to with gh, such as [ \"ghe.example.com\" ]",
    ),
    (
        "local_runs",
        "true or false: whether agents run on this computer (false sends work only to your other computers)",
    ),
    (
        "devices_enabled",
        "an object of a linked computer's key (64 hex characters) to true or false; a computer with no entry is on",
    ),
    (
        "device_host",
        "the key (64 hex characters) of the one computer new links and shares are made on, or null for none",
    ),
    (
        "confirm_thread_delete",
        "true or false: ask before a thread is deleted",
    ),
    (
        "confirm_thread_archive",
        "true or false: ask before a thread is archived",
    ),
    (
        "worktrees_from_origin",
        "true or false: a new worktree's branch starts from origin's copy of its base, fetched first",
    ),
    (
        "worktree_branch_prefix",
        "what a new worktree's branch name starts with, such as seq/ or max/ (a / is added when missing)",
    ),
];
/// Keys whose value is an object merged entry by entry (a patch entry of `null` removes that entry).
const MAPS: [&str; 4] = [
    "shortcuts",
    "tools_enabled",
    "source_control_hosts",
    "devices_enabled",
];
const MAIN: &str = "settings.main";

/// Why a workspace refuses `permission`: full auto, each agent runs on its own permissions, so a workspace sets none.
pub const WORKSPACE_HAS_NO_PERMISSION: &str =
    "Permissions are each agent's own: a workspace sets none.";

fn defaults() -> Value {
    json!({ "theme": "system", "accent": "blue", "text_size": "default", "compact_sidebar": false, "show_marks": true,
        "restore_last": true, "language": "en", "shortcuts": {}, "default_pilot": null, "default_model": null,
        "sandbox": "local", "permission": "full_autonomy", "daily_spend_limit": null, "tools_enabled": {},
        "source_control_hosts": {}, "commit_writing": "off", "writing_instructions": null,
        "source_control_extra_hosts": [], "local_runs": true, "devices_enabled": {},
        "device_host": null, "confirm_thread_delete": true, "confirm_thread_archive": false,
        "worktrees_from_origin": false,
        "worktree_branch_prefix": crate::worktree::BRANCH_PREFIX })
}

/// What `app_settings_get` returns: every key's value in force, and where each comes from ("main" or "workspace"; a
/// map key's source is an object of its entries).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppSettings {
    pub workspace: Option<String>,
    pub values: Value,
    pub source: Value,
}

fn slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

fn name(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= 64)
}

fn valid(key: &str, v: &Value) -> bool {
    let one_of = |opts: &[&str]| v.as_str().is_some_and(|s| opts.contains(&s));
    match key {
        "theme" => one_of(&["light", "dark", "system"]),
        "accent" => one_of(&["blue", "green", "purple", "orange", "black"]),
        "text_size" => one_of(&["small", "default", "large"]),
        "compact_sidebar"
        | "show_marks"
        | "restore_last"
        | "local_runs"
        | "confirm_thread_delete"
        | "confirm_thread_archive"
        | "worktrees_from_origin" => v.is_boolean(),
        "commit_writing" => one_of(&crate::writing::MODES),
        "worktree_branch_prefix" => v.as_str().is_some_and(crate::worktree::valid_prefix),
        "source_control_extra_hosts" => v
            .as_array()
            .is_some_and(|a| a.iter().all(|h| h.as_str().is_some_and(host_name))),
        "writing_instructions" => v
            .as_str()
            .is_some_and(|s| s.chars().count() <= crate::writing::INSTRUCTIONS_MAX),
        "language" => v.as_str().is_some_and(|s| {
            (2..=35).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        }),
        "shortcuts" => v.as_object().is_some_and(|m| {
            m.iter().all(|(a, k)| {
                slug(a)
                    && k.as_str()
                        .is_some_and(|k| (1..=32).contains(&k.chars().count()))
            })
        }),
        "default_pilot" | "sandbox" => name(v),
        "default_model" => match (v["provider"].as_str(), v["model"].as_str()) {
            (Some(p), Some(m)) => {
                v.as_object().is_some_and(|o| o.len() == 2)
                    && crate::providers::registry().provider(p).is_some()
                    && crate::providers::delegate_args(p, Some(m), None).is_ok()
            }
            _ => false,
        },
        "permission" => one_of(&crate::pilots::PERMISSIONS),
        "daily_spend_limit" => v.as_f64().is_some_and(|n| n > 0.0 && n <= 1_000_000.0),
        "device_host" => v.as_str().is_some_and(hex_key),
        "devices_enabled" => v
            .as_object()
            .is_some_and(|m| m.iter().all(|(k, on)| hex_key(k) && on.is_boolean())),
        "tools_enabled" | "source_control_hosts" => v
            .as_object()
            .is_some_and(|m| m.iter().all(|(t, on)| slug(t) && on.is_boolean())),
        _ => false,
    }
}

/// How Ship writes the commit message and pull request for a thread in `workspace`: the writer's instructions for the
/// mode chosen in Settings, Source control, "Commits & pull requests" (`writing::instructions`), or `None` when it is
/// off. Unreadable settings leave it off.
pub fn writing(store: &Store, workspace: Option<&str>) -> Option<String> {
    let v = store.app_settings(workspace).ok()?.values;
    crate::writing::instructions(
        v["commit_writing"].as_str().unwrap_or("off"),
        v["writing_instructions"].as_str().unwrap_or(""),
    )
}

/// One host as `source_control_extra_hosts` keeps it: 1 to 253 characters of lowercase letters, digits, dots and
/// hyphens, with an optional `:port`.
fn host_name(s: &str) -> bool {
    let (name, port) = match s.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (s, None),
    };
    (1..=253).contains(&s.len())
        && port.is_none_or(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
        && name.split('.').all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// The GitHub hosts added in Settings, Source control ("Add host"): Main's `source_control_extra_hosts`, in the order
/// saved. Unreadable settings list none.
pub fn extra_hosts(store: &Store) -> Vec<String> {
    store
        .app_settings(None)
        .ok()
        .and_then(|a| a.values["source_control_extra_hosts"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|h| h.as_str().map(String::from))
        .collect()
}

/// What a run that would start on this computer gets when Settings, Devices has "This computer" off.
pub const LOCAL_RUNS_OFF: &str =
    "Agents are turned off on this computer. Turn them on in Settings, Devices, or send this to another computer.";

/// Whether agents run on this computer: Main's `local_runs` (T3 Code's local environment switch). It names this machine,
/// so a workspace cannot override it and it never syncs. Unreadable settings leave it on.
pub fn local_runs(store: &Store) -> bool {
    store
        .app_settings(None)
        .ok()
        .and_then(|a| a.values["local_runs"].as_bool())
        .unwrap_or(true)
}

/// Whether the linked computer `key` (hex) is switched off in Settings, Devices: Main's `devices_enabled` entry for it
/// is `false`. A computer with no entry is on; unreadable settings switch nothing off.
pub fn device_off(store: &Store, key: &str) -> bool {
    store
        .app_settings(None)
        .ok()
        .and_then(|a| a.values["devices_enabled"].as_object().cloned())
        .unwrap_or_default()
        .iter()
        .any(|(k, on)| k.eq_ignore_ascii_case(key) && on == &Value::Bool(false))
}

/// A computer's key as settings keep it: 64 hex characters.
fn hex_key(k: &str) -> bool {
    k.len() == 64 && k.chars().all(|c| c.is_ascii_hexdigit())
}

/// The computer new links and shares are made on (Settings, Devices, "Make host"): Main's `device_host`, lowercase.
/// It travels with the device sync, so every computer of the person reads the same one; none when unset or unreadable.
pub fn device_host(store: &Store) -> Option<String> {
    store.app_settings(None).ok().and_then(|a| {
        a.values["device_host"]
            .as_str()
            .map(str::to_ascii_lowercase)
    })
}

/// What an ask to a linked computer that is switched off gets.
pub fn device_off_line(name: &str) -> String {
    format!("{name} is turned off in Settings, Devices.")
}

/// Whether new worktrees in `workspace` start from `origin` (Settings, Source control, "New worktrees start from
/// origin"). Unreadable settings leave it off.
pub fn worktrees_from_origin(store: &Store, workspace: Option<&str>) -> bool {
    store
        .app_settings(workspace)
        .is_ok_and(|a| a.values["worktrees_from_origin"] == Value::Bool(true))
}

/// What a new worktree's branch starts with in `workspace` (Settings, Source control, "Branch prefix"), ending in `/`;
/// `seq/` when unset or unreadable.
pub fn branch_prefix(store: &Store, workspace: Option<&str>) -> String {
    store
        .app_settings(workspace)
        .ok()
        .and_then(|a| {
            a.values["worktree_branch_prefix"]
                .as_str()
                .map(str::to_string)
        })
        .filter(|p| crate::worktree::valid_prefix(p))
        .map(|p| crate::worktree::branch_prefix(&p))
        .unwrap_or_else(|| crate::worktree::BRANCH_PREFIX.to_string())
}

/// The hosts switched off in Settings, Source control: Main's `source_control_hosts` entries set to `false`, lowercased.
/// A host with no entry is on. Unreadable settings switch nothing off.
pub fn hosts_off(store: &Store) -> Vec<String> {
    store
        .app_settings(None)
        .ok()
        .and_then(|a| a.values["source_control_hosts"].as_object().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, on)| on == &Value::Bool(false))
        .map(|(h, _)| h.to_ascii_lowercase())
        .collect()
}

/// `patch` applied to `doc`: a key set replaces, `null` removes; a map key's object merges entry by entry. Every key of
/// the result is checked.
pub fn apply(doc: &mut Map<String, Value>, patch: &Value) -> Result<(), ApiError> {
    let patch = patch
        .as_object()
        .ok_or_else(|| ApiError::invalid("The patch is an object of settings."))?;
    for (k, v) in patch {
        let Some((_, takes)) = KEYS.iter().find(|(key, _)| key == k) else {
            return Err(ApiError::invalid(format!("There is no setting {k}.")));
        };
        match (MAPS.contains(&k.as_str()), v) {
            (true, Value::Object(entries)) => {
                let mut m = doc
                    .get(k)
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                for (e, ev) in entries {
                    match ev {
                        Value::Null => m.remove(e),
                        _ => m.insert(e.clone(), ev.clone()),
                    };
                }
                if m.is_empty() {
                    doc.remove(k);
                } else {
                    doc.insert(k.clone(), Value::Object(m));
                }
            }
            (_, Value::Null) => {
                doc.remove(k);
            }
            _ => {
                doc.insert(k.clone(), v.clone());
            }
        }
        if doc.get(k).is_some_and(|v| !valid(k, v)) {
            return Err(ApiError::invalid(format!("{k} takes {takes}.")));
        }
    }
    Ok(())
}

/// `base` with `top` laid over it, map keys entry by entry; `source` marks what `top` set as `label`. A stored value this
/// build does not accept (a newer or older build wrote it) is skipped, so the one beneath stands.
fn overlay(
    base: &mut Map<String, Value>,
    source: &mut Map<String, Value>,
    top: &Map<String, Value>,
    label: &str,
) {
    for (k, v) in top {
        match (MAPS.contains(&k.as_str()), v) {
            (true, Value::Object(entries)) => {
                for (e, ev) in entries.iter().filter(|(e, ev)| {
                    valid(
                        k,
                        &Value::Object(Map::from_iter([((*e).clone(), (*ev).clone())])),
                    )
                }) {
                    base[k][e] = ev.clone();
                    source[k][e] = json!(label);
                }
            }
            _ if base.contains_key(k) && valid(k, v) => {
                base.insert(k.clone(), v.clone());
                source.insert(k.clone(), json!(label));
            }
            _ => {}
        }
    }
}

/// A workspace takes no `permission` ([`WORKSPACE_HAS_NO_PERMISSION`]); clearing one an older build stored is taken.
fn workspace_has_no_permission(workspace: Option<&str>, patch: &Value) -> Result<(), ApiError> {
    match workspace.is_some() && patch.get("permission").is_some_and(|v| !v.is_null()) {
        true => Err(ApiError::invalid(WORKSPACE_HAS_NO_PERMISSION)),
        false => Ok(()),
    }
}

/// A stored `permission` word as a mode; a word this build does not know is none.
fn mode_of(word: &str) -> Option<crate::approval::Mode> {
    use crate::approval::Mode;
    match word {
        "full_autonomy" => Some(Mode::Skip),
        "act_then_tell" => Some(Mode::Auto),
        "ask_first" | "read_only" => Some(Mode::Ask),
        _ => None,
    }
}

fn doc_key(workspace: Option<&str>) -> String {
    workspace.map_or(MAIN.into(), |w| format!("settings.workspace.{w}"))
}

impl Store {
    /// One stored settings document (empty when none is stored, or when it no longer parses: the defaults stand in).
    pub(crate) fn settings_doc(&self, key: &str) -> Result<Map<String, Value>, ApiError> {
        Ok(self
            .kv(key)?
            .and_then(|j| crate::json_from_str::<Map<String, Value>>(&j).ok())
            .unwrap_or_default())
    }

    fn known_workspace(&self, workspace: Option<&str>) -> Result<(), ApiError> {
        let Some(w) = workspace else { return Ok(()) };
        match self.workspace(w) {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(ApiError::not_found(format!("There is no workspace {w}."))),
            Err(e) => Err(ApiError {
                code: "store",
                message: e.to_string(),
            }),
        }
    }

    /// The settings in force for a workspace (`None`: Main): the defaults, then Main, then the workspace's overrides.
    pub fn app_settings(&self, workspace: Option<&str>) -> Result<AppSettings, ApiError> {
        self.known_workspace(workspace)?;
        let mut values = defaults().as_object().cloned().unwrap_or_default();
        // The defaults' maps are empty, so a map key starts with no entries to name.
        let mut source: Map<String, Value> = values
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    if v.is_object() {
                        json!({})
                    } else {
                        json!("main")
                    },
                )
            })
            .collect();
        overlay(&mut values, &mut source, &self.settings_doc(MAIN)?, "main");
        if let Some(w) = workspace {
            // A workspace's `permission` (an older build's) reads as Main's: it changes nothing.
            let mut doc = self.settings_doc(&doc_key(Some(w)))?;
            doc.remove("permission");
            overlay(&mut values, &mut source, &doc, "workspace");
        }
        Ok(AppSettings {
            workspace: workspace.map(String::from),
            values: Value::Object(values),
            source: Value::Object(source),
        })
    }

    /// Change Main (`None`) or a workspace's overrides by `patch` ([`apply`]); `null` on a workspace key inherits Main again.
    pub fn app_settings_set(
        &self,
        workspace: Option<&str>,
        patch: &Value,
    ) -> Result<AppSettings, ApiError> {
        self.known_workspace(workspace)?;
        workspace_has_no_permission(workspace, patch)?;
        let key = doc_key(workspace);
        let mut doc = self.settings_doc(&key)?;
        apply(&mut doc, patch)?;
        self.set_kv(&key, &Value::Object(doc).to_string())?;
        // A Main write joins the device log (a workspace's stays: its key names a local slug).
        crate::memlayers::oplog::pref_logged(&self.conn, &key, patch)?;
        self.changed(Change::Settings {
            workspace: workspace.map(String::from),
        });
        self.app_settings(workspace)
    }

    /// Whether `patch` would be accepted for Main (`None`) or a workspace, checked on a copy: nothing is written.
    pub fn app_settings_check(
        &self,
        workspace: Option<&str>,
        patch: &Value,
    ) -> Result<(), ApiError> {
        self.known_workspace(workspace)?;
        workspace_has_no_permission(workspace, patch)?;
        apply(&mut self.settings_doc(&doc_key(workspace))?, patch)
    }

    /// Drop every override of a workspace: it follows Main again ("Reset to Main").
    pub fn workspace_settings_reset(&self, workspace: &str) -> Result<AppSettings, ApiError> {
        self.known_workspace(Some(workspace))?;
        self.conn.execute(
            "DELETE FROM app_kv WHERE key=?1",
            [doc_key(Some(workspace))],
        )?;
        self.changed(Change::Settings {
            workspace: Some(workspace.into()),
        });
        self.app_settings(Some(workspace))
    }

    /// The permission mode stored explicitly in `app_settings` for Main, or `None` when the person has never saved one
    /// (so callers fall back to `agent-settings.json`). A workspace has no mode of its own.
    pub fn app_settings_explicit_permission(&self) -> Option<crate::approval::Mode> {
        self.settings_doc(MAIN).ok().and_then(|doc| {
            doc.get("permission")
                .and_then(Value::as_str)
                .and_then(mode_of)
        })
    }

    /// The merged `tools_enabled` map in force for `workspace` (or Main), empty on error.
    pub fn app_settings_tools_enabled(&self, workspace: Option<&str>) -> Map<String, Value> {
        let ws = workspace.filter(|w| self.workspace(w).ok().flatten().is_some());
        self.app_settings(ws)
            .ok()
            .and_then(|a| {
                a.values
                    .get("tools_enabled")
                    .and_then(Value::as_object)
                    .cloned()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws(s: &Store, name: &str) -> String {
        s.create_workspace(name, "me").unwrap().id
    }

    #[test]
    fn main_starts_at_the_defaults_with_every_key() {
        let s = Store::memory_db().unwrap();
        let a = s.app_settings(None).unwrap();
        // Sorted: serde_json keeps insertion order when another crate in the build turns on `preserve_order`.
        let mut keys: Vec<&str> = a
            .values
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort();
        let mut want: Vec<&str> = KEYS.iter().map(|(k, _)| *k).collect();
        want.sort();
        assert_eq!(keys, want, "values carries every key, and only those");
        assert_eq!(a.values, defaults());
        assert_eq!(
            a.values["permission"], "full_autonomy",
            "B15: a fresh workspace acts on its own"
        );
        for (k, _) in KEYS {
            let v = &a.values[k];
            assert!(
                v.is_null() || valid(k, v),
                "{k}: the default {v} passes its own check"
            );
        }
        assert_eq!(a.source["theme"], "main");
        assert_eq!(a.source["tools_enabled"], json!({}));
    }

    /// The host is one computer's key, every computer of the person reads the same one (the device sync carries it),
    /// choosing another moves it there too, and anything but a key is refused. Control: none before it is chosen.
    #[test]
    fn the_host_is_one_key_every_computer_reads() {
        let (pc, mac) = (Store::memory_db().unwrap(), Store::memory_db().unwrap());
        let sync = |from: &Store, to: &Store| {
            let device = from.mem_device().unwrap();
            let after = to.mem_vector().unwrap().get(&device).copied().unwrap_or(0);
            to.mem_apply(&from.mem_ops_since(&device, after).unwrap())
                .unwrap();
        };
        assert_eq!(device_host(&mac), None, "control");
        assert!(
            crate::settingstools::ASK_FIRST.contains(&"device_host"),
            "an agent moves it only with a yes"
        );
        let (a, b) = ("AB".repeat(32), "cd".repeat(32));
        pc.app_settings_set(None, &json!({ "device_host": a }))
            .unwrap();
        sync(&pc, &mac);
        assert_eq!(
            device_host(&mac),
            Some("ab".repeat(32)),
            "the other computer reads it"
        );
        mac.app_settings_set(None, &json!({ "device_host": b }))
            .unwrap();
        sync(&mac, &pc);
        assert_eq!(
            device_host(&pc),
            Some(b.clone()),
            "moved from the other computer"
        );
        for bad in [json!("studio"), json!("ab".repeat(31)), json!(7)] {
            assert!(pc
                .app_settings_set(None, &json!({ "device_host": bad }))
                .is_err());
        }
        assert_eq!(device_host(&pc), Some(b));
        pc.app_settings_set(None, &json!({ "device_host": null }))
            .unwrap();
        assert_eq!(device_host(&pc), None, "null: no host");
    }

    #[test]
    fn a_linked_computer_is_on_until_its_entry_says_false() {
        let s = Store::memory_db().unwrap();
        let (a, b) = ("ab".repeat(32), "cd".repeat(32));
        assert!(!device_off(&s, &a), "no entry: on");
        s.app_settings_set(None, &json!({"devices_enabled": {&a: false}}))
            .unwrap();
        assert!(device_off(&s, &a) && device_off(&s, &a.to_uppercase()));
        assert!(!device_off(&s, &b), "the others stay on");
        s.app_settings_set(None, &json!({"devices_enabled": {&a: null}}))
            .unwrap();
        assert!(!device_off(&s, &a), "null removes the entry: on again");
        for bad in [
            json!({"studio": false}),
            json!({ "ab".repeat(31): false }),
            json!({&b: "off"}),
        ] {
            assert!(
                s.app_settings_set(None, &json!({"devices_enabled": bad}))
                    .is_err(),
                "{bad}"
            );
        }
        assert_eq!(
            device_off_line("Studio"),
            "Studio is turned off in Settings, Devices."
        );
    }

    #[test]
    fn local_runs_is_on_until_switched_off_in_main_only() {
        let s = Store::memory_db().unwrap();
        assert!(local_runs(&s), "on by default");
        s.app_settings_set(None, &json!({"local_runs": false}))
            .unwrap();
        assert!(!local_runs(&s));
        assert!(s
            .app_settings_set(None, &json!({"local_runs": "no"}))
            .is_err());
        assert!(!local_runs(&s), "a refused value changes nothing");
        s.app_settings_set(None, &json!({"local_runs": null}))
            .unwrap();
        assert!(local_runs(&s), "null puts it back on");
    }

    #[test]
    fn writing_is_off_until_a_mode_is_chosen_and_follows_it() {
        let s = Store::memory_db().unwrap();
        assert_eq!(writing(&s, None), None, "off by default");
        s.app_settings_set(None, &json!({"commit_writing": "repository"}))
            .unwrap();
        assert!(
            writing(&s, None)
                .unwrap()
                .contains("recent commit subjects"),
            "repository conventions"
        );
        s.app_settings_set(None, &json!({"commit_writing": "conventional"}))
            .unwrap();
        assert!(writing(&s, None).unwrap().contains("Conventional Commits"));
        s.app_settings_set(
            None,
            &json!({"commit_writing": "custom", "writing_instructions": "Say why."}),
        )
        .unwrap();
        assert_eq!(
            writing(&s, None).as_deref(),
            Some("Say why."),
            "custom: the person's own words"
        );
        let too_long = "x".repeat(crate::writing::INSTRUCTIONS_MAX + 1);
        assert!(
            s.app_settings_set(None, &json!({"writing_instructions": too_long}))
                .is_err(),
            "a text past the cap is refused"
        );
        assert!(s
            .app_settings_set(None, &json!({"commit_writing": true}))
            .is_err());
        assert!(s
            .app_settings_set(None, &json!({"commit_writing": "fancy"}))
            .is_err());
        s.app_settings_set(None, &json!({"commit_writing": null}))
            .unwrap();
        assert_eq!(writing(&s, None), None, "back to off");
    }

    #[test]
    fn extra_hosts_lists_only_the_hosts_saved_in_main() {
        let s = Store::memory_db().unwrap();
        assert!(extra_hosts(&s).is_empty(), "no extra hosts by default");
        s.app_settings_set(
            None,
            &json!({"source_control_extra_hosts": ["ghe.corp.test", "git.local:8443"]}),
        )
        .unwrap();
        assert_eq!(extra_hosts(&s), ["ghe.corp.test", "git.local:8443"]);
        let long = "x".repeat(254);
        for bad in [
            json!({"source_control_extra_hosts": ["GHE.Corp.test"]}),
            json!({"source_control_extra_hosts": ["a host"]}),
            json!({"source_control_extra_hosts": [""]}),
            json!({"source_control_extra_hosts": ["-bad.test"]}),
            json!({"source_control_extra_hosts": ["h.test:port"]}),
            json!({"source_control_extra_hosts": [long]}),
            json!({"source_control_extra_hosts": "ghe.corp.test"}),
            json!({"source_control_extra_hosts": [7]}),
        ] {
            let e = s.app_settings_set(None, &bad).unwrap_err();
            assert_eq!(e.code, "invalid", "{bad}");
        }
        s.app_settings_set(None, &json!({"source_control_extra_hosts": []}))
            .unwrap();
        assert!(extra_hosts(&s).is_empty(), "an empty list clears them");
    }

    #[test]
    fn worktrees_from_origin_is_off_until_switched_on() {
        let s = Store::memory_db().unwrap();
        assert!(!worktrees_from_origin(&s, None));
        s.app_settings_set(None, &json!({"worktrees_from_origin": true}))
            .unwrap();
        assert!(worktrees_from_origin(&s, None));
        assert!(s
            .app_settings_set(None, &json!({"worktrees_from_origin": "yes"}))
            .is_err());
    }

    #[test]
    fn the_branch_prefix_is_seq_until_set_and_takes_only_ref_safe_names() {
        let s = Store::memory_db().unwrap();
        assert_eq!(branch_prefix(&s, None), "seq/");
        s.app_settings_set(None, &json!({"worktree_branch_prefix": "max"}))
            .unwrap();
        assert_eq!(branch_prefix(&s, None), "max/", "a missing / is added");
        s.app_settings_set(None, &json!({"worktree_branch_prefix": "team/max/"}))
            .unwrap();
        assert_eq!(branch_prefix(&s, None), "team/max/");
        for bad in [
            "", " ", "-x/", "a..b/", "a//b", "a b/", "/a", "a/.b", "x.lock/", "~a",
        ] {
            assert!(
                s.app_settings_set(None, &json!({ "worktree_branch_prefix": bad }))
                    .is_err(),
                "{bad:?} is refused"
            );
        }
        assert_eq!(
            branch_prefix(&s, None),
            "team/max/",
            "a refused patch writes nothing"
        );
    }

    #[test]
    fn hosts_off_lists_only_the_hosts_switched_off_in_main() {
        let s = Store::memory_db().unwrap();
        assert!(hosts_off(&s).is_empty(), "every host is on by default");
        s.app_settings_set(
            None,
            &json!({"source_control_hosts": {"GHE.Corp.test": false, "github.com": true}}),
        )
        .unwrap();
        assert_eq!(hosts_off(&s), ["ghe.corp.test"]);
        assert!(s
            .app_settings_set(
                None,
                &json!({"source_control_hosts": {"github.com": "off"}})
            )
            .is_err());
        s.app_settings_set(
            None,
            &json!({"source_control_hosts": {"GHE.Corp.test": null}}),
        )
        .unwrap();
        assert!(hosts_off(&s).is_empty(), "a removed entry is on again");
    }

    #[test]
    fn a_workspace_inherits_main_until_it_overrides_and_reset_drops_its_overrides() {
        let s = Store::memory_db().unwrap();
        let naid = ws(&s, "Naid Labs");
        s.app_settings_set(
            None,
            &json!({ "default_pilot": "researcher", "sandbox": "this-mac", "daily_spend_limit": 40,
                     "tools_enabled": { "github": true, "notion": true, "gmail": true } }),
        )
        .unwrap();
        let a = s
            .app_settings_set(
                Some(&naid),
                &json!({ "sandbox": "mac-mini-2", "tools_enabled": { "gmail": false } }),
            )
            .unwrap();
        assert_eq!(a.workspace.as_deref(), Some(naid.as_str()));
        assert_eq!(
            (&a.values["default_pilot"], &a.source["default_pilot"]),
            (&json!("researcher"), &json!("main"))
        );
        assert_eq!(
            (&a.values["sandbox"], &a.source["sandbox"]),
            (&json!("mac-mini-2"), &json!("workspace"))
        );
        // Contract change (full auto): a workspace sets no permission, so Main's is in force there.
        assert_eq!(a.source["permission"], "main");
        assert_eq!(a.values["daily_spend_limit"], 40);
        assert_eq!(
            a.values["tools_enabled"],
            json!({ "github": true, "notion": true, "gmail": false })
        );
        assert_eq!(
            a.source["tools_enabled"],
            json!({ "github": "main", "notion": "main", "gmail": "workspace" })
        );
        // Main moving moves every workspace that does not override the key.
        s.app_settings_set(None, &json!({ "daily_spend_limit": 60 }))
            .unwrap();
        assert_eq!(
            s.app_settings(Some(&naid)).unwrap().values["daily_spend_limit"],
            60
        );
        // `null` on a workspace key inherits Main again.
        let a = s
            .app_settings_set(Some(&naid), &json!({ "sandbox": null }))
            .unwrap();
        assert_eq!(
            (&a.values["sandbox"], &a.source["sandbox"]),
            (&json!("this-mac"), &json!("main"))
        );
        let a = s.workspace_settings_reset(&naid).unwrap();
        assert_eq!(a.values, s.app_settings(None).unwrap().values);
        assert!(a
            .source
            .as_object()
            .unwrap()
            .values()
            .all(|v| v == "main" || v.is_object()));
        assert_eq!(a.source["tools_enabled"]["gmail"], "main");
        // Main's `null` goes back to the default.
        let m = s
            .app_settings_set(None, &json!({ "daily_spend_limit": null }))
            .unwrap();
        assert_eq!(m.values["daily_spend_limit"], Value::Null);
    }

    #[test]
    fn a_bad_key_or_value_is_refused_and_nothing_is_written() {
        let s = Store::memory_db().unwrap();
        let before = s.app_settings(None).unwrap();
        for bad in [
            json!({ "theme": "sepia" }),
            json!({ "accent": "teal" }),
            json!({ "text_size": 14 }),
            json!({ "compact_sidebar": "yes" }),
            json!({ "language": "english please" }),
            json!({ "shortcuts": { "search": "" } }),
            json!({ "shortcuts": "Cmd+K" }),
            json!({ "default_pilot": "" }),
            json!({ "default_model": { "provider": "claude", "model": "--dangerously-skip" } }),
            json!({ "default_model": { "provider": "nobody", "model": "x" } }),
            json!({ "default_model": "grok-4" }),
            json!({ "sandbox": "x".repeat(65) }),
            json!({ "permission": "sometimes" }),
            json!({ "daily_spend_limit": -5 }),
            json!({ "daily_spend_limit": "40" }),
            json!({ "tools_enabled": { "gmail": "off" } }),
            json!({ "theme": "dark", "volume": 3 }),
            json!(["theme"]),
        ] {
            let e = s.app_settings_set(None, &bad).unwrap_err();
            assert_eq!(e.code, "invalid", "{bad}");
        }
        assert_eq!(
            s.app_settings(None).unwrap(),
            before,
            "a refused patch writes nothing"
        );
        assert_eq!(
            s.app_settings_set(None, &json!({ "permission": "sometimes" }))
                .unwrap_err()
                .message,
            "permission takes act_then_tell, ask_first, read_only or full_autonomy."
        );
        let ok = s
            .app_settings_set(
                None,
                &json!({ "default_model": { "provider": "claude", "model": "claude-opus-5-5" },
                         "shortcuts": { "search": "Cmd+Shift+K" }, "language": "pt-BR" }),
            )
            .unwrap();
        assert_eq!(ok.values["shortcuts"], json!({ "search": "Cmd+Shift+K" }));
        let gone = s
            .app_settings_set(None, &json!({ "shortcuts": { "search": null } }))
            .unwrap();
        assert_eq!(gone.values["shortcuts"], json!({}));
    }

    #[test]
    fn an_unknown_workspace_is_not_found_and_each_write_names_its_workspace() {
        let mut s = Store::memory_db().unwrap();
        let seen = std::sync::Arc::new(crate::sync::Mutex::new(vec![]));
        let log = seen.clone();
        s.set_change_hook(move |c| log.lock().unwrap().push((c.clone(), c.event())));
        assert_eq!(s.app_settings(Some("ghost")).unwrap_err().code, "not_found");
        assert_eq!(
            s.app_settings_set(Some("ghost"), &json!({ "theme": "dark" }))
                .unwrap_err()
                .code,
            "not_found"
        );
        assert_eq!(
            s.workspace_settings_reset("ghost").unwrap_err().code,
            "not_found"
        );
        let lab = ws(&s, "Ana Lab");
        s.app_settings_set(None, &json!({ "theme": "dark" }))
            .unwrap();
        s.app_settings_set(Some(&lab), &json!({ "theme": "light" }))
            .unwrap();
        s.workspace_settings_reset(&lab).unwrap();
        let ev = seen.lock().unwrap().clone();
        assert_eq!(
            ev,
            vec![
                (Change::Settings { workspace: None }, "settings://changed"),
                (
                    Change::Settings {
                        workspace: Some(lab.clone())
                    },
                    "settings://changed"
                ),
                (
                    Change::Settings {
                        workspace: Some(lab)
                    },
                    "settings://changed"
                ),
            ]
        );
    }
}
