//! Where work runs (401 Sandboxes, 616 Settings Sandboxes; GAPS 2.6 `sandboxes_list`): this computer, the computers
//! linked as pilots' devices, the sandboxes the person added, and every other sandbox a pilot, the pilots'
//! defaults or Main's settings name. Only this computer runs work today. The store cannot see the peer network, so a
//! linked computer reads offline here (a shell that holds the network may show it online), and a named sandbox nothing
//! provides needs setting up. What the person adds or sets (a name, a kind, a folder, a setup script) is one JSON list in
//! `app_kv` ("sandboxes"), beside Main's `sandbox` setting, so no table.
use crate::changes::Change;
use crate::chatapi::ApiError;
use crate::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

pub const LOCAL: &str = "local";
/// A Pilot placed on whichever computer qualifies for each turn (Auto-route): the shell asks `Machine::auto_route`
/// and refuses the turn when none does, never running here on a guess.
pub const AUTO: &str = "auto";
const KEY: &str = "sandboxes";
pub const KNOWN_DEVICES_KEY: &str = "devices.known";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownDevice {
    pub key: String,
    #[serde(default)]
    pub name: String,
}
/// Set up stops a script after this long.
const SETUP_TIMEOUT_SECS: u32 = 1800;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxKind {
    Local,
    Device,
    Cloud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxState {
    Ready,
    Offline,
    NeedsSetup,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sandbox {
    /// `local`, `device:<key>`, or the name a pilot, a setting or the person gave it.
    pub id: String,
    pub kind: SandboxKind,
    pub name: String,
    pub state: SandboxState,
    /// The pilots whose runs go here, roster order.
    pub pilots: Vec<String>,
    /// Every pilot's runs go here (this computer with no pilot elsewhere).
    pub everyone: bool,
    /// Runs going here now.
    pub runs: usize,
    /// The folder its work starts in, which Open opens.
    pub folder: Option<String>,
    /// What Set up runs in the folder.
    pub setup_script: Option<String>,
    /// Its runner can restart here: this computer's run engine.
    pub restartable: bool,
    /// The person added it: it takes a new name and Remove takes it away.
    pub added: bool,
    /// The pilots allowed to run here (Agents allowed); empty lets every pilot.
    pub allowed: Vec<String>,
}

/// What the person added or set, by sandbox id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Saved {
    id: String,
    name: String,
    kind: SandboxKind,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    setup_script: Option<String>,
    /// The setup script passed since it or the folder last changed.
    #[serde(default)]
    set_up: bool,
    #[serde(default)]
    added: bool,
    #[serde(default)]
    allowed: Vec<String>,
}

/// What Set up did: whether the script passed, its exit code and the tail of its output (secrets and email addresses
/// hidden).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SetupRun {
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub output: String,
    pub duration_ms: i64,
}

/// `local`, or a word for this computer an older build stored ("This Mac", "this-pc").
fn is_local(id: &str) -> bool {
    matches!(
        id.trim().to_ascii_lowercase().replace('-', " ").as_str(),
        "local" | "this mac" | "this pc" | "this computer" | ""
    )
}

fn text(args: &Value, key: &str) -> Result<Option<String>, ApiError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim().to_string()).filter(|s| !s.is_empty())),
        Some(_) => Err(ApiError::invalid(format!("{key} is text."))),
    }
}

fn kind_of(word: &str) -> Result<SandboxKind, ApiError> {
    serde_json::from_value(Value::String(word.into()))
        .map_err(|_| ApiError::invalid("A sandbox is local, device or cloud."))
}

/// Where a pilot's runs go (`sandboxes_list` draws it, `pilot_place` answers it for the run path): its linked
/// computer first, else the sandbox its `sandbox` names (or the pilots' defaults, then Main's setting) against the
/// linked computers and the sandboxes the person added, else that name as a new sandbox, else `local`.
fn place(
    t: &crate::teammates::Teammate,
    fallback: &str,
    devices: &[(String, String)],
    added: &[&Saved],
) -> String {
    if let Some(d) = &t.device {
        return format!("device:{}", d.key);
    }
    let id = t
        .pilot
        .sandbox
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| fallback.to_string());
    if is_local(&id) {
        return LOCAL.into();
    }
    if id.trim().eq_ignore_ascii_case(AUTO) {
        return AUTO.into();
    }
    let named = |name: &str| name.eq_ignore_ascii_case(id.trim());
    devices
        .iter()
        .find(|(_, name)| named(name))
        .map(|(d, _)| d.clone())
        .or_else(|| {
            added
                .iter()
                .find(|r| named(&r.id) || named(&r.name))
                .map(|r| r.id.clone())
        })
        .unwrap_or(id)
}

/// The linked computers' sandbox ids (`device:<key>`) and the names the page shows for them.
fn device_sandboxes(
    known: &[KnownDevice],
    mates: &[crate::teammates::Teammate],
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for d in known {
        if d.key.trim().is_empty() {
            continue;
        }
        let id = format!("device:{}", d.key);
        let name = if d.name.trim().is_empty() {
            d.key.clone()
        } else {
            d.name.clone()
        };
        if out.iter().all(|(k, _)| *k != id) {
            out.push((id, name));
        }
    }
    for t in mates {
        if let Some(d) = &t.device {
            let id = format!("device:{}", d.key);
            let name = if d.name.is_empty() {
                t.name.clone()
            } else {
                d.name.clone()
            };
            if out.iter().all(|(k, _)| *k != id) {
                out.push((id, name));
            }
        }
    }
    out
}

/// A folder on this computer must be there; another machine's cannot be checked from here.
fn folder_ok(kind: SandboxKind, folder: &Option<String>) -> Result<(), ApiError> {
    match folder {
        Some(f) if kind == SandboxKind::Local && !Path::new(f).is_dir() => Err(ApiError::invalid(
            format!("There is no folder {f} on this computer."),
        )),
        _ => Ok(()),
    }
}

/// A setup script is one command line, as a gate's is.
fn script_ok(script: &Option<String>) -> Result<(), ApiError> {
    match script {
        Some(s) if s.len() > 500 || s.chars().any(|c| matches!(c, '\n' | '\r' | '\t' | '\0')) => {
            Err(ApiError::invalid(
                "The setup script is one line of at most 500 characters, without tabs.",
            ))
        }
        _ => Ok(()),
    }
}

/// Runs a setup script in `folder` the way a gate's command runs (`gatehook::run_gate`: the shell, bounded output, a
/// timeout). The caller asks the approval rules first.
pub fn run_setup(folder: &Path, script: &str) -> Result<SetupRun, String> {
    let gate = crate::control::Gate {
        id: "setup".into(),
        name: "Setup".into(),
        event: "push".into(),
        branch: "*".into(),
        command: script.into(),
        timeout_secs: SETUP_TIMEOUT_SECS,
        blocking: false,
        enabled: true,
        run_on_settle: false,
    };
    let r = crate::gatehook::run_gate(folder, &gate, "setup")?;
    Ok(SetupRun {
        ok: r.outcome == "pass",
        exit_code: r.exit_code,
        output: crate::proof::redact(&r.output),
        duration_ms: r.duration_ms,
    })
}

impl Store {
    pub fn known_devices(&self) -> rusqlite::Result<Vec<KnownDevice>> {
        Ok(self
            .kv(KNOWN_DEVICES_KEY)?
            .and_then(|j| crate::json_from_str(&j).ok())
            .unwrap_or_default())
    }

    pub fn record_known_device(&self, key: &str, name: &str) -> rusqlite::Result<()> {
        let key = key.trim();
        if key.is_empty() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let name = name.trim();
        let mut list = self.known_devices()?;
        if let Some(existing) = list.iter_mut().find(|d| d.key == key) {
            if !name.is_empty() {
                existing.name = name.to_string();
            }
        } else {
            list.push(KnownDevice {
                key: key.to_string(),
                name: name.to_string(),
            });
        }
        self.set_kv(
            KNOWN_DEVICES_KEY,
            &crate::json_to_string(&list).unwrap_or_default(),
        )?;
        self.changed(Change::Sandboxes);
        Ok(())
    }

    pub fn remove_known_device(&self, key: &str) -> rusqlite::Result<bool> {
        let mut list = self.known_devices()?;
        let before = list.len();
        list.retain(|d| d.key != key);
        if list.len() == before {
            return Ok(false);
        }
        self.set_kv(
            KNOWN_DEVICES_KEY,
            &crate::json_to_string(&list).unwrap_or_default(),
        )?;
        self.changed(Change::Sandboxes);
        Ok(true)
    }

    fn saved(&self) -> Result<Vec<Saved>, ApiError> {
        Ok(self
            .kv(KEY)?
            .and_then(|j| crate::json_from_str(&j).ok())
            .unwrap_or_default())
    }

    fn save(&self, saved: &[Saved]) -> Result<(), ApiError> {
        self.set_kv(KEY, &crate::json_to_string(saved).unwrap_or_default())?;
        self.changed(Change::Sandboxes);
        Ok(())
    }

    pub fn sandboxes_list(&self) -> Result<Vec<Sandbox>, ApiError> {
        let mates = self.teammates()?;
        let known = self.known_devices()?;
        let saved = self.saved()?;
        let setting = self.app_settings(None)?.values["sandbox"]
            .as_str()
            .map(String::from);
        let fallback = self
            .pilot_defaults()?
            .sandbox
            .or(setting)
            .unwrap_or_else(|| LOCAL.into());
        let devices = device_sandboxes(&known, &mates);
        let added: Vec<&Saved> = saved.iter().filter(|r| r.added).collect();
        let placed: Vec<(String, String)> = mates
            .iter()
            .map(|t| (t.id.clone(), place(t, &fallback, &devices, &added)))
            .collect();
        let here = |id: &str| -> Vec<String> {
            placed
                .iter()
                .filter(|(_, p)| p == id)
                .map(|(c, _)| c.clone())
                .collect()
        };
        let runs: i64 = self.conn.query_row("SELECT count(*) FROM threads WHERE status='running' AND COALESCE(location,'local')='local'", [], |r| r.get(0))?;
        let row = |id: &str, kind, name: &str, state| Sandbox {
            id: id.into(),
            kind,
            name: name.into(),
            state,
            pilots: here(id),
            everyone: false,
            runs: 0,
            folder: None,
            setup_script: None,
            restartable: kind == SandboxKind::Local,
            added: false,
            allowed: vec![],
        };
        let mut out = vec![row(
            LOCAL,
            SandboxKind::Local,
            "This computer",
            SandboxState::Ready,
        )];
        out[0].everyone = out[0].pilots.len() == mates.len();
        out[0].runs = runs as usize;
        for (id, name) in &devices {
            if out.iter().all(|s| s.id != *id) {
                out.push(row(id, SandboxKind::Device, name, SandboxState::Offline));
            }
        }
        for r in &added {
            if out.iter().all(|s| s.id != r.id) {
                let state = match r.kind {
                    SandboxKind::Local => SandboxState::Ready,
                    SandboxKind::Device => SandboxState::Offline,
                    SandboxKind::Cloud => SandboxState::NeedsSetup,
                };
                out.push(row(&r.id, r.kind, &r.name, state));
            }
        }
        for (_, id) in &placed {
            if out.iter().all(|s| s.id != *id) {
                let kind = if id.to_ascii_lowercase().contains("cloud") {
                    SandboxKind::Cloud
                } else {
                    SandboxKind::Device
                };
                out.push(row(id, kind, id, SandboxState::NeedsSetup));
            }
        }
        for b in out.iter_mut() {
            let Some(r) = saved.iter().find(|r| r.id == b.id) else {
                continue;
            };
            b.folder = r.folder.clone();
            b.setup_script = r.setup_script.clone();
            b.added = r.added;
            b.allowed = r.allowed.clone();
            // A setup script on this computer that has not passed yet stands between it and ready.
            if b.kind == SandboxKind::Local && b.setup_script.is_some() && !r.set_up {
                b.state = SandboxState::NeedsSetup;
            }
        }
        Ok(out)
    }

    /// Where one pilot's runs go (`sandboxes_list` draws the same answer): `device:<key>` of a linked computer, a
    /// sandbox id, `local`, or [`AUTO`] (the shell picks a computer for each turn). The run path reads this, so the page and the runs decide one way. A placement that
    /// resolves to nothing — the linked computer's teammate row was deleted, or the name was never a sandbox here —
    /// refuses (656), never running on this computer instead; the page still draws the place as needs setup.
    pub fn pilot_place(&self, t: &crate::teammates::Teammate) -> Result<String, ApiError> {
        let setting = self.app_settings(None)?.values["sandbox"]
            .as_str()
            .map(String::from);
        let fallback = self
            .pilot_defaults()?
            .sandbox
            .or(setting)
            .unwrap_or_else(|| LOCAL.into());
        let devices = device_sandboxes(&self.known_devices()?, &self.teammates()?);
        let saved = self.saved()?;
        let added: Vec<&Saved> = saved.iter().filter(|r| r.added).collect();
        let p = place(t, &fallback, &devices, &added);
        if p != LOCAL
            && p != AUTO
            && !devices.iter().any(|(d, _)| *d == p)
            && !added.iter().any(|r| r.id == p)
        {
            return Err(ApiError::not_found(format!(
                "{} is set to run in {p}, which is not connected. Run {} here or reconnect {p}.",
                t.name, t.name
            )));
        }
        Ok(p)
    }

    fn sandbox_row(&self, id: &str) -> Result<Sandbox, ApiError> {
        self.sandboxes_list()?
            .into_iter()
            .find(|b| b.id == id)
            .ok_or_else(|| ApiError::not_found(format!("There is no sandbox {id}.")))
    }

    /// A name for an added sandbox: 1 to 64 characters, not this computer's, not one the list has (but `own`'s).
    fn sandbox_name(&self, name: Option<String>, own: Option<&str>) -> Result<String, ApiError> {
        let name = name.ok_or_else(|| ApiError::invalid("Name the sandbox."))?;
        if name.chars().count() > 64 {
            return Err(ApiError::invalid(
                "A sandbox name is at most 64 characters.",
            ));
        }
        if is_local(&name) || name.starts_with("device:") || name.trim().eq_ignore_ascii_case(AUTO)
        {
            return Err(ApiError::invalid(format!(
                "{name} is what this computer is called here; choose another name."
            )));
        }
        let taken = self.sandboxes_list()?.into_iter().any(|b| {
            Some(b.id.as_str()) != own
                && (b.id.eq_ignore_ascii_case(&name) || b.name.eq_ignore_ascii_case(&name))
        });
        if taken {
            return Err(ApiError::conflict(format!(
                "There is already a sandbox named {name}."
            )));
        }
        Ok(name)
    }

    /// `sandbox_add { name, kind?, folder?, setup_script? }`: a sandbox the person names (its id is that name), local by
    /// default; a local folder must exist.
    pub fn sandbox_add(&self, args: &Value) -> Result<Sandbox, ApiError> {
        let name = self.sandbox_name(text(args, "name")?, None)?;
        let kind = match text(args, "kind")? {
            Some(k) => kind_of(&k)?,
            None => SandboxKind::Local,
        };
        let (folder, setup_script) = (text(args, "folder")?, text(args, "setup_script")?);
        folder_ok(kind, &folder)?;
        script_ok(&setup_script)?;
        let mut saved = self.saved()?;
        saved.push(Saved {
            id: name.clone(),
            name: name.clone(),
            kind,
            folder,
            setup_script,
            set_up: false,
            added: true,
            allowed: vec![],
        });
        self.save(&saved)?;
        self.sandbox_row(&name)
    }

    /// `sandbox_set { id, name?, folder?, setup_script? }`: a key sent changes (`null` clears the folder or the script),
    /// a key left out stays. Only an added sandbox takes a new name (its id stays, so the pilots placed there stay). A
    /// new folder or script needs Set up again.
    pub fn sandbox_set(&self, args: &Value) -> Result<Sandbox, ApiError> {
        let id = text(args, "id")?.ok_or_else(|| ApiError::invalid("Say which sandbox (id)."))?;
        let row = self.sandbox_row(&id)?;
        let mut saved = self.saved()?;
        let at = match saved.iter().position(|r| r.id == id) {
            Some(i) => i,
            None => {
                saved.push(Saved {
                    id: id.clone(),
                    name: row.name.clone(),
                    kind: row.kind,
                    folder: None,
                    setup_script: None,
                    set_up: false,
                    added: false,
                    allowed: vec![],
                });
                saved.len() - 1
            }
        };
        if args.get("name").is_some() {
            if !row.added {
                return Err(ApiError::invalid(format!(
                    "{} keeps its name; only a sandbox you added takes a new one.",
                    row.name
                )));
            }
            saved[at].name = self.sandbox_name(text(args, "name")?, Some(&id))?;
        }
        if args.get("folder").is_some() {
            let folder = text(args, "folder")?;
            folder_ok(row.kind, &folder)?;
            saved[at].set_up &= folder == saved[at].folder;
            saved[at].folder = folder;
        }
        match args.get("allowed") {
            None => {}
            Some(Value::Null) => saved[at].allowed.clear(),
            Some(Value::Array(a)) if a.iter().all(Value::is_string) => {
                saved[at].allowed = a
                    .iter()
                    .filter_map(|c| c.as_str().map(String::from))
                    .collect();
            }
            Some(_) => return Err(ApiError::invalid("allowed is a list of pilot ids.")),
        }
        if args.get("setup_script").is_some() {
            let script = text(args, "setup_script")?;
            script_ok(&script)?;
            saved[at].set_up &= script == saved[at].setup_script;
            saved[at].setup_script = script;
        }
        self.save(&saved)?;
        self.sandbox_row(&id)
    }

    /// `sandbox_remove { id }`: takes away a sandbox the person added, once no pilot's runs go there; returns the list.
    pub fn sandbox_remove(&self, id: &str) -> Result<Vec<Sandbox>, ApiError> {
        let row = self.sandbox_row(id)?;
        if !row.added {
            return Err(ApiError::conflict(format!(
                "{} is not one you added, so it stays.",
                row.name
            )));
        }
        if !row.pilots.is_empty() {
            let names: Vec<String> = row
                .pilots
                .iter()
                .map(|c| {
                    self.teammate(c)
                        .ok()
                        .flatten()
                        .map_or_else(|| c.clone(), |t| t.name)
                })
                .collect();
            return Err(ApiError::conflict(format!(
                "{} runs there. Choose another sandbox for {} first.",
                names.join(", "),
                if names.len() == 1 {
                    "that pilot"
                } else {
                    "them"
                }
            )));
        }
        let mut saved = self.saved()?;
        saved.retain(|r| r.id != id);
        self.save(&saved)?;
        self.sandboxes_list()
    }

    /// A pilot may run where it is placed only when that sandbox's Agents allowed is empty or names it; else one
    /// plain line says so.
    pub fn sandbox_allows(&self, pilot: &str) -> Result<(), ApiError> {
        let Some(b) = self
            .sandboxes_list()?
            .into_iter()
            .find(|b| b.pilots.iter().any(|c| c == pilot))
        else {
            return Ok(());
        };
        self.check_allowed(pilot, &b)
    }

    /// Auto assigns the Pilot to a virtual row. Check the actual destination as well.
    pub fn sandbox_allows_at(&self, pilot: &str, id: &str) -> Result<(), ApiError> {
        self.check_allowed(pilot, &self.sandbox_row(id)?)
    }

    fn check_allowed(&self, pilot: &str, b: &Sandbox) -> Result<(), ApiError> {
        if b.allowed.is_empty() || b.allowed.iter().any(|a| a.eq_ignore_ascii_case(pilot)) {
            return Ok(());
        }
        let name = self
            .teammate(pilot)
            .ok()
            .flatten()
            .map_or_else(|| pilot.to_string(), |t| t.name);
        Err(ApiError::invalid(format!(
            "{name} is not allowed to run in {}.",
            b.name
        )))
    }

    /// Set up passed in sandbox `id` with `script`: it is ready until its folder or script changes.
    pub fn sandbox_set_up(&self, id: &str, script: &str) -> Result<Sandbox, ApiError> {
        let mut saved = self.saved()?;
        if let Some(r) = saved
            .iter_mut()
            .find(|r| r.id == id && r.setup_script.as_deref() == Some(script))
        {
            r.set_up = true;
            self.save(&saved)?;
        }
        self.sandbox_row(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::teammates::Teammate;
    use serde_json::json;

    fn mate(s: &Store, v: serde_json::Value) {
        let t: Teammate = serde_json::from_value(v).unwrap();
        s.put_teammate(&t).unwrap();
    }

    /// T76: Agents allowed gates the run path: a pilot off the list is refused in one line, one on it runs, and an
    /// empty list lets everyone.
    #[test]
    fn agents_allowed_refuses_a_pilot_off_the_list() {
        let s = Store::memory_db().unwrap();
        mate(
            &s,
            json!({ "id": "juniper", "name": "Juniper", "agent": "claude" }),
        );
        mate(
            &s,
            json!({ "id": "miso", "name": "Miso", "agent": "claude" }),
        );
        assert!(
            s.sandbox_allows("miso").is_ok(),
            "an empty list lets every pilot"
        );
        let b = s
            .sandbox_set(&json!({ "id": "local", "allowed": ["juniper"] }))
            .unwrap();
        assert_eq!(b.allowed, vec!["juniper".to_string()]);
        assert!(s.sandbox_allows("juniper").is_ok(), "on the list it runs");
        let e = s.sandbox_allows("miso").unwrap_err();
        assert_eq!(e.message, "Miso is not allowed to run in This computer.");
        s.sandbox_set(&json!({ "id": "local", "allowed": null }))
            .unwrap();
        assert!(s.sandbox_allows("miso").is_ok(), "cleared, everyone again");
    }

    #[test]
    fn auto_checks_the_selected_computers_own_list() {
        let s = Store::memory_db().unwrap();
        mate(
            &s,
            json!({ "id": "juniper", "name": "Juniper", "agent": "claude", "sandbox": "auto" }),
        );
        let key = "ab".repeat(32);
        let id = format!("device:{key}");
        assert!(s.sandbox_allows_at("juniper", &id).is_err());
        s.record_known_device(&key, "Desk").unwrap();
        assert!(s.sandbox_allows_at("juniper", &id).is_ok());
        s.sandbox_set(&json!({ "id": id, "allowed": ["other"] }))
            .unwrap();
        assert!(s.sandbox_allows("juniper").is_ok());
        assert!(s.sandbox_allows_at("juniper", LOCAL).is_ok());
        assert_eq!(
            s.sandbox_allows_at("juniper", &id).unwrap_err().message,
            "Juniper is not allowed to run in Desk."
        );
        s.sandbox_set(&json!({ "id": id, "allowed": ["Juniper"] }))
            .unwrap();
        assert!(s.sandbox_allows_at("juniper", &id).is_ok());
    }

    #[test]
    fn this_computer_first_then_linked_computers_then_named_sandboxes() {
        let s = Store::memory_db().unwrap();
        let only = s.sandboxes_list().unwrap();
        assert_eq!(only.len(), 1, "this computer is always there");
        assert_eq!(
            (
                only[0].id.as_str(),
                only[0].state,
                only[0].everyone,
                only[0].runs
            ),
            ("local", SandboxState::Ready, true, 0)
        );

        let key = "ab".repeat(32);
        mate(&s, json!({ "id": "ada", "name": "Ada", "agent": "claude" }));
        mate(
            &s,
            json!({ "id": "atlas", "name": "Atlas", "agent": "codex", "sandbox": "Cloud box" }),
        );
        mate(
            &s,
            json!({ "id": "scout", "name": "Scout", "agent": "claude", "sandbox": "This Mac" }),
        );
        mate(
            &s,
            json!({ "id": "mini", "name": "Mini", "agent": "claude", "device": { "key": key, "name": "Mac mini" } }),
        );
        mate(
            &s,
            json!({ "id": "rex", "name": "Rex", "agent": "claude", "sandbox": "mac mini" }),
        );
        let t = s.create_thread("Build", "claude", None).unwrap();
        s.set_status(t, "running").unwrap();

        let all = s.sandboxes_list().unwrap();
        type Row<'a> = (
            &'a str,
            SandboxKind,
            SandboxState,
            Vec<&'a str>,
            bool,
            usize,
        );
        let rows: Vec<Row> = all
            .iter()
            .map(|b| {
                (
                    b.name.as_str(),
                    b.kind,
                    b.state,
                    b.pilots.iter().map(String::as_str).collect(),
                    b.everyone,
                    b.runs,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "This computer",
                    SandboxKind::Local,
                    SandboxState::Ready,
                    vec!["ada", "scout"],
                    false,
                    1
                ),
                (
                    "Mac mini",
                    SandboxKind::Device,
                    SandboxState::Offline,
                    vec!["mini", "rex"],
                    false,
                    0
                ),
                (
                    "Cloud box",
                    SandboxKind::Cloud,
                    SandboxState::NeedsSetup,
                    vec!["atlas"],
                    false,
                    0
                ),
            ]
        );
        assert_eq!(all[1].id, format!("device:{key}"));
        let v = serde_json::to_value(&all[2]).unwrap();
        assert_eq!(
            (v["kind"].as_str(), v["state"].as_str()),
            (Some("cloud"), Some("needs_setup"))
        );
    }

    /// 656: a Pilot whose place is gone refuses on the run path rather than running here without saying so. Its
    /// `sandbox` named a linked computer whose teammate row was deleted, or holds a `device:<key>` nothing carries;
    /// the page still draws the place as needs setup. A Pilot with no placement still runs on this computer.
    #[test]
    fn a_pilot_whose_sandbox_no_longer_resolves_refuses_instead_of_running_here() {
        let s = Store::memory_db().unwrap();
        let key = "cd".repeat(32);
        let dev = format!("device:{key}");
        mate(
            &s,
            json!({ "id": "home", "name": "Home", "agent": "claude", "device": { "key": key, "name": "Home" } }),
        );
        mate(
            &s,
            json!({ "id": "juniper", "name": "Juniper", "agent": "claude", "sandbox": "Home" }),
        );
        mate(
            &s,
            json!({ "id": "vera", "name": "Vera", "agent": "claude", "sandbox": dev.clone() }),
        );
        mate(
            &s,
            json!({ "id": "miso", "name": "Miso", "agent": "claude" }),
        );
        let t = |id: &str| s.teammate(id).unwrap().unwrap();
        assert_eq!(s.pilot_place(&t("juniper")).unwrap(), dev);
        assert_eq!(s.pilot_place(&t("vera")).unwrap(), dev);

        s.remove_teammate("home").unwrap();
        let e = s.pilot_place(&t("juniper")).unwrap_err();
        assert_eq!(e.code, "not_found");
        assert!(
            e.message.contains("Home") && e.message.contains("Juniper"),
            "{}",
            e.message
        );
        let e = s.pilot_place(&t("vera")).unwrap_err();
        assert_eq!(e.code, "not_found");
        assert!(e.message.contains(&dev), "{}", e.message);
        // The page still draws where each would run; nothing moved them here.
        assert_eq!(
            s.sandboxes_list()
                .unwrap()
                .into_iter()
                .filter(|b| !b.pilots.is_empty())
                .map(|b| (b.id, b.state, b.pilots))
                .collect::<Vec<_>>(),
            [
                (
                    "local".to_string(),
                    SandboxState::Ready,
                    vec!["miso".to_string()]
                ),
                (
                    "Home".to_string(),
                    SandboxState::NeedsSetup,
                    vec!["juniper".to_string()]
                ),
                (
                    dev.clone(),
                    SandboxState::NeedsSetup,
                    vec!["vera".to_string()]
                ),
            ]
        );
        // Control: a pilot placed nowhere in particular still runs on this computer.
        assert_eq!(s.pilot_place(&t("miso")).unwrap(), "local");
    }

    /// Item 4: a Pilot placed `auto` (or Settings' default for new Pilots set to Auto) is placed `auto`, which the
    /// shell resolves per turn (`Machine::auto_route`); no sandbox may take the name, and a device placement wins.
    #[test]
    fn a_pilot_placed_auto_is_auto_and_no_sandbox_takes_the_name() {
        let s = Store::memory_db().unwrap();
        mate(
            &s,
            json!({ "id": "ada", "name": "Ada", "agent": "claude", "sandbox": "Auto" }),
        );
        mate(
            &s,
            json!({ "id": "miso", "name": "Miso", "agent": "claude" }),
        );
        let t = |id: &str| s.teammate(id).unwrap().unwrap();
        assert_eq!(s.pilot_place(&t("ada")).unwrap(), AUTO);
        assert_eq!(s.pilot_place(&t("miso")).unwrap(), LOCAL);
        let mut d = s.pilot_defaults().unwrap();
        d.sandbox = Some(AUTO.into());
        s.set_pilot_defaults(&d).unwrap();
        assert_eq!(s.pilot_place(&t("miso")).unwrap(), AUTO, "the default");
        let e = s.sandbox_name(Some("auto".into()), None).unwrap_err();
        assert_eq!(e.code, "invalid");
    }

    fn folder(tag: &str) -> String {
        let d = std::env::temp_dir().join(format!("sandboxes-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.to_string_lossy().into_owned()
    }

    #[test]
    fn the_person_adds_changes_and_removes_sandboxes_and_set_up_makes_one_ready() {
        let mut s = Store::memory_db().unwrap();
        let heard = std::sync::Arc::new(crate::sync::Mutex::new(Vec::new()));
        let h = heard.clone();
        s.set_change_hook(move |c| h.lock().unwrap().push(c.event()));
        let dir = folder("add");
        let docker = s
            .sandbox_add(
                &json!({ "name": " Docker ", "folder": dir, "setup_script": "pnpm install" }),
            )
            .unwrap();
        assert_eq!(
            (
                docker.id.as_str(),
                docker.kind,
                docker.state,
                docker.folder.as_deref(),
                docker.setup_script.as_deref(),
                docker.restartable,
                docker.added
            ),
            (
                "Docker",
                SandboxKind::Local,
                SandboxState::NeedsSetup,
                Some(dir.as_str()),
                Some("pnpm install"),
                true,
                true
            ),
            "a local sandbox with a setup script needs it run first"
        );
        let cloud = s
            .sandbox_add(
                &json!({ "name": "Cloud, 4 vCPU", "kind": "cloud", "folder": "/srv/work" }),
            )
            .unwrap();
        assert_eq!(
            (cloud.state, cloud.restartable, cloud.folder.as_deref()),
            (SandboxState::NeedsSetup, false, Some("/srv/work")),
            "another machine's folder is not checked here"
        );
        for (bad, code) in [
            (json!({ "name": "docker" }), "conflict"),
            (json!({ "name": "This Mac" }), "invalid"),
            (json!({ "name": "This computer" }), "invalid"),
            (json!({ "name": "  " }), "invalid"),
            (json!({ "name": "Box", "kind": "art" }), "invalid"),
            (
                json!({ "name": "Box", "folder": format!("{dir}/missing") }),
                "invalid",
            ),
            (json!({ "name": "Box", "setup_script": "a\nb" }), "invalid"),
            (json!({ "name": "x".repeat(65) }), "invalid"),
        ] {
            assert_eq!(s.sandbox_add(&bad).unwrap_err().code, code, "{bad}");
        }
        let ids: Vec<String> = s
            .sandboxes_list()
            .unwrap()
            .into_iter()
            .map(|b| b.id)
            .collect();
        assert_eq!(ids, ["local", "Docker", "Cloud, 4 vCPU"]);

        // A pilot who names it (in any case) runs there; a new name keeps the id and the pilot.
        mate(
            &s,
            json!({ "id": "atlas", "name": "Atlas", "agent": "codex", "sandbox": "docker" }),
        );
        let renamed = s
            .sandbox_set(&json!({ "id": "Docker", "name": "Docker box" }))
            .unwrap();
        assert_eq!(
            (
                renamed.id.as_str(),
                renamed.name.as_str(),
                renamed.pilots.clone()
            ),
            ("Docker", "Docker box", vec!["atlas".to_string()])
        );
        assert_eq!(
            s.sandbox_set(&json!({ "id": "local", "name": "Mine" }))
                .unwrap_err()
                .code,
            "invalid",
            "this computer keeps its name"
        );
        let here = s
            .sandbox_set(&json!({ "id": "local", "folder": dir }))
            .unwrap();
        assert_eq!(
            (here.folder.as_deref(), here.state, here.added),
            (Some(dir.as_str()), SandboxState::Ready, false)
        );
        assert_eq!(
            s.sandbox_set(&json!({ "id": "nowhere" })).unwrap_err().code,
            "not_found"
        );

        // Set up passing makes it ready; a new script needs it again; clearing the script makes it ready.
        assert_eq!(
            s.sandbox_set_up("Docker", "pnpm install").unwrap().state,
            SandboxState::Ready
        );
        assert_eq!(
            s.sandbox_set_up("Docker", "npm ci").unwrap().state,
            SandboxState::Ready,
            "a pass for another script changes nothing"
        );
        let changed = s
            .sandbox_set(&json!({ "id": "Docker", "setup_script": "npm ci" }))
            .unwrap();
        assert_eq!(changed.state, SandboxState::NeedsSetup);
        let cleared = s
            .sandbox_set(&json!({ "id": "Docker", "setup_script": null, "folder": null }))
            .unwrap();
        assert_eq!(
            (cleared.state, cleared.folder, cleared.setup_script),
            (SandboxState::Ready, None, None)
        );

        // Remove: only one the person added, and only once no pilot runs there.
        assert_eq!(s.sandbox_remove("local").unwrap_err().code, "conflict");
        let e = s.sandbox_remove("Docker").unwrap_err();
        assert_eq!(e.code, "conflict");
        assert!(e.message.contains("Atlas runs there"), "{}", e.message);
        mate(
            &s,
            json!({ "id": "atlas", "name": "Atlas", "agent": "codex" }),
        );
        let left: Vec<String> = s
            .sandbox_remove("Docker")
            .unwrap()
            .into_iter()
            .map(|b| b.id)
            .collect();
        assert_eq!(left, ["local", "Cloud, 4 vCPU"]);
        assert_eq!(s.sandbox_remove("Docker").unwrap_err().code, "not_found");
        assert!(
            heard
                .lock()
                .unwrap()
                .iter()
                .filter(|e| **e == "sandboxes://changed")
                .count()
                >= 8,
            "every write tells the shell: {:?}",
            heard.lock().unwrap()
        );
        let v = serde_json::to_value(&s.sandboxes_list().unwrap()[0]).unwrap();
        assert_eq!(
            (
                v["folder"].as_str(),
                v["setup_script"].clone(),
                v["restartable"].as_bool(),
                v["added"].as_bool()
            ),
            (Some(dir.as_str()), json!(null), Some(true), Some(false))
        );
    }

    #[test]
    fn set_up_runs_the_script_in_the_folder_and_reports_how_it_went() {
        let dir = folder("run");
        let ok = run_setup(Path::new(&dir), "echo ready > made.txt").unwrap();
        assert!(ok.ok, "{ok:?}");
        assert_eq!(ok.exit_code, Some(0));
        assert!(
            Path::new(&dir).join("made.txt").exists(),
            "it ran in the folder"
        );
        let bad = run_setup(
            Path::new(&dir),
            "echo key sk-ant-api03-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa; exit 3",
        )
        .unwrap();
        assert_eq!((bad.ok, bad.exit_code), (false, Some(3)));
        assert!(!bad.output.contains("sk-ant-api03-aaaa"), "{}", bad.output);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn known_devices_list_sandboxes_and_place_pilots_without_device_teammates() {
        let s = Store::memory_db().unwrap();
        let key = "cd".repeat(32);
        s.record_known_device(&key, "Studio Mac").unwrap();

        let known = s.known_devices().unwrap();
        assert_eq!(
            known,
            vec![KnownDevice {
                key: key.clone(),
                name: "Studio Mac".into()
            }]
        );
        assert_eq!(s.teammates().unwrap().len(), 0);

        mate(
            &s,
            json!({ "id": "scout", "name": "Scout", "agent": "claude", "sandbox": format!("device:{key}") }),
        );
        let boxes = s.sandboxes_list().unwrap();
        assert!(
            boxes
                .iter()
                .any(|b| b.id == format!("device:{key}") && b.name == "Studio Mac"),
            "{boxes:?}"
        );
        let scout = s.teammate("scout").unwrap().unwrap();
        assert_eq!(s.pilot_place(&scout).unwrap(), format!("device:{key}"));

        assert!(s.remove_known_device(&key).unwrap());
        assert!(s.known_devices().unwrap().is_empty());
    }
}
