//! Settings state: the store and what the pages select, filter and open. One GPUI global, so a
//! control anywhere changes it and redraws the window.

use gpui::{App, Global, SharedString, Window};

use super::data::{self, PilotRow, Store, Val, WsRow};
use super::marks::{self, MarkEditor};
use super::real::{self, Real};
use nova_kit::marks::MarkSpec;
use nova_kit::overlays::{self, Toast};

pub struct Ui {
    pub store: Store,
    /// The open choice menu, by its id; one at a time.
    pub menu: Option<SharedString>,
    pub mode: usize,
    pub skill_filter: usize,
    pub skill: usize,
    /// The Memory page's side: 0 Personal, 1 the team workspace's.
    pub memory_scope: usize,
    pub tool_filter: usize,
    pub voice: usize,
    pub talk: usize,
    pub read_aloud: usize,
    pub transcription: usize,
    pub speed: f32,
    pub repo_access: usize,
    pub repos: Vec<SharedString>,
    pub mark: MarkEditor,
    /// The pilot slug currently loaded into `mark`, so opening the look editor from any door seeds it for that pilot.
    pub mark_slug: Option<SharedString>,
    pub paused: bool,
    pub shortcuts: Recorder,
    pub imported: Vec<bool>,
    pub setup_tools: Vec<bool>,
    pub setup_step: usize,
    pub accent: usize,
    pub rule: usize,
    pub sandbox: usize,
    /// Whether the chosen computer's settings are open under its row (closed until asked for).
    pub sandbox_open: bool,
    /// Devices shows the Map (else the List). Session only: a new window opens on the List.
    pub devices_map: bool,
    pub plugins: Vec<bool>,
    pub attached: Vec<bool>,
    pub suggestions: Vec<bool>,
    /// Each pilot's mark (the generator's spec): the preset until the Look card or the editor
    /// changes it (GAPS 2.2 `mark` on the pilot profile).
    pub marks: Vec<(SharedString, MarkSpec)>,
    /// The Look card's four marks per pilot, fixed once drawn so picking one never reshuffles
    /// the others under the pointer.
    pub looks: Vec<(SharedString, Vec<MarkSpec>)>,
    /// New pilot saved its mark: the new pilot joins the list.
    pub hired: bool,
    /// A pilot's text card being edited on the person's data: "instructions" or "profile".
    pub editing: Option<&'static str>,
    /// The Mark card's drawing pad: the strokes so far, in pad units (`draw`, docs/pilot-states-plan.md slice 6).
    pub sketch: Vec<Vec<(f32, f32)>>,
    /// The Mark card's Describe line: the words asked and what the Pilot drew (`describe_body`, slice 6b).
    pub described: super::describe_body::Asked,
    /// General > Updates: the last check, download or stage (`None`: not checked yet).
    pub update: Option<nova_data::seq_shell::update::UpdateState>,
    /// General > Updates: the release notes are unfolded.
    pub update_notes: bool,
    /// General > Updates: the line under the card (a failed check or download, or the staged update).
    pub update_line: Option<SharedString>,
    /// General > Updates: every Nova release for this platform as the last check listed them, newest first.
    pub update_releases: Vec<nova_data::seq_shell::update::Release>,
    /// General > Updates: when a check last answered (unix seconds).
    pub update_checked: Option<i64>,
    /// General > Updates: an older version picked, waiting for Go back.
    pub update_back: Option<nova_data::seq_shell::update::Release>,
    /// General > Updates: the update this start refused, in words, until an update goes in or a new download is staged.
    pub update_refusal: Option<SharedString>,
    /// The person's data (the running app); `None` in scenes and tests, which read the sample.
    pub real: Option<Real>,
    /// The person's notes as the Memory page last read them (`None`: read again on the next draw).
    pub memory: Option<real::Memory>,
    /// What the Memory page says is stored, who reads it and the dream, as last read (`None`: read again on the next draw).
    pub stored: Option<super::memory::Stored>,
    /// Settings > Usage as last read (`None`: read again on the next draw; `Some(None)`: no usage yet).
    pub usage: Option<Option<real::UsageView>>,
    /// The note open over the Memory page (its uid), which the item sheet draws.
    pub memory_note: Option<String>,
    /// The Memory page's team workspace and its people, as last read for the workspace kept as current (`None`: read
    /// again on the next draw).
    pub memory_team: Option<(Option<String>, Option<real::TeamRow>)>,
    /// Add agent's choices so far (provider, model, effort).
    pub agent_new: Hire,
    /// The agents the person added, (provider, model, effort), kept as "agents.added".
    pub agents_added: Vec<(SharedString, SharedString, SharedString)>,
    /// Import's one line of result.
    pub import_line: Option<SharedString>,
    /// Where Import everything is (770): the first New thread's row shows the run, not only Settings > Import.
    pub import_run: ImportRun,
    /// What the last Import everything looked at and found, one `(agent id, line)` per agent (1039).
    pub import_report: Vec<(&'static str, String)>,
    /// What the last Import everything brought in: (kind, count, the Settings slug where it lives; empty for the sidebar).
    pub import_came: Vec<(&'static str, usize, &'static str)>,
    /// Import everything worked once on this computer (stored as [`IMPORT_DONE`]): the first New thread no longer offers it.
    pub import_done: bool,
    /// Each agent's past sessions (836), counted off the UI thread once a page opens; `counting` while that runs.
    pub sessions: Option<Vec<(&'static str, &'static str, usize)>>,
    /// The scenes' Import sources (836): sample rows in place of a look at this computer's home folder.
    pub sources: Option<Vec<real::ImportSource>>,
    pub counting: bool,
    /// The sample workspace's project folders, each with whether Remove took it out.
    pub ws_projects: Vec<(SharedString, bool)>,
    /// Plan section 14, P4: the project folder whose icon and colour picker is open under its row (pressing its tile
    /// opens it; a project just added opens it).
    pub ws_look: Option<SharedString>,
    /// The sample's picked looks by folder, as (folder, glyph, colour, plain) (the person's are the store's).
    pub ws_looks: Vec<(SharedString, Option<&'static str>, &'static str, bool)>,
}

/// New pilot, one choice per step (dropdowns first, one thing at a time): its name, its look, then
/// what it runs on (provider, then that provider's model, then effort).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hire {
    pub step: usize,
    pub name: String,
    /// The colour from the kit's full Pilot palette.
    pub colour: usize,
    /// The provider, model and effort by their picker words (the DM's Runs on registry).
    pub provider: Option<SharedString>,
    pub model: Option<SharedString>,
    pub effort: Option<SharedString>,
    /// The agent id a New Pilot runs on (claude, codex, ...); its model is the agent's own (council CM1).
    pub agent: Option<SharedString>,
}

impl Global for Ui {}

/// Import everything's run (770), as the first New thread's row draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportRun {
    /// Not running, and no result left to show on the row.
    #[default]
    Idle,
    /// The core is reading; `import_line` is its progress.
    Running,
    /// It worked; `import_line` says what came in. The row shows it until the next page opens.
    Done,
    /// It stopped on an error; `import_line` says which, until Try again.
    Failed,
}

/// The local UI settings key that remembers an import that worked ("true").
pub const IMPORT_DONE: &str = "import.done";

impl Ui {
    /// A press on computer `i`'s row: it opens that computer's settings under the row, and a second press closes them.
    pub fn open_sandbox(&mut self, i: usize) {
        self.sandbox_open = !(self.sandbox_open && self.sandbox == i);
        self.sandbox = i;
    }

    /// The defaults with whatever the person saved on top (settings, pilot marks, the accent,
    /// a hired pilot); in the running app, every value the core keeps and the person's lists.
    pub fn load(cx: &App) -> Self {
        let mut ui = Self::fixture();
        ui.store.restore(stored);
        for slug in data::PILOTS.iter().chain([&data::NEW_PILOT]).map(|c| c.slug) {
            if let Some(m) = stored(&format!("marks.{slug}")).and_then(|v| nova_kit::marks::body::load(&v)) {
                ui.set_mark(slug, m);
            }
        }
        if let Some(hex) = stored("settings.accent") {
            if let Some(i) = (0..super::general::ACCENTS.len()).find(|&i| accent_hex(i) == hex) {
                ui.accent = i;
            }
        }
        ui.hired = stored("pilots.iris").as_deref() == Some("true");
        ui.import_done = stored(IMPORT_DONE).as_deref() == Some("true");
        super::you::restore(&mut ui);
        ui.shortcuts.restore(stored);
        if let Some(data) = cx.try_global::<nova_data::Data>() {
            ui.real = Some(Real { api: data.api.clone(), home: data.paths.home.clone(), data: data.paths.data.clone(), lists: real::lists_fast(&data.api) });
            ui.hired = false;
            ui.reload_values();
        }
        ui
    }

    /// A pilot changed: its rows and marks again, nothing else.
    pub fn reload_pilots(&mut self) {
        let Some(r) = self.real.as_mut() else { return };
        real::pilots_again(&r.api, &mut r.lists);
        self.stored = None;
        self.marks_again();
    }

    /// Reads the person's data again (after a write, or a change event): the lists, every value the core keeps
    /// (the local-only values stay), and the pilots' marks.
    pub fn reload(&mut self) {
        let Some(r) = self.real.as_mut() else { return };
        RELOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        r.lists = real::lists(&r.api, &r.home);
        self.reload_values();
    }

    /// Every value the core keeps, read again on the lists
    /// already held. A value change runs this on the press (about half a millisecond) and leaves the lists to
    /// [`refresh_lists_later`], off the UI thread.
    pub fn reload_values(&mut self) {
        let Some(r) = self.real.as_ref() else { return };
        let mut base = std::mem::take(&mut self.store);
        base.clear_overrides();
        let generation = base.generation + 1;
        self.store = real::store(&r.api, &r.lists, base);
        self.store.generation = generation;
        self.marks_again();
    }

    /// Each pilot's mark: its profile's shape with the colour kept locally, else the local one, else a preset.
    fn marks_again(&mut self) {
        let Some(r) = self.real.as_ref() else { return };
        for (slug, profile) in r.lists.marks.clone() {
            let local = stored(&format!("marks.{slug}")).and_then(|v| nova_kit::marks::body::load(&v));
            let m = match (profile, local) {
                (Some(p), Some(l)) => {
                    let m = MarkSpec { colour: l.colour, ..p };
                    nova_kit::marks::body::carry(&l, &m);
                    m
                }
                (Some(p), None) => p,
                (None, Some(l)) => l,
                (None, None) => marks::preset(&slug),
            };
            match self.marks.iter_mut().find(|(s, _)| *s == slug) {
                Some(slot) => slot.1 = m,
                None => self.marks.push((slug, m)),
            }
        }
    }

    /// The last 30 days of usage, read once until something changes.
    pub fn usage(&mut self) -> Option<real::UsageView> {
        let r = self.real.as_ref()?;
        if self.usage.is_none() {
            self.usage = Some(real::usage(&r.data));
        }
        self.usage.clone().flatten()
    }

    /// A note changed somewhere: the Memory page reads the notes again when it next draws.
    pub fn memory_stale(&mut self) {
        self.memory = None;
        self.stored = None;
        self.memory_team = None;
    }

    /// The Memory page's team workspace ([`real::team`]): read once for the workspace kept as current, then kept until
    /// a note changes or another workspace is current.
    pub fn memory_team(&mut self) -> Option<real::TeamRow> {
        let r = self.real.as_ref()?;
        let kept = crate::pages::foundations::workspace::current_in(&r.api);
        if self.memory_team.as_ref().is_none_or(|(k, _)| *k != kept) {
            self.memory_team = Some((kept, real::team(&r.api)));
        }
        self.memory_team.as_ref().and_then(|(_, t)| t.clone())
    }

    /// The explainer's paths and per-pilot counts (read once, then kept until a note or a pilot changes).
    pub fn stored(&mut self, home: &std::path::Path) -> Option<super::memory::Stored> {
        let r = self.real.as_ref()?;
        if self.stored.is_none() {
            self.stored = Some(super::memory::stored(&r.api, &r.lists.pilots, home));
        }
        self.stored.clone()
    }

    /// The person's notes, every Pilot's (read once, then kept until a change).
    pub fn memory(&mut self) -> Option<real::Memory> {
        let r = self.real.as_ref()?;
        if self.memory.is_none() {
            self.memory = Some(real::memory(&r.api, None));
        }
        self.memory.clone()
    }

    /// The pilots the pages list: the person's, or the sample three (none in an empty run) and the one New
    /// pilot made.
    pub fn pilots(&self) -> Vec<PilotRow> {
        match &self.real {
            Some(r) => r.lists.pilots.clone(),
            None => data::pilots(self.hired).into_iter().map(PilotRow::from).collect(),
        }
    }

    /// One pilot by slug.
    pub fn pilot(&self, slug: &str) -> Option<PilotRow> {
        match &self.real {
            Some(r) => r.lists.pilots.iter().find(|c| c.slug.as_ref() == slug).cloned(),
            None => Some(data::pilot(slug).into()),
        }
    }

    /// The workspaces the pages list: the person's, or the sample three.
    pub fn workspaces(&self) -> Vec<WsRow> {
        match &self.real {
            Some(r) => r.lists.workspaces.clone(),
            None => data::WORKSPACES.iter().map(WsRow::from).collect(),
        }
    }

    /// Where work can run (`sandboxes_list`): this computer, then the computers and sandboxes the store knows, each
    /// with the pilots whose runs go there.
    pub fn sandboxes(&self) -> Vec<data::Sandbox> {
        let list = self.real.as_ref().and_then(|_| nova_data::current()).and_then(|api| api.sandboxes_list().ok());
        self.sandboxes_from(list)
    }

    /// The rows for the store's sandboxes `list` (read by the caller, once: each read opens factory.json).
    pub fn sandboxes_from(&self, list: Option<Vec<nova_data::sequence_core::sandboxes::Sandbox>>) -> Vec<data::Sandbox> {
        use nova_data::sequence_core::sandboxes::{SandboxKind, SandboxState};
        let Some(r) = &self.real else { return data::sandboxes() };
        let here = data::Sandbox { kind: "laptop", name: crate::pages::home::platform::this_device().into(), line: "Local, ready".into(), pilots: "Everyone".into(), action: "Open" };
        let Some(list) = list.filter(|l| !l.is_empty()) else { return vec![here] };
        let name_of = |id: &String| r.lists.pilots.iter().find(|c| c.slug.as_ref() == id).map_or_else(|| id.clone(), |c| c.name.to_string());
        list.iter()
            .map(|p| {
                let pilots = match (p.everyone, p.pilots.is_empty()) {
                    (true, _) => "Everyone".to_string(),
                    (false, true) => "None".to_string(),
                    _ => p.pilots.iter().map(name_of).collect::<Vec<_>>().join(", "),
                };
                let (kind, line, action) = match (p.kind, p.state) {
                    (SandboxKind::Local, SandboxState::NeedsSetup) => ("laptop", "Local, needs setup", "Set up"),
                    (SandboxKind::Local, _) => ("laptop", "Local, ready", "Open"),
                    (SandboxKind::Cloud, _) => ("cloud", "Needs setup", "Set up"),
                    (_, SandboxState::NeedsSetup) => ("server", "Needs setup", "Connect"),
                    _ => ("laptop", "Not connected", "Connect"),
                };
                let name = if p.id == nova_data::sequence_core::sandboxes::LOCAL { here.name.clone() } else { p.name.clone().into() };
                data::Sandbox { kind, name, line: line.into(), pilots: pilots.into(), action }
            })
            .collect()
    }

    /// This computer and the others the app knows.
    pub fn devices(&self) -> Vec<data::Device> {
        match &self.real {
            Some(r) => r.lists.devices.clone(),
            None => data::devices(),
        }
    }

    /// The choices a select offers.
    pub fn options(&self, key: &str) -> Vec<SharedString> {
        if key == "new_model" {
            return self.default_models();
        }
        self.real.as_ref().and_then(|r| r.lists.options(key)).unwrap_or_else(|| data::options(key))
    }

    /// The Defaults card's Model choices: "Agent default" first, then the models of the agent the defaults run on.
    fn default_models(&self) -> Vec<SharedString> {
        let agent = self.store.get(data::MAIN, "new_agent").text();
        let mut v = vec![SharedString::from(data::AGENT_DEFAULT)];
        match &self.real {
            Some(r) => v.extend(r.lists.models_of(&real::agent_kind(&agent))),
            None => v.extend(data::model_names_of(&agent)),
        }
        v
    }

    pub fn fixture() -> Self {
        Self {
            store: Store::fixture(),
            menu: None,
            mode: 1,
            skill_filter: 0,
            skill: 1,
            memory_scope: 0,
            tool_filter: 0,
            voice: 0,
            talk: 0,
            read_aloud: 1,
            transcription: 0,
            speed: 0.55,
            repo_access: 1,
            repos: vec!["website".into(), "mobile-app".into(), "docs".into()],
            mark: MarkEditor::default(),
            paused: false,
            shortcuts: Recorder::fixture(),
            imported: data::HISTORY.iter().map(|h| h.3).collect(),
            setup_tools: data::SETUP_TOOLS.iter().map(|(b, _)| matches!(*b, "github" | "notion" | "linear" | "vercel")).collect(),
            setup_step: 2,
            accent: 0,
            rule: 0,
            sandbox: 1,
            sandbox_open: false,
            devices_map: false,
            plugins: data::PLUGINS.iter().map(|p| p.3).collect(),
            attached: data::TOOLS.iter().map(data::attached_at_start).collect(),
            suggestions: vec![true; data::SUGGESTIONS.len()],
            marks: data::PILOTS.iter().map(|c| (SharedString::from(c.slug), marks::preset(c.slug))).collect(),
            looks: Vec::new(),
            hired: false,
            editing: None,
            sketch: Vec::new(),
            described: Default::default(),
            update: None,
            update_notes: false,
            update_line: None,
            update_releases: Vec::new(),
            update_checked: None,
            update_back: None,
            update_refusal: None,
            real: None,
            memory: None,
            stored: None,
            memory_note: None,
            memory_team: None,
            usage: None,
            agent_new: Hire::default(),
            agents_added: stored("agents.added").map(|s| agents_from(&s)).unwrap_or_default(),
            import_line: None,
            import_run: ImportRun::Idle,
            import_report: Vec::new(),
            import_came: Vec::new(),
            import_done: false,
            sessions: None,
            sources: None,
            counting: false,
            ws_projects: vec![(crate::fixtures::SAMPLE_SITE_FOLDER.into(), false), (crate::fixtures::SAMPLE_APP_FOLDER.into(), false)],
            ws_look: None,
            ws_looks: Vec::new(),
            mark_slug: None,
        }
    }
}

/// Saves one settings value so it survives a restart: "settings.<key>" for device values,
/// "settings.<workspace>.<key>" for overrides, "marks.<slug>" for pilot marks
/// (native/README.md "Settings"). TODO(polish-a): `foundations::settings::set` once it lands;
/// one line here.
/// How many times the settings state read the lists again on the UI thread ([`Ui::reload`]; W1: a toggle reads none).
static RELOADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The rereads so far ([`RELOADS`]).
pub fn reloads() -> usize {
    RELOADS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn persist(key: &str, value: &str) {
    crate::pages::foundations::settings::set(key, value);
}

/// The added agents as "agents.added" keeps them: one a line, provider, model and effort split by a tab.
pub fn agents_from(s: &str) -> Vec<(SharedString, SharedString, SharedString)> {
    s.lines()
        .filter_map(|l| {
            let mut p = l.split('\t').map(|x| SharedString::from(x.to_string()));
            Some((p.next()?, p.next()?, p.next()?))
        })
        .collect()
}

pub fn agents_to(list: &[(SharedString, SharedString, SharedString)]) -> String {
    list.iter().map(|(p, m, e)| format!("{p}\t{m}\t{e}")).collect::<Vec<_>>().join("\n")
}

/// A saved value (`None` in tests and scene renders: persistence is on only in the app).
pub fn stored(key: &str) -> Option<String> {
    crate::pages::foundations::settings::get(key)
}

/// The core's accent words, in the order of the swatches (601).
const ACCENT_IDS: [&str; 5] = ["blue", "green", "purple", "orange", "black"];

/// Per-App counters that deduplicate `settings://changed` echoes emitted by our own scalar saves,
/// so clicking Light/Dark/Text Size doesn't trigger a redundant `reload_values`, `refresh_lists_later`,
/// or full SQLite sidebar rebuild on the very next frame.
#[derive(Default)]
struct LocalEcho {
    live_listening: bool,
    sidebar_listening: bool,
    live_pending: usize,
    sidebar_pending: usize,
}
impl Global for LocalEcho {}

pub(crate) fn note_live_follower(cx: &mut App) {
    cx.default_global::<LocalEcho>().live_listening = true;
}

pub(crate) fn note_sidebar_follower(cx: &mut App) {
    cx.default_global::<LocalEcho>().sidebar_listening = true;
}

pub(crate) fn take_local_live_echo(cx: &mut App) -> bool {
    let e = cx.default_global::<LocalEcho>();
    if e.live_pending > 0 {
        e.live_pending -= 1;
        true
    } else {
        false
    }
}

pub(crate) fn take_local_sidebar_echo(cx: &mut App) -> bool {
    let e = cx.default_global::<LocalEcho>();
    if e.sidebar_pending > 0 {
        e.sidebar_pending -= 1;
        true
    } else {
        false
    }
}

fn note_local_settings_write(cx: &mut App) {
    let e = cx.default_global::<LocalEcho>();
    if e.live_listening {
        e.live_pending += 1;
    }
    if e.sidebar_listening {
        e.sidebar_pending += 1;
    }
}

fn emits_settings_changed(key: &str) -> bool {
    matches!(
        real::home(key),
        Some(real::Home::App(_) | real::Home::Permission | real::Home::Tool | real::Home::Privacy(_))
    )
}

/// Saves the accent in the core too (the shell reads the local hex at launch).
pub fn save_accent(i: usize, cx: &mut App) {
    let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) else { return };
    let patch = serde_json::json!({ "patch": { "accent": ACCENT_IDS[i.min(4)] } });
    match real::settings(&api, "app_settings_set", patch) {
        Ok(_) => note_local_settings_write(cx),
        Err(e) => eprintln!("could not save the accent: {e}"),
    }
}

/// The swatch the core's accent names.
pub fn accent_index(word: &str) -> Option<usize> {
    ACCENT_IDS.iter().position(|a| *a == word)
}

/// The accent swatch as the shell reads it ("settings.accent", "#rrggbb").
pub fn accent_hex(i: usize) -> String {
    format!("#{:06x}", super::general::ACCENTS.get(i).copied().unwrap_or(super::general::ACCENTS[0]))
}

/// The key a setting persists under.
pub fn persist_key(ws: &str, key: &str) -> String {
    if ws == data::MAIN {
        format!("settings.{key}")
    } else {
        format!("settings.{ws}.{key}")
    }
}

impl Ui {
    /// A pilot's current mark.
    pub fn mark_of(&self, slug: &str) -> MarkSpec {
        self.marks.iter().find(|(s, _)| s.as_ref() == slug).map(|(_, m)| *m).unwrap_or_else(|| marks::preset(slug))
    }
    pub fn set_mark(&mut self, slug: &str, m: MarkSpec) {
        // The look (shape, swatch) rides the seed the profile keeps: a pick writes the resolved look into it.
        let d = nova_kit::marks::shape_of(&m);
        let s = m.colour.and_then(nova_kit::marks::swatch_of_colour).unwrap_or_else(|| nova_kit::marks::pair_of(&m).1);
        let m_input = m;
        let m = MarkSpec { seed: nova_kit::marks::seed_with(d, s), ..m_input };
        // The core keeps a 32-bit seed: the drawn mark is the one it stores.
        let m = if self.real.is_some() { MarkSpec { seed: m.seed & 0xffff_ffff, ..m } } else { m };
        // An edited mark keeps the object body (#1215) the given spec or the old one wore, and the
        // save writes it back: the given spec's own wins the normalized key.
        nova_kit::marks::body::carry(&m_input, &m);
        nova_kit::marks::body::carry(&self.mark_of(slug), &m);
        match self.marks.iter_mut().find(|(s, _)| s.as_ref() == slug) {
            Some(slot) => slot.1 = m,
            None => self.marks.push((SharedString::from(slug.to_string()), m)),
        }
        persist(&format!("marks.{slug}"), &nova_kit::marks::body::stored(&m));
        nova_kit::icons::update_pilot_spec(slug, m);
        if let Some(r) = &self.real {
            let mark = serde_json::json!({ "family": m.family.name(), "lines": m.lines, "angle": m.angle.round() as i32, "seed": m.seed, "colour": m.colour });
            if let Err(e) = r.api.pilot_set(slug, &serde_json::json!({ "mark": mark })) {
                eprintln!("could not save {slug}'s mark: {}", e.message);
            }
        }
    }
    /// The Body row's pick (#1215): the Pilot's current mark wears `body` (or the bar face for `None`) and the save
    /// writes it; no other Pilot's mark changes.
    pub fn set_body(&mut self, slug: &str, body: Option<(nova_kit::marks::body::Body, String)>) {
        let m = self.mark_of(slug);
        nova_kit::marks::body::wear(&m, body);
        persist(&format!("marks.{slug}"), &nova_kit::marks::body::stored(&m));
    }
    /// Import: a pasted definition, worn when the validator takes it; else its first error, one line.
    pub fn import_body(&mut self, slug: &str, json: &str) -> Result<(), String> {
        let b = nova_kit::marks::body::import(json)?;
        self.set_body(slug, Some(b));
        Ok(())
    }
    /// The Look card's four marks for `slug`: made once from the pilot's mark and three the
    /// generator allocates apart from the team, then kept in place. A mark saved in the editor
    /// that is not among them takes the first slot; picking a tile never moves the others.
    pub fn look(&mut self, slug: &str) -> Vec<MarkSpec> {
        let own = self.mark_of(slug);
        let same = |a: &MarkSpec, b: &MarkSpec| MarkSpec { colour: None, ..*a } == MarkSpec { colour: None, ..*b };
        if !self.looks.iter().any(|(s, _)| s.as_ref() == slug) {
            let mut taken = self.others(slug);
            taken.push(own);
            let mut v = vec![own];
            v.extend(nova_kit::marks::team(3, own.seed ^ 0x6c6f_6f6b, &taken));
            self.looks.push((SharedString::from(slug.to_string()), v));
        }
        let set = &mut self.looks.iter_mut().find(|(s, _)| s.as_ref() == slug).expect("made above").1;
        if !set.iter().any(|m| same(m, &own)) {
            set[0] = own;
        }
        set.iter().map(|m| MarkSpec { colour: own.colour, ..*m }).collect()
    }
    /// The other pilots' marks, for allocation.
    pub fn others(&self, slug: &str) -> Vec<MarkSpec> {
        self.marks.iter().filter(|(s, _)| s.as_ref() != slug).map(|(_, m)| *m).collect()
    }
}

/// The settings state, created on first use (with what the person saved).
pub fn ui(cx: &mut App) -> &Ui {
    ensure(cx);
    cx.global::<Ui>()
}

/// Creates the state on first use; in the running app it also starts following the core's change events.
/// Shows Import's progress or result line (T79).
pub fn show_import_line(line: String, cx: &mut App) {
    cx.global_mut::<Ui>().import_line = Some(line.into());
    cx.refresh_windows();
}

/// Import everything ended (770) with `line`: an import that `worked` is stored, so the first New thread offers it once.
pub fn end_import(line: String, worked: bool, cx: &mut App) {
    let ui = cx.global_mut::<Ui>();
    ui.import_line = Some(line.into());
    ui.import_run = if worked { ImportRun::Done } else { ImportRun::Failed };
    if worked {
        ui.import_done = true;
        persist(IMPORT_DONE, "true");
    }
    cx.refresh_windows();
}

/// A page opened (770): a result the row showed has been seen.
pub fn import_seen(cx: &mut App) {
    if cx.has_global::<Ui>() { cx.global_mut::<Ui>().sessions = None }
    if cx.try_global::<Ui>().is_some_and(|u| u.import_run == ImportRun::Done) {
        cx.global_mut::<Ui>().import_run = ImportRun::Idle;
    }
}

pub fn ensure(cx: &mut App) {
    if !cx.has_global::<Ui>() {
        let ui = Ui::load(cx);
        let live = ui.real.is_some();
        cx.set_global(ui);
        if live {
            super::live::follow(cx);
            refresh_lists_later(cx);
        }
    }
}

/// Changes the settings state and redraws. Whatever `f` changes in the store is saved.
pub fn update(window: &mut Window, cx: &mut App, f: impl FnOnce(&mut Ui)) {
    ensure(cx);
    f(cx.global_mut::<Ui>());
    window.refresh();
}

/// Keys the shell reads from the local UI settings at launch (theme, zoom, sidebar), kept there as well.
const LAUNCH_KEYS: [&str; 5] = ["theme", "text_size", "compact_sidebar", "show_marks", "restore_last"];

/// Whether `key` in `ws` is saved in the local UI settings: always without the person's data, else only what the
/// core does not keep and what the shell reads at launch.
fn kept_locally(real: bool, ws: &str, key: &str) -> bool {
    !real || real::home(key).is_none() || (ws == data::MAIN && LAUNCH_KEYS.contains(&key))
}

/// Sets a device-level switch or choice, saves it and redraws.
pub fn set_app(key: &str, v: Val, window: &mut Window, cx: &mut App) {
    set_value(data::MAIN, key, v, window, cx);
}

/// Sets a value in `ws`, saves it (in the core, or the local UI settings) and redraws. A refusal shows as one line.
pub fn set_value(ws: &str, key: &str, v: Val, window: &mut Window, cx: &mut App) {
    if let Some(e) = save(ws, key, v, cx) {
        overlays::toast(Toast::error("Could not save that setting").detail(e), cx);
    }
    window.refresh();
}

/// [`set_value`] without a window: the core's refusal, if any.
pub fn save(ws: &str, key: &str, v: Val, cx: &mut App) -> Option<String> {
    ensure(cx);
    let is_real = cx.global::<Ui>().real.is_some();
    if kept_locally(is_real, ws, key) {
        persist(&persist_key(ws, key), &v.stored());
    }
    let s = cx.global_mut::<Ui>();
    let main = s.store.clone();
    s.store.set(ws, key, v.clone());
    let refused = s.real.as_ref().and_then(|r| real::write(&r.api, &r.lists, &main, ws, key, &v).err());
    let plain_visual = ws == data::MAIN
        && matches!(key, "theme" | "text_size" | "compact_sidebar" | "show_marks" | "restore_last");
    if refused.is_some() || !plain_visual {
        s.reload_values();
    }
    if key == "memory_pilot" {
        s.memory_stale();
    }
    if is_real && refused.is_none() && emits_settings_changed(key) {
        note_local_settings_write(cx);
    }
    refused
}

/// The newest ask for the lists ([`refresh_lists_later`]); an older read that lands after it is dropped.
static LISTS_ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Reads the lists (workspaces, pilots, the connector catalogue and the rest) again on a background thread, then
/// applies them and the values on the UI thread. Asked twice, only the newest read lands. Reading the catalogue asks
/// `gh` whether it is signed in, which took about half a second; on the press that was the lag (W1).
pub fn refresh_lists_later(cx: &mut App) {
    let Some((api, home)) = cx.try_global::<Ui>().and_then(|u| u.real.as_ref()).map(|r| (r.api.clone(), r.home.clone())) else { return };
    let asked = LISTS_ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let read = cx.background_executor().spawn(async move { real::lists(&api, &home) });
    cx.spawn(async move |cx| {
        let lists = read.await;
        if LISTS_ASKED.load(std::sync::atomic::Ordering::Relaxed) != asked {
            return;
        }
        cx.update(|cx| {
            let Some(ui) = cx.try_global::<Ui>().is_some().then(|| cx.global_mut::<Ui>()) else { return };
            let Some(r) = ui.real.as_mut() else { return };
            r.lists = lists;
            ui.reload_values();
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Drops one override of `ws` (the source tag's x).
pub fn reset_value(ws: &str, key: &str, window: &mut Window, cx: &mut App) {
    ensure(cx);
    let s = cx.global_mut::<Ui>();
    s.store.reset(ws, key);
    let wrote = match s.real.as_ref().map(|r| real::reset(&r.api, ws, key)) {
        Some(Ok(())) => emits_settings_changed(key),
        Some(Err(e)) => {
            eprintln!("could not reset {key}: {e}");
            false
        }
        None => false,
    };
    s.reload_values();
    let (local, v) = (kept_locally(s.real.is_some(), ws, key), s.store.get(ws, key).stored());
    if local {
        persist(&persist_key(ws, key), &v);
    }
    if wrote {
        note_local_settings_write(cx);
    }
    window.refresh();
}

/// Drops every override of `ws` ("Reset to Main").
pub fn reset_workspace(ws: &str, window: &mut Window, cx: &mut App) {
    ensure(cx);
    let s = cx.global_mut::<Ui>();
    s.store.reset_all(ws);
    let wrote = match s.real.as_ref().map(|r| real::reset_workspace(&r.api, ws)) {
        Some(Ok(())) => true,
        Some(Err(e)) => {
            eprintln!("could not reset {ws}: {e}");
            false
        }
        None => false,
    };
    s.reload_values();
    persist_all(ws, cx);
    if wrote {
        note_local_settings_write(cx);
    }
    window.refresh();
}

/// Every setting back to its default ("Reset all settings"; the core keeps setup progress).
pub fn reset_everything(window: &mut Window, cx: &mut App) {
    ensure(cx);
    let s = cx.global_mut::<Ui>();
    let g = s.store.generation + 1;
    s.store = Store::fixture();
    if s.real.is_some() {
        s.store.clear_overrides();
    }
    s.store.generation = g;
    if let Some(Err(e)) = s.real.as_ref().map(|r| real::reset_all(&r.api)) {
        eprintln!("could not reset the settings: {e}");
    }
    s.reload_values();
    persist_all(data::MAIN, cx);
    refresh_lists_later(cx);
    window.refresh();
}

/// Saves every value `ws` shows now (after a reset) where the local UI settings keep it.
pub fn persist_all(ws: &str, cx: &mut App) {
    let ui = ui(cx);
    let is_real = ui.real.is_some();
    for key in ui.store.keys() {
        if kept_locally(is_real, ws, &key) {
            persist(&persist_key(ws, &key), &ui.store.get(ws, &key).stored());
        }
    }
}

/// The shortcut list and the recorder (620): click a shortcut, press the new keys. Keys are kept
/// as specs ("cmd-shift-k") and drawn per platform, so a recording made on Windows reads
/// "Ctrl+Shift+K" there and the glyphs on a Mac.
#[derive(Clone, Debug, PartialEq)]
pub struct Recorder {
    /// The spec per action, in `data::SHORTCUTS` order.
    pub keys: Vec<String>,
    pub recording: Option<usize>,
    /// Modifier names held so far while recording ("cmd", "shift").
    pub held: Vec<String>,
}

/// Modifier names in the order a spec writes them (command, then control, alt, shift).
pub const MODIFIERS: [&str; 4] = ["cmd", "ctrl", "alt", "shift"];

/// The action names, in `data::SHORTCUTS` order (the index of `Recorder::keys`).
pub fn shortcut_names() -> impl Iterator<Item = &'static str> {
    data::SHORTCUTS.iter().flat_map(|(_, items)| items.iter().map(|(n, _)| *n))
}

/// A key press as a spec, with the modifier names the recorder writes ("cmd-shift-k").
pub fn spec_of(k: &gpui::Keystroke) -> String {
    let m = &k.modifiers;
    let mut v: Vec<&str> = Vec::new();
    for (on, name) in [(m.platform, "cmd"), (m.control, "ctrl"), (m.alt, "alt"), (m.shift, "shift")] {
        if on {
            v.push(name);
        }
    }
    v.push(k.key.as_str());
    v.join("-").to_lowercase()
}

/// A spec with the secondary key written one way: the defaults say "cmd", which is Ctrl off macOS, so a Ctrl recorded
/// there and the default "cmd" are the same key.
fn same_key(spec: &str, mac: bool) -> String {
    if mac {
        return spec.to_string();
    }
    spec.split('-').map(|p| if p == "ctrl" { "cmd" } else { p }).collect::<Vec<_>>().join("-")
}

impl Recorder {
    pub fn fixture() -> Self {
        let keys = data::SHORTCUTS.iter().flat_map(|(_, items)| items.iter().map(|(_, k)| k.to_string())).collect();
        Self { keys, recording: None, held: Vec::new() }
    }
    /// The person's saved keys over the defaults ("shortcuts.<action>").
    pub fn restore(&mut self, get: impl Fn(&str) -> Option<String>) {
        for (i, name) in shortcut_names().enumerate() {
            if let (Some(k), Some(slot)) = (get(&format!("shortcuts.{name}")).filter(|k| !k.is_empty()), self.keys.get_mut(i)) {
                *slot = k;
            }
        }
    }
    /// The action a key press runs, by the keys shown on the Shortcuts page.
    pub fn action_for(&self, spec: &str, mac: bool) -> Option<&'static str> {
        let want = same_key(spec, mac);
        shortcut_names().zip(&self.keys).find(|(_, k)| same_key(k, mac) == want).map(|(n, _)| n)
    }
    pub fn start(&mut self, i: usize) {
        self.recording = Some(i);
        self.held.clear();
    }
    /// A key event while recording: modifiers accumulate; Escape cancels; any other key ends the
    /// recording with the held modifiers plus the key. `mods` are names from `MODIFIERS`.
    pub fn press(&mut self, key: &str, mods: &[&str]) {
        let Some(i) = self.recording else { return };
        if key == "escape" && mods.is_empty() {
            self.recording = None;
            self.held.clear();
            return;
        }
        let names: Vec<String> = MODIFIERS.iter().filter(|n| mods.contains(n)).map(|n| n.to_string()).collect();
        let is_modifier = MODIFIERS.contains(&key) || matches!(key, "control" | "platform" | "function" | "shift" | "alt");
        if is_modifier || key.is_empty() {
            self.held = names;
            return;
        }
        let mut spec = names;
        spec.push(key.to_lowercase());
        if let Some(slot) = self.keys.get_mut(i) {
            *slot = spec.join("-");
        }
        if let Some(name) = shortcut_names().nth(i) {
            persist(&format!("shortcuts.{name}"), self.keys.get(i).map(String::as_str).unwrap_or(""));
        }
        self.recording = None;
        self.held.clear();
    }
    /// Whether action `i` holds its default keys (T3 Code offers "Reset to default" only on a changed binding).
    pub fn is_default(&self, i: usize) -> bool {
        self.keys.get(i) == Self::fixture().keys.get(i)
    }
    /// Action `i` back to its default keys, and its saved keys cleared.
    pub fn reset_one(&mut self, i: usize) {
        let Some(default) = Self::fixture().keys.get(i).cloned() else { return };
        if let Some(slot) = self.keys.get_mut(i) {
            *slot = default;
        }
        if let Some(name) = shortcut_names().nth(i) {
            persist(&format!("shortcuts.{name}"), "");
        }
        if self.recording == Some(i) {
            self.recording = None;
            self.held.clear();
        }
    }
    pub fn reset(&mut self) {
        *self = Self::fixture();
        for name in shortcut_names() {
            persist(&format!("shortcuts.{name}"), "");
        }
    }
}

thread_local! {
    /// The views that drew a settings page since [`redraw`] last reached them.
    static DRAWN_IN: std::cell::RefCell<Vec<gpui::EntityId>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Notes the view drawing a settings page, so [`redraw`] reaches it. Called while the page draws.
pub fn watch(window: &Window) {
    let v = window.current_view();
    DRAWN_IN.with(|d| {
        let mut d = d.borrow_mut();
        if !d.contains(&v) {
            d.push(v);
        }
    });
}

/// Draws the settings pages again after a change only they show (a fold, a form, a field's error): it notifies the
/// views that drew one, so the open chat and every other cached view keep their frame (a window refresh drops them
/// all). A view notes itself again as it draws; with none noted yet, every window draws.
pub fn redraw(cx: &mut App) {
    let views = DRAWN_IN.with(|d| std::mem::take(&mut *d.borrow_mut()));
    if views.is_empty() {
        return cx.refresh_windows();
    }
    for v in views {
        cx.notify(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_a_shortcut_takes_the_modifiers_then_the_key() {
        use crate::pages::home::platform::caps_on;
        let mut r = Recorder::fixture();
        let search = 2;
        r.start(search);
        r.press("shift", &["cmd", "shift"]);
        assert_eq!(r.held, vec!["cmd".to_string(), "shift".into()], "held modifiers show while recording");
        r.press("f", &["cmd", "shift"]);
        assert_eq!(r.recording, None);
        assert_eq!(r.keys[search], "cmd-shift-f");
        assert_eq!(caps_on(&r.keys[search], false), vec![SharedString::from("Ctrl"), "Shift".into(), "F".into()], "Ctrl words on Windows");
        assert_eq!(caps_on(&r.keys[search], true), vec![SharedString::from("\u{2318}"), "\u{21e7}".into(), "F".into()], "glyphs on macOS");
        r.start(0);
        r.press("escape", &[]);
        assert_eq!(r.recording, None, "Escape cancels");
        assert_eq!(r.keys[0], "cmd-n", "and keeps the old keys");
        r.reset();
        assert_eq!(r, Recorder::fixture());
    }

    #[test]
    fn a_saved_key_runs_its_action_and_the_default_no_longer_does() {
        let mut r = Recorder::fixture();
        assert_eq!(r.action_for("cmd-n", true), Some("New chat"));
        assert_eq!(r.action_for("ctrl-n", false), Some("New chat"), "Ctrl is the secondary key off macOS");
        assert_eq!(r.action_for("ctrl-n", true), None, "and not on a Mac");
        r.restore(|k| (k == "shortcuts.New chat").then(|| "cmd-shift-n".to_string()));
        assert_eq!(r.action_for("cmd-shift-n", true), Some("New chat"));
        assert_eq!(r.action_for("cmd-n", true), None, "the old key is free");
        assert_eq!(r.action_for("cmd-,", true), Some("Settings"), "the others keep theirs");
    }

    /// Every listed shortcut is one the app runs (`foundations::run_shortcut` or the sidebar's row step): the page never
    /// lists a key that does nothing.
    #[test]
    fn every_listed_shortcut_has_an_action() {
        for name in shortcut_names() {
            assert!(crate::pages::foundations::SHORTCUT_ACTIONS.contains(&name), "{name} is listed but nothing runs it");
        }
    }

    #[test]
    fn saving_an_edited_mark_keeps_its_object_body() {
        use nova_kit::marks::body;
        let mut ui = Ui::fixture();
        let slug = "body-keeper-1215";
        let loaded = body::load("lines,3,-45,712150,1|body=rocket").unwrap();
        ui.set_mark(slug, loaded);
        // Contract change (Pilot shapes; was bm3's bot pair, design + swatch * 9): the saved seed carries the look,
        // (shape + 1) * 72 + swatch * 9, the seed's shape in the colour pick's swatch (712150 draws the burst, 10 * 72 +
        // 9); the body follows onto it.
        assert_eq!(body::stored(&ui.mark_of(slug)), "lines,3,-45,729,1|body=rocket", "the load's save keeps the body");
        let edited = MarkSpec::from_stored("lines,5,-30,712151,2").unwrap();
        ui.set_mark(slug, edited);
        assert_eq!(body::stored(&ui.mark_of(slug)), "lines,5,-30,738,2|body=rocket", "an edit's save keeps the body");
        body::clear(&loaded);
        body::clear(&edited);
        body::clear(&ui.mark_of(slug));
    }

    fn worn_id(ui: &Ui, slug: &str) -> Option<String> {
        nova_kit::marks::body::worn(&ui.mark_of(slug)).map(|b| b.id.clone())
    }

    #[test]
    fn picking_a_body_then_bars_takes_it_off() {
        use nova_kit::marks::body;
        let mut ui = Ui::fixture();
        let slug = "body-pick-1215";
        ui.set_mark(slug, MarkSpec::from_stored("lines,3,-45,712160,1").unwrap());
        ui.set_body(slug, body::gallery("rocket").map(|b| (b, "rocket".into())));
        assert_eq!(worn_id(&ui, slug).as_deref(), Some("rocket"));
        // Contract change (Pilot shapes; was bm3's bot pair): the saved seed carries the look (712160 draws the star,
        // 11 * 72 + 9).
        assert_eq!(body::stored(&ui.mark_of(slug)), "lines,3,-45,801,1|body=rocket", "what the save writes");
        ui.set_body(slug, None);
        assert_eq!(worn_id(&ui, slug), None, "Bars takes the body off");
        // The bare-face pick is still a pick (edition 3): the save pins it so the brand default does not come back.
        assert_eq!(body::stored(&ui.mark_of(slug)), "lines,3,-45,801,1|body=none", "and the save pins the bare pick");
        body::clear(&ui.mark_of(slug));
    }

    #[test]
    fn a_body_moves_with_an_edited_mark_and_never_reaches_another_pilot() {
        use nova_kit::marks::body;
        let mut ui = Ui::fixture();
        let (a, b) = ("body-a-1215", "body-b-1215");
        // B's mark differs from A's only in its designed look: the stored form cannot tell them apart.
        let base = MarkSpec::from_stored("lines,3,-45,712170,1").unwrap();
        ui.set_mark(a, MarkSpec { look: Some(0), ..base });
        ui.set_mark(b, MarkSpec { look: Some(1), ..base });
        ui.set_body(a, body::gallery("ghost").map(|g| (g, "ghost".into())));
        assert_eq!(worn_id(&ui, b), None, "picking on A never changes B");
        let old = ui.mark_of(a);
        ui.set_mark(a, old.colour(3));
        assert_eq!(worn_id(&ui, a).as_deref(), Some("ghost"), "the edited mark wears it");
        assert!(body::worn(&old).is_none(), "the old mark keeps no stale body");
        assert_eq!(worn_id(&ui, b), None);
        body::clear(&ui.mark_of(a));
    }

    #[test]
    fn an_imported_body_is_worn_saved_and_back_after_reopening() {
        use nova_kit::marks::body;
        let mut ui = Ui::fixture();
        let slug = "body-import-1215";
        ui.set_mark(slug, MarkSpec::from_stored("lines,3,-45,712180,1").unwrap());
        let e = ui.import_body(slug, r#"{"version":1,"id":"x","name":"X","body":{"path":"M20 20H80V80H20"},"eyes":{"x":50,"y":50,"spacing":16,"scale":1}}"#).expect_err("an open path is refused");
        assert!(!e.is_empty() && !e.contains('\n'), "one line: {e}");
        assert_eq!(worn_id(&ui, slug), None, "a refused definition changes nothing");
        ui.import_body(slug, body::GALLERY[7].1).expect("the ghost's own definition");
        assert_eq!(worn_id(&ui, slug).as_deref(), Some("ghost"));
        // Reopen: the registry forgets, then the saved value (what `set_body` persists) is read back as launch reads it.
        let saved = body::stored(&ui.mark_of(slug));
        body::clear(&ui.mark_of(slug));
        let m = body::load(&saved).unwrap();
        assert_eq!(body::worn(&m).map(|b| b.id.clone()).as_deref(), Some("ghost"), "the body survives save and reopen");
        assert_eq!(body::stored(&m), saved);
        body::clear(&m);
    }

    #[test]
    fn the_look_keeps_its_tiles_in_place_when_one_is_picked() {
        let mut ui = Ui::fixture();
        let before = ui.look("researcher");
        assert_eq!(before.len(), 4);
        ui.set_mark("researcher", before[2]);
        let after = ui.look("researcher");
        // The saved seed carries the drawn look, so a picked tile lands at slot 0 normalized; what matters is the
        // look it draws and that the other tiles never move.
        let pair = |m: &MarkSpec| {
            (nova_kit::marks::shape_of(m), m.colour.and_then(nova_kit::marks::swatch_of_colour).unwrap_or_else(|| nova_kit::marks::pair_of(m).1))
        };
        let bare = |v: &[MarkSpec]| v.iter().map(|m| MarkSpec { colour: None, ..*m }).collect::<Vec<_>>();
        assert_eq!(bare(&after[1..]), bare(&before[1..]), "no tile moved");
        assert_eq!(pair(&after[0]), pair(&before[2]), "slot 0 is the picked mark");
        // A mark from the editor that is not among them takes the first slot only.
        let editor = MarkSpec::from_seed(42);
        ui.set_mark("researcher", editor);
        let again = ui.look("researcher");
        assert_eq!(pair(&again[0]), pair(&editor));
        assert_eq!(bare(&again[1..]), bare(&after[1..]));
    }
}
