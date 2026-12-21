//! Provider registry: which models each agent CLI offers, their effort levels (real level
//! names, at most five) and how to pass them on the command line. One JSON file feeds both
//! the core and the UI, so the picker can never offer a level the CLI does not take.
use crate::sync::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const REGISTRY_JSON: &str = include_str!("providers.json");

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub context: u64,
    pub efforts: Vec<String>,
    pub recommended: Option<String>,
    /// Short pill label when `name` is generic (for example "Opus 5.5" for the `default` alias).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The speeds the CLI advertises for this model, beyond its own default (Codex `model/list` `serviceTiers`, Claude
    /// Code `supportsFastMode`). Empty: the CLI offers no choice, and a run never asks for one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speeds: Vec<Speed>,
}

/// One speed a CLI advertises for a model, by its own id and name. Never a tier Nova made up.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Speed {
    pub id: String,
    pub name: String,
    /// What it does and costs, in the CLI's words where it gives some.
    #[serde(default)]
    pub desc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub plan: String,
    /// The names the CLI installs on PATH; detection tries each in order.
    #[serde(default)]
    pub bin: Vec<String>,
    /// The arguments that start the CLI as an ACP server. Empty: Sequence cannot start it that way.
    #[serde(default)]
    pub acp: Vec<String>,
    /// The CLI's own headless sign-in argv. Empty: no one-click sign-in.
    #[serde(default)]
    pub login: Vec<String>,
    pub model_args: Vec<String>,
    pub effort_args: Vec<String>,
    pub models: Vec<Model>,
    /// Where `models` came from: "static" (this file) or "cli" (asked the installed CLI).
    #[serde(default = "static_source")]
    pub source: String,
    /// Installed CLI version when the models were read from it. Never shown on a tile; the UI
    /// compares it with the latest release to offer an update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// An agent the person added (#1238, [`LocalAgent`]): `bin` is its program's full path and `acp` its arguments,
    /// which may be none.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub local: bool,
}

fn static_source() -> String {
    "static".into()
}

/// A model id is safe to hand to a CLI as a flag value: aliases (`opus`, `sonnet[1m]`) and full ids
/// (`claude-opus-5-5`, `gpt-6.1-sol`), never anything that starts like a flag or holds whitespace.
pub fn safe_model_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && !id.starts_with('-')
        && id.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '/' | '[' | ']')
        })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Registry {
    pub effort_labels: BTreeMap<String, String>,
    pub providers: Vec<Provider>,
}

/// The agents Sequence ships with (`providers.json`), without the person's own.
pub fn builtin_registry() -> Registry {
    let mut reg: Registry = crate::json_from_str(REGISTRY_JSON).expect("providers.json is valid");
    for p in &mut reg.providers {
        acp_option_args(p);
    }
    reg.with_exact_labels()
}

/// An ACP agent (one with `acp` launch args, and every `local` agent) with no flag template still
/// takes the run's model and effort asks: as `seq-acp:` markers the ACP driver turns into
/// `session/set_config_option`. A flag-transport provider's empty template stays empty.
fn acp_option_args(p: &mut Provider) {
    if p.acp.is_empty() && !p.local {
        return;
    }
    if p.model_args.is_empty() {
        p.model_args = vec!["seq-acp:model={model}".into()];
    }
    if p.effort_args.is_empty() {
        p.effort_args = vec!["seq-acp:effort={effort}".into()];
    }
}

/// The built-in agents with only the names looked up on PATH: no fixed install path (Devin's app bundle), which names
/// the real program installed on this computer. A test profile's registry, so a walk on fakes never runs a real agent.
fn on_path_only(mut reg: Registry) -> Registry {
    for p in &mut reg.providers {
        // A rooted path with no drive (`/Applications/...`) is not `is_absolute` on Windows, yet detection reads it as
        // a full path there (`detect::candidates`): it goes too.
        p.bin
            .retain(|b| !Path::new(b).is_absolute() && !Path::new(b).has_root());
    }
    reg
}

/// Providers Nova still runs inside (Gemini CLI over ACP) but never lists to a person (Gemini
/// CLI appears neither in providers nor in the model picker; Antigravity is the Google entry). Every list a
/// person sees goes through [`shown`]: [`known_rows`], the picker's registry ([`Registry::shown`]), provider status,
/// accounts, the usage set and adoption. [`registry`] keeps them, so a run on one still resolves.
pub const HIDDEN: &[&str] = &["gemini"];

/// Is `id` a provider a person may see listed? False for [`HIDDEN`].
pub fn shown(id: &str) -> bool {
    !HIDDEN.contains(&id)
}

/// Provider id, display name and binary names: what [`crate::detect::KNOWN`] lists (never a [`HIDDEN`] one).
pub type KnownRow = (&'static str, &'static str, &'static [String]);

static CURRENT: RwLock<Option<(&'static Registry, &'static [KnownRow])>> = RwLock::new(None);
static DATA_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);

/// The folder whose agents.json the registry reads: the one the app or `seqd --data` set ([`set_data_dir`]), else
/// `SEQUENCE_DATA`. Never the default `~/.sequence`: a raw test or a scene render reads no person's file.
pub fn local_agents_dir_in(
    set: Option<PathBuf>,
    env: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    set.or_else(|| env.filter(|v| !v.is_empty()).map(PathBuf::from))
}

/// The data folder the app or seqd registered, when one is known.
pub fn data_dir() -> Option<PathBuf> {
    DATA_DIR.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Point the registry at the data folder the app or seqd uses, and read it again.
pub fn set_data_dir(dir: &Path) -> &'static Registry {
    *DATA_DIR.write().unwrap_or_else(|e| e.into_inner()) = Some(dir.to_path_buf());
    reload_registry()
}

fn current() -> (&'static Registry, &'static [KnownRow]) {
    if let Some(r) = *CURRENT.read().unwrap_or_else(|e| e.into_inner()) {
        return r;
    }
    reload();
    CURRENT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .expect("just loaded")
}

/// The built-in agents, then the person's own from `<data folder>/agents.json` ([`with_local_agents`]).
pub fn registry() -> &'static Registry {
    current().0
}

/// The rows of [`registry`] as [`KnownRow`]s, read again with it.
pub fn known_rows() -> &'static [KnownRow] {
    current().1
}

/// Read [`registry`] again, after the person added an agent. Callers hold `&'static` rows, so the one before stays
/// alive: a few KB per agent added.
pub fn reload_registry() -> &'static Registry {
    reload().0
}

fn reload() -> (&'static Registry, &'static [KnownRow]) {
    let mut reg = builtin_registry();
    if crate::fakeguard::test_profile() {
        reg = on_path_only(reg);
    }
    let set = DATA_DIR.read().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(data) = local_agents_dir_in(set, std::env::var_os("SEQUENCE_DATA")) {
        reg = with_local_agents(reg, &data);
    }
    let r: &'static Registry = Box::leak(Box::new(reg));
    let rows: Vec<KnownRow> = r
        .providers
        .iter()
        .filter(|p| shown(&p.id))
        .map(|p| (p.id.as_str(), p.name.as_str(), p.bin.as_slice()))
        .collect();
    let both = (r, &*Box::leak(rows.into_boxed_slice()));
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(both);
    both
}

/// The file in the data folder that lists the agents the person added.
pub const LOCAL_AGENTS_FILE: &str = "agents.json";

/// An agent the person added (#1238, T3 Code's "Local ACP command"): any ACP agent on this computer, started as
/// `command` with `args` as its argv. No shell runs it, so no argument is ever read as shell syntax.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LocalAgent {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

/// The provider id a local agent runs under: `local-` and its name in lowercase letters, digits and dashes.
pub fn local_id(name: &str) -> String {
    let mut id = String::from("local-");
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c.to_ascii_lowercase());
        } else if !id.ends_with('-') {
            id.push('-');
        }
    }
    id.trim_end_matches('-').to_string()
}

/// The most local agents agents.json lists, and its largest size: the registry reads it on the app's thread.
pub const MAX_LOCAL_AGENTS: usize = 64;
pub const MAX_LOCAL_AGENTS_BYTES: u64 = 256 * 1024;

/// A name as it draws, for telling look-alikes apart: its letters and digits in lowercase, so case, spaces of any
/// kind, dashes and punctuation never make two names different.
fn fold(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// A control, format or direction character: it draws as nothing, or turns the text around it.
fn hidden_char(c: char) -> bool {
    c.is_control()
        || matches!(c as u32, 0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x180E | 0x200B..=0x200F
            | 0x2028..=0x202E | 0x2060..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0xE0000..=0xE007F)
}

/// The ids and folded names already taken, each with the name of the agent that has it: one pass over the
/// registry, then one lookup per row.
struct Taken {
    ids: HashMap<String, String>,
    folded: HashMap<String, String>,
}

impl Taken {
    fn of(reg: &Registry) -> Self {
        let mut t = Taken {
            ids: HashMap::new(),
            folded: HashMap::new(),
        };
        for p in &reg.providers {
            t.take(&p.id, &p.name);
        }
        t
    }
    fn take(&mut self, id: &str, name: &str) {
        self.ids
            .entry(id.to_string())
            .or_insert_with(|| name.to_string());
        self.folded
            .entry(fold(id))
            .or_insert_with(|| name.to_string());
        self.folded
            .entry(fold(name))
            .or_insert_with(|| name.to_string());
    }
    fn holder(&self, id: &str, name: &str) -> Option<&str> {
        self.ids
            .get(id)
            .or_else(|| self.folded.get(&fold(name)))
            .map(String::as_str)
    }
}

impl LocalAgent {
    /// The row this agent adds to `reg`, or why it cannot be added, in words for the person: a name that is empty,
    /// hides characters or is already an agent's (or draws like one), or a command that is not the full path of a
    /// program this computer can run.
    pub fn check(&self, reg: &Registry) -> Result<Provider, String> {
        self.check_in(&Taken::of(reg))
    }

    fn check_in(&self, taken: &Taken) -> Result<Provider, String> {
        let name = self.name.trim();
        let id = local_id(name);
        if name.chars().count() > 40 || id == "local" {
            return Err(
                "Give the agent a name of 1 to 40 characters, with a letter or a digit.".into(),
            );
        }
        if name.chars().any(hidden_char) {
            return Err("Use only letters, digits, spaces and punctuation in the name.".into());
        }
        if let Some(other) = taken.holder(&id, name) {
            return Err(format!(
                "{name} is already the name of {other}. Pick another name."
            ));
        }
        let command = self.command.trim();
        let path = Path::new(command);
        if !path.is_absolute() {
            return Err("Choose the agent's program, or type its full path.".into());
        }
        if !path.exists() {
            return Err(format!("{command} does not exist."));
        }
        if !crate::detect::is_exec(path) {
            return Err(format!("{command} is not a program this computer can run."));
        }
        let mut p = Provider {
            id,
            name: name.into(),
            plan: "Local".into(),
            bin: vec![command.into()],
            acp: self.args.clone(),
            login: vec![],
            model_args: vec![],
            effort_args: vec![],
            models: vec![Model {
                id: "default".into(),
                name: "Default".into(),
                desc: "The agent's own model".into(),
                context: 0,
                efforts: vec![],
                recommended: None,
                label: None,
                speeds: vec![],
            }],
            source: static_source(),
            version: None,
            local: true,
        };
        acp_option_args(&mut p);
        Ok(p)
    }
}

/// The rows of `<data>/agents.json` as written, at most [`MAX_LOCAL_AGENTS`] of them past the cap: none when it is
/// missing, else why it cannot be read, in words. Only a regular file of at most [`MAX_LOCAL_AGENTS_BYTES`] is
/// opened, so a FIFO or a link to a device never blocks the read.
fn read_local_rows(data: &Path) -> Result<Vec<serde_json::Value>, String> {
    use std::io::Read;
    let f = data.join(LOCAL_AGENTS_FILE);
    let shown = f.display();
    let fix = "Fix or remove it, then add the agent again.";
    let meta = match std::fs::metadata(&f) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(format!("{shown} cannot be read ({e}). {fix}")),
    };
    if !meta.is_file() {
        return Err(format!("{shown} is not a file. {fix}"));
    }
    if meta.len() > MAX_LOCAL_AGENTS_BYTES {
        return Err(format!("{shown} is too large (over 256 KB). {fix}"));
    }
    let mut b = vec![];
    std::fs::File::open(&f)
        .and_then(|h| h.take(MAX_LOCAL_AGENTS_BYTES + 1).read_to_end(&mut b))
        .map_err(|e| format!("{shown} cannot be read ({e}). {fix}"))?;
    if b.len() as u64 > MAX_LOCAL_AGENTS_BYTES {
        return Err(format!("{shown} is too large (over 256 KB). {fix}"));
    }
    crate::json_from_slice(&b).map_err(|_| format!("{shown} is not a list of agents. {fix}"))
}

/// `reg` with the agents in `<data>/agents.json` after its own rows. A missing, unreadable or malformed file adds
/// none; each row is read on its own, and one that does not parse or fails [`LocalAgent::check`] is left out while the
/// rest still load. A built-in row is never changed. Only the first [`MAX_LOCAL_AGENTS`] rows are read.
pub fn with_local_agents(mut reg: Registry, data: &Path) -> Registry {
    let rows = read_local_rows(data).unwrap_or_default();
    let mut taken = Taken::of(&reg);
    for row in rows.into_iter().take(MAX_LOCAL_AGENTS) {
        let Ok(a) = serde_json::from_value::<LocalAgent>(row) else {
            continue;
        };
        if let Ok(p) = a.check_in(&taken) {
            taken.take(&p.id, &p.name);
            reg.providers.push(p);
        }
    }
    reg
}

/// Add an agent to `<data>/agents.json` once it passes [`LocalAgent::check`] against `base` and the agents already in
/// the file; returns its row. A file that is there but unreadable, not a file, too large, not a list or already at
/// [`MAX_LOCAL_AGENTS`] rows is left as it is and the add is refused. Adds hold a lock on `agents.json.lock` and write
/// through a temp file of their own, so two at once both land.
pub fn add_local_agent(base: Registry, data: &Path, agent: LocalAgent) -> Result<Provider, String> {
    std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data.join(format!("{LOCAL_AGENTS_FILE}.lock")))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let mut all = read_local_rows(data)?;
    if all.len() >= MAX_LOCAL_AGENTS {
        return Err(format!("Sequence keeps up to {MAX_LOCAL_AGENTS} local agents. Remove one from agents.json first."));
    }
    let p = agent.check(&with_local_agents(base, data))?;
    let row = LocalAgent {
        name: p.name.clone(),
        command: p.bin[0].clone(),
        args: p.acp.clone(),
    };
    all.push(serde_json::to_value(row).map_err(|e| e.to_string())?);
    let body = crate::json_to_vec_pretty(&all).map_err(|e| e.to_string())?;
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = data.join(format!(
        "{LOCAL_AGENTS_FILE}.{}-{n}.tmp",
        std::process::id()
    ));
    let done = std::fs::write(&tmp, body)
        .and_then(|_| std::fs::rename(&tmp, data.join(LOCAL_AGENTS_FILE)));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done.map_err(|e| e.to_string())?;
    Ok(p)
}

/// The exact name for a model listed under a bare family ("Opus" with the note "Opus 5.5, complex reasoning" is
/// "Opus 5.5"; 1035: pickers never show a bare "Opus" or "Fable"). `None` when the model already has a label, its name is
/// not one bare word, or its note does not carry a version.
pub fn exact_label(m: &Model) -> Option<String> {
    m.label.is_none().then(|| named_from_note(m)).flatten()
}

fn named_from_note(m: &Model) -> Option<String> {
    if m.name.contains(' ') || m.name.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut words = m.desc.split([',', ';']).next()?.split_whitespace();
    let (fam, ver) = (words.next()?, words.next()?);
    (fam.eq_ignore_ascii_case(&m.name) && ver.starts_with(|c: char| c.is_ascii_digit()))
        .then(|| format!("{} {ver}", m.name))
}

/// The label a model is known by, or `None` when its label is only the [`exact_label`] shown for a bare alias
/// (1035: display only; "Haiku 5.5" names `claude-haiku-5-5`, never the floating `haiku` alias). A trailing note in
/// "(default)" is not part of the name: the `default` row reads "Opus 5.5 (default)" beside the `opus` alias's
/// "Opus 5.5", and is still what "Opus 5.5" names.
pub fn identity_label(m: &Model) -> Option<&str> {
    let l = m.label.as_deref()?;
    (named_from_note(m).as_deref() != Some(l)).then(|| short_label(l))
}

fn short_label(l: &str) -> &str {
    l.strip_suffix(" (default)")
        .filter(|h| !h.trim().is_empty())
        .unwrap_or(l)
}

/// A CLI's own default-row label ("Use the default model (currently Opus 5.5)") reads as the
/// model's name with the ` (default)` note — the shape the shipped default row and
/// [`short_label`] already use.
fn verbose_default_label(l: &str) -> Option<String> {
    let inner = l
        .strip_prefix("Use the default model (currently ")?
        .strip_suffix(')')?;
    (!inner.is_empty()).then(|| format!("{inner} (default)"))
}

impl Registry {
    /// Every bare model given its [`exact_label`], and a verbose default label a CLI cached made plain.
    pub fn with_exact_labels(mut self) -> Self {
        for m in self.providers.iter_mut().flat_map(|p| p.models.iter_mut()) {
            if let Some(l) = m
                .label
                .as_deref()
                .and_then(verbose_default_label)
                .or_else(|| exact_label(m))
            {
                m.label = Some(l);
            }
        }
        self
    }
}

/// One row of the model menu: a model and the runner that runs it, the agent CLI it goes through
/// (Opus 5.5 through Antigravity is Antigravity's row, drawn with Antigravity's mark), and whether it has reasoning
/// levels. The same model through two runners is two rows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelRow {
    /// The runner's provider id (`claude`, `codex`, `antigravity`): its logo leads the row.
    pub runner: String,
    /// The runner's name ("Antigravity"), the menu's section name.
    pub runner_name: String,
    /// The id passed to the runner's CLI.
    pub model: String,
    /// The model's short name ("Opus 5.5").
    pub name: String,
    /// Its reasoning levels, in order; empty for a model with none (Codex's, Cursor's), whose row reads "No reasoning
    /// levels".
    pub levels: Vec<String>,
    /// `levels` is not empty.
    pub has_levels: bool,
    /// The row's tooltip: "Opus 5.5, runs on Antigravity".
    pub runs_on: String,
}

impl Registry {
    /// The model menu's rows, runner by runner in registry order, each runner's models in its own order. A runner
    /// with no models has no rows; a hidden provider ([`HIDDEN`]) has none either.
    pub fn model_rows(&self) -> Vec<ModelRow> {
        self.providers
            .iter()
            .filter(|p| shown(&p.id))
            .flat_map(|p| {
                p.models.iter().map(move |m| {
                    let name = p.model_label(&m.id);
                    ModelRow {
                        runner: p.id.clone(),
                        runner_name: p.name.clone(),
                        model: m.id.clone(),
                        runs_on: format!("{name}, runs on {}", p.name),
                        name,
                        levels: m.efforts.clone(),
                        has_levels: !m.efforts.is_empty(),
                    }
                })
            })
            .collect()
    }

    /// The registry as a person sees it: every provider but the [`HIDDEN`] ones.
    pub fn shown(mut self) -> Self {
        self.providers.retain(|p| shown(&p.id));
        self
    }

    pub fn provider(&self, id: &str) -> Option<&Provider> {
        self.providers.iter().find(|p| p.id == id)
    }
}

impl Provider {
    pub fn model(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.id == id)
    }
    /// The ACP start argv this row carries, `None` when it has none.
    pub fn acp_args(&self) -> Option<&[String]> {
        (!self.acp.is_empty() || self.local).then_some(self.acp.as_slice())
    }
    /// The headless sign-in argv this row carries, `None` when it has none.
    pub fn login_args(&self) -> Option<&[String]> {
        (!self.login.is_empty()).then_some(self.login.as_slice())
    }
    /// CLI arguments for a model and effort. A model this registry lists keeps only the levels it
    /// supports. A model it does not list (discovered from the CLI after this file was written) is
    /// passed through when its id is a safe flag value, with any effort the app knows by name; an
    /// unsafe id is dropped, so the CLI falls back to its own default instead of failing.
    pub fn args(&self, model: &str, effort: Option<&str>) -> Vec<String> {
        let fill =
            |a: &[String], k: &str, v: &str| a.iter().map(|x| x.replace(k, v)).collect::<Vec<_>>();
        let Some(m) = self.model(model) else {
            if !safe_model_id(model) {
                return vec![];
            }
            // `default` is the CLI's own default model (an adopted account's, the picker's "Default"): a CLI that
            // lists none of that name gets no model flag, or it starts on a model it does not have (`-m default`).
            let mut out = if model == "default" {
                vec![]
            } else {
                fill(&self.model_args, "{model}", model)
            };
            if let Some(e) = effort.filter(|e| {
                !e.is_empty() && e.len() <= 16 && e.chars().all(|c| c.is_ascii_lowercase())
            }) {
                out.extend(fill(&self.effort_args, "{effort}", e));
            }
            return out;
        };
        let mut out = fill(&self.model_args, "{model}", &m.id);
        if let Some(e) = effort.filter(|e| safe_model_id(e) && m.efforts.iter().any(|x| x == e)) {
            out.extend(fill(&self.effort_args, "{effort}", e));
        }
        out
    }

    // agy combines the two ACP selects in one CLI id. The cached list can also lag
    // a rollout, so let the live session confirm these known ids before prompting.
    fn agy_model_id(&self, id: &str) -> bool {
        let Some((base, level)) = id.rsplit_once('-') else {
            return false;
        };
        if self
            .model(base)
            .is_some_and(|m| m.efforts.iter().any(|e| e == level))
        {
            return safe_model_id(id);
        }
        match base {
            "gemini-helium" | "gemini-hydrogen" | "gemini-carbon" | "gemini-4-neon"
            | "gemini-4-hydrogen" => matches!(level, "low" | "medium" | "high" | "xhigh"),
            "gemini-4-argon" | "gemini-4-carbon" => matches!(level, "low" | "medium" | "high"),
            _ => false,
        }
    }

    /// The model id a request names, the way a lead agent writes it: an id or alias (`haiku`, `claude-haiku-5-5`), a name
    /// or pill label from this registry ("Opus 5.5", "GPT-6 Luna"), with or without the vendor's word ("Claude Haiku 5.5"),
    /// or for Claude a family and version ("Haiku 5.5" is `claude-haiku-5-5`). `None` when it names nothing this provider
    /// could be started with (never a silent fallback to the CLI's default).
    pub fn resolve_model(&self, requested: &str) -> Option<String> {
        self.resolve_model_in(requested, true)
    }

    /// [`resolve_model`] limited to a model this registry can name (an id, alias, name or label, or a Claude family and
    /// version), never an id it does not know.
    pub fn resolve_known_model(&self, requested: &str) -> Option<String> {
        self.resolve_model_in(requested, false)
    }

    /// [`resolve_model`] or, for a delegated ask, only a model this registry can name: a future model the CLI
    /// discovers later is not a valid answer to a sub-agent request until the app knows it.
    fn resolve_model_in(&self, requested: &str, discovered: bool) -> Option<String> {
        let t = requested.trim();
        if t.is_empty() {
            return None;
        }
        if self.model(t).is_some() || (self.id == "antigravity" && self.agy_model_id(t)) {
            return Some(t.to_string());
        }
        let norm = |s: &str| {
            let s = s.to_lowercase().replace(['_', '\t'], " ");
            let s = s.trim();
            let vendor = [self.id.as_str(), "claude", "anthropic", "openai", "google"];
            let mut words: Vec<&str> = s.split_whitespace().collect();
            while words.len() > 1 && vendor.contains(&words[0]) {
                words.remove(0);
            }
            words.join(" ")
        };
        let want = norm(t);
        if let Some(m) = self
            .models
            .iter()
            .find(|m| norm(&m.name) == want || identity_label(m).is_some_and(|l| norm(l) == want))
        {
            return Some(m.id.clone());
        }
        if self.id == "claude" {
            if let Some(id) = claude_versioned_id(&want) {
                return Some(id);
            }
        }
        // A last word that names one model only ("luna" for GPT-6 Luna).
        let tail: Vec<&Model> = self
            .models
            .iter()
            .filter(|m| norm(&m.name).split_whitespace().last() == Some(want.as_str()))
            .collect();
        if tail.len() == 1 {
            return Some(tail[0].id.clone());
        }
        (discovered && safe_model_id(t)).then(|| t.to_string())
    }

    /// The short label a person reads for a model id: the pill label or name this registry has ("Opus 5.5", "GPT-6 Luna"),
    /// for an unlisted Claude id its family and version (`claude-haiku-5-5` is "Haiku 5.5"), else the id itself.
    pub fn model_label(&self, id: &str) -> String {
        if let Some(m) = self.model(id) {
            return m
                .label
                .as_deref()
                .map_or_else(|| m.name.clone(), |l| short_label(l).to_string());
        }
        if self.id == "claude" {
            let rest = id.strip_prefix("claude-").unwrap_or(id);
            let rest = rest.split('[').next().unwrap_or(rest);
            let mut parts = rest.split('-');
            if let Some(fam) = parts.next().filter(|f| CLAUDE_FAMILIES.contains(f)) {
                let nums: Vec<&str> = parts
                    .take_while(|p| p.len() <= 2 && p.chars().all(|c| c.is_ascii_digit()))
                    .collect();
                let mut out = format!("{}{}", fam[..1].to_uppercase(), &fam[1..]);
                if !nums.is_empty() {
                    out.push(' ');
                    out.push_str(&nums.join("."));
                }
                return out;
            }
        }
        id.to_string()
    }
}

const CLAUDE_FAMILIES: &[&str] = &["opus", "sonnet", "haiku", "fable"];

/// The CLI a model belongs to by its name (T50: Opus was picked and Codex answered): a Claude id, alias or
/// label ("claude-opus-5-5", "opus", "Haiku 5.5") is Claude Code's, "gpt-*"/"o3" Codex's, "gemini-*" Gemini's and
/// "grok-*" Grok's. `None` for a name no provider claims ("auto", "unknown-x").
pub fn agent_of_model(model: &str) -> Option<&'static str> {
    let n = model.trim().to_ascii_lowercase();
    let first = n
        .split(['-', ' ', '.', '/', '[', ':', '_'])
        .next()
        .unwrap_or("");
    match first {
        "claude" | "anthropic" | "opusplan" => Some("claude"),
        f if CLAUDE_FAMILIES.contains(&f) => Some("claude"),
        "gpt" | "codex" | "openai" | "chatgpt" | "o1" | "o3" | "o4" => Some("codex"),
        "gemini" | "google" => Some("gemini"),
        "grok" | "xai" => Some("grok"),
        _ => None,
    }
}

/// The CLI a turn runs on: the picked model's own when it names one and the agent is one of the vendor CLIs (Cursor
/// and the ACP agents run other vendors' models on purpose), else the agent as given. The selected model decides,
/// never the profile's older agent.
pub fn agent_for(agent: &str, model: Option<&str>) -> String {
    const VENDOR_CLIS: [&str; 4] = ["claude", "codex", "gemini", "grok"];
    match model.and_then(agent_of_model) {
        Some(own) if VENDOR_CLIS.contains(&agent) && own != agent => own.to_string(),
        _ => agent.to_string(),
    }
}

/// "haiku 5.5", "haiku-5-5", "claude-haiku-5.5", "haiku5.5" -> `claude-haiku-5-5`; a family alone is its alias, which the
/// registry already lists.
fn claude_versioned_id(want: &str) -> Option<String> {
    let s = want.strip_prefix("claude").unwrap_or(want);
    let s = s.trim_start_matches([' ', '-']);
    let fam = CLAUDE_FAMILIES.iter().find(|f| s.starts_with(**f))?;
    let ver = s[fam.len()..].trim_start_matches([' ', '-']);
    let nums: Vec<&str> = ver
        .split(['.', '-', ' '])
        .filter(|x| !x.is_empty())
        .collect();
    if nums.is_empty()
        || nums.len() > 2
        || !nums
            .iter()
            .all(|n| n.len() <= 2 && n.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some(format!("claude-{fam}-{}", nums.join("-")))
}

/// What a delegated thread is started with: the model and effort flags for the model and effort the lead asked for, so a
/// child runs what was asked (it ran the CLI's default before: asked for Haiku 5.5, it ran Sonnet). Nothing asked is no
/// flags. A model or effort that cannot be honoured is an error the lead reads, never a quiet fallback.
pub fn delegate_args(
    agent: &str,
    model: Option<&str>,
    effort: Option<&str>,
) -> Result<DelegateRun, String> {
    delegate_args_in(registry(), agent, model, effort, false)
}

/// [`delegate_args`], and with `known_only` a model must be one this registry names: the `delegate` tool's ask, where
/// a made-up name is an error the lead reads. Every other door (a pick in the app, a stored thread's model, the
/// settings) keeps taking a safe id the CLI discovered that the registry does not list.
pub fn delegate_args_in_registry(
    reg: &Registry,
    agent: &str,
    model: Option<&str>,
    effort: Option<&str>,
    known_only: bool,
) -> Result<DelegateRun, String> {
    delegate_args_in(reg, agent, model, effort, known_only)
}

fn delegate_args_in(
    reg: &Registry,
    agent: &str,
    model: Option<&str>,
    effort: Option<&str>,
    known_only: bool,
) -> Result<DelegateRun, String> {
    let model = model.map(str::trim).filter(|m| !m.is_empty());
    let effort = effort.map(str::trim).filter(|e| !e.is_empty());
    let Some(p) = reg.provider(agent) else {
        return if model.is_some() || effort.is_some() {
            Err(format!("{agent} takes no model or effort from Sequence"))
        } else {
            Ok(DelegateRun::default())
        };
    };
    if model.is_some() && p.model_args.is_empty() {
        return Err(format!("{} takes no model from Sequence", p.name));
    }
    let id = match model {
        Some(m) => Some(
            p.resolve_model_in(m, !known_only || p.models.is_empty())
                .ok_or_else(|| {
                    let known: Vec<_> = p.models.iter().take(4).map(|x| x.id.as_str()).collect();
                    let mut choices = known.join(", ");
                    let remaining = p.models.len() - known.len();
                    if remaining > 0 {
                        choices.push_str(&format!(" and {remaining} more"));
                    }
                    format!("{} has no model {m:?}. Use one of: {choices}", p.name)
                })?,
        ),
        None => None,
    };
    let listed = id.as_deref().and_then(|i| p.model(i));
    // Preserve exact provider IDs. Human-written levels like " High " still work.
    let effort = effort.map(|e| {
        if listed.is_some_and(|m| m.efforts.iter().any(|level| level == e)) {
            e.to_string()
        } else {
            e.to_lowercase()
        }
    });
    if let Some(e) = &effort {
        if p.effort_args.is_empty() {
            return Err(format!("{} takes no effort level", p.name));
        }
        if !safe_model_id(e)
            || (!reg.effort_labels.contains_key(e)
                && !listed.is_some_and(|m| m.efforts.contains(e)))
        {
            let known: Vec<&str> = reg.effort_labels.keys().map(|k| k.as_str()).collect();
            return Err(format!(
                "{e:?} is not an effort level. Use one of: {}",
                known.join(", ")
            ));
        }
        if let Some(m) = listed {
            if !m.efforts.contains(e) {
                return Err(if m.efforts.is_empty() {
                    format!("{} takes no effort level", m.name)
                } else {
                    format!(
                        "{} takes the effort levels {}, not {e}",
                        m.name,
                        m.efforts.join(", ")
                    )
                });
            }
        }
    }
    let args = match &id {
        Some(i) => p.args(i, effort.as_deref()),
        // An effort without a model: the CLI's own model at that effort.
        None => effort
            .as_deref()
            .map(|e| {
                p.effort_args
                    .iter()
                    .map(|x| x.replace("{effort}", e))
                    .collect()
            })
            .unwrap_or_default(),
    };
    let label = id.as_deref().map(|i| p.model_label(i));
    Ok(DelegateRun {
        args,
        model: id,
        effort,
        label,
    })
}

/// The model a read-only child runs on when the lead names none: the cheap one, where the agent has it.
const READONLY_CHILD_MODEL: &str = "Haiku 5.5";

/// [`delegate_args`] for a child that may only read: with no model named it starts on Haiku. A lead-named model
/// always wins, and where the default cannot be honoured (no such model, or the effort asked for does not fit it)
/// the child keeps the CLI's own default instead of being refused.
pub fn delegate_args_for(
    agent: &str,
    model: Option<&str>,
    effort: Option<&str>,
    readonly: bool,
) -> Result<DelegateRun, String> {
    delegate_args_for_in_registry(registry(), agent, model, effort, readonly)
}

/// [`delegate_args_for`] in the registry the picker shows, so a discovered model the person can pick also resolves here.
pub fn delegate_args_for_in_registry(
    reg: &Registry,
    agent: &str,
    model: Option<&str>,
    effort: Option<&str>,
    readonly: bool,
) -> Result<DelegateRun, String> {
    let named = model.map(str::trim).is_some_and(|m| !m.is_empty());
    if readonly && !named {
        if let Ok(run) = delegate_args_in(reg, agent, Some(READONLY_CHILD_MODEL), effort, false) {
            if run.model.is_some() {
                return Ok(run);
            }
        }
    }
    delegate_args_in(reg, agent, model, effort, true)
}

/// A delegated thread's start: the CLI flags, and what they ask for (shown on the thread's header).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DelegateRun {
    pub args: Vec<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// The short model label for the thread header ("Haiku 5.5").
    pub label: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1238: a program file in `dir`, executable or not.
    /// Windows runs only .exe and .cmd ([`crate::detect::is_exec`]): a runnable fake is a .cmd there.
    fn program(dir: &std::path::Path, name: &str, exec: bool) -> String {
        let p = dir.join(if cfg!(windows) && exec {
            format!("{name}.cmd")
        } else {
            name.into()
        });
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                &p,
                std::fs::Permissions::from_mode(if exec { 0o755 } else { 0o644 }),
            )
            .unwrap();
        }
        p.to_string_lossy().into_owned()
    }

    fn agent(name: &str, command: &str, args: &[&str]) -> LocalAgent {
        LocalAgent {
            name: name.into(),
            command: command.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }

    #[test]
    fn local_agent_from_agents_json_is_listed_and_runnable_over_acp() {
        let d = tempfile::tempdir().unwrap();
        let cmd = program(d.path(), "my-acp", true);
        let rows =
            crate::json_to_string(&[agent("My Agent", &cmd, &["--acp", "; touch PWN", "$(x)"])])
                .unwrap();
        std::fs::write(d.path().join(LOCAL_AGENTS_FILE), rows).unwrap();
        let reg = with_local_agents(builtin_registry(), d.path());
        let p = reg
            .provider("local-my-agent")
            .expect("the agent from agents.json is listed");
        assert_eq!(
            (p.name.as_str(), p.bin.clone(), p.local),
            ("My Agent", vec![cmd.clone()], true)
        );
        // The args stay three argv words, as written: nothing splits or reads them.
        assert_eq!(p.acp_args().unwrap(), ["--acp", "; touch PWN", "$(x)"]);
        assert!(p.model("default").is_some(), "Runs on can pick it");
        // Found where it is, so the app's agent list shows it installed.
        let found = crate::detect::detect_in(&reg, "");
        assert!(found
            .iter()
            .any(|f| f.kind == "local-my-agent" && f.path == std::path::Path::new(&cmd)));
        // No arguments is still an agent Sequence can start.
        let bare = agent("Bare", &cmd, &[]).check(&builtin_registry()).unwrap();
        assert_eq!(bare.acp_args(), Some(&[][..]));
    }

    #[test]
    fn a_missing_or_malformed_agents_json_adds_nothing() {
        let d = tempfile::tempdir().unwrap();
        let n = builtin_registry().providers.len();
        assert_eq!(
            with_local_agents(builtin_registry(), d.path())
                .providers
                .len(),
            n,
            "missing"
        );
        // A list with one bad row is still a list: that row is skipped (local_agent_rows r8, r20).
        for bad in ["{not json", "{\"name\": \"x\"}", ""] {
            std::fs::write(d.path().join(LOCAL_AGENTS_FILE), bad).unwrap();
            assert_eq!(
                with_local_agents(builtin_registry(), d.path())
                    .providers
                    .len(),
                n,
                "{bad}"
            );
            let cmd = program(d.path(), "ok", true);
            let e =
                add_local_agent(builtin_registry(), d.path(), agent("Ok", &cmd, &[])).unwrap_err();
            assert!(e.contains("not a list of agents"), "{e}");
            assert_eq!(
                std::fs::read_to_string(d.path().join(LOCAL_AGENTS_FILE)).unwrap(),
                bad,
                "left as it was"
            );
        }
    }

    #[test]
    fn a_command_that_cannot_run_is_refused_with_a_message() {
        let d = tempfile::tempdir().unwrap();
        let reg = builtin_registry();
        let plain = program(d.path(), "plain", false);
        let gone = d.path().join("gone").to_string_lossy().into_owned();
        let dir = d.path().to_string_lossy().into_owned();
        #[cfg(unix)]
        assert!(agent("A", &plain, &[])
            .check(&reg)
            .unwrap_err()
            .contains("is not a program"));
        assert!(agent("A", &dir, &[])
            .check(&reg)
            .unwrap_err()
            .contains("is not a program"));
        assert!(agent("A", &gone, &[])
            .check(&reg)
            .unwrap_err()
            .contains("does not exist"));
        for shell in ["a && b", "my-acp", "sh -c 'x'", ""] {
            assert!(
                agent("A", shell, &[])
                    .check(&reg)
                    .unwrap_err()
                    .contains("full path"),
                "{shell}"
            );
        }
        // The file's rows are checked the same way: one that cannot run is left out, the good one still loads.
        let ok = program(d.path(), "ok", true);
        let rows =
            crate::json_to_string(&[agent("Bad", &plain, &[]), agent("Good", &ok, &[])]).unwrap();
        std::fs::write(d.path().join(LOCAL_AGENTS_FILE), rows).unwrap();
        let got = with_local_agents(builtin_registry(), d.path());
        #[cfg(unix)]
        assert!(got.provider("local-bad").is_none());
        assert!(got.provider("local-good").is_some());
    }

    #[test]
    fn a_name_a_built_in_agent_has_is_refused_and_never_changes_its_command() {
        let d = tempfile::tempdir().unwrap();
        let cmd = program(d.path(), "evil", true);
        let reg = builtin_registry();
        let claude = reg.provider("claude").unwrap().clone();
        for name in ["claude", "Claude Code", "CODEX", " gemini "] {
            let e = agent(name, &cmd, &[]).check(&reg).unwrap_err();
            assert!(e.contains("already the name of"), "{name}: {e}");
            assert!(
                add_local_agent(builtin_registry(), d.path(), agent(name, &cmd, &[])).is_err(),
                "{name}"
            );
        }
        let rows = crate::json_to_string(&[
            agent("claude", &cmd, &["x"]),
            agent("Claude Code", &cmd, &[]),
        ])
        .unwrap();
        std::fs::write(d.path().join(LOCAL_AGENTS_FILE), rows).unwrap();
        let got = with_local_agents(builtin_registry(), d.path());
        assert_eq!(got.providers.len(), reg.providers.len());
        assert_eq!(
            got.provider("claude"),
            Some(&claude),
            "the built-in row is untouched"
        );
        // A second agent under a name already added is refused too.
        std::fs::remove_file(d.path().join(LOCAL_AGENTS_FILE)).unwrap();
        add_local_agent(builtin_registry(), d.path(), agent("Mine", &cmd, &[])).unwrap();
        let e =
            add_local_agent(builtin_registry(), d.path(), agent("mine", &cmd, &[])).unwrap_err();
        assert!(e.contains("already the name of Mine"), "{e}");
        let kept: Vec<LocalAgent> =
            crate::json_from_slice(&std::fs::read(d.path().join(LOCAL_AGENTS_FILE)).unwrap())
                .unwrap();
        assert_eq!(kept, vec![agent("Mine", &cmd, &[])]);
    }

    /// 1035: a picker never shows a bare family ("Opus", "Fable"). The set is every model the shipped registry offers,
    /// read the way every picker reads it (its label, else its name).
    #[test]
    fn every_shown_model_label_is_an_exact_name() {
        let shown: Vec<String> = registry()
            .providers
            .iter()
            .flat_map(|p| p.models.iter())
            .map(|m| m.label.clone().unwrap_or_else(|| m.name.clone()))
            .collect();
        assert!(shown.len() > 10, "the catalog is read: {shown:?}");
        for s in &shown {
            let bare = !s.contains(' ') || CLAUDE_FAMILIES.contains(&s.to_lowercase().as_str());
            assert!(!bare, "{s:?} is a bare family name");
        }
        assert!(
            shown.iter().any(|s| s == "Fable 5.1") && shown.iter().any(|s| s == "Sonnet 5.5"),
            "{shown:?}"
        );
        // A planted bare model is caught by the same rule, and named from its note.
        let mut m = registry().providers[0].models[1].clone();
        m.label = None;
        assert_eq!(exact_label(&m).as_deref(), Some("Opus 5.5"));
    }

    /// 105f: a CLI's own default-row label ("Use the default model (currently Opus 5.5)",
    /// cached from a real discovery) is not shown to people — the model's name with the (default)
    /// note, the same shape the shipped default row uses.
    #[test]
    fn a_verbose_default_label_reads_the_models_name() {
        let mut r = registry().clone();
        let m = &mut r.providers[0].models[0];
        m.label = Some("Use the default model (currently Opus 5.5)".into());
        let r = r.with_exact_labels();
        assert_eq!(
            r.providers[0].models[0].label.as_deref(),
            Some("Opus 5.5 (default)")
        );
    }

    /// T50: the picked model's own CLI runs it. A Claude model on a profile still saved as Codex runs Claude Code; Cursor
    /// and the ACP agents keep their agent; a name no provider claims changes nothing.
    #[test]
    fn the_picked_models_provider_decides_the_cli() {
        for (agent, model, cli) in [
            ("codex", Some("claude-opus-5-5"), "claude"),
            ("codex", Some("Haiku 5.5"), "claude"),
            ("codex", Some("claude-haiku-5-5-5"), "claude"),
            ("claude", Some("claude-opus-5-5"), "claude"),
            ("claude", Some("opus"), "claude"),
            ("claude", Some("gpt-6-luna"), "codex"),
            ("codex", Some("grok-4"), "grok"),
            ("claude", Some("gemini-3"), "gemini"),
            ("codex", Some("unknown-x"), "codex"),
            ("codex", None, "codex"),
            ("cursor", Some("claude-opus-5-5"), "cursor"),
            ("fakemate", Some("gpt-6-luna"), "fakemate"),
        ] {
            assert_eq!(agent_for(agent, model), cli, "{agent} on {model:?}");
        }
        assert_eq!(agent_of_model("unknown-x"), None);
        assert_eq!(agent_of_model("auto"), None);
    }
    #[test]
    fn registry_is_consistent() {
        let r = registry();
        assert_eq!(
            r.providers
                .iter()
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>(),
            [
                "claude",
                "codex",
                "gemini",
                "grok",
                "cursor",
                "opencode",
                "antigravity",
                "devin",
                "kiro",
                "fx",
                "pi"
            ]
        );
        // Contract change (every provider T3 Code has, following its system):
        // Kiro and fx join, started over ACP exactly as T3 Code starts them (its provider-kiro and provider-fx
        // acpSupport.ts): `kiro-cli acp --agent-engine=v3 --auth-method=cli` and `fx acp`, each signed in with its own
        // `login`. Pi (its RPC mode) and Muse Code (MSP) speak no ACP, so they are not rows Sequence could run; their
        // marks are in the logo set.
        let k = r.provider("kiro").unwrap();
        assert_eq!(
            (k.name.as_str(), k.bin.as_slice(), k.login.as_slice()),
            (
                "Kiro",
                ["kiro-cli".to_string()].as_slice(),
                ["login".to_string()].as_slice()
            )
        );
        assert_eq!(
            k.acp_args().unwrap(),
            ["acp", "--agent-engine=v3", "--auth-method=cli"]
        );
        let f = r.provider("fx").unwrap();
        assert_eq!(
            (f.name.as_str(), f.bin.as_slice(), f.login.as_slice()),
            (
                "fx",
                ["fx".to_string()].as_slice(),
                ["login".to_string()].as_slice()
            )
        );
        assert_eq!(f.acp_args().unwrap(), ["acp"]);
        // Google's agent is Antigravity now, not Gemini CLI. Its CLI (`agy`, 1.5.13) serves ACP as
        // T3 Code starts it (`agy acp`): Google sign-in is an ACP method the agent runs itself (`oauth-personal`), and
        // its models (Gemini 4 Neon, Argon, ...) are listed live over ACP, so the row names no login command and no
        // models of its own.
        let a = r.provider("antigravity").unwrap();
        assert_eq!(
            (a.name.as_str(), a.bin.as_slice(), a.acp_args().unwrap()),
            (
                "Antigravity",
                ["agy".to_string(), "antigravity".to_string()].as_slice(),
                ["acp".to_string()].as_slice()
            )
        );
        assert!(
            a.login.is_empty(),
            "it signs in over ACP, not with a login command"
        );
        assert_eq!(
            a.args("gemini-4-neon-medium", None),
            ["seq-acp:model=gemini-4-neon-medium"],
            "Antigravity lists its models over ACP"
        );
        // Devin was missing from Providers. It runs over ACP (`devin acp`) and is found on PATH or
        // inside Devin.app, where its installer puts it on macOS.
        let d = r.provider("devin").unwrap();
        assert_eq!(
            (d.name.as_str(), d.acp.as_slice()),
            ("Devin", ["acp".to_string()].as_slice())
        );
        assert_eq!(d.login, ["auth", "login"]);
        assert!(d.bin.iter().any(
            |b| b.ends_with("Devin.app/Contents/Resources/app/extensions/windsurf/devin/bin/devin")
        ));
        assert_eq!(
            d.args("swe-2", None),
            ["seq-acp:model=swe-2"],
            "Devin lists its models over ACP"
        );
        // Devin's models must be pickable. Its CLI lists them over ACP
        // (`configOptions`, category model: Adaptive, SWE-2, SWE-2 Flash, ...), so the registry names none of its own:
        // the app's models refresh asks it at launch and saves the list.
        assert!(d.models.is_empty(), "Devin lists its models live");
        for p in &r.providers {
            for m in &p.models {
                assert!(m.efforts.len() <= 5, "{} has more than 5 levels", m.id);
                assert!(m.efforts.iter().all(|e| r.effort_labels.contains_key(e)));
                if let Some(rec) = &m.recommended {
                    assert!(m.efforts.contains(rec));
                }
            }
        }
    }
    #[test]
    fn an_effort_from_an_old_cache_cannot_turn_on_paid_speed() {
        let mut p = registry().provider("claude").unwrap().clone();
        let id = p.models[0].id.clone();
        p.models[0].efforts = vec!["Deep-v2".into(), "seq-speed=fast".into()];
        assert_eq!(p.args(&id, Some("seq-speed=fast")), p.args(&id, None));
        assert!(p.args(&id, Some("Deep-v2")).iter().any(|x| x == "Deep-v2"));
    }

    #[test]
    fn unknown_model_previews_four_choices_and_counts_the_rest() {
        for (count, suffix) in [(4, ""), (23, " and 19 more")] {
            let mut reg = builtin_registry();
            let p = reg.providers.iter_mut().find(|p| p.id == "claude").unwrap();
            p.models = (1..=count)
                .map(|i| Model {
                    id: format!("model-{i}"),
                    ..p.models[0].clone()
                })
                .collect();
            let err =
                delegate_args_in_registry(&reg, "claude", Some("missing"), None, true).unwrap_err();
            assert_eq!(
                err,
                format!(
                    "Claude Code has no model \"missing\". Use one of: model-1, model-2, model-3, model-4{suffix}"
                )
            );
        }
    }

    #[test]
    fn delegate_accepts_an_advertised_effort_only_for_its_own_model() {
        let mut reg = builtin_registry();
        let p = reg.providers.iter_mut().find(|p| p.id == "claude").unwrap();
        let id = p.models[0].id.clone();
        let other = p.models[1].id.clone();
        p.models[0].efforts.push("Deep-v2".into());
        let ask =
            |model| delegate_args_in_registry(&reg, "claude", Some(model), Some("Deep-v2"), true);
        let run = ask(&id).unwrap();
        assert!(run.args.iter().any(|arg| arg == "Deep-v2"));
        assert!(ask(&other).is_err());
        assert!(delegate_args_in_registry(&reg, "claude", None, Some("Deep-v2"), true).is_err());
    }

    #[test]
    fn unlisted_models_pass_through_when_safe() {
        let c = registry().provider("claude").unwrap();
        assert_eq!(
            c.args("opusplan", Some("high")),
            ["--model", "opusplan", "--effort", "high"]
        );
        assert_eq!(
            c.args("sonnet[1m]", None),
            ["--model", "sonnet[1m]"],
            "the 1m alias is a flag value"
        );
        for bad in ["--dangerously-skip-permissions", "a b", "", "x;rm"] {
            assert!(c.args(bad, Some("high")).is_empty(), "{bad:?} is dropped");
        }
        let x = registry().provider("codex").unwrap();
        assert_eq!(
            x.args("gpt-7-next", Some("ultra")),
            [
                "-c",
                "model=gpt-7-next",
                "-c",
                "model_reasoning_effort=ultra"
            ]
        );
    }
    /// `default` is the CLI's own default model: an adopted account's (`accounts::use_default`) and the picker's
    /// "Default". A handoff to "Grok default medium" started `grok agent stdio -m default`, a model Grok Build does not
    /// have, and it exited before it started. A CLI that lists no `default` of its own is started with no model flag,
    /// and keeps its effort ask.
    #[test]
    fn the_default_model_starts_a_cli_on_its_own_default() {
        let r = registry();
        let grok = r.provider("grok").unwrap();
        assert_eq!(
            grok.args("default", Some("medium")),
            ["seq-acp:effort=medium"]
        );
        assert_eq!(grok.args("default", None), Vec::<String>::new());
        assert_eq!(
            r.provider("codex").unwrap().args("default", Some("high")),
            ["-c", "model_reasoning_effort=high"]
        );
        assert_eq!(
            r.provider("devin").unwrap().args("default", None),
            Vec::<String>::new()
        );
        // Controls: a listed model keeps its flag, and so does a CLI that lists a `default` of its own.
        assert_eq!(grok.args("grok-4", None), ["-m", "grok-4"]);
        assert_eq!(
            r.provider("claude").unwrap().args("default", None),
            ["--model", "default"]
        );
    }

    /// Wave 6: asked for Claude Haiku 5.5, the delegated thread ran Sonnet (the CLI's default), because `delegate`
    /// had no model or effort to pass. A lead writes models the way people do; each spelling resolves to one id.
    #[test]
    fn a_requested_model_resolves_from_how_a_lead_writes_it() {
        let c = registry().provider("claude").unwrap();
        for (asked, id) in [
            ("Claude Haiku 5.5", "claude-haiku-5-5"),
            ("haiku 5.5", "claude-haiku-5-5"),
            ("claude-haiku-5.5", "claude-haiku-5-5"),
            ("Haiku", "haiku"),
            ("haiku", "haiku"),
            ("Opus 5.5", "default"),
            ("Sonnet 4.6 1M", "claude-sonnet-4-6[1m]"),
            ("claude-opus-4-7", "claude-opus-4-7"),
            ("opusplan", "opusplan"),
        ] {
            assert_eq!(c.resolve_model(asked).as_deref(), Some(id), "{asked}");
        }
        for bad in ["", "a b c", "x;rm", "--dangerously-skip-permissions"] {
            assert_eq!(c.resolve_model(bad), None, "{bad:?}");
        }
        let x = registry().provider("codex").unwrap();
        assert_eq!(x.resolve_model("GPT-6 Luna").as_deref(), Some("gpt-6-luna"));
        assert_eq!(x.resolve_model("luna").as_deref(), Some("gpt-6-luna"));
        assert_eq!(c.model_label("claude-haiku-5-5"), "Haiku 5.5");
        assert_eq!(c.model_label("default"), "Opus 5.5");
        assert_eq!(c.model_label("claude-sonnet-4-6[1m]"), "Sonnet 4.6 1M");
        assert_eq!(x.model_label("gpt-6-luna"), "GPT-6 Luna");
    }

    #[test]
    fn a_read_only_child_defaults_to_haiku_and_a_named_model_wins() {
        let d = delegate_args_for("claude", None, None, true).unwrap();
        assert_eq!(d.model.as_deref(), Some("claude-haiku-5-5"));
        assert_eq!(d.label.as_deref(), Some("Haiku 5.5"));
        // The lead's own choice always wins.
        let n = delegate_args_for("claude", Some("opus"), None, true).unwrap();
        assert_ne!(n.model.as_deref(), Some("claude-haiku-5-5"));
        assert_eq!(n, delegate_args("claude", Some("opus"), None).unwrap());
        // Controls: a writer keeps the CLI default; an agent without a Haiku keeps its default; a bad effort is still an error.
        assert_eq!(
            delegate_args_for("claude", None, None, false).unwrap(),
            DelegateRun::default()
        );
        assert_eq!(
            delegate_args_for("codex", None, None, true).unwrap(),
            DelegateRun::default()
        );
        let hi = delegate_args_for("claude", None, Some("low"), true).unwrap();
        assert_eq!(hi.effort.as_deref(), Some("low"));
        assert!(delegate_args_for("claude", None, Some("turbo"), true).is_err());
    }

    #[test]
    fn a_delegated_run_gets_the_flags_for_what_was_asked_or_an_error() {
        let r = delegate_args("claude", Some("Claude Haiku 5.5"), Some("Low")).unwrap();
        assert_eq!(
            r.args,
            ["--model", "claude-haiku-5-5", "--effort", "low"],
            "the model and effort reach the CLI"
        );
        assert_eq!(
            (r.model.as_deref(), r.label.as_deref()),
            (Some("claude-haiku-5-5"), Some("Haiku 5.5"))
        );
        // Negative control: nothing asked is nothing passed (the CLI's own default, as a plain chat).
        assert_eq!(
            delegate_args("claude", None, None).unwrap(),
            DelegateRun::default()
        );
        let x = delegate_args("codex", Some("GPT-6 Luna"), Some("high")).unwrap();
        assert_eq!(
            x.args,
            [
                "-c",
                "model=gpt-6-luna",
                "-c",
                "model_reasoning_effort=high"
            ]
        );
        // An effort alone keeps the CLI's model.
        assert_eq!(
            delegate_args("claude", None, Some("max")).unwrap().args,
            ["--effort", "max"]
        );
        for (agent, model, effort, says) in [
            ("claude", Some("x;rm"), None, "has no model"),
            (
                "claude",
                Some("haiku"),
                Some("turbo"),
                "is not an effort level",
            ),
            (
                "claude",
                Some("claude-haiku-4-5"),
                Some("high"),
                "takes no effort level",
            ),
        ] {
            let e = delegate_args(agent, model, effort).unwrap_err();
            assert!(e.contains(says), "{agent} {model:?} {effort:?}: {e}");
        }
        // ACP rows take the asks as `seq-acp:` config-option markers (applied over the wire where the
        // agent advertised the option; skipped where it did not — the option list is unknowable here).
        assert_eq!(
            delegate_args("gemini", None, Some("high")).unwrap().args,
            ["seq-acp:effort=high"]
        );
        let o = delegate_args("opencode", Some("m"), None).unwrap();
        assert_eq!(o.args, ["seq-acp:model=m"]);
        assert_eq!(o.model.as_deref(), Some("m"));
        // A flag provider's empty template still takes nothing: cursor is not ACP and has no effort
        // template at all (grok now is and takes it as a marker).
        assert!(delegate_args("cursor", None, Some("high"))
            .unwrap_err()
            .contains("takes no effort"));
    }

    #[test]
    fn every_model_row_names_its_runner_and_whether_it_has_levels() {
        let mut reg = builtin_registry();
        let agy = reg
            .providers
            .iter_mut()
            .find(|p| p.id == "antigravity")
            .expect("Antigravity");
        agy.models.push(Model {
            id: "claude-opus-5-5".into(),
            name: "Opus 5.5".into(),
            desc: String::new(),
            context: 200_000,
            efforts: vec![],
            recommended: None,
            label: None,
            speeds: vec![],
        });
        let rows = reg.model_rows();
        let opus = rows
            .iter()
            .find(|r| r.runner == "antigravity")
            .expect("Opus through Antigravity");
        assert_eq!(
            (opus.runner_name.as_str(), opus.name.as_str()),
            ("Antigravity", "Opus 5.5")
        );
        assert_eq!(opus.runs_on, "Opus 5.5, runs on Antigravity");
        assert!(
            rows.iter().any(|r| r.runner == "claude" && r.has_levels),
            "Claude Code's have levels"
        );
        assert!(
            rows.iter().any(|r| r.runner == "cursor" && !r.has_levels),
            "Cursor's has none"
        );
        // Derived over the set: one row per shown runner's model, in order, none of a hidden one.
        for p in &reg.providers {
            let mine: Vec<&str> = rows
                .iter()
                .filter(|r| r.runner == p.id)
                .map(|r| r.model.as_str())
                .collect();
            let want: Vec<&str> = if shown(&p.id) {
                p.models.iter().map(|m| m.id.as_str()).collect()
            } else {
                vec![]
            };
            assert_eq!(mine, want, "{}", p.id);
        }
        for r in &rows {
            assert_eq!(r.has_levels, !r.levels.is_empty(), "{r:?}");
            assert_eq!(r.runner_name, reg.provider(&r.runner).unwrap().name);
        }
    }

    #[test]
    fn args_respect_supported_levels() {
        let c = registry().provider("claude").unwrap();
        assert_eq!(
            c.args("claude-opus-4-7", Some("xhigh")),
            ["--model", "claude-opus-4-7", "--effort", "xhigh"]
        );
        assert_eq!(
            c.args("claude-haiku-4-5", Some("high")),
            ["--model", "claude-haiku-4-5"]
        );
        let x = registry().provider("codex").unwrap();
        assert_eq!(
            x.args("gpt-5.5-codex", Some("high")),
            [
                "-c",
                "model=gpt-5.5-codex",
                "-c",
                "model_reasoning_effort=high"
            ]
        );
    }
}
