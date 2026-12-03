//! The first run as steps: one glass panel on the homepage's sky, one step at a time, each with only its own controls
//! and one action. Eight steps: sign in to a provider; your name; your first Pilot's name; its look and colour; its
//! model and the access that model's provider offers; the folder it works in; what it can use on this computer (the
//! macOS permissions and the person's own Chrome, each one press, all of it skippable); and a last look before the app.
//! Every step arrives with its answer filled, so each is one click, and every answer lives on a Settings page afterwards.
//! This is the steps' model; [`view`] draws them. The providers come from the back end (`Api::first_run`). The run is anchored on the setup
//! guide's direct thread, which routes the focused view; nothing is written to that thread.

/// One provider the sign-in step offers (the back end's `FoundProvider`, field for field).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The provider id (`claude`, `codex`).
    pub provider: String,
    /// Its name as the app shows it.
    pub name: String,
    /// Set up: Nova holds an account for it. It arrives picked.
    pub found: bool,
    pub signed_in: bool,
    /// The plan of its account, when one is known.
    pub plan: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    SignIn,
    You,
    Pilot,
    Look,
    Model,
    Folder,
    Computer,
    Ready,
}

impl Step {
    pub const ALL: [Step; 8] = [Step::SignIn, Step::You, Step::Pilot, Step::Look, Step::Model, Step::Folder, Step::Computer, Step::Ready];

    /// The Settings pages that hold this step's answers afterwards.
    pub fn settings(self) -> &'static [&'static str] {
        match self {
            Step::SignIn => &["providers"],
            Step::You => &["account"],
            Step::Pilot | Step::Look => &["pilots"],
            Step::Model => &["threads", "access"],
            Step::Folder => &["workspaces"],
            Step::Computer => &["tools"],
            Step::Ready => &[RUN_AGAIN],
        }
    }

    /// The step's question, over its controls.
    pub fn heading(self) -> &'static str {
        match self {
            Step::SignIn => "Sign in to your AI",
            Step::You => "What's your name?",
            Step::Pilot => "Name your first Pilot",
            Step::Look => "Pick its look",
            Step::Model => "Model and access",
            Step::Folder => "Where it works",
            Step::Computer => "What it can use",
            Step::Ready => "You're all set",
        }
    }

    /// The one short line under the question, only where it changes what the person does.
    pub fn line(self) -> Option<&'static str> {
        match self {
            Step::SignIn => Some("Use a plan you already pay for."),
            Step::Model => Some(CHOSEN_ONCE),
            _ => None,
        }
    }

    /// The step's one action: Continue, and on the last step the way into the app.
    pub fn action(self) -> &'static str {
        if self == Step::Ready { "Get to work" } else { "Continue" }
    }

    pub fn key(self) -> &'static str {
        match self {
            Step::SignIn => "sign_in",
            Step::You => "you",
            Step::Pilot => "pilot",
            Step::Look => "look",
            Step::Model => "model",
            Step::Folder => "folder",
            Step::Computer => "computer",
            Step::Ready => "ready",
        }
    }

    /// A saved step by its key. A run saved on the one Pilot form it had before resumes on the Pilot's name.
    pub fn parse(s: &str) -> Option<Step> {
        if s == "make" {
            return Some(Step::Pilot);
        }
        Step::ALL.into_iter().find(|x| x.key() == s)
    }
}

/// Where "Run setup again" lives.
pub const RUN_AGAIN: &str = "general";

/// The run's answers so far. Back keeps every one of them; only a new answer replaces one.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub providers: Vec<Found>,
    /// The providers signed in on the first step, in the offer's order.
    pub picked: Vec<String>,
    /// The provider the first Pilot runs on: the first picked.
    pub default: Option<String>,
    /// The person's own name, saved to the profile when the step is left.
    pub name: Option<String>,
    /// The first Pilot: a [`JOBS`] key or [`OWN`].
    pub job: Option<String>,
    /// The first Pilot's name.
    pub pilot: Option<String>,
    /// Its look: an index into the kit's bot designs.
    pub look: Option<usize>,
    /// Its colour: a palette index from the offered colours.
    pub colour: Option<usize>,
    /// How much it does without asking: a [`MODES`] key, the core's mode word.
    pub mode: Option<String>,
    /// The model it runs on, by the registry id; none keeps the provider's own default.
    pub model: Option<String>,
    /// The folder it works in when one other than the default was chosen; none is the default folder.
    pub folder: Option<String>,
    /// The step on screen; `None` once the run ended (finished or Skip setup).
    pub at: Option<Step>,
}

impl Run {
    /// A run from what the back end holds: the providers set up here arrive picked.
    pub fn new(providers: Vec<Found>) -> Self {
        let picked: Vec<String> = providers.iter().filter(|p| p.found).map(|p| p.provider.clone()).collect();
        let default = picked.first().cloned();
        // Every step arrives answered, so its action is never greyed out: our first Pilot with its name, the access new
        // Pilots start on, and the default folder.
        let mut run = Run { providers, picked, default, name: None, job: None, pilot: None, look: None, colour: None, mode: Some(super::pilot_form::starting_mode(None).into()), model: None, folder: None, at: Some(Step::SignIn) };
        run.pick_job(JOBS[0].0);
        run
    }

    /// The model picked in the agent-first picker: its agent runs the Pilot, on that model (the agent's own default
    /// is no model of its own).
    pub fn pick_model(&mut self, agent: String, model: String) {
        self.model = (model != DEFAULT_MODEL).then_some(model);
        self.default = Some(agent);
    }

    /// "Step 2 of 5" for the step on screen.
    pub fn count(&self) -> Option<String> {
        let i = self.index()?;
        Some(format!("Step {} of {}", i + 1, Step::ALL.len()))
    }

    /// The step on screen's place in [`Step::ALL`].
    pub fn index(&self) -> Option<usize> {
        let at = self.at?;
        Step::ALL.iter().position(|s| *s == at)
    }

    pub fn toggle(&mut self, provider: &str) {
        match self.picked.iter().position(|p| p == provider) {
            Some(i) => {
                self.picked.remove(i);
            }
            None => {
                self.picked.push(provider.to_string());
                self.sort_picked();
            }
        }
        self.lead();
    }

    /// The providers signed in when the first step is left: they are the picks, and the first leads.
    pub fn signed(&mut self, ids: Vec<String>) {
        self.picked = ids;
        self.sort_picked();
        self.lead();
    }

    fn sort_picked(&mut self) {
        let order: Vec<&str> = self.providers.iter().map(|p| p.provider.as_str()).collect();
        nova_data::sequence_core::sort::by_key(&mut self.picked, |p| order.iter().position(|o| o == p));
    }

    /// The default stays while it is still picked; otherwise the first pick leads and its model is its own default.
    fn lead(&mut self) {
        if self.default.as_ref().is_some_and(|d| self.picked.contains(d)) {
            return;
        }
        self.default = self.picked.first().cloned();
        self.model = None;
    }

    /// Whether Next is live: the step has an answer.
    pub fn answered(&self) -> bool {
        match self.at {
            Some(Step::SignIn | Step::Folder | Step::Computer | Step::Ready) => true,
            Some(Step::You) => self.name.as_deref().is_some_and(|n| !n.trim().is_empty()),
            Some(Step::Pilot) => self.pilot.as_deref().is_some_and(|n| !n.trim().is_empty()),
            Some(Step::Look) => self.look.is_some() && self.colour.is_some(),
            Some(Step::Model) => self.mode.is_some(),
            None => false,
        }
    }

    /// Next: the step after this one; on the last, its action ends the run.
    pub fn next(&mut self) {
        let Some(at) = self.at else { return };
        self.at = Step::ALL.into_iter().find(|s| *s > at);
    }

    /// Whether the action on the step on screen ends the run.
    pub fn next_is_end(&self) -> bool {
        self.at.is_some_and(|at| !Step::ALL.iter().any(|s| *s > at))
    }

    /// The step before the one on screen.
    pub fn previous(&self) -> Option<Step> {
        let at = self.at?;
        Step::ALL.into_iter().rfind(|s| *s < at)
    }

    /// Back: the step before, with every answer kept.
    pub fn back(&mut self) {
        if let Some(to) = self.previous() {
            self.at = Some(to);
        }
    }

    /// Picks the first Pilot: a new pick starts from that Pilot's own name, look and colour; the same pick keeps
    /// what was changed.
    pub fn pick_job(&mut self, key: &str) {
        if self.job.as_deref() == Some(key) {
            return;
        }
        self.job = Some(key.to_string());
        let (name, look, colour) = start_look(key);
        (self.pilot, self.look, self.colour) = (Some(name), Some(look), Some(colour));
    }

    /// Skip setup: the run ends where it stands.
    pub fn skip_setup(&mut self) {
        self.at = None;
    }
}

/// A job's Pilot as it starts: its preset's name, and the shape and colour of its preset mark. A key that is none of
/// ours starts unnamed, in the first shape and the first offered colour.
fn start_look(key: &str) -> (String, usize, usize) {
    use nova_kit::marks::OFFERED_COLOURS;
    let Some(i) = JOBS.iter().position(|j| j.0 == key) else { return (String::new(), 0, OFFERED_COLOURS[0]) };
    let (design, colour) = job_looks()[i];
    (hire_preset(JOBS[i].2).unwrap_or_default(), design, colour)
}

/// The look each of our Pilots starts with, in [`JOBS`] order: its preset's own shape and the offered colour it wears,
/// unless one before it already wears that shape, then the first shape none wears yet, so no two of them look alike.
fn job_looks() -> [(usize, usize); 4] {
    use nova_kit::marks::{shape_of, wearing, Shape, OFFERED_COLOURS};
    let marks = nova_kit::marks::spec::presets();
    let mut used = vec![];
    JOBS.map(|(_, _, preset)| {
        let spec = hire_preset(preset).and_then(|n| marks.iter().find(|p| p.name == n).map(|p| p.spec));
        let (shape, colour) = spec.map_or((0, OFFERED_COLOURS[0]), |spec| (shape_of(&spec).index(), wearing(&spec)));
        let shape = if used.contains(&shape) { (0..Shape::ALL.len()).find(|d| !used.contains(d)).unwrap_or(shape) } else { shape };
        used.push(shape);
        (shape, colour)
    })
}

/// The mark the run's Pilot wears: its shape, carried in the seed as New Pilot's is, in its colour
/// (`settings::marks::draw_mark` paints it).
pub fn look_spec(run: &Run) -> nova_kit::marks::MarkSpec {
    look_in(run.look.unwrap_or(0), run.colour.unwrap_or(nova_kit::marks::OFFERED_COLOURS[0]))
}

/// Shape `look` in colour `colour`, as a mark.
pub fn look_in(look: usize, colour: usize) -> nova_kit::marks::MarkSpec {
    use nova_kit::marks::{seed_with, swatch_of_colour, MarkSpec, Shape};
    MarkSpec::from_seed(seed_with(Shape::ALL[look % Shape::ALL.len()], swatch_of_colour(colour).unwrap_or(0))).colour(colour)
}

/// Where the run's answers, its thread and its guide's id are kept.
const RUN_KEY: &str = "first_run.run";
const THREAD_KEY: &str = "first_run.thread";
const MATE_KEY: &str = "first_run.mate";
// product-copy: begin. The setup guide's own name (amendment 4), not sample content; the neutral-sample scan
// (fixtures::tests) skips this block only.
pub const NOVA: &str = "Nova";
pub const NO_THREAD: &str = "Nova has no thread.";
/// The Pilots of ours a run offers: (key, the first work it takes, the core's hire preset). One per hire preset the
/// core ships (`pilots::presets`), each true to that preset's job.
pub const JOBS: [(&str, &str, &str); 4] = [
    ("code", "Fixes a bug and proves it", "shipper"),
    ("research", "Watches pages for changes", "scout"),
    ("checks", "Reviews changes before you merge", "reviewer"),
    ("room", "Splits a launch into tasks", "lead"),
];
/// How much Pilots do without asking (the site's three, T3 Code's runtime modes): (the core's mode word, its name,
/// its icon, what it means).
pub const MODES: [(&str, &str, &str, &str); 3] = [
    ("skip", "Full access", "zap", "Runs everything and tells you after."),
    ("auto", "Auto", "shield-check", nova_data::sequence_core::approval::AUTO_ASKS),
    ("edits", "Accept edits", "pencil", "Edits go through. Commands wait for you."),
];
// product-copy: end

/// The access step's line: the choice is made once and every new thing keeps it.
pub const CHOSEN_ONCE: &str = "Chosen once, and everything made after keeps it.";

/// A job by key.
pub fn job(key: &str) -> Option<(&'static str, &'static str, &'static str)> {
    JOBS.into_iter().find(|j| j.0 == key)
}

/// The picked mode.
pub fn mode(run: &Run) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    MODES.into_iter().find(|m| Some(m.0) == run.mode.as_deref())
}

/// The access choices a provider offers, in [`MODES`] order: those among `listed`, its own mode words as
/// `agent_modes` lists them; all three when it lists none of them.
pub fn modes_offered(listed: &[String]) -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    let offered: Vec<_> = MODES.into_iter().filter(|m| listed.iter().any(|l| l == m.0)).collect();
    if offered.is_empty() { MODES.to_vec() } else { offered }
}

/// The access kept on a provider that offers `offered`: the one on while it is offered, else Full access, else its
/// first.
pub fn mode_kept(mode: Option<&str>, offered: &[(&'static str, &'static str, &'static str, &'static str)]) -> &'static str {
    let has = |k: &str| offered.iter().find(|m| m.0 == k).map(|m| m.0);
    mode.and_then(has).or_else(|| has(MODES[0].0)).or_else(|| offered.first().map(|m| m.0)).unwrap_or(MODES[0].0)
}

thread_local! {
    /// Each provider's own access modes, read once from the back end.
    static PROVIDER_MODES: std::cell::RefCell<std::collections::HashMap<String, Vec<String>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// The access choices `provider` offers: its own modes as the back end lists them (`agent_modes`), read once.
pub fn provider_modes(provider: &str, cx: &gpui::App) -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    let listed = PROVIDER_MODES.with(|m| m.borrow().get(provider).cloned()).unwrap_or_else(|| {
        let listed = nova_data::api(cx).and_then(|api| nova_data::seq_shell::rt::block_on(api.agent_modes(provider.to_string())).ok()).unwrap_or_default();
        PROVIDER_MODES.with(|m| m.borrow_mut().insert(provider.to_string(), listed.clone()));
        listed
    });
    modes_offered(&listed)
}

/// A hire preset's Pilot name (`pilots::presets`, by id).
pub fn hire_preset(id: &str) -> Option<String> {
    nova_data::sequence_core::pilots::presets().into_iter().find(|p| p.id == id).map(|p| p.name)
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Saved {
    picked: Vec<String>,
    default: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    job: Option<String>,
    #[serde(default)]
    pilot: Option<String>,
    #[serde(default)]
    look: Option<usize>,
    #[serde(default)]
    colour: Option<usize>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    folder: Option<String>,
    at: Option<String>,
}

/// The run of the store: its answers (kv) over the providers offered now; a fresh run when none is kept.
pub fn load(s: &nova_data::sequence_core::Store, providers: Vec<Found>) -> Run {
    let mut run = Run::new(providers);
    // The access New Pilot starts on too: what was already chosen for new Pilots.
    run.mode = Some(super::pilot_form::starting_mode(s.pilot_defaults().ok().as_ref()).into());
    if let Some(v) = s.kv(RUN_KEY).ok().flatten().and_then(|v| serde_json::from_str::<Saved>(&v).ok()) {
        (run.picked, run.default, run.name, run.job, run.folder) = (v.picked, v.default, v.name, v.job, v.folder);
        (run.pilot, run.look, run.colour, run.mode, run.model) = (v.pilot, v.look, v.colour, v.mode, v.model);
        run.at = v.at.as_deref().and_then(Step::parse);
    }
    run
}

/// Whether the saved run still has a step to show, as [`load`] reads it (no saved run is a run at its first step).
/// The gates a frame asks use this: they hold the store, and [`providers`] reads the store too (the window hung for
/// good on that second lock).
fn live(s: &nova_data::sequence_core::Store) -> bool {
    match s.kv(RUN_KEY).ok().flatten().and_then(|v| serde_json::from_str::<Saved>(&v).ok()) {
        Some(v) => v.at.as_deref().and_then(Step::parse).is_some(),
        None => true,
    }
}

/// The saved run as it stands. The providers are read before the store is locked: reading them locks it too.
fn current(cx: &gpui::App) -> Option<Run> {
    let api = nova_data::api(cx)?;
    let found = providers(cx);
    let s = api.store.lock().ok()?;
    Some(load(&s, found))
}

pub fn save(s: &nova_data::sequence_core::Store, run: &Run) -> Result<(), String> {
    let v = Saved {
        picked: run.picked.clone(),
        default: run.default.clone(),
        name: run.name.clone(),
        job: run.job.clone(),
        pilot: run.pilot.clone(),
        look: run.look,
        colour: run.colour,
        mode: run.mode.clone(),
        model: run.model.clone(),
        folder: run.folder.clone(),
        at: run.at.map(|a| a.key().into()),
    };
    s.set_kv(RUN_KEY, &serde_json::to_string(&v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// A folder's last name, as its row names it.
pub fn folder_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map_or(path.to_string(), |n| n.to_string_lossy().into_owned())
}

/// The person's name, saved where the profile keeps it: the kit's person and the app's `me.name`, the same two the
/// sidebar's own rename writes (`nova_shell::on_rename`).
pub fn save_my_name(name: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    nova_kit::platform::set_me(Some(name));
    super::settings::set("me.name", name);
}

/// The first launch's run: opens it when it is due and names Nova, the thread's Pilot, to route to; `None` once done.
pub fn launch(api: &nova_data::Api, providers: Vec<Found>) -> Result<Option<String>, String> {
    if !due(api) {
        // A run that ended before Nova was let go: the setup guide is not a Pilot to keep.
        retire_nova(api);
        return Ok(None);
    }
    open(api, providers).map(|(mate, _)| Some(mate))
}

/// The setup guide's Pilot id while the run keeps it: the Pilot the run made, still named [`NOVA`] (one the person made
/// with that name is theirs).
pub fn guide(api: &nova_data::Api) -> Option<String> {
    let made = api.store.lock().ok().and_then(|s| s.kv(MATE_KEY).ok().flatten()).filter(|id| !id.is_empty())?;
    api.teammates_list(None).is_ok_and(|l| l.iter().any(|t| t.id == made && t.name == NOVA && t.device.is_none())).then_some(made)
}

/// Lets the setup guide go once the run is over. Only the Pilot the run made is removed (`MATE_KEY`, still named
/// [`NOVA`]); one the person made with that name is theirs.
pub fn retire_nova(api: &nova_data::Api) -> bool {
    guide(api).is_some_and(|id| api.teammate_remove(id).unwrap_or(false))
}

/// Opens the run: the setup guide (made once) and its direct thread, the route the focused steps draw on. Returns
/// the guide's id and the thread.
pub fn open(api: &nova_data::Api, providers: Vec<Found>) -> Result<(String, i64), String> {
    use nova_data::sequence_core::teammates::Draft;
    // The guide runs on a provider the person added; nothing added yet: Claude, as before.
    let added: Vec<String> = api.accounts_list().unwrap_or_default().into_iter().filter(|p| !p.accounts.is_empty()).map(|p| p.provider).collect();
    let start = crate::chat::real::new_thread_model(api).map_or_else(|| "claude".to_string(), |(a, _)| a);
    let mate = match api.teammates_list(None).map_err(|e| e.to_string())?.into_iter().find(|t| t.name == NOVA && t.device.is_none()) {
        Some(m) if !added.is_empty() && !added.contains(&m.agent) => {
            let draft = Draft { name: m.name.clone(), role: m.role.clone(), color: m.color.clone(), head: m.head, agent: start, model: None, effort: None, routing: m.routing.clone(), tools: m.tools.clone() };
            api.teammate_save(draft, Some(m.id.clone()), None).map_err(|e| e.to_string())?
        }
        Some(m) => m,
        None => api.teammate_save(Draft { name: NOVA.into(), agent: start, ..Default::default() }, None, None).map_err(|e| e.to_string())?,
    };
    let id = api.teammate_dm(mate.id.clone(), None).map_err(|e| e.to_string())?["thread_id"].as_i64().ok_or(NO_THREAD)?;
    let s = api.store.lock().map_err(|_| "The store is busy.".to_string())?;
    s.set_kv(THREAD_KEY, &id.to_string()).map_err(|e| e.to_string())?;
    s.set_kv(MATE_KEY, &mate.id).map_err(|e| e.to_string())?;
    // A run starts where none is saved: the first open, and again after "Run setup again" cleared it.
    if s.kv(RUN_KEY).ok().flatten().is_none() {
        save(&s, &load(&s, providers))?;
    }
    Ok((mate.id, id))
}

/// The run's thread, when one was opened.
pub fn thread(s: &nova_data::sequence_core::Store) -> Option<i64> {
    s.kv(THREAD_KEY).ok().flatten().and_then(|v| v.parse().ok())
}

/// True while the first run is live on `thread_id` (not finished or skipped).
pub fn active_on_thread(thread_id: Option<i64>, cx: &gpui::App) -> bool {
    let Some(tid) = thread_id else { return false };
    let Some(api) = nova_data::api(cx) else { return false };
    let Ok(s) = api.store.lock() else { return false };
    thread(&s) == Some(tid) && live(&s)
}

/// True on the setup guide's chat once the guide is let go ([`retire_nova`]): a real chat from then on.
pub fn retired_on_thread(thread_id: Option<i64>, cx: &gpui::App) -> bool {
    let Some(tid) = thread_id else { return false };
    let Some(api) = nova_data::api(cx) else { return false };
    let ended = api.store.lock().is_ok_and(|s| thread(&s) == Some(tid) && !live(&s));
    ended && guide(&api).is_none()
}

/// The run's thread when `route` is the guide's live direct thread: the steps draw there without the sidebar.
pub fn active_for_route(route: &nova_shell::Route, cx: &gpui::App) -> Option<i64> {
    let nova_shell::Route::Dm(mate_id) = route else { return None };
    let api = nova_data::api(cx)?;
    let s = api.store.lock().ok()?;
    let saved_mate = s.kv(MATE_KEY).ok().flatten()?;
    if saved_mate != mate_id.as_ref() {
        return None;
    }
    let tid = thread(&s)?;
    live(&s).then_some(tid)
}

/// The providers offered when a test or scene stages its own; otherwise the back end's ([`providers`]).
pub struct Staged(pub Vec<Found>);
impl gpui::Global for Staged {}

impl From<nova_data::seq_shell::first_run::FoundProvider> for Found {
    fn from(p: nova_data::seq_shell::first_run::FoundProvider) -> Self {
        Found { provider: p.provider, name: p.name, found: p.found, signed_in: p.signed_in, plan: p.plan }
    }
}

/// What the run reads of the back end: the providers and the accounts. Each read opens the accounts database, and a
/// frame asks a dozen times, so a press waited on them. They are read once and kept until a sign-in is under way (its
/// steps change the accounts), it ends, or [`forget`] drops them.
struct Held {
    providers: Vec<Found>,
    accounts: Vec<nova_data::sequence_core::accounts::ProviderAccounts>,
    /// A sign-in was running when this was read: it is read again each frame until none is.
    flowing: bool,
    /// The workspace the run is in, and the mode every new chat starts in now: the preview draws them.
    workspace: Option<String>,
    mode: Option<String>,
}

thread_local! {
    static HELD: std::cell::RefCell<Option<std::rc::Rc<Held>>> = const { std::cell::RefCell::new(None) };
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether a sign-in for any of `kinds` has steps still to come.
fn flowing(kinds: &[Found], cx: &gpui::App) -> bool {
    use crate::pages::settings::{clis, providers as prov};
    kinds.iter().any(|p| prov::connect_running(&p.provider, cx) || prov::code_login_active(&p.provider, cx) || clis::signing_now(&p.provider, cx))
}

fn held(cx: &gpui::App) -> Option<std::rc::Rc<Held>> {
    let api = nova_data::api(cx)?;
    if let Some(h) = HELD.with(|h| h.borrow().clone()) {
        if !h.flowing && !flowing(&h.providers, cx) {
            return Some(h);
        }
    }
    READS.with(|r| r.set(r.get() + 1));
    let providers: Vec<Found> = api.first_run().ok().map(|f| f.providers.into_iter().map(Found::from).collect()).unwrap_or_default();
    let flowing = flowing(&providers, cx);
    // The workspace and the starting mode do not change while a sign-in flows: read once and kept across its re-reads.
    let kept = HELD.with(|h| h.borrow().as_ref().map(|h| (h.workspace.clone(), h.mode.clone())));
    let (workspace, mode) = kept.unwrap_or_else(|| {
        let list = api.workspaces_list(None).unwrap_or_default();
        let workspace = super::workspace::shown(&list, super::workspace::current_in(&api).as_deref()).and_then(|i| list.get(i)).map(|w| w.name.clone());
        let mode = serde_json::to_value(crate::pages::settings::real::agent_settings(&api).permission).ok().and_then(|v| v.as_str().map(String::from));
        (workspace, mode)
    });
    let h = std::rc::Rc::new(Held { providers, accounts: api.accounts_list().unwrap_or_default(), flowing, workspace, mode });
    HELD.with(|k| *k.borrow_mut() = Some(h.clone()));
    Some(h)
}

/// What the run holds as it is, read only when nothing is held: the preview's workspace and mode never start a re-read.
fn kept(cx: &gpui::App) -> Option<std::rc::Rc<Held>> {
    HELD.with(|h| h.borrow().clone()).or_else(|| held(cx))
}

/// Drops what the run kept of the back end: the next draw reads it again.
pub fn forget() {
    HELD.with(|h| *h.borrow_mut() = None);
}

/// How many times the run has read the back end (the interaction budget counts them).
pub fn reads() -> usize {
    READS.with(|r| r.get())
}

/// The providers the sign-in step offers: `Api::first_run`, the set-up ones first. Nothing is scanned for it.
pub fn providers(cx: &gpui::App) -> Vec<Found> {
    if let Some(s) = cx.try_global::<Staged>() {
        return s.0.clone();
    }
    held(cx).map(|h| h.providers.clone()).unwrap_or_default()
}

/// The workspace the run is in, read once with the rest of [`Held`].
pub fn workspace_name(cx: &gpui::App) -> Option<String> {
    kept(cx).and_then(|h| h.workspace.clone())
}

/// The mode every new chat starts in until the run picks one: a [`MODES`] key, read once with [`Held`].
pub fn starting_mode(cx: &gpui::App) -> Option<String> {
    kept(cx).and_then(|h| h.mode.clone())
}

/// The accounts Nova holds, as Settings lists them.
pub fn accounts(cx: &gpui::App) -> Vec<nova_data::sequence_core::accounts::ProviderAccounts> {
    held(cx).map(|h| h.accounts.clone()).unwrap_or_default()
}

/// Shown once: the run is due on this data folder until it is finished or skipped.
pub fn due(api: &nova_data::Api) -> bool {
    api.first_run().is_ok_and(|f| !f.done)
}

/// The Pilot permission a run mode gives the first Pilot.
pub fn pilot_permission_for_mode(mode: &str) -> Option<&'static str> {
    match mode {
        "skip" => Some("full_autonomy"),
        "auto" => Some("act_then_tell"),
        "edits" => Some("ask_first"),
        _ => None,
    }
}

/// The run's end (the last step's action, or Skip setup): the first Pilot is hired as chosen, the first plan and model
/// become the default where Settings keeps it, the picked mode is the one every new chat starts in, a chosen folder is
/// where new threads open, and the run is not shown again. A hire that fails leaves the run open on its
/// step, so a taken name can be changed. The hired Pilot's id, to open its chat.
pub fn finish(api: &nova_data::Api, run: &Run) -> Result<Option<String>, String> {
    let hired = match &run.job {
        Some(_) => Some(hire(api, run)?),
        None => None,
    };
    if let Some(p) = &run.default {
        let model = run.model.clone().unwrap_or_else(|| DEFAULT_MODEL.into());
        crate::pages::settings::threads::save_model(api, Some((p.clone(), model)))?;
    }
    if let Some(m) = &run.mode {
        crate::pages::settings::real::set_mode(api, m)?;
    }
    if let Some(permission) = run.mode.as_deref().and_then(pilot_permission_for_mode) {
        if let Ok(mut defaults) = api.pilot_defaults_get() {
            defaults.permission = serde_json::from_value(serde_json::json!(permission)).ok();
            let _ = api.pilot_defaults_set(&defaults);
        }
        if let Some(id) = &hired {
            api.pilot_set(id, &serde_json::json!({ "permission": permission })).map_err(|e| e.to_string())?;
        }
    }
    // A new thread opens in the first project; with none chosen, in the default folder.
    if let Some(f) = &run.folder {
        let s = api.store.lock().map_err(|_| "The store is busy.".to_string())?;
        s.add_project(f, &folder_name(f), f).map_err(|e| e.to_string())?;
    }
    api.first_run_set_done(true).map_err(|e| e.to_string())?;
    // Nova anchored the run; it is not one of the person's Pilots.
    retire_nova(api);
    Ok(hired)
}

/// Hires the run's Pilot through Settings' own New Pilot path, from its preset, with the name, mark, provider and model
/// the run chose.
fn hire(api: &nova_data::Api, run: &Run) -> Result<String, String> {
    let presets = api.pilot_defaults_get().map(|d| d.presets).unwrap_or_default();
    let preset = run.job.as_deref().and_then(job).and_then(|j| presets.iter().find(|p| p.id == j.2));
    let name = run.pilot.clone().unwrap_or_default();
    let model = run.model.as_deref().filter(|m| *m != DEFAULT_MODEL);
    crate::pages::settings::real::hire_as(api, preset, &look_spec(run), &name, run.default.as_deref(), model, None).map_err(|e| format!("Could not make {}. {e}", if name.trim().is_empty() { "the Pilot" } else { name.trim() }))
}

/// A provider's own default model (the registry's `default` row: "Opus 5.5 (default)").
pub const DEFAULT_MODEL: &str = "default";

/// The models `provider` offers, as (registry id, the name a pill shows).
pub fn models(provider: &str) -> Vec<(String, String)> {
    let reg = nova_data::seq_shell::Api::list_models();
    reg.providers.iter().find(|p| p.id == provider).map(|p| p.models.iter().map(|m| (m.id.clone(), m.label.clone().unwrap_or_else(|| m.name.clone()))).collect()).unwrap_or_default()
}

/// "Run setup again": the run is due again and starts from its first step when it opens.
pub fn again(api: &nova_data::Api) -> Result<(), String> {
    api.first_run_set_done(false).map_err(|e| e.to_string())?;
    let s = api.store.lock().map_err(|_| "The store is busy.".to_string())?;
    s.delete_kv(RUN_KEY).map_err(|e| e.to_string())
}

/// Scene 014's computer: Claude Code found and signed in, Codex found but signed out, Cursor not found.
pub fn scene_providers() -> Vec<Found> {
    let f = |provider: &str, name: &str, found: bool, signed_in: bool, plan: Option<&str>| Found { provider: provider.into(), name: name.into(), found, signed_in, plan: plan.map(Into::into) };
    vec![
        f("claude", "Claude Code", true, true, Some("Max")),
        f("codex", "Codex", true, false, None),
        f("antigravity", "Antigravity", false, false, None),
        f("opencode", "OpenCode", true, false, None),
        f("cursor", "Cursor", false, false, None),
        f("grok", "Grok Build", false, false, None),
    ]
}

#[path = "first_run_view.rs"]
mod view;
pub use view::{ask_for_code, done_with_code, focused_view, focused_view_at};
#[cfg(any(test, feature = "catalog"))]
pub use view::{stage_opened, stage_other, Frame};
#[cfg(test)]
pub(crate) use view::asking_for_code;

#[cfg(test)]
mod tests {
    use super::*;

    /// Auto says one sentence wherever it is described, the core's, which its test keeps to what Auto asks before: the
    /// first run and a Pilot's access pills, New Pilot's modes, the model menu's access note and Add people's modes.
    /// They were four different lines, one of them wrong ("Does the work, then tells you what it did").
    #[test]
    fn every_place_that_describes_auto_says_the_one_sentence() {
        use nova_data::sequence_core::approval::{Mode, AUTO_ASKS};
        let first = MODES.iter().find(|m| m.0 == "auto").unwrap().3;
        let pilot = crate::pages::settings::describe::MODES.iter().find(|m| m.0 == "act_then_tell").unwrap().2;
        let menu = super::super::model_menu::access_note(&nova_data::seq_shell::agents::AUTO);
        let share = crate::chat::share::MODES.iter().find(|m| m.0 == Mode::Auto).unwrap().2;
        assert_eq!([first, pilot, menu, share], [AUTO_ASKS; 4]);
    }

    /// The access step says the choice is made once and carried to everything made after.
    #[test]
    fn the_access_step_says_it_is_chosen_once() {
        assert_eq!(Step::Model.line(), Some(CHOSEN_ONCE));
        assert!(CHOSEN_ONCE.contains("once") && CHOSEN_ONCE.matches('.').count() == 1, "{CHOSEN_ONCE}");
    }

    fn found(id: &str, found: bool, signed_in: bool) -> Found {
        let name = match id {
            "claude" => "Claude Code",
            "codex" => "Codex",
            "cursor" => "Cursor",
            "antigravity" => "Antigravity",
            "opencode" => "OpenCode",
            "grok" => "Grok Build",
            other => other,
        };
        Found { provider: id.into(), name: name.into(), found, signed_in, plan: None }
    }

    fn sample() -> Vec<Found> {
        vec![found("claude", true, true), found("codex", true, false), found("cursor", false, false)]
    }

    fn leak(s: String) -> &'static str {
        Box::leak(s.into_boxed_str())
    }

    /// Contract change: the Pilot is asked one thing at a time, so the run is eight steps in this order (a provider,
    /// your name, the Pilot's name, its look and colour, its model and access, its folder, what it can use on this
    /// computer, a last look), each reached by its one action, counted "Step n of 8". Onboarding lets people set up
    /// the tools they may want to use on their computer while they start, so the computer step comes where the run
    /// asks what the Pilot may use. Every action says Continue but
    /// the last, which says Get to work and ends the run.
    #[test]
    fn the_steps_come_in_order_and_the_last_action_ends_the_run() {
        assert_eq!(Step::ALL, [Step::SignIn, Step::You, Step::Pilot, Step::Look, Step::Model, Step::Folder, Step::Computer, Step::Ready]);
        let mut run = Run::new(sample());
        let mut seen = vec![];
        while let Some(at) = run.at {
            seen.push((at, run.count().unwrap(), run.next_is_end(), at.action()));
            run.next();
        }
        let n = Step::ALL.len();
        let want: Vec<(Step, String, bool, &str)> = Step::ALL.iter().enumerate().map(|(i, s)| (*s, format!("Step {} of 8", i + 1), i + 1 == n, if i + 1 == n { "Get to work" } else { "Continue" })).collect();
        assert_eq!(seen, want);
        assert_eq!(run.at, None, "the last action ends the run");
        assert_eq!(Step::parse("make"), Some(Step::Pilot), "a run saved on the one Pilot form resumes on the Pilot's name");
        for s in Step::ALL {
            assert_eq!(Step::parse(s.key()), Some(s), "{s:?} reads back by its key");
        }
    }

    /// Contract change: the panel's question names the step on screen (the top bar no longer repeats it as a title),
    /// no two steps ask the same, and none is called Plans.
    #[test]
    fn each_step_asks_its_own_question_and_none_is_plans() {
        let headings: Vec<&str> = Step::ALL.iter().map(|s| s.heading()).collect();
        assert_eq!(headings, ["Sign in to your AI", "What's your name?", "Name your first Pilot", "Pick its look", "Model and access", "Where it works", "What it can use", "You're all set"]);
        let unique: std::collections::BTreeSet<&str> = headings.iter().copied().collect();
        assert_eq!(unique.len(), headings.len(), "no two steps ask the same");
        assert!(headings.iter().all(|h| !h.contains("Plans")), "none is called Plans");
    }

    /// Short questions, one short subtitle at most (a single sentence), and an action of a few words.
    #[test]
    fn each_step_says_the_least_it_can() {
        let lines: Vec<&str> = Step::ALL.iter().filter_map(|s| s.line()).collect();
        assert!(lines.len() < Step::ALL.len(), "control: not every step has a subtitle");
        for s in Step::ALL {
            assert!(s.heading().split_whitespace().count() <= 5, "{s:?}: a short question");
            if let Some(l) = s.line() {
                assert!(l.split_whitespace().count() <= 8 && l.matches(['.', '!', '?']).count() == 1, "{s:?}: one short sentence: {l}");
            }
            assert!(s.action().split_whitespace().count() <= 3, "{s:?}: a short action");
        }
    }

    /// Each answer lives on a Settings page that exists (derived over every step and "Run setup again").
    #[test]
    fn every_first_run_step_names_where_it_lives_in_settings() {
        use crate::pages::settings::{parse, Sub, GROUPS};
        let nav: Vec<&str> = GROUPS.iter().flat_map(|(_, rows)| rows.iter().map(|r| r.0)).collect();
        for s in Step::ALL {
            assert!(!s.settings().is_empty(), "{s:?} names a page");
        }
        for slug in Step::ALL.iter().flat_map(|s| s.settings().iter().copied()).chain([RUN_AGAIN]) {
            assert!(nav.contains(&slug), "{slug} is a page in the Settings nav");
            assert!(slug == "general" || parse(slug).0 != Sub::General, "{slug} opens its own page");
        }
    }

    /// What is set up here arrives picked; leaving the sign-in step, the providers signed in are the picks, the first
    /// leads, and a lead that is no longer picked gives way with its model.
    #[test]
    fn the_signed_in_providers_are_the_picks_and_the_first_leads() {
        let mut run = Run::new(sample());
        assert_eq!(run.picked, ["claude", "codex"]);
        assert_eq!(run.default.as_deref(), Some("claude"));
        run.model = Some("sonnet".into());
        run.signed(vec!["cursor".into(), "codex".into()]);
        assert_eq!(run.picked, ["codex", "cursor"], "the offer's order");
        assert_eq!((run.default.as_deref(), run.model.as_deref()), (Some("codex"), None), "the first leads, on its own default model");
        run.model = Some("gpt".into());
        run.signed(vec!["cursor".into(), "codex".into()]);
        assert_eq!(run.model.as_deref(), Some("gpt"), "a lead still picked keeps its model");
        run.signed(vec![]);
        assert_eq!(run.default, None, "nothing signed in, nothing leads");
    }

    /// Every step arrives answered (our first Pilot with its name, the access new Pilots start on, the default folder),
    /// so each is one click; only a name the computer does not give is ever asked for.
    #[test]
    fn every_choice_arrives_with_its_first_option_on() {
        let mut run = Run::new(sample());
        let start = super::super::pilot_form::starting_mode(None);
        assert_eq!((run.job.as_deref(), run.mode.as_deref(), run.folder.as_deref()), (Some(JOBS[0].0), Some(start), None));
        assert_eq!(run.pilot, hire_preset(JOBS[0].2), "the first Pilot comes with its name");
        assert!(MODES.iter().any(|m| m.0 == start), "control: the starting access is one of the three");
        run.next();
        assert!(!run.answered(), "control: with no name, You waits for one");
        run.name = Some("Rin Okafor".into());
        while let Some(at) = run.at {
            assert!(run.answered(), "{at:?} is answered on arrival");
            run.next();
        }
    }

    /// Contract change (M2's Pilot shapes; was a bot design): our four Pilots start in four different shapes, each its
    /// preset's own where no Pilot before it wears that shape, in one of the offered colours.
    #[test]
    fn our_pilots_each_start_in_their_own_look() {
        let starts: Vec<(usize, usize)> = JOBS.iter().map(|j| { let s = start_look(j.0); (s.1, s.2) }).collect();
        let unique: std::collections::BTreeSet<usize> = starts.iter().map(|s| s.0).collect();
        assert_eq!(unique.len(), JOBS.len(), "no two alike: {starts:?}");
        assert!(starts.iter().all(|s| s.0 < nova_kit::marks::Shape::ALL.len() && super::super::pilot_form::palette().contains(&s.1)), "each a shape, in an offered colour: {starts:?}");
        let first = nova_kit::marks::spec::presets().into_iter().find(|p| Some(p.name.to_string()) == hire_preset(JOBS[0].2)).expect("control: the first preset has a mark");
        assert_eq!(starts[0].0, nova_kit::marks::shape_of(&first.spec).index(), "the first keeps its preset's own shape");
    }

    /// The look picked is the shape the Pilot draws: every shape in every offered colour reads back from its mark.
    #[test]
    fn every_shape_and_colour_reads_back_from_the_mark() {
        use nova_kit::marks::{shape_of, Shape};
        for (i, want) in Shape::ALL.into_iter().enumerate() {
            for &c in super::super::pilot_form::palette() {
                let spec = look_in(i, c);
                assert_eq!((shape_of(&spec), spec.colour), (want, Some(c)), "shape {i} in {c}");
                let kept = nova_kit::marks::MarkSpec { seed: spec.seed & 0xffff_ffff, ..spec };
                assert_eq!(shape_of(&kept), want, "shape {i} survives the 32 bits the core keeps");
            }
        }
    }

    /// The model is one select on the chat box's agent-first picker: its pick sets the agent and the model together,
    /// and the agent's own default is no model of its own.
    #[test]
    fn a_model_pick_sets_the_agent_and_its_model() {
        let mut run = Run::new(sample());
        run.pick_model("codex".into(), "gpt".into());
        assert_eq!((run.default.as_deref(), run.model.as_deref()), (Some("codex"), Some("gpt")));
        run.pick_model("claude".into(), DEFAULT_MODEL.into());
        assert_eq!((run.default.as_deref(), run.model.as_deref()), (Some("claude"), None));
    }

    /// A run walked to its last step with every answer given.
    fn answered() -> Run {
        let mut run = Run::new(sample());
        run.signed(vec!["claude".into()]);
        run.next();
        run.name = Some("Rin Okafor".into());
        assert!(run.answered(), "control: the name answers You");
        run.next();
        run.pilot = Some("Lookout".into());
        assert_eq!(run.at, Some(Step::Pilot), "control: the Pilot's name");
        run.next();
        (run.look, run.colour) = (Some(3), Some(6));
        run.next();
        (run.mode, run.model) = (Some("edits".into()), Some("sonnet".into()));
        assert_eq!(run.at, Some(Step::Model), "control: its model and access");
        run.next();
        run.folder = Some("/work/site".into());
        run.next();
        assert_eq!(run.at, Some(Step::Computer), "control: what it can use, answered as it arrives");
        run.next();
        assert_eq!(run.at, Some(Step::Ready), "control: walked to the last step");
        assert!(run.answered(), "control: and answered it");
        run
    }

    /// Back keeps the answers. Back from the last step to the first leaves every answer as it was; the action walks
    /// forward over them again.
    #[test]
    fn back_keeps_every_answer() {
        let full = answered();
        let mut run = full.clone();
        let mut at = vec![];
        while run.previous().is_some() {
            run.back();
            at.push(run.at.unwrap());
            assert_eq!(Run { at: full.at, ..run.clone() }, full, "Back to {:?} keeps every answer", run.at);
        }
        assert_eq!(at, [Step::Computer, Step::Folder, Step::Model, Step::Look, Step::Pilot, Step::You, Step::SignIn], "one step at a time");
        let before = run.clone();
        run.back();
        assert_eq!(run, before, "the first step has nothing behind it");
        // A blank answer is none.
        let mut half = Run::new(sample());
        half.next();
        assert!(!half.answered(), "You waits for a name");
        half.name = Some("  ".into());
        assert!(!half.answered(), "a blank name is none");
        // The same Pilot picked again keeps its changed name and look; another starts from its own.
        run.pick_job(JOBS[0].0);
        assert_eq!((run.pilot.as_deref(), run.look, run.colour), (Some("Lookout"), Some(3), Some(6)));
        run.pick_job("research");
        assert_eq!(run.pilot, hire_preset("scout"), "a new pick starts from its own name");
        run.pilot = Some(" ".into());
        run.at = Some(Step::Pilot);
        assert!(!run.answered(), "and the Pilot step waits for a name");
        run.at = Some(Step::Look);
        assert!(run.answered(), "control: the look step asks no name");
        run.colour = None;
        assert!(!run.answered(), "but waits for a colour");
        run.at = Some(Step::Model);
        run.mode = None;
        assert!(!run.answered(), "and the model step for an access");
    }

    /// The name and the choices persist: every answer, and the step, survive a save and a load.
    #[gpui::test]
    fn the_name_and_every_choice_persist(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("first-run-persist"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mut run = answered();
        save(&api.store.lock().unwrap(), &run).unwrap();
        assert_eq!(load(&api.store.lock().unwrap(), sample()), run, "the run reads back as it was saved");
        run.back();
        save(&api.store.lock().unwrap(), &run).unwrap();
        let back = load(&api.store.lock().unwrap(), sample());
        assert_eq!(back, run, "and after Back");
        assert_eq!(back.at, Some(Step::Computer));
        assert_eq!((back.name.as_deref(), back.folder.as_deref()), (Some("Rin Okafor"), Some("/work/site")));
    }

    /// The whole focused run as the app draws it: it follows the run's thread through the Dm route, as the app does.
    struct Walk(String);
    impl gpui::Render for Walk {
        fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            use gpui::{InteractiveElement, Styled};
            match active_for_route(&nova_shell::Route::Dm(self.0.clone().into()), cx) {
                Some(t) => focused_view(t, window, cx),
                None => gpui::IntoElement::into_any_element(gpui::div().debug_selector(|| "first-run-over".into()).size_full()),
            }
        }
    }

    /// The walks run one at a time: the profile name and the settings store they save it to are the process's own, so a
    /// walk's Next on You would land in another walk's folder. Held until the test's thread ends.
    fn one_walk_at_a_time() {
        static WALK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        thread_local! {
            static HELD: std::cell::RefCell<Option<std::sync::MutexGuard<'static, ()>>> = const { std::cell::RefCell::new(None) };
        }
        HELD.with(|h| {
            if h.borrow().is_none() {
                *h.borrow_mut() = Some(WALK.lock().unwrap_or_else(|e| e.into_inner()));
            }
        });
    }

    fn walk<'a>(cx: &'a mut gpui::TestAppContext, tag: &str) -> (std::sync::Arc<nova_data::Api>, &'a mut gpui::VisualTestContext) {
        one_walk_at_a_time();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp(tag), cx);
            cx.set_global(Staged(sample()));
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (mate, _) = open(&api, sample()).unwrap();
        let (_, vcx) = cx.add_window_view(|_, _| Walk(mate));
        vcx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(900.)));
        vcx.run_until_parked();
        (api, vcx)
    }

    fn now(api: &nova_data::Api) -> Run {
        load(&api.store.lock().unwrap(), sample())
    }

    fn click(vcx: &mut gpui::VisualTestContext, sel: &'static str) {
        let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
        vcx.simulate_click(b.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
    }

    fn redraw(vcx: &mut gpui::VisualTestContext) {
        vcx.update(|_, cx| {
            forget();
            cx.refresh_windows();
        });
        vcx.run_until_parked();
    }

    /// The line under the access pills is whole: at the full and the smallest window, at Default and Large text, each
    /// mode's line wraps inside the card (Auto's ran out at both edges, cut), and Continue stands still whichever pill
    /// is on, so the card does not jump. Control: Auto's line is wider than the card, so it is two lines or more.
    #[gpui::test]
    fn the_access_line_is_whole_inside_the_card_and_continue_stands_still(cx: &mut gpui::TestAppContext) {
        use nova_kit::typeface::TextSize;
        let (api, vcx) = walk(cx, "first-run-access-line");
        api.accounts_use_default("claude", "claude", DEFAULT_MODEL).unwrap();
        redraw(vcx);
        for _ in 0..4 {
            click(vcx, "first-next:on");
        }
        assert!(vcx.debug_bounds("first-step:model").is_some(), "control: the access step is on screen");
        let mut bad = Vec::new();
        for (w, h) in [(1440., 900.), (720., 480.)] {
            for size in [TextSize::Default, TextSize::Large] {
                vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
                vcx.update(|_, cx| nova_kit::theme::set_text_size(size, cx));
                redraw(vcx);
                let mut stands = Vec::new();
                for (key, _, _, line) in MODES {
                    if vcx.debug_bounds(leak(format!("first-mode-{key}:off"))).is_some() {
                        click(vcx, leak(format!("first-mode-{key}:off")));
                    }
                    let at = format!("{w}x{h} {size:?} {key}");
                    bad.extend(super::super::pilot_form::line_faults(vcx, "first", "first-card", line, &at));
                    if key == "auto" {
                        bad.extend(super::super::pilot_form::wraps(vcx, "first", &at));
                    }
                    stands.push((key, vcx.debug_bounds("first-next:on").expect("Continue").origin));
                }
                if stands.iter().any(|s| s.1 != stands[0].1) {
                    bad.push(format!("{w}x{h} {size:?}: Continue moves with the pill: {stands:?}"));
                }
            }
        }
        vcx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// One step per screen: the header names it, the panel holds its question, and its action is live only once it has
    /// an answer. Walked by clicks from the first step to the last; the Pilot is hired as chosen (its look and colour,
    /// the access picked for its model, on the provider signed in) and its chat opens; the run is not shown again.
    #[gpui::test]
    fn a_walk_by_clicks_sets_up_the_pilot_as_chosen(cx: &mut gpui::TestAppContext) {
        nova_kit::platform::set_me(Some("Rin Okafor"));
        let (api, vcx) = walk(cx, "first-run-walk");
        api.accounts_use_default("claude", "claude", DEFAULT_MODEL).unwrap();
        redraw(vcx);
        let step = |vcx: &mut gpui::VisualTestContext, s: Step| {
            let key = s.key();
            assert!(vcx.debug_bounds(leak(format!("first-step:{key}"))).is_some(), "{s:?} is the step on screen");
            let i = Step::ALL.iter().position(|x| *x == s).unwrap();
            assert!(vcx.debug_bounds(leak(format!("first-dot-{i}:on"))).is_some() && vcx.debug_bounds("first-heading").is_some(), "its dot and its question say where you are");
        };
        step(vcx, Step::SignIn);
        assert!(vcx.debug_bounds("first-back").is_none(), "the first step has nothing behind it");
        assert!(vcx.debug_bounds("first-sign-in-claude-state:signed").is_some(), "Claude Code's account reads signed in");
        click(vcx, "first-next:on");
        step(vcx, Step::You);
        assert_eq!(now(&api).picked, ["claude"], "the provider signed in is the pick; Codex, found signed out, is not");
        assert!(vcx.debug_bounds("first-name").is_some(), "the step holds its name field");
        click(vcx, "first-next:on");
        // Contract change: the Pilot is asked one thing at a time: its name, then its look and colour, then its model
        // and the access that model's provider offers, each on its own step.
        step(vcx, Step::Pilot);
        assert!(vcx.debug_bounds("first-face").is_some() && vcx.debug_bounds("first-pilot-name").is_some(), "the Pilot as it will look, over its name");
        assert!(vcx.debug_bounds("first-looks").is_none() && vcx.debug_bounds("first-model").is_none(), "its name alone");
        click(vcx, "first-next:on");
        step(vcx, Step::Look);
        let arrived = now(&api);
        let look = (arrived.look.unwrap_or(0) + 1) % nova_kit::marks::Shape::ALL.len();
        let colour = *super::super::pilot_form::palette().iter().find(|c| Some(**c) != arrived.colour).unwrap();
        click(vcx, leak(format!("first-look-{look}:off")));
        click(vcx, leak(format!("first-colour-{colour}:off")));
        assert!(vcx.debug_bounds("first-pilot-name").is_none() && vcx.debug_bounds("first-mode-skip:on").is_none() && vcx.debug_bounds("first-model").is_none(), "its look and colour alone");
        click(vcx, "first-next:on");
        step(vcx, Step::Model);
        assert!(vcx.debug_bounds("first-model").is_some(), "the model first");
        assert!(vcx.debug_bounds("first-mode-skip:on").is_some(), "then its provider's access, on Full access as it arrives");
        click(vcx, "first-mode-edits:off");
        assert_eq!(now(&api).mode.as_deref(), Some("edits"), "the access picked");
        click(vcx, "first-next:on");
        step(vcx, Step::Folder);
        assert!(vcx.debug_bounds("first-folder:default").is_some(), "the default folder arrives as the answer");
        let projects = api.projects_list().unwrap().len();
        click(vcx, "first-next:on");
        step(vcx, Step::Computer);
        click(vcx, "first-next:on");
        step(vcx, Step::Ready);
        for row in ["first-ready-claude", "first-ready-name", "first-ready-pilot", "first-ready-folder"] {
            assert!(vcx.debug_bounds(row).is_some(), "the last look shows {row}");
        }
        click(vcx, "first-next:on");
        assert!(vcx.debug_bounds("first-run-over").is_some(), "Get to work ends the run");
        assert!(!due(&api), "it is not shown again");
        let first = hire_preset(JOBS[0].2).unwrap();
        let mates = api.teammates_list(None).unwrap();
        let hired = mates.iter().find(|t| t.name == first).unwrap_or_else(|| panic!("{first} is hired: {:?}", mates.iter().map(|t| &t.name).collect::<Vec<_>>()));
        assert_eq!(hired.agent, "claude", "on the provider signed in");
        let spec = crate::pages::home::backend::spec_of(hired);
        assert_eq!(nova_kit::marks::shape_of(&spec), nova_kit::marks::Shape::ALL[look], "in the shape chosen");
        assert_eq!(spec.colour, Some(colour), "and the colour chosen");
        assert_eq!(api.projects_list().unwrap().len(), projects, "the default folder adds no project");
        assert_eq!(crate::pages::settings::real::agent_settings(&api).permission, serde_json::from_value(serde_json::json!("edits")).unwrap(), "every new chat starts in the access picked");
        assert_eq!(api.pilot_defaults_get().unwrap().permission, serde_json::from_value(serde_json::json!("ask_first")).ok(), "and so does every new Pilot");
        assert_eq!(crate::pages::settings::threads::read(&api).model, Some(("claude".to_string(), DEFAULT_MODEL.to_string())), "on the provider's own model");
        assert!(mates.iter().all(|t| t.name != NOVA), "the setup guide is not left behind");
        nova_kit::platform::set_me(None);
    }

    /// The You step asks for a name, and its action saves the name typed to the profile, the same store the sidebar's
    /// rename writes. The store is the process's own, so the name is one no other test types.
    #[gpui::test]
    fn the_name_step_saves_to_the_profile(cx: &mut gpui::TestAppContext) {
        const TYPED: &str = "Ada Mensah";
        one_walk_at_a_time();
        super::super::settings::enable_for_this_test();
        let (api, vcx) = walk(cx, "first-run-name");
        // Read after the walk's boot: a test process's first boot moves SEQUENCE_DATA to its own folder.
        let dir = super::super::settings::data_dir().expect("the store is on");
        click(vcx, "first-next:on");
        assert!(vcx.debug_bounds("first-name").is_some(), "the step asks for a name in its field");
        click(vcx, "first-name");
        vcx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
        vcx.simulate_input(TYPED);
        assert_ne!(super::super::settings::get_in(&dir, "me.name").as_deref(), Some(TYPED), "control: nothing saved before the action");
        click(vcx, "first-next:on");
        assert_eq!(now(&api).at, Some(Step::Pilot));
        assert_eq!(now(&api).name.as_deref(), Some(TYPED), "the run holds it");
        assert_eq!(super::super::settings::get_in(&dir, "me.name").as_deref(), Some(TYPED), "the profile keeps it");
    }

    /// Back keeps the answers on screen too: back from the model to the look with its look still on, over the Pilot's
    /// name, to You with the name still there; the action walks on over them.
    #[gpui::test]
    fn back_on_screen_keeps_the_answers(cx: &mut gpui::TestAppContext) {
        let (api, vcx) = walk(cx, "first-run-back");
        for _ in 0..3 {
            click(vcx, "first-next:on");
        }
        assert_eq!(now(&api).at, Some(Step::Look), "control: at the look");
        let look = (now(&api).look.unwrap_or(0) + 1) % nova_kit::marks::Shape::ALL.len();
        click(vcx, leak(format!("first-look-{look}:off")));
        click(vcx, "first-next:on");
        assert_eq!(now(&api).at, Some(Step::Model));
        click(vcx, "first-back");
        assert_eq!(now(&api).at, Some(Step::Look));
        assert!(vcx.debug_bounds(leak(format!("first-look-{look}:on"))).is_some(), "the look is still on");
        click(vcx, "first-back");
        assert_eq!(now(&api).at, Some(Step::Pilot));
        click(vcx, "first-back");
        let kept = now(&api);
        assert_eq!((kept.at, kept.look), (Some(Step::You), Some(look)));
        assert!(kept.name.as_deref().is_some_and(|n| !n.trim().is_empty()), "and the name");
        click(vcx, "first-next:on");
        assert!(vcx.debug_bounds("first-next:on").is_some(), "the kept answers still answer their steps");
    }

    /// The folder step: the default folder arrives as the answer; Change asks the OS for a folder, the one it gives
    /// takes the row, the last look names it, and the run's end keeps it as the folder a new thread opens in.
    #[gpui::test]
    fn the_folder_step_keeps_the_folder_chosen_for_new_threads(cx: &mut gpui::TestAppContext) {
        let (api, vcx) = walk(cx, "first-run-folder");
        for _ in 0..Step::ALL.iter().position(|s| *s == Step::Folder).unwrap() {
            click(vcx, "first-next:on");
        }
        assert_eq!(now(&api).at, Some(Step::Folder), "control: at the folder");
        assert!(vcx.debug_bounds("first-folder:default").is_some(), "the default folder arrives as the answer");
        let root = nova_data::testing::TestDir::new("first-run-folder");
        let pick = root.path().join("site");
        std::fs::create_dir_all(&pick).unwrap();
        click(vcx, "first-folder-change");
        assert!(vcx.did_prompt_for_paths(), "Change asks the OS for a folder");
        let given = pick.clone();
        vcx.simulate_path_prompt_response(move |_| Some(vec![given]));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let path = pick.to_string_lossy().into_owned();
        assert_eq!(now(&api).folder.as_deref(), Some(path.as_str()), "the run holds it");
        assert!(vcx.debug_bounds("first-folder:chosen").is_some(), "the chosen folder takes the row");
        click(vcx, "first-next:on");
        click(vcx, "first-next:on");
        assert!(vcx.debug_bounds("first-ready-folder").is_some(), "the last look names it");
        click(vcx, "first-next:on");
        assert!(vcx.debug_bounds("first-run-over").is_some(), "control: the run is over");
        assert_eq!(api.projects_list().unwrap().first().map(|p| p.path.clone()), Some(path), "a new thread opens in it");
    }

    /// Every step arrives answered, so setup is one click a step: from a fresh run with a provider signed in, the action
    /// once per step lands in the app with our first Pilot hired on that provider, in the access new Pilots start on.
    #[gpui::test]
    fn one_click_a_step_sets_up_with_what_each_step_arrives_with(cx: &mut gpui::TestAppContext) {
        nova_kit::platform::set_me(Some("Rin Okafor"));
        let (api, vcx) = walk(cx, "first-run-one-click");
        api.accounts_use_default("claude", "claude", DEFAULT_MODEL).unwrap();
        redraw(vcx);
        let projects = api.projects_list().unwrap().len();
        let mut clicks = 0;
        while vcx.debug_bounds("first-run-over").is_none() {
            assert!(clicks < Step::ALL.len(), "no step asks for more than its one click");
            click(vcx, "first-next:on");
            clicks += 1;
        }
        assert_eq!(clicks, Step::ALL.len(), "one click a step");
        let first = hire_preset(JOBS[0].2).unwrap();
        let mates = api.teammates_list(None).unwrap();
        let hired = mates.iter().find(|t| t.name == first).unwrap_or_else(|| panic!("{first} is hired: {:?}", mates.iter().map(|t| &t.name).collect::<Vec<_>>()));
        assert_eq!(hired.agent, "claude", "on the provider signed in");
        let start = super::super::pilot_form::starting_mode(None);
        assert_eq!(crate::pages::settings::real::agent_settings(&api).permission, serde_json::from_value(serde_json::json!(start)).unwrap(), "in the access new Pilots start on");
        assert_eq!(api.projects_list().unwrap().len(), projects, "the default folder adds no project");
        nova_kit::platform::set_me(None);
    }

    /// Skip setup works and lands in a usable app: the run is over and not shown again, the setup guide is gone, and
    /// its route draws the app instead of the steps.
    #[gpui::test]
    fn skip_setup_lands_in_a_usable_app(cx: &mut gpui::TestAppContext) {
        let (api, vcx) = walk(cx, "first-run-skip");
        let mate = guide(&api).expect("control: the guide is there during the run");
        assert!(vcx.debug_bounds("first-steps").is_some(), "control: the steps are drawn");
        click(vcx, "first-skip-setup");
        assert!(vcx.debug_bounds("first-steps").is_none() && vcx.debug_bounds("first-run-over").is_some(), "the steps are gone");
        assert!(!due(&api), "not shown again");
        assert_eq!(guide(&api), None, "the guide is let go");
        assert_eq!(cx.update(|cx| active_for_route(&nova_shell::Route::Dm(mate.into()), cx)), None, "its route is no longer the run");
        let start = || crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac);
        let nova = cx.update(|cx| gpui::AppContext::new(cx, |_| start()));
        cx.update(|cx| super::super::first_launch(&nova, cx));
        assert_eq!(cx.update(|cx| nova.read(cx).route.clone()), nova_shell::Route::Home, "the next launch opens the app");
    }

    /// The person's own Chrome as the Browser page stages it: chosen or not, listening or not, attached or not.
    fn chrome(choice: &'static str, listening: bool, attached: bool) -> crate::pages::settings::browser::Now {
        use crate::pages::settings::browser::{Now, Yours};
        Now { choice, available: true, yours: Some(Yours { name: "Chrome", switch_url: "chrome://inspect/#remote-debugging".into(), listening }), attached }
    }

    /// A fresh run walked to the computer step, with macOS lacking `missing` and the person's own browser `yours` (none:
    /// this computer's own, which a test never sees).
    fn to_computer<'a>(cx: &'a mut gpui::TestAppContext, tag: &str, missing: Vec<nova_data::seq_shell::computer::Grant>, yours: Option<crate::pages::settings::browser::Now>) -> (std::sync::Arc<nova_data::Api>, &'a mut gpui::VisualTestContext) {
        crate::pages::settings::tools::stage_grants(Some(missing));
        crate::pages::settings::browser::stage_now(yours);
        let (api, vcx) = walk(cx, tag);
        while now(&api).at != Some(Step::Computer) {
            click(vcx, "first-next:on");
        }
        (api, vcx)
    }

    fn drawn(vcx: &mut gpui::VisualTestContext, sel: String) -> bool {
        vcx.debug_bounds(leak(sel)).is_some()
    }

    /// Onboarding lets people set up the tools they may want to use on their computer while they start. After the
    /// folder, the run offers what the Pilot can use: a row for each macOS
    /// permission computer use lacks, its Open going to that list in System Settings, and the person's own Chrome with
    /// Connect. A computer with no Chrome or Edge leaves that row out (no line saying what is missing).
    #[gpui::test]
    fn the_computer_step_offers_each_missing_grant_and_their_chrome(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::computer::Grant;
        let (_api, vcx) = to_computer(cx, "first-run-computer", vec![Grant::Accessibility, Grant::ScreenRecording], Some(chrome(crate::pages::settings::browser::NOVA.0, false, false)));
        assert!(vcx.debug_bounds("first-step:computer").is_some() && vcx.debug_bounds("first-computer-rows:card").is_some(), "the step's rows on their card");
        for g in ["accessibility", "screen-recording"] {
            assert!(drawn(vcx, format!("first-grant-{g}:missing")) && drawn(vcx, format!("first-grant-{g}-open")), "{g}: missing, with Open");
        }
        assert!(vcx.debug_bounds("first-chrome:off").is_some() && vcx.debug_bounds("first-chrome-connect").is_some(), "their Chrome, with Connect");
        click(vcx, "first-grant-screen-recording-open");
        let (_, list) = crate::pages::settings::tools::grant_link(Grant::ScreenRecording);
        assert_eq!(vcx.opened_url().as_deref(), Some(list), "Open goes to its list in System Settings");
        crate::pages::settings::browser::stage_now(None);
        redraw(vcx);
        assert!(vcx.debug_bounds("first-chrome:off").is_none() && vcx.debug_bounds("first-chrome-connect").is_none(), "no Chrome or Edge here: no row");
        assert!(drawn(vcx, "first-grant-accessibility:missing".into()), "control: the permissions still draw");
        crate::pages::settings::tools::stage_grants(None);
    }

    /// A permission is given in System Settings, away from the app, and macOS is asked again only when the app comes back
    /// to the front: a frame drawn meanwhile asks nothing (nothing polls at idle), and coming back shows it done here and
    /// in Settings > Tools, which reads the same answer.
    #[gpui::test]
    fn a_grant_shows_done_when_the_app_comes_back_to_the_front(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::tools;
        use nova_data::seq_shell::computer::Grant;
        let (_api, vcx) = to_computer(cx, "first-run-grant-front", vec![Grant::Accessibility, Grant::ScreenRecording], None);
        let front = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|w, _| w.activate_window());
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        };
        front(vcx);
        assert!(drawn(vcx, "first-grant-accessibility:missing".into()), "control: missing as the step arrives");
        vcx.deactivate_window();
        tools::grant_later(Some(vec![Grant::ScreenRecording]));
        redraw(vcx);
        assert!(drawn(vcx, "first-grant-accessibility:missing".into()), "a frame away from the front asks macOS nothing");
        front(vcx);
        assert!(drawn(vcx, "first-grant-accessibility:done".into()) && drawn(vcx, "first-grant-accessibility-done".into()), "back in front: Accessibility is done");
        assert!(!drawn(vcx, "first-grant-accessibility-open".into()), "with no Open");
        assert!(drawn(vcx, "first-grant-screen-recording:missing".into()), "control: Screen Recording still is not");
        assert_eq!(tools::missing_grants(), [Grant::ScreenRecording], "Settings > Tools reads the same answer");
        tools::stage_grants(None);
    }

    /// macOS reads Screen Recording only as the app opens. Once its list was opened from the step, its row offers Reopen:
    /// one press relaunches the app, and the run comes back on this step.
    #[gpui::test]
    fn screen_recording_offers_reopen_and_the_run_comes_back_on_this_step(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::computer::Grant;
        let (api, vcx) = to_computer(cx, "first-run-reopen", vec![Grant::ScreenRecording], None);
        assert!(drawn(vcx, "first-grant-accessibility:done".into()), "control: Accessibility given already");
        assert!(!drawn(vcx, "first-grant-screen-recording-reopen".into()), "nothing to reopen for before its list was opened");
        click(vcx, "first-grant-screen-recording-open");
        assert!(drawn(vcx, "first-grant-screen-recording-reopen".into()) && !drawn(vcx, "first-grant-screen-recording-open".into()), "opened: Reopen takes Open's place");
        let mut restart = vcx.expect_restart();
        click(vcx, "first-grant-screen-recording-reopen");
        assert!(matches!(restart.try_recv(), Ok(Some(_))), "Reopen relaunches the app");
        assert_eq!(now(&api).at, Some(Step::Computer), "the run is kept on this step");
        open(&api, sample()).unwrap();
        assert_eq!(now(&api).at, Some(Step::Computer), "and opens there again");
        crate::pages::settings::tools::stage_grants(None);
    }

    /// Setting up Chrome is one press: the person clicks once and the command runs in the background, with no one
    /// else's help needed. Chrome needs the person
    /// to turn remote debugging on and click Allow; the step says so in the fewest words. Connect is the one press: while
    /// the attach waits the row spins and says what Chrome needs, and once they allow it is done. (The attach itself,
    /// heard the moment Chrome writes its port file, is held by seq-shell's
    /// `your_chrome_attaches_the_moment_its_port_file_appears`.)
    #[gpui::test]
    fn connect_attaches_their_chrome_and_the_row_says_what_chrome_needs(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::browser::{self, Attaching};
        let (_api, vcx) = to_computer(cx, "first-run-chrome", Vec::new(), Some(chrome(crate::pages::settings::browser::NOVA.0, false, false)));
        let set = |vcx: &mut gpui::VisualTestContext, at: Attaching| {
            vcx.update(|_, cx| cx.set_global(at));
            redraw(vcx);
        };
        let off = browser::waiting(&chrome("yours", false, false).yours.unwrap());
        set(vcx, Attaching { busy: true, line: Some(off.clone()) });
        assert!(vcx.debug_bounds("first-chrome:waiting").is_some() && vcx.debug_bounds("first-chrome-spinner").is_some(), "the attach waits: a spinner");
        assert!(vcx.debug_bounds("first-chrome-connect").is_none(), "and no second Connect");
        let allow = browser::waiting(&chrome("yours", true, false).yours.unwrap());
        // Off macOS the step names the page that holds the switch (browser::waiting; its own test holds both lines).
        let turn_on = if cfg!(target_os = "macos") {
            "Turn on remote debugging in Chrome, then click Allow"
        } else {
            "Paste chrome://inspect/#remote-debugging in Chrome, turn it on, then click Allow"
        };
        assert_eq!((off.as_str(), allow.as_str()), (turn_on, "Click Allow in Chrome"), "what Chrome needs, in the fewest words");
        set(vcx, Attaching::default());
        assert!(vcx.debug_bounds("first-chrome:off").is_some(), "control: back to Connect");
        click(vcx, "first-chrome-connect");
        assert!(vcx.debug_bounds("first-chrome:done").is_some() && vcx.debug_bounds("first-chrome-done").is_some(), "they allowed: done");
        assert!(vcx.debug_bounds("first-chrome-connect").is_none() && vcx.debug_bounds("first-chrome-spinner").is_none(), "nothing left to press");
        let now = vcx.update(|_, cx| browser::browser_now(cx));
        assert_eq!((now.choice, now.attached), ("yours", true), "their Chrome is the browser Pilots use, the Browser page's own state");
        browser::stage_now(None);
    }

    /// The first run only let a person pick a Claude model for their first assistant: the model step's menu offered
    /// only the providers Nova already held a signed-in account for, so Codex, left at Sign in on the first step (its
    /// CLI's own login is adopted only on that press), was not there. A provider need not be signed in yet for the
    /// person to choose its tools. So the menu
    /// offers every provider the run offers, signed in or not; a model from one not signed in is kept, and that
    /// provider's own sign-in row comes up on this step, so the person signs in there and carries on.
    #[gpui::test]
    fn the_model_step_offers_every_provider_and_a_signed_out_pick_brings_its_sign_in(cx: &mut gpui::TestAppContext) {
        let (api, vcx) = walk(cx, "first-run-models");
        api.accounts_use_default("claude", "claude", DEFAULT_MODEL).unwrap();
        redraw(vcx);
        while now(&api).at != Some(Step::Model) {
            click(vcx, "first-next:on");
        }
        assert_eq!(now(&api).picked, ["claude"], "control: Codex was left signed out on the first step");
        click(vcx, "first-model");
        assert!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).is_some(), "the model menu opened");
        // The rail lists the providers the open menu's picker does not hold off (`ModelMenu::offered`).
        let offered = vcx.update(|_, cx| {
            let providers = super::super::composer::model_providers(nova_kit::ActiveTheme::theme(cx).text1);
            let picker = super::super::composer::shared_picker(cx);
            let picker = picker.read(cx);
            providers.iter().filter(|p| !p.agent.is_empty() && !picker.is_off(p)).map(|p| p.agent.to_string()).collect::<Vec<_>>()
        });
        for id in ["claude", "codex"] {
            assert!(offered.iter().any(|a| a == id), "{id} is offered in the menu: {offered:?}");
        }
        vcx.update(nova_kit::overlays::close_all);
        assert!(!drawn(vcx, "first-sign-in-codex".into()), "control: no sign-in row before a Codex model is picked");
        let gpt = models("codex").first().map(|(id, _)| id.clone()).expect("the registry has Codex models");
        vcx.update(|_, cx| (super::view::on().model)("codex".into(), gpt.clone(), cx));
        redraw(vcx);
        let run = now(&api);
        assert_eq!((run.at, run.default.as_deref(), run.model.as_deref()), (Some(Step::Model), Some("codex"), Some(gpt.as_str())), "the pick is kept, on this step");
        assert!(drawn(vcx, "first-sign-in-codex".into()), "Codex's own sign-in comes up on the model step");
    }

    /// The Chrome row in the first run gave no link to copy, so its setup could not be done. The
    /// row said "Turn on remote debugging in Chrome" and never showed where. Now, while their Chrome's switch is off,
    /// the row shows the address itself as text they can select, with Copy, which puts it on the clipboard and says
    /// Copied; it stays while the attach waits. A Chrome that already listens needs no address (control).
    #[gpui::test]
    fn the_chrome_row_shows_its_address_with_copy(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::browser::{self, Attaching};
        let url = "chrome://inspect/#remote-debugging";
        let (_api, vcx) = to_computer(cx, "first-run-chrome-address", Vec::new(), Some(chrome(browser::NOVA.0, false, false)));
        // The kit records painted runs in debug builds only.
        #[cfg(debug_assertions)]
        vcx.update(|_, cx| nova_kit::selectable::forget_painted(cx));
        redraw(vcx);
        assert!(drawn(vcx, "first-chrome-address".into()), "the address is on the row");
        #[cfg(debug_assertions)]
        {
            let painted = vcx.update(|_, cx| nova_kit::selectable::painted(cx));
            assert!(painted.iter().any(|(k, _)| k.as_ref() == "first-chrome-address"), "as text the person can select: {painted:?}");
        }
        assert!(drawn(vcx, "first-chrome-address-copy".into()) && !drawn(vcx, "first-chrome-address-copied".into()), "with Copy");
        // The same small button as Connect beside it: words only, so the shorter word is the smaller button.
        let (copy, connect) = (vcx.debug_bounds("first-chrome-address-copy").unwrap(), vcx.debug_bounds("first-chrome-connect").unwrap());
        assert_eq!(copy.size.height, connect.size.height, "Copy is Connect's height");
        // A leading glyph would add its 16 and the 8 after it: Copy would be as wide as Connect.
        assert!(f32::from(connect.size.width - copy.size.width) >= 12., "Copy reads smaller than Connect: {copy:?} beside {connect:?}");
        click(vcx, "first-chrome-address-copy");
        assert_eq!(vcx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text())).as_deref(), Some(url), "Copy puts the address on the clipboard");
        assert!(drawn(vcx, "first-chrome-address-copied".into()), "and says Copied");
        vcx.update(|_, cx| cx.set_global(Attaching { busy: true, line: Some(browser::waiting(&chrome("yours", false, false).yours.unwrap())) }));
        redraw(vcx);
        assert!(drawn(vcx, "first-chrome:waiting".into()) && drawn(vcx, "first-chrome-address".into()), "the address stays while the attach waits");
        vcx.update(|_, cx| cx.set_global(Attaching::default()));
        browser::stage_now(Some(chrome(browser::NOVA.0, true, false)));
        redraw(vcx);
        assert!(drawn(vcx, "first-chrome:off".into()) && !drawn(vcx, "first-chrome-address".into()), "control: a listening Chrome needs no address");
        browser::stage_now(None);
    }

    /// Adding a GitHub account and signing in to it on a phone, a Mac or another device is all it takes to link them.
    /// The computer step offers GitHub first: Sign in is one press, the code then shows with Copy code and
    /// open GitHub as one press (the code copied, GitHub's page open), and once GitHub says yes this computer links to
    /// the person's others there. Linking needs the peer node, so signing in here turns peer chats on. The line
    /// that explained it ("Links your computers signed in to it. Turns on peer chats.") is gone as noise. Signed out,
    /// the row is the logo, GitHub and Sign in, with no line under it.
    #[gpui::test]
    fn the_computer_step_signs_in_with_github_and_links_this_computer(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::github;
        cx.update(|cx| github::sample_flow(true, cx));
        let (_api, vcx) = to_computer(cx, "first-run-github", Vec::new(), None);
        assert!(vcx.debug_bounds("first-github:off").is_some() && vcx.debug_bounds("first-github-sign-in").is_some(), "GitHub, with Sign in");
        assert!(vcx.debug_bounds("first-github:off-line").is_none(), "no line under GitHub while signed out");
        assert!(vcx.update(|_, cx| nova_data::peers(cx)).is_none(), "control: no node before the press");
        click(vcx, "first-github-sign-in");
        assert!(vcx.debug_bounds("first-github:waiting").is_some(), "the code shows");
        click(vcx, "first-github-open");
        let code = vcx.update(|_, cx| github::app_flow(cx).1.expect("waiting").user_code);
        assert_eq!(vcx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some(code.as_str()), "one press copies the code");
        assert!(vcx.opened_url().is_some_and(|u| u.contains("github.com")), "and opens GitHub");
        vcx.update(|_, cx| github::app_finish(Ok(()), cx));
        redraw(vcx);
        assert!(vcx.debug_bounds("first-github:done").is_some() && vcx.debug_bounds("first-github-done").is_some(), "signed in: done");
        let node = vcx.update(|_, cx| nova_data::peers(cx)).expect("the node runs, so the account links this computer");
        assert!(nova_data::peers::consented(&node), "peer chats are on");
        node.shutdown();
    }

    /// Cursor's agent is called Grok Build now; the step offers the most common (Antigravity, Codex, Claude Code) plus
    /// an Other option. The step's rows are those three in that order, then Other. Since Cursor's agent is Grok Build,
    /// Cursor's own agent is never offered, Other open or not.
    #[gpui::test]
    fn the_sign_in_step_offers_three_apps_then_other(cx: &mut gpui::TestAppContext) {
        let (_api, vcx) = walk(cx, "first-run-other");
        let list = vec![found("claude", false, false), found("codex", false, false), found("cursor", false, false), found("antigravity", false, false), found("grok", false, false), found("opencode", true, false)];
        vcx.update(|_, cx| cx.set_global(Staged(list)));
        redraw(vcx);
        let top = |vcx: &mut gpui::VisualTestContext, sel: &'static str| vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn")).top();
        let order: Vec<_> = ["first-sign-in-antigravity", "first-sign-in-codex", "first-sign-in-claude", "first-sign-in-other"].into_iter().map(|s| top(vcx, s)).collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "Antigravity, Codex, Claude Code, then Other: {order:?}");
        assert!(vcx.debug_bounds("first-other-opencode").is_none() && vcx.debug_bounds("first-other-grok").is_none(), "under Other until it is opened");
        click(vcx, "first-sign-in-other");
        assert!(vcx.debug_bounds("first-other-opencode").is_some() && vcx.debug_bounds("first-other-grok").is_some(), "Other opens the rest");
        assert!(vcx.debug_bounds("first-other-cursor").is_none() && vcx.debug_bounds("first-sign-in-cursor").is_none(), "Cursor is never offered");
        assert_eq!(["first-sign-in-antigravity", "first-sign-in-codex", "first-sign-in-claude"].iter().filter(|s| vcx.debug_bounds(s).is_some()).count(), 3, "not listed twice");
        click(vcx, "first-sign-in-other");
        assert!(vcx.debug_bounds("first-other-grok").is_none(), "Other closes again");
    }

    /// Other drops down three to five more apps, such as Devin, under its button.
    /// Other lists the coding apps Settings > Coding apps knows (ACP agents such as Devin
    /// and Pi too), the ones on this computer first, then a fixed order (Grok Build, Devin, Pi, OpenCode, Kiro, fx), at
    /// most five (three today, so Continue stays on a 900 px window), and "More in Settings" when there are more. Each row ends in the control Settings gives that app.
    #[gpui::test]
    fn other_lists_up_to_five_coding_apps_found_first_with_their_settings_control(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::clis;
        let (_api, vcx) = walk(cx, "first-run-other-five");
        let known = clis::known();
        let kinds: Vec<String> = known.iter().map(|c| c.kind.clone()).collect();
        assert!(["devin", "pi", "kiro", "fx", "opencode", "grok"].iter().all(|k| kinds.iter().any(|x| x == k)), "control: the registry has them: {kinds:?}");
        let at = |vcx: &mut gpui::VisualTestContext, k: &str| vcx.debug_bounds(leak(format!("first-other-{k}"))).map(|b| b.top());
        // Nothing on this computer: the most used, in order.
        vcx.update(|_, cx| {
            clis::set(cx, known.clone());
        });
        redraw(vcx);
        click(vcx, "first-sign-in-other");
        let mut none: Vec<(String, gpui::Pixels)> = kinds.iter().filter_map(|k| at(vcx, k).map(|t| (k.clone(), t))).collect();
        nova_data::sequence_core::sort::by_key(&mut none, |(_, t)| *t);
        assert_eq!(none.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["grok", "devin", "pi"], "Grok Build, Devin and Pi");
        click(vcx, "first-sign-in-other");
        // Kiro is on this computer; nothing else is.
        let list: Vec<clis::Cli> = known.into_iter().map(|c| if c.kind == "kiro" { clis::Cli { path: Some("kiro-cli".into()), version: Some("1.0.0".into()), sign_in: clis::SignIn::SignedIn, ..c } } else { c }).collect();
        vcx.update(|_, cx| {
            clis::set(cx, list.clone());
        });
        redraw(vcx);
        click(vcx, "first-sign-in-other");
        let shown: Vec<(String, gpui::Pixels)> = kinds.iter().filter_map(|k| at(vcx, k).map(|t| (k.clone(), t))).collect();
        assert!((3..=5).contains(&shown.len()), "three to five apps: {shown:?}");
        assert!(shown.iter().any(|(k, _)| k == "devin"), "Devin is offered: {shown:?}");
        let cont = vcx.debug_bounds("first-next:on").expect("Continue");
        assert!(cont.bottom() <= gpui::px(900.), "Continue stays on the window with Other open: {cont:?}");
        assert!(!shown.iter().any(|(k, _)| k == "cursor"), "Cursor is not");
        let first = shown.iter().min_by_key(|(_, t)| *t).unwrap();
        assert_eq!(first.0, "kiro", "the app on this computer leads: {shown:?}");
        assert!(vcx.debug_bounds("first-other-done-kiro").is_some(), "installed and signed in: the check");
        let more = vcx.debug_bounds("first-other-more").expect("more apps than five: More in Settings");
        assert!(shown.iter().all(|(_, t)| *t < more.top()), "More in Settings is the last row");
        for (k, _) in shown.iter().filter(|(k, _)| k != "kiro") {
            let i = list.iter().position(|c| &c.kind == k).unwrap();
            let want = match list[i].install {
                Some(clis::Install::Page { .. }) => format!("agent-get-{i}"),
                Some(_) => format!("agent-install-{i}"),
                None if clis::install_page(k).is_some() => format!("agent-get-{i}"),
                None => continue,
            };
            assert!(vcx.debug_bounds(leak(want.clone())).is_some(), "{k}: the control Settings gives it, {want}");
        }
        click(vcx, "first-other-more");
        assert!(vcx.debug_bounds("first-other-more-on").is_some(), "More in Settings is taken: Settings > Coding apps opens after the run");
    }

    /// One list, one row: every row on the sign-in step (the common apps, Other, the apps under it, More in Settings) is
    /// the kit's item row, one height; every button at a row's end is the row size, whether the row built it for the
    /// first run or Settings gave it; and a done app says so in a word beside its check, never a bare check.
    #[gpui::test]
    fn the_sign_in_rows_are_one_height_with_row_size_buttons(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::clis;
        let (_api, vcx) = walk(cx, "first-run-one-row");
        let list = vec![found("claude", false, false), found("codex", false, false), found("antigravity", false, false)];
        let known = clis::known();
        let apps: Vec<clis::Cli> = known.into_iter().map(|c| if c.kind == "kiro" { clis::Cli { path: Some("kiro-cli".into()), version: Some("1.0.0".into()), sign_in: clis::SignIn::SignedIn, ..c } } else { c }).collect();
        vcx.update(|_, cx| {
            cx.set_global(Staged(list));
            clis::set(cx, apps.clone());
        });
        redraw(vcx);
        click(vcx, "first-sign-in-other");
        let mut rows: Vec<String> = ["antigravity", "codex", "claude"].iter().map(|k| format!("first-sign-in-{k}")).collect();
        rows.push("first-sign-in-other".into());
        rows.push("first-other-more".into());
        rows.extend(apps.iter().map(|c| format!("first-other-{}", c.kind)).filter(|s| vcx.debug_bounds(leak(s.clone())).is_some()));
        assert!(rows.len() >= 7, "control: three apps, Other, three under it and More: {rows:?}");
        let css = |p: gpui::Pixels| f32::from(p) / f32::from(nova_kit::units::u(1.));
        for r in &rows {
            let b = vcx.debug_bounds(leak(r.clone())).unwrap_or_else(|| panic!("{r} is drawn"));
            assert_eq!(css(b.size.height), nova_kit::controls::ITEM_H, "{r}: the one row height");
        }
        let mut buttons: Vec<String> = ["antigravity", "codex", "claude"].iter().map(|k| format!("first-sign-in-{k}-go")).collect();
        buttons.extend((0..apps.len()).flat_map(|i| [format!("agent-get-{i}"), format!("agent-install-{i}")]).filter(|s| vcx.debug_bounds(leak(s.clone())).is_some()));
        assert!(buttons.len() >= 5, "control: three Sign in and two of Settings' controls: {buttons:?}");
        for btn in &buttons {
            let b = vcx.debug_bounds(leak(btn.clone())).unwrap_or_else(|| panic!("{btn} is drawn"));
            assert_eq!(css(b.size.height), nova_kit::controls::PillSize::Small.height(), "{btn}: the row button size");
        }
        assert!(vcx.debug_bounds("first-other-done-kiro").is_some(), "control: Kiro is done");
        assert!(vcx.debug_bounds("status-first-other-done-kiro-label").is_some(), "a done app says it in a word");
    }

    /// The signed-out row has no line, but a failed sign-in still says why under it (the control for the line check).
    #[gpui::test]
    fn the_github_row_has_no_line_until_a_sign_in_fails(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::github;
        cx.update(|cx| github::sample_flow(true, cx));
        let (_api, vcx) = to_computer(cx, "first-run-github-line", Vec::new(), None);
        assert!(vcx.debug_bounds("first-github:off").is_some() && vcx.debug_bounds("first-github:off-line").is_none(), "GitHub and Sign in, nothing under");
        click(vcx, "first-github-sign-in");
        vcx.update(|_, cx| github::app_finish(Err("GitHub said no".into()), cx));
        redraw(vcx);
        assert!(vcx.debug_bounds("first-github:off-line").is_some(), "control: a failure shows its line");
    }

    /// Skipping GitHub is Continue: nothing signs in and peer chats stay off.
    #[gpui::test]
    fn skipping_github_turns_nothing_on(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| crate::pages::settings::github::sample_flow(true, cx));
        let (api, vcx) = to_computer(cx, "first-run-github-skip", Vec::new(), None);
        assert!(vcx.debug_bounds("first-github-sign-in").is_some(), "control: GitHub is offered");
        click(vcx, "first-next:on");
        assert_eq!(now(&api).at, Some(Step::Ready));
        assert!(vcx.update(|_, cx| nova_data::peers(cx)).is_none(), "no node, no consent");
        assert!(!vcx.update(|_, cx| crate::pages::settings::github::sample_signed_in(cx)), "not signed in");
    }

    /// Skipping is one press: Continue with nothing pressed leaves the step as it found it. No list in System Settings
    /// opened, no relaunch, no browser chosen or attach started, the last look says nothing about it, and Back shows
    /// the step as it was.
    #[gpui::test]
    fn skipping_the_computer_step_leaves_nothing_behind(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::{browser, tools};
        use nova_data::seq_shell::computer::Grant;
        let missing = vec![Grant::Accessibility, Grant::ScreenRecording];
        let (api, vcx) = to_computer(cx, "first-run-computer-skip", missing.clone(), Some(chrome(crate::pages::settings::browser::NOVA.0, false, false)));
        let mut restart = vcx.expect_restart();
        let before = vcx.update(|_, cx| browser::browser_now(cx));
        click(vcx, "first-next:on");
        assert_eq!(now(&api).at, Some(Step::Ready), "one press past it");
        assert_eq!(vcx.opened_url(), None, "no list opened");
        assert!(matches!(restart.try_recv(), Ok(None)), "no relaunch");
        assert_eq!(vcx.update(|_, cx| browser::browser_now(cx)), before, "no browser chosen");
        assert!(!vcx.update(|_, cx| cx.try_global::<browser::Attaching>().is_some_and(|a| a.busy || a.line.is_some())), "no attach started");
        assert_eq!(tools::missing_grants(), missing, "nothing asked of macOS");
        assert!(vcx.debug_bounds("first-ready-rows:card").is_some(), "control: the last look is drawn");
        for sel in ["first-chrome:off", "first-grant-accessibility:missing", "first-computer-rows:card"] {
            assert!(vcx.debug_bounds(sel).is_none(), "the last look says nothing of it: {sel}");
        }
        click(vcx, "first-back");
        assert!(vcx.debug_bounds("first-grant-accessibility-open").is_some() && vcx.debug_bounds("first-chrome-connect").is_some(), "Back shows it as it was");
        browser::stage_now(None);
        tools::stage_grants(None);
    }

    /// A login found on the computer is not reported as signed in: its row says signed in once Nova holds the account
    /// its own sign-in made.
    #[gpui::test]
    fn the_sign_in_rows_show_the_real_state(cx: &mut gpui::TestAppContext) {
        let (api, vcx) = walk(cx, "first-run-real-state");
        assert!(sample()[0].signed_in, "control: Claude Code is signed in on the computer");
        assert!(vcx.debug_bounds("first-sign-in-claude-state:out").is_some(), "but has no account here: not signed in");
        assert!(vcx.debug_bounds("first-sign-in-claude-go").is_some(), "and offers Sign in");
        api.accounts_use_default("claude", "claude", DEFAULT_MODEL).unwrap();
        redraw(vcx);
        assert!(vcx.debug_bounds("first-sign-in-claude-state:signed").is_some(), "its account made: signed in");
        assert!(vcx.debug_bounds("first-sign-in-claude-go").is_none(), "with no Sign in again");
    }

    /// Keyboard: Enter goes on when the step has its answer, in a field too, and Escape goes back.
    #[gpui::test]
    fn enter_goes_on_and_escape_goes_back(cx: &mut gpui::TestAppContext) {
        let (api, vcx) = walk(cx, "first-run-keys");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(now(&api).at, Some(Step::You), "Enter on the first step");
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
        click(vcx, "first-name");
        vcx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a backspace enter" } else { "ctrl-a backspace enter" });
        vcx.run_until_parked();
        assert_eq!(now(&api).at, Some(Step::You), "no name: Enter in the name field stays");
        vcx.simulate_input("Rin Okafor");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(now(&api).at, Some(Step::Pilot), "Enter in the name field goes on");
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert_eq!(now(&api).at, Some(Step::You), "Escape goes back");
    }

    /// The step's one action is Apple's large control (50 tall), the width of the panel's content, at the panel's foot
    /// under the step's controls; the panel stands clear of the window's bottom edge. Contract change: Sign in is the
    /// app's own button at its row size (the small pill), as every button at the end of a list row is in Settings, no
    /// pill of the first run's own; it was the dialog size, which made one list carry two button heights. Contract change (DECISIONS,
    /// onboarding: "Back is the top bar's word button at the top left, the size of Skip setup, never a pill under the
    /// choices"): Back is no longer a link under the action; where it stands is held by
    /// `back_is_the_top_bars_word_on_every_step_after_the_first`.
    #[gpui::test]
    fn the_action_is_large_and_spans_the_panel(cx: &mut gpui::TestAppContext) {
        let (_api, vcx) = walk(cx, "first-run-foot");
        let pill = vcx.debug_bounds("first-sign-in-claude-go").expect("a Sign in button");
        assert!((f32::from(pill.size.height) - nova_kit::controls::PillSize::Small.height()).abs() <= 0.5, "Sign in is the app's row-size button: {pill:?}");
        click(vcx, "first-next:on");
        let card = vcx.debug_bounds("first-card").expect("the panel");
        let foot = vcx.debug_bounds("first-foot").expect("the foot");
        let next = vcx.debug_bounds("first-next:on").expect("the action");
        let h = vcx.update(|w, _| w.viewport_size().height);
        assert!(f32::from(h - card.bottom()) >= nova_kit::units::sp_8 - 0.5, "air under the panel: {card:?} in {h:?}");
        assert!(foot.bottom() <= card.bottom() && foot.top() >= card.top(), "the foot is the panel's own");
        assert!((f32::from(next.size.height) - nova_kit::glass::ACTION_H).abs() <= 0.5, "the action is the large control: {next:?}");
        let inset = f32::from(card.size.width - next.size.width) / 2.;
        assert!((inset - nova_kit::units::sp_12).abs() <= 1.5, "the action spans the panel's content: {inset}");
        let field = vcx.debug_bounds("first-name").expect("the step's field");
        assert!(field.bottom() < foot.top(), "the step ends above its foot");
    }

    /// Each step centred its panel on the window, so the dots and the question jumped up to 95 px
    /// every time Continue was pressed. The panel's top is pinned: the dots stand at one y on every step (the sign-in
    /// step with a login waiting for its code too), and a taller step grows downward, clear of the window's foot.
    #[gpui::test]
    fn the_dots_stand_at_one_height_on_every_step(cx: &mut gpui::TestAppContext) {
        let (_api, vcx) = walk(cx, "first-run-dots");
        let h = vcx.update(|w, _| f32::from(w.viewport_size().height));
        let mut seen: Vec<(String, f32)> = vec![];
        let mut look = |vcx: &mut gpui::VisualTestContext, what: String| {
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            let dots = vcx.debug_bounds("first-progress").unwrap_or_else(|| panic!("{what}: the dots are drawn"));
            let card = vcx.debug_bounds("first-card").unwrap_or_else(|| panic!("{what}: the panel is drawn"));
            assert!(h - f32::from(card.bottom()) >= nova_kit::units::sp_8 - 0.5, "{what}: the panel ends clear of the window's foot: {card:?} in {h}");
            seen.push((what, f32::from(dots.top())));
        };
        vcx.update(|_, cx| ask_for_code("codex", None, |_, _| Ok(()), cx));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("first-code-field").is_some(), "control: the sign-in step waits for a code");
        look(vcx, "sign_in with a code asked".into());
        vcx.update(|_, cx| done_with_code("codex", cx));
        vcx.run_until_parked();
        for (i, s) in Step::ALL.iter().enumerate() {
            look(vcx, s.key().into());
            if i + 1 < Step::ALL.len() {
                click(vcx, "first-next:on");
            }
        }
        assert_eq!(seen.len(), Step::ALL.len() + 1, "control: every step was looked at");
        let first = seen[0].1;
        assert!(seen.iter().all(|s| (s.1 - first).abs() <= 0.5), "the dots stand at one height on every step: {seen:?}");
    }

    /// Contract change (DECISIONS, onboarding: "Back is the top bar's word button at the top left,
    /// the size of Skip setup, never a pill under the choices"; Buttons: "No small text link beside a button"): Back was a
    /// small text link under Continue. On every step after the first it is the top bar's word on the left, across from
    /// Skip setup at its size and on its line, and nothing sits under the action; the first step has none.
    #[gpui::test]
    fn back_is_the_top_bars_word_on_every_step_after_the_first(cx: &mut gpui::TestAppContext) {
        let (_api, vcx) = walk(cx, "first-run-back-bar");
        let w = vcx.update(|win, _| f32::from(win.viewport_size().width));
        for (i, s) in Step::ALL.iter().enumerate() {
            let skip = vcx.debug_bounds("first-skip-setup").unwrap_or_else(|| panic!("{s:?}: Skip setup"));
            let back = vcx.debug_bounds("first-back");
            if i == 0 {
                assert!(back.is_none(), "the first step has nothing behind it");
            } else {
                let back = back.unwrap_or_else(|| panic!("{s:?}: Back is drawn"));
                let (card, foot) = (vcx.debug_bounds("first-card").expect("the panel"), vcx.debug_bounds("first-foot").expect("the foot"));
                assert!(back.bottom() <= card.top(), "{s:?}: Back stands above the panel, not under its action: {back:?} over {card:?}");
                assert!((f32::from(back.center().y) - f32::from(skip.center().y)).abs() <= 0.5, "{s:?}: on Skip setup's line: {back:?} {skip:?}");
                assert!((f32::from(back.size.height) - f32::from(skip.size.height)).abs() <= 0.5, "{s:?}: at Skip setup's size: {back:?} {skip:?}");
                assert!(f32::from(back.right()) < w / 2. && f32::from(skip.left()) > w / 2., "{s:?}: Back on the left, Skip setup on the right");
                assert!(foot.bottom() <= card.bottom() && !foot.contains(&back.center()), "{s:?}: the foot holds the action alone");
            }
            if i + 1 < Step::ALL.len() {
                click(vcx, "first-next:on");
            }
        }
    }

    /// Dark set the provider rows on a group card and light on hairlines alone. The same card in
    /// both: the providers on the sign-in step, and the last look's rows, each on a ground a touch off the glass, in
    /// light and in dark.
    #[gpui::test]
    fn the_rows_stand_on_one_group_card_in_light_and_dark(cx: &mut gpui::TestAppContext) {
        let (_api, vcx) = walk(cx, "first-run-group-card");
        let modes = |vcx: &mut gpui::VisualTestContext, sel: &'static str| {
            for (mode, name, sky) in [(nova_kit::theme::Mode::Light, "light", "first-sky-day"), (nova_kit::theme::Mode::Dark, "dark", "first-sky-night")] {
                vcx.update(|_, cx| nova_kit::theme::set_mode(mode, cx));
                redraw(vcx);
                vcx.update(|w, cx| w.draw(cx).clear(cx));
                assert!(vcx.debug_bounds(sky).is_some(), "control: drawn in {name}");
                assert!(vcx.debug_bounds(leak(format!("{sel}:card"))).is_some(), "{sel} in {name}: the rows on their card");
            }
        };
        modes(vcx, "first-sign-in-rows");
        vcx.update(|_, cx| nova_kit::theme::set_mode(nova_kit::theme::Mode::Light, cx));
        redraw(vcx);
        for _ in 0..Step::ALL.len() - 1 {
            click(vcx, "first-next:on");
        }
        modes(vcx, "first-ready-rows");
    }

    /// BRAND 20: "The done colour is for a diff line and a drawn check, never a sentence." In the steps' view the done
    /// colour colours a check and nothing else. Contract change: a done row's check and its word come from the kit's
    /// status mark (the check in the done colour, the word in second text), so the view names no colour of its own for
    /// it. Control: a sentence planted in the done colour is caught.
    #[test]
    fn the_done_colour_draws_only_a_check() {
        let sentences = |src: &str| src.lines().filter(|l| l.contains("t.ok") && !l.contains("icon(\"check\"")).map(str::trim).map(str::to_string).collect::<Vec<_>>();
        let view = include_str!("first_run_view.rs");
        assert!(view.contains("StatusMark::ok("), "control: the view draws its done states as the kit's status mark");
        assert_eq!(sentences("    label(\"Signed in\", SECONDARY, t.ok)").len(), 1, "control: a sentence in the done colour is caught");
        assert_eq!(sentences(view), Vec::<String>::new(), "the done colour draws only a check");
    }

    /// The no-op text system, keeping every line the window lays out (home/start.rs, tests/real_glue.rs).
    #[derive(Default)]
    struct Drawn(std::sync::Mutex<Vec<String>>);

    impl gpui::PlatformTextSystem for Drawn {
        fn add_fonts(&self, fonts: Vec<std::borrow::Cow<'static, [u8]>>) -> gpui::Result<()> {
            gpui::NoopTextSystem.add_fonts(fonts)
        }
        fn all_font_names(&self) -> Vec<String> {
            gpui::NoopTextSystem.all_font_names()
        }
        fn font_id(&self, descriptor: &gpui::Font) -> gpui::Result<gpui::FontId> {
            gpui::NoopTextSystem.font_id(descriptor)
        }
        fn font_metrics(&self, font_id: gpui::FontId) -> gpui::FontMetrics {
            gpui::NoopTextSystem.font_metrics(font_id)
        }
        fn typographic_bounds(&self, font_id: gpui::FontId, glyph_id: gpui::GlyphId) -> gpui::Result<gpui::Bounds<f32>> {
            gpui::NoopTextSystem.typographic_bounds(font_id, glyph_id)
        }
        fn advance(&self, font_id: gpui::FontId, glyph_id: gpui::GlyphId) -> gpui::Result<gpui::Size<f32>> {
            gpui::NoopTextSystem.advance(font_id, glyph_id)
        }
        fn glyph_for_char(&self, font_id: gpui::FontId, ch: char) -> Option<gpui::GlyphId> {
            gpui::NoopTextSystem.glyph_for_char(font_id, ch)
        }
        fn glyph_raster_bounds(&self, params: &gpui::RenderGlyphParams) -> gpui::Result<gpui::Bounds<gpui::DevicePixels>> {
            gpui::NoopTextSystem.glyph_raster_bounds(params)
        }
        fn rasterize_glyph(&self, params: &gpui::RenderGlyphParams, raster_bounds: gpui::Bounds<gpui::DevicePixels>) -> gpui::Result<(gpui::Size<gpui::DevicePixels>, Vec<u8>)> {
            gpui::NoopTextSystem.rasterize_glyph(params, raster_bounds)
        }
        fn layout_line(&self, text: &str, font_size: gpui::Pixels, runs: &[gpui::FontRun]) -> gpui::LineLayout {
            self.0.lock().unwrap().push(text.to_string());
            gpui::NoopTextSystem.layout_line(text, font_size, runs)
        }
        fn recommended_rendering_mode(&self, font_id: gpui::FontId, font_size: gpui::Pixels) -> gpui::TextRenderingMode {
            gpui::NoopTextSystem.recommended_rendering_mode(font_id, font_size)
        }
    }

    /// One sign-in row as the step draws it, for the accounts given.
    struct SignInRow(Vec<nova_data::sequence_core::accounts::ProviderAccounts>);
    impl gpui::Render for SignInRow {
        fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            view::sign_in_row(&sample()[0], &self.0, window, cx)
        }
    }

    /// "Max 20x | dev@example.com" and "Opus 5.5 | Full access" drew the separator as text, where
    /// `typeface::SEP` is never drawn and its parts stand a gap apart. No line the first run lays out holds it: on any
    /// step walked from the first to the last, nor on a sign-in row whose account names its plan and its email. Controls:
    /// the parts themselves are laid out.
    #[test]
    fn no_step_draws_the_separator() {
        use nova_data::sequence_core::accounts::{AccountRow, ConnectedAs, ProviderAccounts, SignIn};
        use nova_kit::typeface::SEP;
        let rec = std::sync::Arc::new(Drawn::default());
        let mut app = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, rec.clone());
        let (api, vcx) = walk(&mut app, "first-run-no-sep");
        api.accounts_use_default("claude", "claude", DEFAULT_MODEL).unwrap();
        redraw(vcx);
        while now(&api).at != Some(Step::Ready) {
            click(vcx, "first-next:on");
        }
        let take = || std::mem::take(&mut *rec.0.lock().unwrap());
        let mut drawn = take();
        // The last look again in a window of its own: a window lays a line out once, so this one lays out all of it.
        let mate = guide(&api).expect("control: the run's guide");
        let (_, again) = app.add_window_view(move |_, _| Walk(mate));
        again.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(900.)));
        again.run_until_parked();
        again.update(|w, cx| w.draw(cx).clear(cx));
        assert!(again.debug_bounds("first-step:ready").is_some(), "control: the last look is drawn");
        let ready = take();
        let access = mode(&now(&api)).expect("control: an access is picked").1;
        let account = AccountRow {
            id: "a1".into(),
            provider: "claude".into(),
            name: "Work".into(),
            plan: Some("Max 20x".into()),
            identity: Some("dev@example.com".into()),
            connected_as: ConnectedAs::CliSignIn,
            is_default: true,
            created_at: 0,
            sign_in: SignIn::SignedIn,
        };
        let held = vec![ProviderAccounts { provider: "claude".into(), accounts: vec![account], overrides: vec![] }];
        let (_, row) = app.add_window_view(move |_, _| SignInRow(held));
        row.run_until_parked();
        row.update(|w, cx| w.draw(cx).clear(cx));
        let signed = take();
        drawn.extend(ready.iter().chain(&signed).cloned());
        let joined: Vec<&String> = drawn.iter().filter(|l| l.contains(SEP) || l.contains(" | ")).collect();
        assert!(joined.is_empty(), "no line holds the separator: {joined:?}");
        assert!(ready.iter().any(|l| l == access), "control: the last look lays out its access on its own: {ready:?}");
        for part in ["Max 20x", "dev@example.com"] {
            assert!(signed.iter().any(|l| l == part), "control: the row lays out {part} on its own: {signed:?}");
        }
    }

    /// A step reached by its action or Back comes in on one even motion and settles; the first step draws at rest, and
    /// with motion stilled every step lands at once.
    #[gpui::test]
    fn a_step_comes_in_on_one_motion_and_settles(cx: &mut gpui::TestAppContext) {
        let (_api, vcx) = walk(cx, "first-run-motion");
        let settle = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|_, _| nova_kit::motion::set_virtual_now(Some(nova_kit::motion::now() + std::time::Duration::from_secs(1))));
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        };
        assert!(vcx.debug_bounds("first-step-arriving").is_none(), "the first step draws at rest");
        click(vcx, "first-next:on");
        assert!(vcx.debug_bounds("first-step-arriving").is_some(), "the next step comes in");
        settle(vcx);
        assert!(vcx.debug_bounds("first-step-arriving").is_none(), "and settles");
        click(vcx, "first-back");
        assert!(vcx.debug_bounds("first-step-arriving").is_some(), "Back comes in on the same motion");
        settle(vcx);
        nova_kit::motion::set_rest(true);
        click(vcx, "first-next:on");
        let still = vcx.debug_bounds("first-step-arriving").is_none();
        nova_kit::motion::set_rest(false);
        vcx.update(|_, _| nova_kit::motion::set_virtual_now(None));
        assert!(still, "with motion stilled the step lands at once");
    }

    /// Contract change: the step is one glass panel in the middle of the window, on the homepage's sky, with no app
    /// preview beside it; it is a compact panel (480 to 560 wide) at a wide window and at the narrowest it still fits
    /// with air on both sides.
    #[gpui::test]
    fn the_step_stands_in_the_middle_of_the_window(cx: &mut gpui::TestAppContext) {
        let (_api, vcx) = walk(cx, "first-run-middle");
        assert!(vcx.debug_bounds("first-sky-day").is_some(), "the day sky under it in light");
        for w in [1440., nova_kit::units::WINDOW_MIN_W] {
            vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(900.)));
            vcx.run_until_parked();
            vcx.update(|win, cx| win.draw(cx).clear(cx));
            let card = vcx.debug_bounds("first-card").expect("the panel");
            let mid = f32::from(card.center().x);
            assert!((mid - w / 2.).abs() <= 1., "centred across at {w}: {card:?}");
            assert!(f32::from(card.left()) >= nova_kit::units::sp_8 - 0.5, "air on its left at {w}");
            assert!((480. ..=560.5).contains(&f32::from(card.size.width)), "a compact panel at {w}: {card:?}");
            assert!(vcx.debug_bounds("first-live-preview").is_none() && vcx.debug_bounds("company-frame").is_none(), "no app preview beside it at {w}");
        }
        let h = vcx.update(|w, _| f32::from(w.viewport_size().height));
        let card = vcx.debug_bounds("first-card").unwrap();
        let (above, below) = (f32::from(card.top()), h - f32::from(card.bottom()));
        assert!(above > 100. && below > 100., "it stands in the middle, not at the top: {above} over, {below} under");
        // A window shorter than the step: the panel scrolls from its top, never cut off under the top bar.
        vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(300.)));
        vcx.run_until_parked();
        vcx.update(|win, cx| win.draw(cx).clear(cx));
        let card = vcx.debug_bounds("first-card").unwrap();
        let bar = vcx.debug_bounds("first-progress").unwrap();
        assert!(f32::from(card.size.height) > 300., "control: the step is taller than the window");
        assert!(f32::from(card.top()) >= 52., "its top stands below the top bar: {card:?}");
        assert!(f32::from(bar.top()) >= 52., "and the progress shows: {bar:?}");
    }

    /// Slice 4: on real data the first launch opens the run in the real shell, not the old full-window flow; once the
    /// run is done, the next launch stays where it starts.
    #[gpui::test]
    fn the_first_launch_opens_the_run_in_the_real_shell_once(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(nova_data::testing::boot_temp("first-launch"), cx);
            cx.set_global(Staged(sample()));
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let start = || crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac);
        let nova = cx.update(|cx| gpui::AppContext::new(cx, |_| start()));
        cx.update(|cx| super::super::first_launch(&nova, cx));
        let route = cx.update(|cx| nova.read(cx).route.clone());
        let mate = api.teammates_list(None).unwrap().into_iter().find(|t| t.name == NOVA).expect("the run's guide is made");
        assert_eq!(route, nova_shell::Route::Dm(mate.id.clone().into()), "the launch lands on the run");
        assert!(cx.update(|cx| nova.read(cx).onboarding.is_none()), "the old full-window flow stays shut");
        api.first_run_set_done(true).unwrap();
        let again = cx.update(|cx| gpui::AppContext::new(cx, |_| start()));
        cx.update(|cx| super::super::first_launch(&again, cx));
        assert_eq!(cx.update(|cx| again.read(cx).route.clone()), nova_shell::Route::Home, "a finished run is not shown again");
    }

    /// "Run setup again" makes the run due and it starts again from its first step; the steps write nothing into the
    /// guide's thread.
    #[gpui::test]
    fn run_setup_again_reopens_it_from_the_first_step(cx: &mut gpui::TestAppContext) {
        let (api, vcx) = walk(cx, "first-run-again");
        let t = thread(&api.store.lock().unwrap()).unwrap();
        click(vcx, "first-next:on");
        assert!(api.thread_messages(t, None, None).unwrap().is_empty(), "a step writes nothing into a chat");
        click(vcx, "first-skip-setup");
        assert!(!due(&api));
        again(&api).unwrap();
        assert!(due(&api), "Run setup again makes it due");
        open(&api, sample()).unwrap();
        assert_eq!(now(&api).at, Some(Step::SignIn), "from its first step");
    }

    /// Each provider's CLI has its own access modes: the step offers only those, in the order the three are named,
    /// and an access the provider does not offer gives way to Full access, or to its first where it has none.
    #[test]
    fn a_provider_offers_only_its_own_access() {
        let words = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let keys = |o: &[(&'static str, &'static str, &'static str, &'static str)]| o.iter().map(|m| m.0).collect::<Vec<_>>();
        let planted = modes_offered(&words(&["edits", "skip"]));
        assert_eq!(keys(&planted), ["skip", "edits"], "only the two it lists, in the named order");
        assert_eq!(mode_kept(Some("edits"), &planted), "edits", "an access it offers is kept");
        assert_eq!(mode_kept(Some("auto"), &planted), "skip", "one it does not gives way to Full access");
        let no_full = modes_offered(&words(&["auto", "edits"]));
        assert_eq!(mode_kept(Some("skip"), &no_full), "auto", "with no Full access, its first");
        assert_eq!(keys(&modes_offered(&[])), ["skip", "auto", "edits"], "control: one that lists none is offered all three");
        assert_eq!(keys(&modes_offered(&words(&["plan"]))), ["skip", "auto", "edits"], "and so is one that lists none of ours");
    }

    /// The back end's own lists: Claude Code and Codex each offer all three, read from `agent_modes`. Contract change
    /// (an agent's access must route to that agent's own permission system): an
    /// agent's levels are its CLI's own, and Codex's CLI has no Accept edits (its third is Read only, which the first run
    /// does not name), so Codex offers the two of the three it has. Each agent's expectation comes from its levels.
    #[gpui::test]
    fn claude_and_codex_offer_the_three_their_back_end_lists(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("first-run-provider-modes"), cx));
        for p in ["claude", "codex"] {
            let ids: Vec<&str> = nova_data::seq_shell::agents::levels_of(p).iter().map(|l| l.id).collect();
            let want: Vec<_> = MODES.iter().copied().filter(|m| ids.contains(&m.0)).collect();
            let offered = cx.update(|cx| provider_modes(p, cx));
            assert_eq!(offered, want, "{p} offers the ones of the three its CLI has");
        }
        assert_eq!(cx.update(|cx| provider_modes("claude", cx)), MODES.to_vec(), "control: Claude Code offers all three");
        let codex: Vec<&str> = cx.update(|cx| provider_modes("codex", cx)).iter().map(|m| m.0).collect();
        assert_eq!(codex, ["skip", "auto"], "control: Codex lacks Accept edits");
    }

    /// The rows the items drawn under `sels` (each `:on` or `:off`) fall in, top to bottom: each row's middle x and
    /// how many it holds.
    fn rows_of(vcx: &mut gpui::VisualTestContext, sels: &[String]) -> Vec<(f32, usize)> {
        let mut rows: std::collections::BTreeMap<i32, (f32, f32, usize)> = std::collections::BTreeMap::new();
        for s in sels {
            let b = [":on", ":off"].iter().find_map(|st| vcx.debug_bounds(leak(format!("{s}{st}")))).unwrap_or_else(|| panic!("{s} is drawn"));
            let r = rows.entry(f32::from(b.top()).round() as i32).or_insert((f32::MAX, f32::MIN, 0));
            (r.0, r.1, r.2) = (r.0.min(f32::from(b.left())), r.1.max(f32::from(b.right())), r.2 + 1);
        }
        rows.values().map(|(l, r, n)| ((l + r) / 2., *n)).collect()
    }

    fn row_middles(vcx: &mut gpui::VisualTestContext, sels: &[String]) -> Vec<f32> {
        rows_of(vcx, sels).into_iter().map(|r| r.0).collect()
    }

    fn colour_sels(p: &str) -> Vec<String> {
        super::super::pilot_form::palette().iter().map(|c| format!("{p}-colour-{c}")).collect()
    }

    /// The colours as one row of the form draws them, at a set width: centred within it, or packed from the left as
    /// New Pilot packs them.
    struct Colours(Option<f32>);
    impl gpui::Render for Colours {
        fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            use gpui::{ParentElement, Styled};
            let run = Run::new(sample());
            let (s, on) = (view::shape(&run, cx), view::on());
            gpui::div().w(gpui::px(COLOURS_W)).child(super::super::pilot_form::colour_dots(&s, &on, self.0, window, cx))
        }
    }
    const COLOURS_W: f32 = 520.;

    /// Centred: the colours drawn centred sit on the middle of their width; the same colours packed from
    /// the left, as New Pilot draws them, are told apart.
    #[gpui::test]
    fn the_colours_centred_sit_on_the_middle(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(nova_data::testing::boot_temp("first-run-colours-centred"), cx);
        });
        for centred in [true, false] {
            let (_, vcx) = cx.add_window_view(move |_, _| Colours(centred.then_some(COLOURS_W)));
            vcx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(600.)));
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            let middles = row_middles(vcx, &colour_sels("first"));
            assert!(!middles.is_empty(), "control: the colours are drawn");
            let off = middles.iter().map(|m| (m - COLOURS_W / 2.).abs()).fold(0., f32::max);
            if centred {
                assert!(off <= 1., "centred on the middle: {middles:?}");
            } else {
                assert!(off > 8., "control: packed from the left is told apart: {middles:?}");
            }
        }
    }

    /// Centre everything: on the Pilot, look and model steps the question, the Pilot's face, every row of looks
    /// and colours, the model select and the access with its line stand on the panel's middle.
    #[gpui::test]
    fn the_pilot_steps_stand_on_the_panels_middle(cx: &mut gpui::TestAppContext) {
        // Measured at rest: a step comes in on a motion that slides it.
        nova_kit::motion::set_rest(true);
        let (api, vcx) = walk(cx, "first-run-centred");
        api.accounts_use_default("claude", "claude", DEFAULT_MODEL).unwrap();
        redraw(vcx);
        let on_middle = |vcx: &mut gpui::VisualTestContext, what: &str, x: f32| {
            let card = vcx.debug_bounds("first-card").expect("the panel");
            let mid = f32::from(card.center().x);
            assert!((x - mid).abs() <= 1., "{what} stands on the panel's middle: {x} for {mid}");
        };
        let centre = |vcx: &mut gpui::VisualTestContext, sel: &'static str| f32::from(vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn")).center().x);
        for _ in 0..2 {
            click(vcx, "first-next:on");
        }
        assert_eq!(now(&api).at, Some(Step::Pilot), "control: at the Pilot's name");
        for sel in ["first-heading", "first-face", "first-pilot-name"] {
            let x = centre(vcx, sel);
            on_middle(vcx, sel, x);
        }
        click(vcx, "first-next:on");
        assert_eq!(now(&api).at, Some(Step::Look), "control: at the look");
        let x = centre(vcx, "first-face");
        on_middle(vcx, "the face", x);
        let looks: Vec<String> = (0..nova_kit::marks::Shape::ALL.len()).map(|i| format!("first-look-{i}")).collect();
        for (i, x) in row_middles(vcx, &looks).into_iter().enumerate() {
            on_middle(vcx, &format!("look row {i}"), x);
        }
        for (i, x) in row_middles(vcx, &colour_sels("first")).into_iter().enumerate() {
            on_middle(vcx, &format!("colour row {i}"), x);
        }
        // M2's twelve shapes in two even rows of six (twelve 48 tiles do not fit one row), its twelve colours in one.
        let counts = |rows: Vec<(f32, usize)>| rows.into_iter().map(|r| r.1).collect::<Vec<_>>();
        assert_eq!(counts(rows_of(vcx, &looks)), [6, 6], "the twelve shapes, six and six");
        assert_eq!(counts(rows_of(vcx, &colour_sels("first"))), [12], "the twelve colours in one row");
        click(vcx, "first-next:on");
        assert_eq!(now(&api).at, Some(Step::Model), "control: at the model");
        let modes: Vec<String> = provider_modes_now(vcx).into_iter().map(|k| format!("first-mode-{k}")).collect();
        assert!(!modes.is_empty(), "control: the provider offers its access");
        for (i, x) in row_middles(vcx, &modes).into_iter().enumerate() {
            on_middle(vcx, &format!("access row {i}"), x);
        }
        for sel in ["first-model", "first-mode-line"] {
            let x = centre(vcx, sel);
            on_middle(vcx, sel, x);
        }
        nova_kit::motion::set_rest(false);
    }

    /// In light mode the Pilot's face sat on a small white backdrop that had no reason to be there. The Pilot's face
    /// stands bare on the glass on its name and look steps, in light and in dark.
    #[gpui::test]
    fn the_pilots_face_stands_bare_on_the_glass(cx: &mut gpui::TestAppContext) {
        let (api, vcx) = walk(cx, "first-run-bare-face");
        for _ in 0..2 {
            click(vcx, "first-next:on");
        }
        for (mode, name) in [(nova_kit::theme::Mode::Light, "light"), (nova_kit::theme::Mode::Dark, "dark")] {
            vcx.update(|_, cx| nova_kit::theme::set_mode(mode, cx));
            redraw(vcx);
            assert!(vcx.update(|_, cx| nova_kit::theme::target_mode(cx) == mode), "control: drawn in {name}");
            for (step, what) in [(Step::Pilot, "the name step"), (Step::Look, "the look step")] {
                assert_eq!(now(&api).at, Some(step), "control: at {what}");
                assert!(vcx.debug_bounds("first-face").is_some(), "{what} in {name}: the Pilot's face");
                assert!(vcx.debug_bounds("first-face-tile").is_none(), "{what} in {name}: no tile behind it");
                click(vcx, if step == Step::Pilot { "first-next:on" } else { "first-back" });
            }
        }
    }

    /// The Pilot's face as the New Pilot form draws it, on the form's own ground.
    struct FormFace;
    impl gpui::Render for FormFace {
        fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            let run = Run::new(sample());
            super::super::pilot_form::face_tile(&view::shape(&run, cx), cx)
        }
    }

    /// Control for the bare face: the New Pilot form's face keeps its tile on the card's ground, and the check sees it.
    #[gpui::test]
    fn the_forms_face_keeps_its_tile(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(nova_data::testing::boot_temp("first-run-form-face"), cx);
        });
        let (_, vcx) = cx.add_window_view(|_, _| FormFace);
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(vcx.debug_bounds("first-face").is_some() && vcx.debug_bounds("first-face-tile").is_some(), "the form's face in its tile");
    }

    /// The access keys the run's provider offers, as the model step reads them.
    fn provider_modes_now(vcx: &mut gpui::VisualTestContext) -> Vec<&'static str> {
        vcx.update(|_, cx| provider_modes("claude", cx).into_iter().map(|m| m.0).collect())
    }

    /// With nothing held of the back end, the gates a frame asks locked the store and then read the
    /// workspaces under the same lock: the window hung for good. They answer from the run's own rows.
    #[gpui::test]
    fn the_gates_a_frame_asks_never_wait_on_the_store_they_hold(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("first-run-gate"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (mate, t) = open(&api, sample()).unwrap();
        forget();
        let over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = over.clone();
        std::thread::spawn(move || {
            for _ in 0..200 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if seen.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
            }
            eprintln!("the_gates_a_frame_asks_never_wait_on_the_store_they_hold: a gate hung on the store for 20 s");
            std::process::exit(101);
        });
        let before = reads();
        let route = nova_shell::Route::Dm(mate.clone().into());
        assert_eq!(cx.update(|cx| active_for_route(&route, cx)), Some(t), "the run is live on its route");
        assert!(cx.update(|cx| active_on_thread(Some(t), cx)), "and on its thread");
        assert_eq!(reads(), before, "neither gate reads the accounts or the workspaces");
        forget();
        let (_, vcx) = cx.add_window_view(|_, _| Walk(mate));
        vcx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(900.)));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("first-step:sign_in").is_some(), "the run draws its step");
        forget();
        click(vcx, "first-next:on");
        over.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}
