//! 605g, New Pilot, the one form every entry opens (chat-style setup is dropped; the form's steps are simple,
//! imaginative and as few as can be): the first run's "Make it yours" form in a focus card, its name, look,
//! colour, access and model, then Create Pilot. Every choice arrives filled (a free name, a colour, the access already
//! chosen for Pilots), so Create works at once; nothing is made until it is pressed.
//!
//! The draft comes from [`draft`], the one drafter: today a pure keyword-to-role table, so scenes and tests need no
//! model call. A model-backed drafter replaces that one function; nothing else reads the table.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{div, AnyElement, App, AppContext, Div, ElementId, Entity, Global, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::card as kcard;
use nova_kit::controls::{dialog, Button, TextField};
use nova_kit::marks::MarkSpec;
use nova_kit::typeface::{label, Role};
use nova_kit::units::sp_12;
use nova_kit::{u, ActiveTheme, MarkState};
use nova_shell::{Dm, DmWho, Route};

use super::clis::{self, Cli};
use super::data::{ASK_FIRST_WORD, AUTO_WORD, FULL_ACCESS_WORD, READ_ONLY_WORD};
use super::state::ui;
use crate::pages::foundations::{first_run, pilot_form};

/// A sample job sentence for the drafter: the mockup's.
pub const SAMPLE_SENTENCE: &str = "Watch our competitors' launch pages and tell me what changed every morning";

/// When a Pilot wakes: on a message, or on a clock schedule the core routine stores. The event
/// options left the menu: the core routine wakes on `app_start`/`thread_done` only, so nothing Create
/// could write could keep "When a PR opens" — a control that does nothing says less than a removed one.
pub const WAKES: [&str; 5] = ["On message", "Every day 9:00", "Weekdays 9:00", "Mondays 9:00", "Every hour"];
/// The tools a draft can name.
pub const TOOLS: [&str; 5] = ["Browser", "Files", "Terminal", "GitHub", "Mail"];
/// How much a Pilot does on its own (permission modes, not specific tool calls), as T3 Code's
/// runtime modes name them, in the core `permission` words: (word, name, what it means). Narrowest to widest, with
/// read only last: it is the rare one.
pub const MODES: [(&str, &str, &str); 4] = [
    ("ask_first", ASK_FIRST_WORD, "Asks before it changes anything"),
    ("act_then_tell", AUTO_WORD, nova_data::sequence_core::approval::AUTO_ASKS),
    ("full_autonomy", FULL_ACCESS_WORD, "Never stops to ask; every step is logged"),
    ("read_only", READ_ONLY_WORD, "Reads and answers; changes nothing"),
];
/// The mode word of Full access.
pub const FULL: &str = "full_autonomy";
/// A new Pilot's mode until the person picks one: fail closed, like the asks.
pub const DEFAULT_MODE: &str = "ask_first";

/// The core's instructions cap (`pilots::check`); the card's field stops at it and Create fails closed past it.
const INSTRUCTIONS_MAX: usize = 600;
/// The composer's cap: its sentence becomes the first instruction line, so it stops short of the cap by the
/// longest a role's added lines could take.
const SENTENCE_MAX: usize = INSTRUCTIONS_MAX - 160;

/// One role the drafter knows: the words that pick it, the names it offers and what its Pilot starts with.
pub struct RoleDraft {
    /// The big pill on the opening screen.
    pub chip: &'static str,
    /// The sentence the pill drafts from.
    pub example: &'static str,
    /// Word starts that pick this role (a trailing space asks for the whole word).
    words: &'static [&'static str],
    names: &'static [&'static str],
    /// The core hire preset it starts from (`pilot_defaults_get().presets`), when one fits.
    preset: Option<&'static str>,
    /// Its look: a place in [`looks`] (the cast body for its job).
    mark: usize,
    lines: &'static [&'static str],
    tools: &'static [&'static str],
    wakes: &'static str,
}

/// The roles the pills offer, in order.
pub const ROLES: [RoleDraft; 4] = [
    RoleDraft {
        chip: "Research",
        example: "Research a topic I name and report back what you find, with sources",
        words: &[
            "research",
            "find",
            "look up",
            "compar",
            "competitor",
            "watch",
            "monitor",
            "track",
            "news",
            "summar",
            "learn",
            "pric",
        ],
        names: &["Finch", "Sage", "Scout"],
        preset: Some("lead"),
        mark: 2,
        lines: &[
            "Report only what changed or what you found, with links.",
            "Keep it under ten lines.",
            "Say what you could not confirm.",
        ],
        tools: &["Browser"],
        wakes: "On message",
    },
    RoleDraft {
        chip: "Review PRs",
        example: "Review each pull request and point out bugs before it merges",
        words: &["review", "pull request", "pr ", "prs ", "diff", "bug", "test", "audit", "lint", "code "],
        names: &["Lynx", "Proof", "Hawk"],
        preset: Some("reviewer"),
        mark: 7,
        lines: &["Read the change cold and try to break it.", "Report each finding with a failing case."],
        tools: &["GitHub", "Terminal"],
        wakes: "On message",
    },
    RoleDraft {
        chip: "Sort inbox",
        example: "Sort my inbox and draft replies to what needs me",
        words: &["inbox", "email", "mail", "message", "repl", "triage", "sort", "support", "ticket"],
        names: &["Relay", "Courier", "Post"],
        preset: None,
        mark: 10,
        lines: &["Sort new mail into needs you, FYI and done.", "Draft replies, and never send one without asking."],
        tools: &["Mail"],
        wakes: "On message",
    },
    RoleDraft {
        chip: "Ship releases",
        example: "Write the release notes and ship each tagged release",
        words: &["release", "ship", "deploy", "changelog", "version", "tag", "launch", "publish", "notes "],
        names: &["Herald", "Pilot", "Beacon"],
        preset: None,
        mark: 6,
        lines: &["Collect what changed since the last release.", "Write the notes for the people who use the product."],
        tools: &["GitHub", "Terminal"],
        wakes: "On message",
    },
];

/// The role a sentence no keyword picks.
const GENERAL: RoleDraft = RoleDraft {
    chip: "Pilot",
    example: "",
    words: &[],
    names: &["Wren", "Juniper", "Quill"],
    preset: None,
    mark: 0,
    lines: &["Say what you did and what is left."],
    tools: &["Files"],
    wakes: "On message",
};

/// Schedule words, checked in order (a weekday morning is not every day).
const SCHEDULES: [(&[&str], &str); 4] = [
    (&["weekday"], "Weekdays 9:00"),
    (&["every morning", "each morning", "every day", "each day", "daily"], "Every day 9:00"),
    (&["every week", "weekly", "monday"], "Mondays 9:00"),
    (&["every hour", "hourly"], "Every hour"),
];

/// A draft Pilot: everything Create makes it with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    /// The person's sentence, as they sent it.
    pub sentence: String,
    pub name: String,
    /// A place in [`looks`]: the cast body it wears.
    pub mark: usize,
    /// The colour it wears (a palette index): a random offered one until the person picks.
    pub colour: usize,
    /// The core hire preset it starts from.
    pub preset: Option<String>,
    /// Two to four lines.
    pub instructions: String,
    /// The agent id it runs on (claude, codex, ...): the first connected one until a model is picked on the last step.
    pub runs_on: String,
    /// The model picked on the last step, `(name, id)`; none keeps the agent's own default.
    pub model: Option<(String, String)>,
    /// The effort picked with it.
    pub effort: Option<String>,
    /// One of the [`MODES`] words.
    pub permission: String,
    /// One of [`WAKES`].
    pub wakes: String,
    /// Some of [`TOOLS`].
    pub tools: Vec<String>,
    /// Core `ASK_BEFORE` words.
    pub asks_before: Vec<String>,
}

/// What the drafter may look at: the agents it can run on (ids, the first is the default) and the @handles taken.
#[derive(Default)]
pub struct Seen {
    pub agents: Vec<String>,
    pub taken: Vec<String>,
}

/// Finds the role whose keywords best match `sentence`.
fn role_for(sentence: &str) -> &'static RoleDraft {
    let text = format!(
        " {} ",
        sentence.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>()
    );
    let hits = |r: &RoleDraft| r.words.iter().filter(|w| text.contains(&format!(" {w}"))).count();
    ROLES.iter().fold((&GENERAL, 0), |best, r| if hits(r) > best.1 { (r, hits(r)) } else { best }).0
}

/// THE drafter: a sentence (and Regenerate's `attempt`) to a draft with every field filled. Pure and deterministic:
/// the role whose words the sentence holds most (else a general Pilot), the sentence as the first instruction line,
/// a schedule the sentence names, else the role's wake. A model-backed drafter replaces this one function.
pub fn draft(sentence: &str, seen: &Seen, attempt: usize) -> Draft {
    let text = format!(
        " {} ",
        sentence.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>()
    );
    let role = role_for(sentence);
    let wakes = SCHEDULES
        .iter()
        .find(|(words, _)| words.iter().any(|w| text.contains(&format!(" {w}"))))
        .map_or(role.wakes, |s| s.1);
    let first = {
        let s = sentence.trim().trim_end_matches(['.', '!', '?']);
        let s: String = s.chars().take(SENTENCE_MAX).collect();
        let mut c = s.chars();
        c.next().map(|f| format!("{}{}.", f.to_uppercase(), c.as_str())).unwrap_or_default()
    };
    let lines: Vec<&str> = std::iter::once(first.as_str())
        .filter(|l| !l.is_empty())
        .chain(role.lines.iter().copied())
        .take(4)
        .collect();
    let tools: Vec<String> = role.tools.iter().map(|s| s.to_string()).collect();
    Draft {
        sentence: sentence.trim().to_string(),
        name: free_name(role.names, &seen.taken, attempt),
        mark: (role.mark + attempt) % looks().len(),
        colour: random_colour(),
        preset: role.preset.map(str::to_string),
        instructions: lines.join("\n"),
        runs_on: seen.agents.first().cloned().unwrap_or_else(|| "claude".into()),
        model: None,
        effort: None,
        permission: DEFAULT_MODE.to_string(),
        wakes: wakes.to_string(),
        // Fail closed: every irreversible ask starts ON (the person can untick); Email exactly when Mail is a tool.
        asks_before: nova_data::sequence_core::pilots::ASK_BEFORE
            .iter()
            .filter(|w| **w != "email" || tools.iter().any(|t| t == "Mail"))
            .map(|s| s.to_string())
            .collect(),
        tools,
    }
}

/// A colour for a new Pilot, at random: one of the offered colours, drawn
/// from the clock and a counter so two drafts in a row differ.
fn random_colour() -> usize {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as u64);
    let mix = nova_kit::marks::palette::hash(&format!("{nanos}:{}", N.fetch_add(1, Ordering::Relaxed)));
    let offered = nova_kit::marks::OFFERED_COLOURS;
    offered[(mix % offered.len() as u64) as usize]
}

/// The `attempt`-th name of `names` no teammate holds, else the first with the next free number.
fn free_name(names: &[&str], taken: &[String], attempt: usize) -> String {
    use nova_data::sequence_core::teammates::handle_of;
    let free = |n: &String| !taken.contains(&handle_of(n));
    let open: Vec<String> = names.iter().map(|n| n.to_string()).filter(free).collect();
    if !open.is_empty() {
        return open[attempt % open.len()].clone();
    }
    (2..).map(|k| format!("{}{k}", names[0])).find(free).unwrap_or_default()
}

/// Up to three free suggested names for the current job's role, offered as big pills on the name step.
pub fn suggested_names(sentence: &str, taken: &[String]) -> Vec<String> {
    use nova_data::sequence_core::teammates::handle_of;
    let role = role_for(sentence);
    let mut out: Vec<String> = role
        .names
        .iter()
        .map(|n| n.to_string())
        .filter(|n| !taken.contains(&handle_of(n)))
        .collect();
    if out.is_empty() {
        out.push(free_name(role.names, taken, 0));
    }
    out
}

/// A core `ASK_BEFORE` word as its pill says it ("email" is Email).
pub fn ask_label(word: &str) -> String {
    let mut c = word.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}


/// What Create says.
pub const CREATE: &str = "Create Pilot";

/// The flow's state: the draft and its name field.
#[derive(Default)]
pub struct Describe {
    pub draft: Option<Draft>,
    /// The name as it is typed, seeded with the draft's.
    name: Option<Entity<TextField>>,
    /// The flow is open in its focus card over the screen ([`open`]), not as a page.
    pub modal: bool,
}

impl Global for Describe {}

pub fn state(cx: &mut App) -> &mut Describe {
    cx.default_global::<Describe>()
}

/// The focus card, as wide as the first run's, and the air it keeps above and below in the window.
pub const CARD_W: f32 = 560.0;
const MARGIN: f32 = 48.0;
const MARGINS: f32 = 2. * MARGIN;

/// Opens New Pilot as the focus card. Every entry in the app comes here (the sidebar's plus, the New menu, the Pilots
/// list); the route underneath stays.
pub fn open(w: &mut Window, cx: &mut App) {
    reset(cx);
    // A staged scene (605g) opens on its sample.
    take_stage(cx);
    state(cx).modal = true;
    let mut o = crate::pages::modal::overlay_plain(CARD_W, false, |window, cx| card(true, window, cx).into_any_element());
    o.on_close = Some(Rc::new(|_, cx| state(cx).modal = false));
    nova_kit::overlays::open(o, w, cx);
}

/// New Pilot on its own page route (`pilots/new`): the same card, centred in the content column.
pub fn page(window: &mut Window, cx: &mut App) -> Div {
    div()
        .debug_selector(|| "describe".into())
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .pt(u(sp_12))
        .pb(u(sp_12))
        .child(card(false, window, cx))
}

/// The card: its head, the one Pilot form, and its foot with Cancel beside Create Pilot.
fn card(modal: bool, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let d = ensure(cx);
    let name = name_field(&d, cx);
    let named = !name.read(cx).text().trim().is_empty();
    let agents = agents(cx);
    let agent = Some(d.runs_on.clone()).filter(|a| !a.is_empty()).map(|id| {
        let shown = agents.iter().find(|a| a.0 == id).map_or_else(|| first_run::providers(cx).into_iter().find(|p| p.provider == id).map_or(id.clone(), |p| p.name), |a| a.1.to_string());
        (id, shown)
    });
    let shape = pilot_form::Shape {
        prefix: "describe",
        name,
        looks: looks().len(),
        look: d.mark,
        draw: Rc::new(|i, c, size, surface, cx| look_mark(i, Some(c), size, surface, cx)),
        colour: d.colour,
        modes: &first_run::MODES,
        mode: mode_of(&d.permission).map(str::to_string),
        agent,
        model: d.model.as_ref().map(|m| m.1.clone()),
    };
    let on = pilot_form::On {
        look: Rc::new(|i, cx| edit(cx, move |d| d.mark = i)),
        colour: Rc::new(|c, cx| edit(cx, move |d| d.colour = c)),
        mode: Rc::new(|k, cx| edit(cx, move |d| d.permission = first_run::pilot_permission_for_mode(k).unwrap_or(DEFAULT_MODE).to_string())),
        model: Rc::new(|a, m, cx| {
            let word = first_run::models(&a).into_iter().find(|x| x.0 == m).map_or_else(|| m.clone(), |x| x.1);
            edit(cx, move |d| {
                d.model = (m != first_run::DEFAULT_MODEL).then_some((word, m));
                d.runs_on = a;
            })
        }),
    };
    let form = pilot_form::form(shape, on, window, cx);
    let cancel = kcard::quiet(ElementId::Name("describe-cancel".into()), "Cancel").on_click(|_, w, cx| cancel(w, cx));
    let create = Button::decision("describe-create", CREATE, true);
    let create = if named { create.on_click(|_, w, cx| create_pilot(w, cx)) } else { create.disabled() };
    let create_sel = format!("describe-create:{}", if named { "on" } else { "off" });
    let foot = dialog::foot("describe-foot-row", [("describe-cancel".to_string(), cancel)], Some((create_sel, create))).debug_selector(|| "describe-foot".into());
    // The one pop-up shell; on its own page the card keeps the head without the x.
    let head = if modal {
        dialog::head("describe", "New Pilot", None, cx)
    } else {
        div().flex_none().p(u(dialog::PAD)).child(label("New Pilot", dialog::TITLE, t.text1).debug_selector(|| "describe-title".into()))
    };
    let frame = if modal { dialog::surface(cx).debug_selector(|| "describe-card".into()) } else { kcard::frame(cx).bg(t.bg).rounded(u(dialog::RADIUS)).debug_selector(|| "describe-page-card".into()) };
    let frame = frame.w_full().max_w(u(CARD_W)).flex().flex_col();
    // Over a window shorter than the form, the card keeps its head and foot and the form scrolls between them.
    let frame = if modal { frame.max_h(window.viewport_size().height - gpui::px(MARGINS)) } else { frame };
    let body = div().id("describe-scroll").flex_1().min_h_0().overflow_y_scroll().px(u(dialog::PAD)).pt(u(dialog::GAP)).child(form);
    let frame = frame.child(head).child(body).child(foot);
    // The x last, so Tab reaches the form and its actions first.
    if modal { frame.child(dialog::close("describe-close")) } else { frame }
}

/// The name field, seeded with the draft's name: Enter creates, Escape cancels.
fn name_field(d: &Draft, cx: &mut App) -> Entity<TextField> {
    if let Some(f) = state(cx).name.clone() {
        return f;
    }
    let seed = d.name.clone();
    let f = cx.new(|cx| {
        let mut f = TextField::new("Its name", Role::BODY, cx);
        f.set_text(seed, cx);
        f.on_submit(|_, w, cx| create_pilot(w, cx));
        f.on_cancel(cancel);
        f
    });
    state(cx).name = Some(f.clone());
    f
}

/// The form's access for a stored permission word (read only is set on the Pilot's own page).
fn mode_of(permission: &str) -> Option<&'static str> {
    first_run::MODES.iter().map(|m| m.0).find(|k| first_run::pilot_permission_for_mode(k) == Some(permission))
}

/// Cancel: the card closes, or the page goes back to the Pilots list.
fn cancel(w: &mut Window, cx: &mut App) {
    if state(cx).modal {
        nova_kit::overlays::close(w, cx);
    } else {
        super::navigate(Route::SettingsPage("pilots".into()), w, cx);
    }
}

/// Create Pilot: the name typed is checked as the core will keep it, then the Pilot is made.
fn create_pilot(w: &mut Window, cx: &mut App) {
    let typed = state(cx).name.clone().map(|f| f.read(cx).text().trim().to_string()).unwrap_or_default();
    if typed.is_empty() {
        return;
    }
    match nova_data::sequence_core::teammates::check_name(&typed, &taken(cx)) {
        Ok(name) => {
            edit_state(cx, |d| d.name = name);
            make(w, cx);
        }
        Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error(e), cx),
    }
}

/// A fresh flow: a new draft and name field on the next draw.
pub fn reset(cx: &mut App) {
    *state(cx) = Describe::default();
}

/// The draft the form fills in: a free name, every irreversible ask already ON (fail closed).
fn ensure(cx: &mut App) -> Draft {
    if let Some(d) = state(cx).draft.clone() {
        return d;
    }
    let d = drafted_from("", 0, cx);
    state(cx).draft = Some(d.clone());
    d
}

thread_local! {
    /// The scene 605g stages its sample on the next draw.
    static STAGED: Cell<bool> = const { Cell::new(false) };
}

/// Stages New Pilot's sample (two agents installed) for the next draw.
pub fn stage() {
    STAGED.with(|s| s.set(true));
}

/// Two agent programs installed, as a scene's computer has them.
pub fn sample_clis() -> Vec<Cli> {
    let cli = |kind: &str, name: &'static str| Cli {
        kind: kind.into(),
        name: name.into(),
        path: Some(std::path::PathBuf::from(format!("/usr/local/bin/{kind}"))),
        version: None,
        sign_in: clis::SignIn::SignedIn,
        account: None,
        env: vec![],
        cwd: None,
        install: None,
    };
    vec![cli("claude", "Claude Code"), cli("codex", "Codex")]
}

/// Applies a staged scene: two agents installed and a fresh draft.
pub fn take_stage(cx: &mut App) {
    if !STAGED.with(|s| s.replace(false)) {
        return;
    }
    clis::set(cx, sample_clis());
    reset(cx);
    ensure(cx);
}

/// The installed agents, (id, name).
fn agents(cx: &mut App) -> Vec<(String, gpui::SharedString)> {
    super::pilots::agents(cx)
}

/// The @handles the Pilots hold.
fn taken(cx: &mut App) -> Vec<String> {
    use nova_data::sequence_core::teammates::handle_of;
    ui(cx).pilots().iter().flat_map(|c| [handle_of(&c.name), c.slug.to_lowercase()]).collect()
}

fn drafted_from(sentence: &str, attempt: usize, cx: &mut App) -> Draft {
    let seen = Seen {
        agents: agents(cx).into_iter().map(|a| a.0).collect(),
        taken: taken(cx),
    };
    let mut d = draft(sentence, &seen, attempt);
    let chosen = nova_data::api(cx).and_then(|api| api.pilot_defaults_get().ok());
    if let Some(p) = first_run::pilot_permission_for_mode(pilot_form::starting_mode(chosen.as_ref())) {
        d.permission = p.to_string();
    }
    d
}

fn edit_state(cx: &mut App, f: impl FnOnce(&mut Draft)) {
    if let Some(d) = state(cx).draft.as_mut() {
        f(d);
    }
}

/// Changes the draft in place and redraws.
fn edit(cx: &mut App, f: impl FnOnce(&mut Draft)) {
    edit_state(cx, f);
    cx.refresh_windows();
}

/// The looks the talk offers: the twelve Pilot shapes.
pub fn looks() -> &'static [nova_kit::marks::Shape] {
    &nova_kit::marks::Shape::ALL
}

/// Look `i` drawn `size` px on `surface`, in its own colour.
fn look_mark(i: usize, colour: Option<usize>, size: f32, surface: gpui::Hsla, cx: &App) -> AnyElement {
    let spec = MarkSpec { colour, ..mark_spec(i) };
    nova_kit::marks::paint::bot_face(&spec, size, nova_kit::marks::State::Idle, nova_kit::icons::spec_ink(&spec, cx.theme()), surface)
}

/// The face Create hands the core: a preset's, its seed moved to carry shape `i` (the look rides the seed's low part,
/// inside the 32 bits the core keeps).
pub fn mark_spec(i: usize) -> MarkSpec {
    use nova_kit::marks::{pair_of, seed_with, LOOK_SEEDS};
    let p = nova_kit::marks::spec::presets();
    let s = p[i % p.len()].spec;
    let base = s.seed & 0xffff_ffff;
    let seed = base - base % LOOK_SEEDS + seed_with(looks()[i % looks().len()], pair_of(&s).1);
    MarkSpec {
        pattern: None,
        weight: None,
        colour: None,
        look: None,
        seed,
        ..s
    }
}

/// The mark Create hands the core: the look's face in the draft's colour.
pub fn created_spec(d: &Draft) -> MarkSpec {
    MarkSpec { colour: Some(d.colour), ..mark_spec(d.mark) }
}

/// What Create saves as the Pilot's instructions: its lines, as the field holds them. When it wakes is
/// the Pilot's routine and what it can call is its tools list — real fields now, not prose.
pub fn saved_instructions(d: &Draft) -> String {
    d.instructions.trim().to_string()
}

/// The catalogue id (`Connector.extra["catalog"]`) a connector chip grants on, when one is installed.
fn chip_connector(chip: &str) -> Option<&'static str> {
    match chip {
        "GitHub" => Some("github"),
        "Mail" => Some("gmail"),
        _ => None,
    }
}

/// The draft's Wakes word as the Pilot's routine: `check_routine_at` takes a clock time or an
/// every-minutes; "On message" is no routine. The prompt is what the person wrote it should do.
fn routine_of(d: &Draft) -> Option<nova_data::sequence_core::teammates::Routine> {
    use nova_data::sequence_core::teammates::{At, Routine};
    let at = |time: &str, weekdays: Vec<u8>| At {
        time: time.to_string(),
        weekdays,
        since: None,
    };
    let mut r = Routine {
        prompt: d.instructions.trim().to_string(),
        enabled: true,
        ..Routine::default()
    };
    match d.wakes.as_str() {
        "Every day 9:00" => r.at = Some(at("09:00", vec![])),
        "Weekdays 9:00" => r.at = Some(at("09:00", vec![1, 2, 3, 4, 5])),
        "Mondays 9:00" => r.at = Some(at("09:00", vec![1])),
        "Every hour" => r.every_minutes = Some(60),
        _ => return None,
    }
    Some(r)
}

/// A step after `hire_as` failed: the part-made Pilot goes, and the error comes back to the toast.
fn undo(api: &nova_data::Api, id: &str, e: String) -> String {
    let _ = api.teammate_remove(id.to_string());
    e
}

/// Makes the Pilot on the person's data: the preset it starts from, its name, mark and agent, then its
/// instructions, asks and permission, routine and connector grants: every part the card showed. The form asks how
/// much it can do, not which tools, so no hidden tool list is saved, and Full access lifts a
/// preset's (`Store::pilot_set`). A step that fails takes the part-made Pilot with it, so nothing half-set is left.
fn make_real(api: &nova_data::Api, d: &Draft) -> Result<String, String> {
    let presets = api.pilot_defaults_get().map(|x| x.presets).unwrap_or_default();
    let preset = d.preset.as_deref().and_then(|p| presets.iter().find(|t| t.id == p));
    let model = d.model.as_ref().map(|m| m.1.as_str());
    let id = super::real::hire_as(api, preset, &created_spec(d), &d.name, Some(&d.runs_on), model, d.effort.as_deref())?;
    // Full access never stops to ask (Full access means no asks): it keeps no ask-before words.
    let asks: &[String] = if d.permission == FULL { &[] } else { &d.asks_before };
    let profile = serde_json::json!({ "instructions": saved_instructions(d), "ask_before": asks, "permission": d.permission });
    api.pilot_set(&id, &profile).map_err(|e| undo(api, &id, e.message))?;
    api.teammate_routine_set(id.clone(), routine_of(d)).map_err(|e| undo(api, &id, e))?;
    // Full access is every plugin too, not only the tools: each installed connector is switched on for it.
    if d.permission == FULL {
        let all = api.connectors_list(None).map(|v| v.connectors).unwrap_or_default();
        for c in all {
            api.connector_set(c.id, format!("teammate:{id}"), Some(true)).map_err(|e| undo(api, &id, e))?;
        }
        return Ok(id);
    }
    for chip in TOOLS {
        let Some(catalog) = chip_connector(chip) else {
            continue;
        };
        let installed = api
            .connectors_list(None)
            .map(|v| v.connectors)
            .unwrap_or_default()
            .into_iter()
            .find(|c| c.extra.get("catalog").and_then(|v| v.as_str()) == Some(catalog));
        if let Some(c) = installed {
            let on = d.tools.iter().any(|t| t == chip);
            api.connector_set(c.id, format!("teammate:{id}"), Some(on)).map_err(|e| undo(api, &id, e))?;
        }
    }
    Ok(id)
}

/// Create: the Pilot is made (on the person's data, else in the sample), its row joins Direct, its DM opens.
fn make(w: &mut Window, cx: &mut App) {
    let Some(d) = state(cx).draft.clone().filter(|d| !d.name.trim().is_empty()) else {
        return;
    };
    let api = nova_data::api(cx);
    let key = match &api {
        Some(api) => match make_real(api, &d) {
            Ok(id) => id,
            Err(e) => {
                let (line, _) = nova_data::plain_error(&e);
                return nova_kit::overlays::toast(nova_kit::overlays::Toast::error(line), cx);
            }
        },
        None => d.name.trim().to_string(),
    };
    if state(cx).modal {
        nova_kit::overlays::close(w, cx);
    }
    let model = api.clone().map(|api| {
        let mut m = crate::real::sidebar(&api);
        crate::pages::foundations::sidebar_menu::apply(&mut m, cx);
        m
    });
    if let Some(Some(nova)) = w.root::<crate::Nova>() {
        let name = d.name.trim().to_string();
        let route_key = key.clone();
        let spec = created_spec(&d);
        nova.update(cx, move |v, cx| {
            match model {
                Some(m) => v.model = m,
                None if !v.model.direct.iter().any(|r| r.key.as_ref() == key) => {
                    // The new Pilot's row goes after the Pilots already there, above people and groups.
                    let at = v.model.direct.iter().rposition(|r| matches!(r.who, DmWho::Pilot(_))).map_or(0, |i| i + 1);
                    // The same face the card showed: the roster mark `known` fields, like the sidebar's.
                    let who = DmWho::Pilot(nova_kit::icons::pilot(&key, &name, spec));
                    let row = Dm {
                        key: key.into(),
                        who,
                        name: name.into(),
                        status: "Idle".into(),
                        working: false,
                        live: MarkState::Idle,
                        unread: None,
                        presence: None,
                        latest: None,
                    };
                    v.model.direct.insert(at, row);
                }
                None => {}
            }
            v.collapsed.resize(v.model.sections.len(), false);
            v.route = Route::Dm(route_key.into());
            cx.notify();
        });
    }
    reset(cx);
    // The look picked is the bot design its seed carries (`created_spec`): no body to save beside it.
    super::state::update(w, cx, |s| s.reload());
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    /// New Pilot offers the twelve shapes, and the look picked is the shape the made Pilot draws: its seed carries it
    /// through the 32 bits the core keeps, in the picked colour, wearing no cast body.
    #[test]
    fn the_looks_are_the_twelve_shapes_and_the_pick_is_what_the_pilot_draws() {
        use nova_kit::marks::{shape_of, Shape};
        assert_eq!(looks().len(), Shape::ALL.len(), "twelve looks");
        for (i, want) in Shape::ALL.into_iter().enumerate() {
            let d = Draft { mark: i, colour: 15, ..Draft::default() };
            let spec = created_spec(&d);
            let kept = MarkSpec { seed: spec.seed & 0xffff_ffff, ..spec };
            assert_eq!(shape_of(&kept), want, "look {i}");
            assert_eq!(spec.colour, Some(15), "look {i} keeps the colour");
            assert!(nova_kit::marks::body::worn(&spec).is_none(), "look {i} wears no cast body");
        }
    }

    /// New Pilot drawn in a 1404 x 864 window at `route`, after `ready` set the agent programs (`None`: never checked).
    fn open(ready: Option<bool>, route: &str, cx: &mut TestAppContext) -> VisualTestContext {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            reset(cx);
            match ready {
                Some(true) => drop(clis::set(cx, sample_clis())),
                Some(false) => drop(clis::set(cx, vec![])),
                None => {}
            }
        });
        let size = gpui::size(gpui::px(1404.), gpui::px(864.));
        let opts = gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))),
            ..Default::default()
        };
        let route = route.to_string();
        let window = cx.update(|cx| {
            cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new(Route::SettingsPage(route.into()), nova_shell::Chrome::Mac)))
                .unwrap()
        });
        let vcx = VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        vcx
    }

    fn click(vcx: &mut VisualTestContext, sel: &'static str) {
        let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
        vcx.simulate_click(b.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
    }

    fn drafted_now(vcx: &mut VisualTestContext) -> Option<Draft> {
        vcx.update(|_, cx| state(cx).draft.clone())
    }

    fn route(vcx: &mut VisualTestContext) -> Route {
        vcx.update(|w, cx| w.root::<crate::Nova>().flatten().map(|n| n.read(cx).route.clone()).unwrap())
    }

    /// Contract change (chat-style setup gave way to the same 'Make it yours' form as onboarding step 4): New Pilot
    /// is one card holding the first run's form, with no talk, and every choice arrives filled, so Create Pilot is live at once.
    #[gpui::test]
    fn new_pilot_is_the_first_runs_form_with_create(cx: &mut TestAppContext) {
        let mut vcx = open(Some(true), "pilots/new", cx);
        for sel in ["describe-page-card", "describe-form", "describe-face", "describe-pilot-name", "describe-looks", "describe-colours", "describe-model", "describe-foot", "describe-cancel", "describe-create:on"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{sel} drawn");
        }
        for talk in ["describe-question", "describe-input", "describe-feed", "describe-progress"] {
            assert!(vcx.debug_bounds(talk).is_none(), "no talk: {talk}");
        }
        let d = drafted_now(&mut vcx).expect("a draft");
        assert!(!d.name.is_empty(), "a free name arrives filled: {d:?}");
        let mode = mode_of(&d.permission).expect("the access arrives on one of the three");
        assert!(vcx.debug_bounds(Box::leak(format!("describe-mode-{mode}:on").into_boxed_str())).is_some(), "and shows it");
        let face = crate::pages::foundations::pilot_form::per_row(looks().len());
        assert!(face >= 1, "control: the looks fall in rows");
    }

    /// A new Pilot starts on the autonomy already chosen for Pilots, and the form shows it picked.
    #[gpui::test]
    fn new_pilot_starts_on_the_autonomy_already_chosen(cx: &mut TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("describe-full-kept"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mut defaults = api.pilot_defaults_get().unwrap();
        defaults.permission = serde_json::from_value(serde_json::json!("act_then_tell")).ok();
        api.pilot_defaults_set(&defaults).unwrap();
        let mut vcx = open(Some(true), "pilots/new", cx);
        assert_eq!(vcx.update(|_, cx| ensure(cx).permission), "act_then_tell", "control: Auto chosen, a new Pilot starts on Auto");
        assert!(vcx.debug_bounds("describe-mode-auto:on").is_some(), "the form shows Auto");
        defaults.permission = serde_json::from_value(serde_json::json!(FULL)).ok();
        api.pilot_defaults_set(&defaults).unwrap();
        let mut vcx = open(Some(true), "pilots/new", cx);
        assert_eq!(vcx.update(|_, cx| ensure(cx).permission), FULL, "Full access, chosen once, is where a new Pilot starts");
        assert!(vcx.debug_bounds("describe-mode-skip:on").is_some(), "the form shows it picked");
    }

    /// One default for both forms (coordinator, Nov 29: "Use one default for both, set in one place, and add a test"):
    /// the first run and New Pilot, on the same workspace, start on the same access, for a workspace that never chose
    /// (the core's Full access) and once Auto is chosen for new Pilots.
    #[gpui::test]
    fn the_first_run_and_new_pilot_start_on_one_access(cx: &mut TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("describe-one-access"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let first = |api: &nova_data::Api| first_run::load(&api.store.lock().unwrap(), Vec::new()).mode.unwrap();
        let on = |vcx: &mut VisualTestContext, mode: &str| vcx.debug_bounds(Box::leak(format!("describe-mode-{mode}:on").into_boxed_str())).is_some();
        let fresh = first(&api);
        assert_eq!(fresh, "skip", "control: a workspace that never chose starts on Full access");
        let mut vcx = open(Some(true), "pilots/new", cx);
        assert!(on(&mut vcx, &fresh), "New Pilot starts where the first run does: {fresh}");
        let mut defaults = api.pilot_defaults_get().unwrap();
        defaults.permission = serde_json::from_value(serde_json::json!("act_then_tell")).ok();
        api.pilot_defaults_set(&defaults).unwrap();
        let chosen = first(&api);
        assert_eq!(chosen, "auto", "Auto chosen for new Pilots is where the first run starts");
        let mut vcx = open(Some(true), "pilots/new", cx);
        assert!(on(&mut vcx, &chosen), "and where New Pilot starts");
    }

    /// New Pilot's line under the access pills is whole: at the full and the smallest window, at Default and Large
    /// text, each mode's line wraps inside the card (Auto's ran past the card's right edge, cut). Control: Auto's line is
    /// wider than the card, so it is two lines or more.
    #[gpui::test]
    fn new_pilots_access_line_is_whole_inside_the_card(cx: &mut TestAppContext) {
        use nova_kit::typeface::TextSize;
        let mut vcx = open(Some(true), "pilots/new", cx);
        let mut bad = Vec::new();
        for (w, h) in [(1404., 864.), (720., 480.)] {
            for size in [TextSize::Default, TextSize::Large] {
                vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
                vcx.update(|w, cx| {
                    nova_kit::theme::set_text_size(size, cx);
                    w.draw(cx).clear(cx);
                });
                vcx.run_until_parked();
                // As a person would: the access line scrolled into view on a short window.
                let card = vcx.debug_bounds("describe-page-card").expect("the card").center();
                vcx.simulate_event(gpui::ScrollEvent { position: card, delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-900.))), ..Default::default() });
                vcx.update(|w, cx| w.draw(cx).clear(cx));
                vcx.run_until_parked();
                for (key, _, _, line) in first_run::MODES {
                    let off: &'static str = Box::leak(format!("describe-mode-{key}:off").into_boxed_str());
                    if vcx.debug_bounds(off).is_some() {
                        click(&mut vcx, off);
                    }
                    let at = format!("{w}x{h} {size:?} {key}");
                    bad.extend(pilot_form::line_faults(&mut vcx, "describe", "describe-page-card", line, &at));
                    if key == "auto" {
                        bad.extend(pilot_form::wraps(&mut vcx, "describe", &at));
                    }
                }
            }
        }
        vcx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// Create Pilot makes it as the form shows it on the sample: the look, colour and access picked, the name typed; the
    /// Direct row joins, its DM opens, and the flow is fresh again. Before it nothing was made.
    #[gpui::test]
    fn create_makes_the_pilot_as_the_form_shows_it(cx: &mut TestAppContext) {
        let mut vcx = open(Some(true), "pilots/new", cx);
        let rows = |vcx: &mut VisualTestContext| {
            vcx.update(|w, cx| w.root::<crate::Nova>().flatten().unwrap().read(cx).model.direct.iter().map(|d| d.name.to_string()).collect::<Vec<_>>())
        };
        click(&mut vcx, "describe-look-2:off");
        // A new Pilot's colour is random, so the pick is tested from a known start: the draft holds the first colour
        // (one run in twelve drew the fourth at random, its swatch was already on and the click found no `:off`), and
        // a press picks the fourth.
        let (held, c) = (pilot_form::palette()[0], pilot_form::palette()[3]);
        vcx.update(|_, cx| edit(cx, |d| d.colour = held));
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        click(&mut vcx, Box::leak(format!("describe-colour-{c}:off").into_boxed_str()));
        click(&mut vcx, "describe-mode-auto:off");
        click(&mut vcx, "describe-pilot-name");
        vcx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
        vcx.simulate_input("Marlow");
        let d = drafted_now(&mut vcx).unwrap();
        assert_eq!((d.mark, d.colour, d.permission.as_str()), (2, c, "act_then_tell"), "the picks are the draft's");
        assert!(!rows(&mut vcx).contains(&"Marlow".to_string()), "nothing is made before Create");
        click(&mut vcx, "describe-create:on");
        let rows = rows(&mut vcx);
        assert_eq!(rows.iter().filter(|n| *n == "Marlow").count(), 1, "one Direct row: {rows:?}");
        assert_eq!(route(&mut vcx), Route::Dm("Marlow".into()), "its DM opens");
        assert!(drafted_now(&mut vcx).is_none(), "the flow is fresh again");
    }

    /// A box of blanks counts as no name: Create waits, and Enter makes nothing.
    #[gpui::test]
    fn whitespace_is_not_a_name(cx: &mut TestAppContext) {
        let mut vcx = open(Some(true), "pilots/new", cx);
        assert!(vcx.debug_bounds("describe-create:on").is_some(), "control: live with the name it arrives with");
        click(&mut vcx, "describe-pilot-name");
        vcx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a backspace space space" } else { "ctrl-a backspace space space" });
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("describe-create:off").is_some(), "Create waits for a name");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(route(&mut vcx), Route::SettingsPage("pilots/new".into()), "Enter makes nothing");
    }

    /// Cancel on the page goes back to the Pilots list; in the card it closes the card.
    #[gpui::test]
    fn cancel_leaves_without_making_anything(cx: &mut TestAppContext) {
        let mut vcx = open(Some(true), "pilots/new", cx);
        click(&mut vcx, "describe-cancel");
        assert_eq!(route(&mut vcx), Route::SettingsPage("pilots".into()));
        vcx.update(super::super::open_new_pilot);
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("describe-card").is_some(), "control: the card is open");
        click(&mut vcx, "describe-cancel");
        nova_kit::motion::run_out();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(vcx.debug_bounds("describe-card").is_none(), "Cancel closes it");
    }

    /// Each new draft wears a colour drawn from the
    /// offered ones, its look drawn in it, and Create hands that colour on.
    #[test]
    fn a_new_pilot_gets_a_random_offered_colour() {
        let seen: std::collections::BTreeSet<usize> = (0..40).map(|_| draft("", &Seen::default(), 0).colour).collect();
        let offered: Vec<usize> = super::super::pilots::colour_choices().collect();
        assert!(seen.iter().all(|c| offered.contains(c)), "only offered colours: {seen:?}");
        assert!(seen.len() > 1, "not one fixed colour: {seen:?}");
        let d = draft("", &Seen::default(), 0);
        assert_eq!(created_spec(&d).colour, Some(d.colour), "Create hands the colour on");
    }

    /// Every draft fails closed: the four irreversible asks start ON, Email too exactly when the Mail tool is.
    #[gpui::test]
    fn every_preset_draft_asks_before_delete_publish_spend_and_merge(_cx: &mut TestAppContext) {
        let seen = Seen {
            agents: vec!["claude".into()],
            taken: vec![],
        };
        for (chip, s) in ROLES.iter().map(|r| (r.chip, r.example)).chain([("Pilot", "Help me plan the offsite")]) {
            for attempt in [0, 1, 2] {
                let d = draft(s, &seen, attempt);
                for ask in ["delete", "publish", "spend", "merge"] {
                    assert!(d.asks_before.iter().any(|a| a == ask), "{chip} (try {attempt}): {ask} starts ON: {:?}", d.asks_before);
                }
                assert_eq!(
                    d.asks_before.iter().any(|a| a == "email"),
                    d.tools.iter().any(|t| t == "Mail"),
                    "{chip} (try {attempt}): Email is ON exactly when Mail is: {:?}",
                    d.asks_before
                );
            }
        }
    }

    /// The drafter on its own: every role's sentence and one no keyword picks, all fields filled.
    #[gpui::test]
    fn the_drafter_fills_every_field(_cx: &mut TestAppContext) {
        let seen = Seen {
            agents: vec!["codex".into()],
            taken: vec!["finch".into()],
        };
        for s in ROLES.iter().map(|r| r.example).chain(["Help me plan the offsite", ""]) {
            let d = draft(s, &seen, 0);
            assert!(
                !d.name.is_empty() && d.name != "Finch" && !d.instructions.is_empty() && d.runs_on == "codex" && WAKES.contains(&d.wakes.as_str()),
                "{s}: {d:?}"
            );
            assert!(!d.tools.is_empty() && !d.asks_before.is_empty(), "{s}: {d:?}");
        }
    }

    /// The New Pilot entries in `src`'s code (its test module cut off): each "pilots/new..." route literal and each
    /// `open_new_pilot` call, as (kind, the literal or the call).
    fn entries_in(src: &str) -> Vec<(&'static str, String)> {
        let inline = |i: &usize| src[i + 12..].trim_start().starts_with("mod ") && src[i + 12..].lines().find(|l| !l.trim().is_empty()).is_some_and(|l| l.trim_end().ends_with('{'));
        let code = src.match_indices("#[cfg(test)]").map(|(i, _)| i).find(inline).map_or(src, |i| &src[..i]);
        let mut out = Vec::new();
        for (i, _) in code.match_indices("\"pilots/new") {
            let end = code[i + 1..].find('"').map_or(code.len(), |j| i + 2 + j);
            out.push(("route", code[i..end].to_string()));
        }
        for _ in code.matches("open_new_pilot") {
            out.push(("call", "open_new_pilot".to_string()));
        }
        out
    }

    /// Every .rs file under native/'s crates' src, by its path from native/.
    fn native_sources() -> Vec<(String, String)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let mut todo: Vec<std::path::PathBuf> = ["app", "data", "kit", "scenes", "shell", "surfaces"].iter().map(|c| root.join(c).join("src")).collect();
        let mut out = Vec::new();
        while let Some(dir) = todo.pop() {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let rel = p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                    out.push((rel, std::fs::read_to_string(&p).unwrap_or_default()));
                }
            }
        }
        out
    }

    /// ui-r4 finding 17 (keep one flow and fix it): every way into New Pilot, found by a scan of native/'s code,
    /// names the one flow: the bare "pilots/new" route or `open_new_pilot`, never a step route of a second flow.
    #[gpui::test]
    fn every_new_pilot_entry_opens_the_one_flow(cx: &mut TestAppContext) {
        let planted = entries_in("#[cfg(test)]\nmod t;\nfn a() { go(\"pilots/new/look\"); open_new_pilot(w, cx) }\n#[cfg(test)]\nmod tests {\n fn t() { \"pilots/new/x\" }\n}");
        assert_eq!(planted, [("route", "\"pilots/new/look\"".to_string()), ("call", "open_new_pilot".to_string())]);
        let found: Vec<(String, &'static str, String)> = native_sources().into_iter().flat_map(|(f, s)| entries_in(&s).into_iter().map(move |(k, e)| (f.clone(), k, e))).collect();
        for file in ["shell/src/sidebar.rs", "scenes/src/pages/factory/mod.rs", "scenes/src/chat/add.rs", "scenes/src/pages/settings/pilots.rs"] {
            assert!(found.iter().any(|(f, ..)| f == file), "the scan finds the entry in {file}: {found:?}");
        }
        for (file, kind, e) in &found {
            assert!(*kind == "call" || e == "\"pilots/new\"", "{file}: {e} is not the one flow's route");
        }
        for ready in [Some(true), Some(false), None] {
            let mut vcx = open(ready, "pilots/new", cx);
            assert!(vcx.debug_bounds("describe-foot").is_some() && vcx.debug_bounds("hire-step").is_none(), "{ready:?}: the route draws the one flow");
            for (from, how) in [("pilots", "call"), ("general", "route")] {
                let mut vcx = open(ready, from, cx);
                vcx.update(|w, cx| match how {
                    "call" => super::super::open_new_pilot(w, cx),
                    _ => super::super::sheet::open_for(&Route::SettingsPage("pilots/new".into()), &Route::Home, w, cx).then_some(()).unwrap(),
                });
                vcx.run_until_parked();
                assert!(vcx.debug_bounds("describe-card").is_some() && vcx.debug_bounds("hire-step").is_none(), "{ready:?} {how}: the focus card");
                vcx.update(nova_kit::overlays::close);
                vcx.run_until_parked();
            }
        }
    }

}
