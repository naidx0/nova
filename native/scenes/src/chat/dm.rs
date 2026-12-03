//! DM header status (COMPONENTS A, 105 to 110) and the Pilot's status card (107): its face, name and state, Stop while
//! it runs, and the run's newest steps. The card lives on the overlay layer (Escape closes it, focus returns, a route
//! change closes it) and hangs from the Pilot's live face on the working line. Its settings live in Details.
//!
//! On the person's store every choice is the pilot's: the model goes to its profile (`teammate_save`); autonomy, ask
//! before, sandbox and spend limit to its pilot fields (`pilot_set`); memory to the DM's chat (`memory_temporary`:
//! off means the chat neither reads nor writes notes).

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, AppContext, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::serde_json::{json, Value};
use nova_data::sequence_core::approval::Mode;
use nova_data::sequence_core::pilots::Permission;
use nova_data::sequence_core::teammates::{Draft, Teammate};
use nova_data::Api;
use crate::pages::settings::data::{ASK_FIRST_WORD, AUTO_WORD, FULL_ACCESS_WORD, READ_ONLY_WORD};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix, Button, PillSize};
use nova_kit::controls::focus::KeyRing;
use nova_kit::overlays::{self, Align, Lead, MenuEntry, MenuItem, Overlay, Placement, Rect, Side};
use nova_kit::typeface::{label, Role};
use nova_kit::units::HEADER_H;
use nova_kit::{live_mark, u, ActiveTheme};

use super::view::{sandboxes, ThreadView};
use crate::pages::foundations::composer::OnPick;

pub const ID: &str = "dm-status";
/// Wide enough that the Pilot's current work reads in full.
const WIDTH: f32 = 400.0;
/// Autonomy by permission index (ask first, act then tell, read only, full autonomy); the menu offers all but read only.
/// One vocabulary with creation and Settings (`settings::data::PILOT_PERMISSIONS`; DECISIONS "Approvals"): Auto is
/// act_then_tell and Full access is full_autonomy.
pub const AUTONOMY: [&str; 4] = [ASK_FIRST_WORD, AUTO_WORD, READ_ONLY_WORD, FULL_ACCESS_WORD];
/// Auto wears the shield the first run gives it: a check of its own read as the menu's tick.
const AUTONOMY_MENU: [(usize, &str); 3] = [(0, "eye"), (1, "shield-check"), (3, "spark")];
/// The Always-ask-before chips: the stored word and its label.
pub const ASK_CHIPS: [(&str, &str); 3] = [("email", "Sending email"), ("merge", "Merging"), ("spend", "Spending")];

/// A DM's Pilot: its autonomy (an index in [`AUTONOMY`]), where its work runs, the monthly spend limit (`None`: off),
/// whether the chat uses memory, what it always asks before, how many notes its memory holds and its tools.
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub permission: usize,
    pub sandbox: SharedString,
    pub spend: Option<f64>,
    pub memory: bool,
    pub ask_before: Vec<String>,
    pub notes: usize,
    pub tools: Vec<String>,
}

impl Default for Prefs {
    /// The 107 sample: Auto, this computer, no limit, memory on, asking before all three.
    fn default() -> Self {
        Prefs {
            permission: 1,
            sandbox: sandboxes()[0].into(),
            spend: None,
            memory: true,
            ask_before: ASK_CHIPS.iter().map(|(w, _)| w.to_string()).collect(),
            notes: 1284,
            tools: vec!["gmail".into(), "notion".into(), "x".into()],
        }
    }
}

/// "Gmail, Notion, X": the tools by name, at most three, then how many more.
pub fn tools_label(tools: &[String]) -> String {
    if tools.is_empty() {
        return "None".into();
    }
    let name = |s: &String| {
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
    };
    let mut out: Vec<String> = tools.iter().take(3).map(name).collect();
    if tools.len() > 3 {
        out.push(format!("{} more", tools.len() - 3));
    }
    out.join(", ")
}

/// "1,284".
pub fn count_label(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Where work can run: this computer, the cloud, and the pilot's own place when it names another.
pub fn sandbox_options(current: &str) -> Vec<SharedString> {
    let mut v: Vec<SharedString> = sandboxes().iter().map(|s| SharedString::from(*s)).collect();
    if !v.iter().any(|s| s.as_ref() == current) {
        v.push(current.to_string().into());
    }
    v
}

/// The spend limits offered: off, $50 and $150 a month, and the pilot's own when it set another.
pub fn spend_options(current: Option<f64>) -> Vec<Option<f64>> {
    let mut v = vec![None, Some(50.0), Some(150.0)];
    if !v.contains(&current) {
        v.push(current);
        nova_data::sequence_core::sort::by(&mut v, &|a, b| a.unwrap_or(0.0).total_cmp(&b.unwrap_or(0.0)));
    }
    v
}

/// "Off", "$50 a month".
pub fn spend_label(v: Option<f64>) -> String {
    match v {
        None => "Off".into(),
        Some(x) if x.fract() == 0.0 => format!("${} a month", x as i64),
        Some(x) => format!("${x:.2} a month"),
    }
}

const STORED_PERMISSIONS: [&str; 4] = ["ask_first", "act_then_tell", "read_only", "full_autonomy"];

/// A pilot's saved settings, and its DM chat's memory switch.
pub fn load_prefs(api: &Api, pilot: &Teammate, thread: Option<i64>) -> Prefs {
    let c = &pilot.pilot;
    let permission = match c.permission {
        Some(Permission::AskFirst) => 0,
        Some(Permission::ActThenTell) => 1,
        Some(Permission::ReadOnly) => 2,
        Some(Permission::FullAutonomy) => 3,
        // No pilot permission: the profile's approval, else the chat's mode (Auto by default).
        None => match pilot.approval {
            Some(Mode::Ask) => 0,
            _ => 1,
        },
    };
    let sandbox = c.sandbox.clone().unwrap_or_else(|| sandboxes()[0].to_string()).into();
    let memory = thread.is_none_or(|id| !temporary(api, id, None));
    let notes = api.teammate_memory_list(pilot.id.clone()).map(|m| m.len()).unwrap_or(0);
    let tools = pilot.tools.clone().unwrap_or_default();
    Prefs { permission, sandbox, spend: c.spend_cap_month_usd, memory, ask_before: c.ask_before.clone(), notes, tools }
}

/// The DM chat's temporary switch (memapi `memory_temporary`): sets it when `on` is given, and returns it.
fn temporary(api: &Api, chat: i64, on: Option<bool>) -> bool {
    let mut args = json!({ "chat": chat });
    if let Some(on) = on {
        args["on"] = Value::Bool(on);
    }
    let s = api.store.lock().unwrap();
    nova_data::sequence_core::memapi::call(&s, "memory_temporary", &args).ok().and_then(|v| v["on"].as_bool()).unwrap_or(false)
}

/// What a changed row writes to the store.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Permission(usize),
    Sandbox(SharedString),
    Spend(Option<f64>),
    Memory(bool),
    /// A model by its catalogue name ("Sonnet 5.5") and the effort picked with it (a registry id; none keeps the
    /// pilot's own).
    Model(SharedString, Option<String>),
    /// [`Change::Model`] for a picked row: its agent and model id travel with it, so its name is never looked up (1102).
    ModelIds(SharedString, (String, String), Option<String>),
    /// What it always asks before (`email`, `merge`, `spend`).
    AskBefore(Vec<String>),
    /// No model of its own: the agent's applies (CM2, "Agent default").
    AgentDefault,
}

/// Saves one DM setting for `pilot` (the DM's thread for memory). An error is one short line.
pub fn save(api: &Api, pilot: &str, thread: Option<i64>, change: &Change) -> Result<(), String> {
    let patch = match change {
        Change::Permission(i) => json!({ "permission": STORED_PERMISSIONS[(*i).min(3)] }),
        Change::AskBefore(words) => json!({ "ask_before": words }),
        // This computer is the default: stored as no sandbox, so it reads as "This PC" or "This Mac" wherever it opens.
        Change::Sandbox(s) if s.as_ref() == sandboxes()[0] => json!({ "sandbox": null }),
        Change::Sandbox(s) => json!({ "sandbox": s.as_ref() }),
        Change::Spend(v) => json!({ "spend_cap_month_usd": v }),
        Change::Memory(on) => {
            let Some(id) = thread else { return Err("This chat has no messages yet.".into()) };
            temporary(api, id, Some(!on));
            return Ok(());
        }
        Change::Model(name, effort) => return save_model(api, pilot, name, None, effort.as_deref()),
        Change::ModelIds(name, ids, effort) => return save_model(api, pilot, name, Some(ids.clone()), effort.as_deref()),
        Change::AgentDefault => return save_agent_default(api, pilot),
    };
    api.pilot_set(pilot, &patch).map(|_| ()).map_err(|e| e.message)
}

/// The pilot's model by its catalogue name: the profile's agent and model change, everything else stays.
fn save_model(api: &Api, pilot: &str, name: &str, ids: Option<(String, String)>, effort: Option<&str>) -> Result<(), String> {
    let t = api.teammates_list(None).ok().and_then(|ts| ts.into_iter().find(|t| t.id == pilot)).ok_or("That Pilot is gone.")?;
    let current = t.model.as_deref().map(|m| (t.agent.as_str(), m));
    let (agent, model) = ids.or_else(|| super::turn::model_ids_from(name, current)).ok_or_else(|| format!("{name} is not in the model list."))?;
    let draft = |effort: Option<String>| Draft {
        name: t.name.clone(),
        role: t.role.clone(),
        color: t.color.clone(),
        head: t.head,
        agent: agent.clone(),
        model: Some(model.clone()),
        effort,
        routing: t.routing.clone(),
        tools: t.tools.clone(),
    };
    // The picked effort, else the pilot's own; a model that does not take it saves without one.
    api.teammate_save(draft(effort.map(str::to_string).or(t.effort.clone())), Some(t.id.clone()), None)
        .or_else(|_| api.teammate_save(draft(None), Some(t.id.clone()), None))
        .map(|_| ())
}

/// The pilot keeps its agent and drops its own model, so the agent's applies.
fn save_agent_default(api: &Api, pilot: &str) -> Result<(), String> {
    let t = api.teammates_list(None).ok().and_then(|ts| ts.into_iter().find(|t| t.id == pilot)).ok_or("That Pilot is gone.")?;
    let draft = Draft {
        name: t.name.clone(),
        role: t.role.clone(),
        color: t.color.clone(),
        head: t.head,
        agent: t.agent.clone(),
        model: None,
        effort: t.effort.clone(),
        routing: t.routing.clone(),
        tools: t.tools.clone(),
    };
    api.teammate_save(draft, Some(t.id.clone()), None).map(|_| ())
}

/// What the header's model slot says when the Pilot has no pick (council CM2).
pub const AGENT_DEFAULT: &str = "Agent default";
pub const SAVE_AS_PILOTS: &str = "Save as this Pilot's model";
/// The tail of a default model's name: "Opus 5.5 (default)".
pub const DEFAULT_TAIL: &str = " (default)";

/// A Pilot with no model picked runs its agent's default, the registry's first model; it is named with
/// DEFAULT_TAIL, never left blank. None only when the registry lists no models for `agent`.
pub fn default_model_word(agent: &str) -> Option<SharedString> {
    let list = Api::list_models();
    let m = list.provider(agent).and_then(|p| p.models.first())?;
    let name = m.label.clone().unwrap_or(m.name.clone());
    // The shipped default row is already "Opus 5.5 (default)": one tail, never two.
    Some(if name.ends_with(DEFAULT_TAIL) { name.into() } else { format!("{name}{DEFAULT_TAIL}").into() })
}

/// The DM header's words: the agent it runs on (logo and name), then the model in muted text.
#[derive(Clone, Debug, PartialEq)]
pub struct RunsOn {
    pub agent: SharedString,
    pub model: SharedString,
    /// The agent's program id ("claude"), which keys its model list and its logo.
    pub id: SharedString,
    /// True while no model is picked: the agent's applies.
    pub default: bool,
}

impl RunsOn {
    /// What the header draws after the agent's logo (just the icon and then the model name, not
    /// both): the picked model, or with none the agent's default (its first listed) model; never the agent's name.
    pub fn shown(&self) -> SharedString {
        if !self.default {
            return self.model.clone();
        }
        default_model_word(&self.id).unwrap_or_else(|| self.model.clone())
    }
}

/// "Runs on <agent>  <model>" for a thread: a real thread reads its agent and whether a model is picked; a sample's
/// agent follows its model's provider.
pub fn runs_on(m: &super::data::ThreadModel) -> RunsOn {
    let (id, model, default) = match m.real.as_ref() {
        Some(r) if r.model.is_none() => (r.agent.clone(), SharedString::from(AGENT_DEFAULT), true),
        Some(r) => (r.agent.clone(), m.model.clone(), false),
        None => {
            let id = match nova_kit::catalog::provider_of(&m.model) {
                Some(nova_kit::catalog::Provider::OpenAI) => "codex",
                Some(nova_kit::catalog::Provider::Cursor) => "cursor",
                Some(nova_kit::catalog::Provider::Xai) => "grok",
                Some(nova_kit::catalog::Provider::Google) => "gemini",
                _ => "claude",
            };
            (id.to_string(), m.model.clone(), false)
        }
    };
    let agent = nova_data::sequence_core::detect::KNOWN.iter().find(|k| k.0 == id).map_or_else(|| nova_kit::catalog::Provider::parse(&id).map_or(id.as_str(), |p| p.product()), |k| k.1);
    RunsOn { agent: agent.to_string().into(), model, id: id.into(), default }
}

/// The effort level a thread runs at: its own pick, else the composer's, else the model's recommended one. The Model row
/// shows it and the model menu checks it, so the two never disagree.
pub fn thread_level(v: &ThreadView, cx: &App) -> Option<crate::pages::foundations::composer::Level> {
    let shown = runs_on(&v.model).shown();
    let name = shown.strip_suffix(DEFAULT_TAIL).unwrap_or(&shown);
    let levels = crate::pages::foundations::composer::levels_of(name);
    v.model
        .real
        .as_ref()
        .and_then(|r| r.effort.as_deref())
        .and_then(|id| levels.iter().find(|l| l.id.as_ref() == id))
        .or_else(|| v.composer.read(cx).effort.and_then(|ix| levels.get(ix)))
        .or_else(|| levels.iter().find(|l| l.recommended))
        .cloned()
}

/// The Model row's picker (orchestrator, Nov 22: one model picker everywhere): the app's one model selector, the same
/// component the chat box opens, with this thread's two rows of its own as the selector's hooks: "Agent default" and
/// "Save as this Pilot's model" (CM2). A pick changes this thread only; the save row stores the current choice on the Pilot.
pub fn model_picker(view: &Entity<ThreadView>, cx: &App) -> (SharedString, crate::pages::foundations::composer::OnPick, crate::pages::foundations::model_menu::Hooks) {
    let ro = runs_on(&view.read(cx).model);
    let (pv, dv, sv) = (view.clone(), view.clone(), view.clone());
    let on_pick: crate::pages::foundations::composer::OnPick = std::rc::Rc::new(move |name, _, effort, ids, _, cx| pick_row_at(&pv, Some(name), ids, Some(effort), cx));
    let hooks = crate::pages::foundations::model_menu::Hooks {
        on_save: Some(std::rc::Rc::new(move |_, cx| save_to_pilot(&sv, cx))),
        on_default: Some(std::rc::Rc::new(move |_, _, _, cx| pick_for_thread(&dv, None, cx))),
        at_default: ro.default,
        ids: thread_ids(&view.read(cx).model),
        level: thread_level(view.read(cx), cx).map(|l| l.id),
        access: None,
        offer: None,
    };
    (if ro.default { SharedString::default() } else { ro.model }, on_pick, hooks)
}

/// The Details Autonomy row's last row: the rest of the Pilot's settings, on its page in Settings.
pub const MORE_SETTINGS: &str = "More settings";

/// The Details Autonomy row's menu (no second panel repeating Model and Autonomy over
/// Details): the three choices, a pick saved at once, then "More settings" for the rest.
pub fn autonomy_entries(view: &Entity<ThreadView>, cx: &mut App) -> Vec<MenuEntry> {
    let now = view.read(cx).prefs.permission;
    let mut out: Vec<MenuEntry> = AUTONOMY_MENU
        .iter()
        .map(|&(i, glyph)| {
            let v = view.clone();
            let lead = Lead::Icon(if now == i { "check" } else { glyph });
            MenuEntry::Item(MenuItem::new(format!("dm-autonomy-pick-{i}"), lead, AUTONOMY[i]).on_select(move |_, cx| {
                v.update(cx, |v, cx| {
                    v.prefs.permission = i;
                    cx.notify();
                });
                persist(&v, Change::Permission(i), cx);
            }))
        })
        .collect();
    out.push(MenuEntry::Divider);
    let v = view.clone();
    out.push(MenuEntry::Item(MenuItem::new("dm-autonomy-more", Lead::None, MORE_SETTINGS).on_select(move |w, cx| open_pilot_settings(&v, w, cx))));
    out
}

/// A header pick: this thread's model only (`None`: the agent's default). The Pilot is not touched.
pub fn pick_for_thread(view: &Entity<ThreadView>, name: Option<SharedString>, cx: &mut App) {
    let ids = name.as_ref().and_then(|n| super::turn::model_ids(n));
    pick_row(view, name, ids, cx)
}

/// [`pick_for_thread`] for a menu row that carries its agent and model id.
pub fn pick_row(view: &Entity<ThreadView>, name: Option<SharedString>, ids: Option<(String, String)>, cx: &mut App) {
    pick_row_at(view, name, ids, None, cx)
}

/// [`pick_row`] at the menu's picked level (`effort`, an index into the model's levels; `None`: its default). Details
/// once dropped the level, so the row, its check and the next turn kept the old one.
pub fn pick_row_at(view: &Entity<ThreadView>, name: Option<SharedString>, ids: Option<(String, String)>, effort: Option<usize>, cx: &mut App) {
    let api = nova_data::api(cx);
    let thread = view.read(cx).model.real.as_ref().and_then(|r| r.thread_id);
    let ids = ids.or_else(|| name.as_ref().and_then(|n| super::turn::model_ids(n)));
    let level = name.as_ref().zip(effort).and_then(|(n, e)| super::turn::effort_id(n, e));
    view.update(cx, |v, cx| {
        match &name {
            Some(n) => {
                v.model.model = n.clone();
                v.model.model_icon = nova_kit::catalog::model_icon(n).unwrap_or("");
                if let (Some(r), Some((agent, model))) = (v.model.real.as_mut(), ids.as_ref()) {
                    r.agent = agent.clone();
                    r.model = Some(model.clone());
                    r.effort = level.clone();
                }
                // The box runs the thread's next turn: it takes the model and level as its own selector would.
                let icon = v.model.model_icon;
                v.composer.update(cx, |c, cx| {
                    c.config.model = n.clone();
                    c.config.model_icon = icon;
                    c.effort = effort;
                    if let Some((agent, _)) = ids.as_ref() {
                        c.runner = Some(agent.clone().into());
                    }
                    c.set_chip_muted(false, cx);
                });
            }
            None => {
                let agent = runs_on(&v.model).agent;
                v.model.model = agent;
                if let Some(r) = v.model.real.as_mut() {
                    r.model = None;
                    r.effort = None;
                }
            }
        }
        cx.notify();
    });
    if let (Some(api), Some(id), Some((agent, model))) = (api, thread, ids) {
        if let Err(e) = api.turn_switch_model(id, &agent, &model, level.as_deref()) {
            crate::pages::home::backend::fail(e.message, cx);
        }
    }
}

/// "Save as this Pilot's model": the header's current choice goes on the Pilot's profile (its model field).
pub fn save_to_pilot(view: &Entity<ThreadView>, cx: &mut App) {
    let ro = runs_on(&view.read(cx).model);
    let change = match thread_ids(&view.read(cx).model) {
        _ if ro.default => Change::AgentDefault,
        // The thread's own agent and model ids (1117): a twin row reading the same name saves itself, not the first.
        Some(ids) => Change::ModelIds(ro.model, ids, None),
        None => Change::Model(ro.model, None),
    };
    persist(view, change, cx);
}

/// A real thread's own agent and model ids, when it has a model picked.
pub fn thread_ids(m: &super::data::ThreadModel) -> Option<(String, String)> {
    m.real.as_ref().and_then(|r| r.model.clone().map(|model| (r.agent.clone(), model)))
}

/// Saves a change made in the panel when the DM is on the store; a failure says so in a toast.
fn persist(view: &Entity<ThreadView>, change: Change, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let (pilot, thread) = {
        let v = view.read(cx);
        let Some(r) = v.model.real.as_ref() else { return };
        (r.teammate.clone(), r.thread_id)
    };
    let Some(pilot) = pilot else { return };
    if let Err(e) = save(&api, &pilot, thread, &change) {
        crate::pages::home::backend::fail(e.to_string(), cx);
    }
}

/// BRAND.md 10 and 16: the top bar's name sits in the middle in a 36 high full pill, one hairline round it: a face 20
/// (or the room's kind icon), 8, then the name at 17 / 22 weight 600. 8 in on the face's side, 16 on the other.
pub const PILL_H: f32 = 36.0;
pub const PILL_LEAD: f32 = 20.0;
const PILL_PAD_L: f32 = 8.0;
const PILL_PAD_R: f32 = 16.0;
const PILL_GAP: f32 = 8.0;
/// A long name ends in an ellipsis before the pill outgrows the bar.
const PILL_NAME_MAX: f32 = 360.0;
/// The rename field that stands in for the name while it is edited (from Details).
/// Where the shell starts the title on the left; the bar centres the pill between it and the right inset.
const TITLE_LEFT: f32 = 20.0;

/// The name pill: `lead` (a face or a kind icon) then `name`. `on_click` makes it a button (a Pilot's opens Details);
/// without it the pill only names the room.
pub fn title_pill(id: &'static str, lead: AnyElement, name: SharedString, on_click: Option<nova_kit::controls::Callback>, window: &mut Window, cx: &mut App) -> AnyElement {
    sized_pill(id, lead, PILL_LEAD, HEAD_TITLE, name, on_click, window, cx)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sized_pill(id: &'static str, lead: AnyElement, lead_size: f32, role: Role, name: SharedString, on_click: Option<nova_kit::controls::Callback>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let gid = gpui::ElementId::Name(id.into());
    let hs = hover_state(gid.clone(), window, cx);
    let h = if on_click.is_some() { hover_mix(&hs, window, cx) } else { 0.0 };
    let pill = div()
        .id(gid.clone())
        .debug_selector(move || id.into())
        // It shrinks only when the bar's controls need the room (top_bar); its name clips, its lead never does.
        .flex_initial()
        .min_w_0()
        .h(u(PILL_H))
        .pl(u(PILL_PAD_L))
        .pr(u(PILL_PAD_R))
        .flex()
        .items_center()
        .gap(u(PILL_GAP))
        .rounded_full()
        .border(u(1.))
        .border_color(t.border_control)
        .bg(mix(gpui::transparent_black(), t.hover, h))
        .occlude()
        // A group's lead (its stacked faces and "+N") may run wider than its height.
        .child(div().flex_none().h(u(lead_size)).min_w(u(lead_size)).flex().items_center().justify_center().child(lead))
        // Cut sideways only, so a g or a y keeps its tail (the label clipped its own line box before).
        .child(nova_kit::typeface::clip_line(label(name, role, t.text1), 0.).w_auto().flex_shrink(1.).min_w_0().max_w(u(PILL_NAME_MAX)).debug_selector(|| "title-pill-clip".into()));
    match on_click {
        Some(f) => pill
            .cursor_pointer()
            .map(|d| KeyRing::new(&gid, None, window, cx).on(d, PILL_H / 2., gpui::px(0.), &t))
            .on_hover(fade_listener(hs))
            .on_click(move |_, window, cx| f(window, cx))
            .tooltip(overlays::Tooltip::text("Details"))
            .into_any_element(),
        None => pill.into_any_element(),
    }
}

/// BRAND.md 10 and 16: the bar's title area with the pill in the middle of the bar and `right` (the room's own
/// controls) at its right edge. The shell lays the title from 20 in to its right inset (150 on Windows, where the
/// caption buttons sit), so the left pad evens the two sides and the pill lands on the bar's centre.
/// Two even sides hold the pill on the centre while the room's controls fit beside it; past that the controls keep
/// their width and the pill gives way, its name clipping first, so the two never draw over each other (audit chats-r3
/// #1: at 720 the faces drew over "# site-launch").
pub fn top_bar(pill: AnyElement, right: Option<AnyElement>, cx: &App) -> AnyElement {
    let inset = cx.try_global::<nova_shell::chrome::ActiveChrome>().map_or(TITLE_LEFT, |c| c.0.header_right_inset());
    let side = || div().flex_1().h_full().flex().items_center();
    div()
        .debug_selector(|| "top-bar".into())
        .relative()
        .size_full()
        .flex()
        .items_center()
        .pl(u((inset - TITLE_LEFT).max(0.)))
        .child(side().min_w_0())
        .child(pill)
        .child(side().justify_end().children(right.map(|r| div().flex_none().h_full().flex().items_center().occlude().debug_selector(|| "header-right".into()).child(r))))
        .into_any_element()
}

/// A channel's or a thread's title sits on the bar's left and stays discreet, as a coding
/// session's does: its kind glyph (none on a channel, whose "#" leads the name), the name at the session title's 14 / 400,
/// then quiet second words. Pressing it opens Details. A Pilot's keeps the centred pill.
pub fn room_title(id: &'static str, lead: Option<&'static str>, name: SharedString, sub: Option<SharedString>, on_click: Option<nova_kit::controls::Callback>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let gid = gpui::ElementId::Name(id.into());
    let hs = hover_state(gid.clone(), window, cx);
    let h = if on_click.is_some() { hover_mix(&hs, window, cx) } else { 0.0 };
    let el = div()
        .id(gid.clone())
        .debug_selector(move || id.into())
        .flex_initial()
        .min_w_0()
        .h(u(PILL_H))
        .px(u(ROOM_TITLE_PAD))
        .flex()
        .items_center()
        .gap(u(8.))
        .rounded_full()
        .bg(mix(gpui::transparent_black(), t.hover, h))
        .occlude()
        .children(lead.map(|g| div().flex_none().child(nova_kit::icons::icon(g, nova_shell::header::SESSION_GLYPH, t.text2))))
        .child(nova_kit::typeface::clip_line(label(name, nova_shell::header::SESSION_TITLE, t.text1), 0.).w_auto().flex_shrink(1.).min_w_0().max_w(u(PILL_NAME_MAX)).debug_selector(|| "room-title-name".into()))
        .children(sub.map(|s| nova_kit::typeface::parted(s, nova_shell::header::SESSION_TITLE, t.text3).flex_none()));
    match on_click {
        Some(f) => el
            .cursor_pointer()
            .map(|d| KeyRing::new(&gid, None, window, cx).on(d, PILL_H / 2., gpui::px(0.), &t))
            .on_hover(fade_listener(hs))
            .on_click(move |_, window, cx| f(window, cx))
            .tooltip(overlays::Tooltip::text("Details"))
            .into_any_element(),
        None => el.into_any_element(),
    }
}

/// The hover wash's reach past the title's words. The bar starts that much left of the header's title column (which
/// keeps 6 for a focus ring), so the words stand where a coding session's do.
const ROOM_TITLE_PAD: f32 = 6.0;

/// The bar with `title` on its left (a channel, a thread) and `right` (the room's own controls) at its right edge.
pub fn left_bar(title: AnyElement, right: Option<AnyElement>) -> AnyElement {
    div()
        .debug_selector(|| "top-bar".into())
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .ml(u(-ROOM_TITLE_PAD))
        .flex()
        .items_center()
        .gap(u(12.))
        .child(div().flex_1().min_w_0().h_full().flex().items_center().child(title))
        .children(right.map(|r| div().flex_none().h_full().flex().items_center().occlude().debug_selector(|| "header-right".into()).child(r)))
        .into_any_element()
}

/// The rename field's slot for a DM view: the header shows the field while it holds one (Details starts it).
pub(crate) fn title_slot(view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Entity<Option<Entity<nova_kit::controls::TextArea>>> {
    window.use_keyed_state(gpui::ElementId::Name(format!("dm-title-edit-{}", view.entity_id()).into()), cx, |_, _| None::<Entity<nova_kit::controls::TextArea>>)
}

/// A Pilot thread's top bar title (BRAND.md 10): its face and name in the centred pill; pressing it opens Details on
/// the right (closed by default). The rename field lives in Details, where the name is pressed.
pub fn header_title(view: &Entity<ThreadView>, m: nova_kit::icons::Mark, state: nova_kit::MarkState, name: SharedString, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let face = live_mark(m, state, PILOT_LEAD, t.bg, window, cx);
    let d = view.clone();
    let pill = sized_pill("dm-title", face.into_any_element(), PILOT_LEAD, PILOT_TITLE, name, Some(Rc::new(move |_, cx| d.update(cx, |v, cx| v.toggle_details(cx)))), window, cx);
    let right = div().flex().items_center().gap(u(4.)).child(super::pane_toggle(view)).children(super::side_toggle(view, cx));
    top_bar(pill, Some(right.into_any_element()), cx)
}

/// Change look: the Pilot's mark editor (BRAND.md 10: pressing its face in Details).
pub(crate) fn change_look(view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    if let Some(id) = pilot_id(view, cx) {
        crate::pages::settings::state::update(window, cx, |s| s.mark_slug = None);
        crate::pages::settings::navigate(nova_shell::Route::SettingsPage(format!("pilots/{id}/mark").into()), window, cx);
    }
}

/// The DM's Pilot id: the stored teammate on the person's data, else the sample's key.
pub(crate) fn pilot_id(view: &Entity<ThreadView>, cx: &App) -> Option<String> {
    let v = view.read(cx);
    v.model.real.as_ref().and_then(|r| r.teammate.clone()).or_else(|| v.model.pilot.as_ref().map(|_| v.model.name.to_lowercase()))
}

/// The one sentence a refused rename left under the field in Details (`None` when there is none).
pub(crate) fn rename_problem(view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Entity<Option<String>> {
    window.use_keyed_state(gpui::ElementId::Name(format!("dm-title-problem-{}", view.entity_id()).into()), cx, |_, _| None::<String>)
}

/// The name as the core will keep it for this DM's Pilot, or the one sentence that says why not (the rule New Pilot asks:
/// `teammates::check_name`, the other Pilots' handles taken).
fn checked_name(view: &Entity<ThreadView>, typed: &str, cx: &App) -> Result<String, String> {
    let me = view.read(cx).model.real.as_ref().and_then(|r| r.teammate.clone());
    let taken: Vec<String> = nova_data::api(cx)
        .and_then(|api| api.teammates_list(None).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|t| Some(&t.id) != me.as_ref())
        .flat_map(|t| [t.id.clone(), nova_data::sequence_core::teammates::handle_of(&t.name)])
        .collect();
    nova_data::sequence_core::teammates::check_name(typed, &taken)
}

/// Swaps the name in Details for a one-line field holding it; Return saves it when the name is one the core takes (else
/// the field stays, with the reason under it), Escape leaves.
pub(crate) fn start_rename(view: &Entity<ThreadView>, slot: Entity<Option<Entity<nova_kit::controls::TextArea>>>, problem: Entity<Option<String>>, window: &mut Window, cx: &mut App) {
    start_rename_with(view, slot, problem, window, cx, checked_name, rename);
}

/// The rename field, with the room's own check and save: Return saves a taken name, Escape leaves, a refused one stays
/// with its reason under it.
pub(crate) fn start_rename_with(
    view: &Entity<ThreadView>,
    slot: Entity<Option<Entity<nova_kit::controls::TextArea>>>,
    problem: Entity<Option<String>>,
    window: &mut Window,
    cx: &mut App,
    check: fn(&Entity<ThreadView>, &str, &App) -> Result<String, String>,
    save: fn(&Entity<ThreadView>, &str, &mut App),
) {
    use nova_kit::controls::{AreaStyle, TextArea, TextAreaEvent};
    let name = view.read(cx).model.name.to_string();
    let area = cx.new(|cx| {
        let mut a = TextArea::new("Name", AreaStyle::line(HEAD_TITLE.size, nova_kit::typeface::line_of(HEAD_TITLE)), cx);
        a.set_text(name, cx);
        a
    });
    let (s, v) = (slot.clone(), view.clone());
    cx.subscribe(&area, move |area, e: &TextAreaEvent, cx| {
        let done = match e {
            TextAreaEvent::Submit => {
                let typed = area.read(cx).text().to_string();
                match check(&v, &typed, cx) {
                    Ok(name) => {
                        save(&v, &name, cx);
                        true
                    }
                    Err(e) => {
                        problem.update(cx, |x, _| *x = Some(e));
                        cx.refresh_windows();
                        false
                    }
                }
            }
            TextAreaEvent::Changed => {
                problem.update(cx, |x, _| *x = None);
                false
            }
            TextAreaEvent::Escape => true,
            _ => false,
        };
        if done {
            problem.update(cx, |x, _| *x = None);
            s.update(cx, |x, _| *x = None);
            cx.refresh_windows();
        }
    })
    .detach();
    window.focus(&area.read(cx).focus_handle_ref().clone(), cx);
    slot.update(cx, |x, _| *x = Some(area));
}

/// Renames the DM's Pilot: the view at once, the stored profile when there is one (a failure is a toast).
pub fn rename(view: &Entity<ThreadView>, name: &str, cx: &mut App) {
    view.update(cx, |v, cx| {
        v.model.name = name.to_string().into();
        cx.notify();
    });
    let Some(api) = nova_data::api(cx) else { return };
    let Some(id) = view.read(cx).model.real.as_ref().and_then(|r| r.teammate.clone()) else { return };
    if let Err(e) = save_name(&api, &id, name) {
        crate::pages::home::backend::fail(e, cx);
    }
}

/// The pilot's name: everything else on its profile stays.
fn save_name(api: &Api, pilot: &str, name: &str) -> Result<(), String> {
    let t = api.teammates_list(None).ok().and_then(|ts| ts.into_iter().find(|t| t.id == pilot)).ok_or("That Pilot is gone.")?;
    let draft = Draft {
        name: name.to_string(),
        role: t.role.clone(),
        color: t.color.clone(),
        head: t.head,
        agent: t.agent.clone(),
        model: t.model.clone(),
        effort: t.effort.clone(),
        routing: t.routing.clone(),
        tools: t.tools.clone(),
    };
    api.teammate_save(draft, Some(t.id.clone()), None).map(|_| ()).map_err(|e| e.to_string())
}

/// The model's logo in Details (the provider's, `catalog::model_icon`).
pub const MODEL_LOGO: f32 = 16.0;
/// The room's name in the top-bar pill: BRAND.md 5's screen title, 17 / 500 (it drew 600, heavier than the table).
pub const HEAD_TITLE: Role = nova_shell::header::TITLE;
/// A Pilot's name in its chat's top bar and its face, large enough not to read small.
pub const PILOT_TITLE: Role = Role::PILOT_TITLE;
pub const PILOT_LEAD: f32 = 24.0;

/// Where each DM's status door (its Pilot's live face on the working line) was last drawn, so the card hangs from it.
#[derive(Default)]
struct Triggers(std::collections::HashMap<gpui::EntityId, overlays::AnchorSlot>);

impl gpui::Global for Triggers {}

/// The status door's slot for the DM view `id`: the card hangs from it.
pub(crate) fn trigger(id: gpui::EntityId, cx: &mut App) -> overlays::AnchorSlot {
    cx.default_global::<Triggers>().0.entry(id).or_default().clone()
}

/// The card stands over the face that opened it (the live line sits at the thread's foot, on the chat box), left edges
/// together, and moves to stay inside the window.
pub const STATUS_PLACE: Placement = Placement::new(Side::Top, Align::Start).gap(4.0);

/// Where the card hangs before its face was first drawn (a scene opening it in its first frame): the chat's left under
/// the header; it moves to the face once the face is drawn.
fn anchor(_cx: &mut App) -> Rect {
    Rect::new(0.0, HEADER_H, 0.0, 0.0)
}

/// Opens the Pilot's status card on the overlay layer.
pub fn open_status(view: Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    view.update(cx, |v, cx| {
        v.settings_open = true;
        cx.notify();
    });
    open_overlay(view, window, cx);
}

/// "More settings" (the Details Autonomy menu's last row): the rest of the Pilot's settings are its page in Settings
/// (DECISIONS, Pilot editor: how it runs, Memory and tools, Instructions), never a second card over Details.
pub fn open_pilot_settings(view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    if let Some(id) = pilot_id(view, cx) {
        crate::pages::settings::navigate(nova_shell::Route::SettingsPage(format!("pilots/{id}").into()), window, cx);
    }
}

/// The overlay itself; the caller has set the view's state (a view staging itself in its own
/// render cannot be updated through its entity).
pub fn open_overlay(view: Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    let (draw, closed) = (view.clone(), view);
    let slot = trigger(draw.entity_id(), cx);
    let at = slot.rect(cx).unwrap_or_else(|| anchor(cx));
    let o = Overlay::popover(ID, at, STATUS_PLACE, move |w, cx| panel(&draw, w, cx)).follow(slot).on_close(move |_, cx| {
        closed.update(cx, |v, cx| {
            v.settings_open = false;
            cx.notify();
        });
    });
    overlays::open(o, window, cx);
}

/// The DM's Pilot's saved agent and model ids, read from the store.
fn pilot_ids(view: &Entity<ThreadView>, cx: &App) -> Option<(String, String)> {
    let api = nova_data::api(cx)?;
    let pilot = view.read(cx).model.real.as_ref()?.teammate.clone()?;
    let t = api.teammates_list(None).ok()?.into_iter().find(|t| t.id == pilot)?;
    t.model.map(|m| (t.agent, m))
}

/// After a Pilot model save: the view takes the saved ids, as [`pick_row`] does, so it never holds stale ones.
fn note_pilot_ids(view: &Entity<ThreadView>, effort: Option<String>, cx: &mut App) {
    let Some((agent, model)) = pilot_ids(view, cx) else { return };
    // A model the thread was switched to (a header pick) moves with the Pilot, so the next turn runs what the view
    // reads (it once read Codex while the stored pick stayed Claude Opus). A thread with no pick follows the Pilot.
    let thread = view.read(cx).model.real.as_ref().and_then(|r| r.thread_id);
    if let (Some(api), Some(id)) = (nova_data::api(cx), thread) {
        if api.turn_next_get(id).is_ok_and(|n| n.agent.is_some()) {
            let moved = api.turn_switch_model(id, &agent, &model, effort.as_deref()).or_else(|_| api.turn_switch_model(id, &agent, &model, None));
            if let Err(e) = moved {
                crate::pages::home::backend::fail(e.message, cx);
            }
        }
    }
    view.update(cx, |v, cx| {
        if let Some(r) = v.model.real.as_mut() {
            r.agent = agent;
            r.model = Some(model);
            r.effort = effort;
        }
        cx.notify();
    });
}

/// A pick that moves the Pilot itself to a model (its profile), with the picked level: the thread takes the saved ids.
pub fn keep_handler(view: &Entity<ThreadView>) -> OnPick {
    let v = view.clone();
    Rc::new(move |name, icon, effort, ids, _, cx| {
        v.update(cx, |v, cx| {
            v.model.model = name.clone();
            v.model.model_icon = icon;
            cx.notify();
        });
        let effort = super::turn::effort_id(&name, effort);
        let change = match ids {
            Some(ids) => Change::ModelIds(name, ids, effort.clone()),
            None => Change::Model(name, effort.clone()),
        };
        persist(&v, change, cx);
        note_pilot_ids(&v, effort, cx);
    })
}

/// The card's corner radius.
const CARD_R: f32 = 14.0;

/// A quiet card holding rows.
fn card(id: &'static str, t: &nova_kit::Theme) -> gpui::Div {
    div().debug_selector(move || id.into()).relative().w_full().rounded(u(CARD_R)).bg(t.bg).flex().flex_col().overflow_hidden()
}

/// The card's outline, added after its rows; a border would push the rows off the grid.
fn outline(t: &nova_kit::Theme) -> gpui::Div {
    div().absolute().inset_0().rounded(u(CARD_R)).border(nova_kit::units::hair(0.5)).border_color(t.border_card)
}

/// The newest reply's work in this DM: the run in flight if there is one, else the last one, with its duration. A live
/// DM stores its run as one working line (`Item::Activity`), in flight while a step runs or the Pilot's live row
/// follows it.
pub fn current_work(items: &[super::data::Item]) -> Option<(bool, SharedString, Vec<super::data::Step>)> {
    use super::data::Item;
    let ix = items.iter().rposition(|it| matches!(it, Item::Message { work: Some(_), .. } | Item::Activity { .. }))?;
    let live = items[ix + 1..].iter().any(|it| matches!(it, Item::Thinking { state, .. } if *state != nova_kit::MarkState::Waiting));
    let (duration, steps) = match &items[ix] {
        Item::Message { work: Some(w), .. } => (&w.duration, &w.steps),
        Item::Activity { duration, steps, .. } => (duration, steps),
        _ => return None,
    };
    Some((live || steps.iter().any(|s| s.running), duration.clone(), steps.clone()))
}

/// The card's head row: the Pilot's mark, name and state (or Stop while it runs) on one line.
const PANEL_HEAD_H: f32 = 44.0;
const PANEL_HEAD_MARK: f32 = 28.0;
/// The card's one action while the Pilot runs.
pub const STOP: &str = "Stop";

/// How many of the run's newest steps the panel lists.
pub const NOW_STEPS: usize = 3;
/// A Now row's height: one state slot and its line.
const NOW_ROW_H: f32 = 36.0;
/// A step's line: the panel less its padding, the state slot, the gaps and room for a meta.
const NOW_TEXT_W: f32 = 240.0;
/// The state slot before each step — it matches the old tool tile so the text column does not move.
const NOW_TILE: f32 = 20.0;

/// The panel shows what the Pilot is doing: the run's newest steps.
/// The rows organize on state, not tiles — a spinner for the step in flight, a check for the
/// ones done, an alert for a fail; the rainbow tool tiles read as noise. "Now" while it runs, "Last run" once done.
fn now_card(items: &[super::data::Item], window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let t = cx.theme().clone();
    let (running, duration, steps) = current_work(items)?;
    let head = if running { "Now".to_string() } else { format!("Last run, {duration}") };
    let mut card = card("dm-card-now", &t).child(
        div()
            .h(u(NOW_ROW_H))
            .px(u(nova_kit::units::sp_6))
            .flex()
            .items_center()
            .debug_selector(|| "dm-now-head".into())
            .child(label(head, Role::CAPTION, t.text3)),
    );
    let skip = steps.len().saturating_sub(NOW_STEPS);
    for (i, step) in steps.iter().skip(skip).enumerate() {
        let ink = if step.failed { t.bad } else if step.running { t.text1 } else { t.text2 };
        let state: AnyElement = if step.running {
            nova_kit::controls::spinner(14., t.text3, window, cx)
        } else if step.failed {
            nova_kit::icons::icon("alert-circle", 14., t.bad).into_any_element()
        } else {
            nova_kit::icons::icon("check", 14., t.ok).into_any_element()
        };
        card = card.child(
            div()
                .debug_selector(move || format!("dm-now-step-{i}"))
                .h(u(NOW_ROW_H))
                .px(u(nova_kit::units::sp_6))
                .flex()
                .items_center()
                .gap(u(nova_kit::units::sp_5))
                .child(div().w(u(NOW_TILE)).flex_none().flex().items_center().justify_center().child(state))
                .child(nova_kit::typeface::clip_line(label(step.text.clone(), Role::BODY, ink), NOW_TEXT_W))
                .child(div().flex_1())
                .children(step.meta.clone().map(|m| label(m, Role::CAPTION, t.text3))),
        );
    }
    Some(card.child(outline(&t)).into_any_element())
}

/// The Pilot's status card (no second panel repeating Model and Autonomy
/// over Details): what it is doing and nothing to set. Its face, name and state on one row, Stop there while it runs,
/// then the run's newest steps. Its settings live in Details.
fn panel(view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let v = view.read(cx);
    let (pilot, name, items) = (v.model.pilot.clone(), v.model.name.clone(), v.model.items.clone());
    let running = current_work(&items).is_some_and(|(r, _, _)| r);
    let head = pilot.map(|(m, _, status)| {
        let sv = view.clone();
        let right: AnyElement = if running {
            div()
                .debug_selector(|| "dm-stop".into())
                .child(Button::secondary("dm-stop", STOP).size(PillSize::Small).on_click(move |_, window, cx| {
                    sv.update(cx, |v, cx| v.stop_now(cx));
                    overlays::close(window, cx);
                }))
                .into_any_element()
        } else {
            // BRAND.md 2: the state in words, no status dot.
            label(status, Role::SECONDARY, t.text3).debug_selector(|| "dm-panel-state".into()).into_any_element()
        };
        div()
            .debug_selector(|| "dm-panel-head".into())
            .h(u(PANEL_HEAD_H))
            .px(u(nova_kit::units::sp_6))
            .flex()
            .items_center()
            .gap(u(10.))
            .child(super::items::mark_on(m, PANEL_HEAD_MARK, t.raised, &t))
            .child(label(name.clone(), Role::NAME, t.text1))
            .child(div().flex_1())
            .child(div().flex_none().child(right))
    });
    let now = now_card(&items, window, cx);
    div().debug_selector(|| "dm-panel".into()).relative().w(u(WIDTH)).p(u(12.)).flex().flex_col().gap(u(12.)).children(head).children(now).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Audit chats-r3 #1 (shot 720/102-dark): at a 720 window the channel's member faces drew over its pill and cut
    /// "# site-launch" to "site-lau". Every room whose top bar carries controls at its right (a channel, a group
    /// chat), at every reachable width: the pill ends before the controls start and stays inside the bar; with room
    /// to spare (1404) it still sits on the bar's centre.
    #[gpui::test]
    fn the_rooms_pill_never_draws_under_the_bars_controls(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        type Room = (&'static str, fn() -> nova_shell::Route, &'static str);
        let rooms: [Room; 2] = [
            ("channel", || { super::super::stage(super::super::Moment::Thread102); nova_shell::Route::Channel("site-launch".into()) }, "channel-title"),
            ("group", || { crate::fixtures::stage_group_chats(); nova_shell::Route::Dm("group-team".into()) }, "group-title"),
        ];
        for (room, route, pill_id) in rooms {
            for w in [720., 900., 1100., 1404.] {
                let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route(), nova_shell::Chrome::Mac));
                vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(864.)));
                vcx.run_until_parked();
                vcx.update(|window, cx| window.draw(cx).clear(cx));
                let pill = vcx.debug_bounds(pill_id).unwrap_or_else(|| panic!("{room} at {w}: the pill draws"));
                let right = vcx.debug_bounds("header-right").unwrap_or_else(|| panic!("{room} at {w}: the controls draw"));
                let bar = vcx.debug_bounds("top-bar").unwrap_or_else(|| panic!("{room} at {w}: the bar draws"));
                assert!(
                    f32::from(pill.right()) <= f32::from(right.left()) + 0.5,
                    "{room} at {w}: the pill runs under the controls: {pill:?} vs {right:?}"
                );
                assert!(f32::from(pill.left()) >= f32::from(bar.left()) - 0.5, "{room} at {w}: the pill stays in the bar: {pill:?} vs {bar:?}");
                // Contract change: a channel's title sits on the bar's left, discreet; a
                // group chat keeps the centred pill until that surface is walked.
                if room == "channel" {
                    let name = vcx.debug_bounds("room-title-name").unwrap_or_else(|| panic!("{room} at {w}: the name draws"));
                    assert!((f32::from(name.left()) - f32::from(bar.left()) - ROOM_TITLE_PAD).abs() <= 1., "{room} at {w}: the name starts at the bar's left: {name:?} vs {bar:?}");
                } else if w >= 1404. {
                    let (pc, bc) = (f32::from(pill.center().x), f32::from(bar.center().x));
                    assert!((pc - bc).abs() <= 1., "{room} at {w}: with room the pill sits on the bar's centre: {pc} vs {bc}");
                }
            }
        }
    }

    /// The Pilot's settings (the picked references, Grok Bot's DM): Full access and the Always-ask-before words land on the Pilot
    /// and read back; its tools and notes count read as "Gmail, Notion, X" and "1,284".
    #[test]
    fn the_pilot_panel_saves_autonomy_and_ask_before() {
        let api = nova_data::testing::boot_temp("dm-autonomy").api;
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
        save(&api, &mate.id, Some(dm), &Change::Permission(3)).unwrap();
        save(&api, &mate.id, Some(dm), &Change::AskBefore(vec!["email".into(), "spend".into()])).unwrap();
        let again = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap();
        assert_eq!((again.pilot.permission, again.approval), (Some(Permission::FullAutonomy), Some(Mode::Skip)));
        let p = load_prefs(&api, &again, Some(dm));
        assert_eq!((p.permission, AUTONOMY[p.permission]), (3, "Full access"));
        assert_eq!(p.ask_before, ["email", "spend"]);
        assert_eq!(AUTONOMY_MENU.map(|(i, _)| AUTONOMY[i]), ["Ask first", "Auto", "Full access"]);
        assert_eq!(tools_label(&["gmail".into(), "notion".into(), "x".into(), "slack".into()]), "Gmail, Notion, X, 1 more");
        assert_eq!(tools_label(&[]), "None");
        assert_eq!([count_label(12), count_label(1284), count_label(1234567)], ["12", "1,284", "1,234,567"]);
    }

    /// A direct thread reads back as Grok Bot's DM: a day divider before the person's first bubble, the Pilot's reply,
    /// and "Seen" under the last bubble (reading it marks it seen). No joined row in a channel either.
    #[test]
    fn a_direct_thread_reads_back_with_a_day_divider_and_seen() {
        let api = nova_data::testing::boot_temp("dm-seen").api;
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
        {
            let s = api.store.lock().unwrap();
            s.add_message(dm, "user", "text", "Watch the docs site.").unwrap();
            s.add_message(dm, "assistant", "text", "Every morning, from my sandbox.").unwrap();
        }
        let items = super::super::real::items_of(&api, dm, true, nova_kit::icons::Mark::Scout);
        assert!(matches!(&items[0], super::super::data::Item::Day(d) if d.starts_with("Today ")), "{items:?}");
        assert!(matches!(&items[1], super::super::data::Item::Bubble { .. }), "{items:?}");
        assert_eq!(items.last(), Some(&super::super::data::Item::Seen { mine: false }), "{items:?}");
        assert_eq!(api.thread_unread(Some(&[dm])).unwrap()[0].unread, 0, "reading it marks it seen");
    }

    /// B2: a sent message's `[[kind:Name]]` draws as its inline chip on the
    /// person's data, never as brackets: the person's bubble read from the store, the Pilot's answer that names it,
    /// and the goal line the ask became.
    /// Audit ui-r1 #35 (Nov 24): a DM's "Worked for" steps start closed, even in a DM with a folder (a Pilot DM is
    /// never a coding thread); its line opens them, and each turn keeps its own state.
    #[gpui::test]
    fn a_dms_steps_start_closed_and_open_per_turn(cx: &mut gpui::TestAppContext) {
        use super::super::data::{self as data, ChatSource, Item, Kind, Step};
        use nova_kit::icons::Mark;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-steps"), cx);
        });
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
        let step = |t: &str| Step { glyph: "file", text: t.to_string().into(), meta: None, running: false, failed: false, opens: None, call: None };
        let turn = |d: &str, t: &str| Item::Activity { mark: Mark::Lead, verb: "worked".into(), duration: d.into(), steps: vec![step(t)], closing: None, collapsed: true, turn: None };
        view.update(cx, |v, cx| {
            v.model.kind = Kind::Dm;
            v.coding = true;
            v.set_items(vec![turn("4s", "Read src/app.rs"), Item::line(Mark::Lead, "Done."), turn("9s", "Read src/lib.rs")]);
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("step-glyph-Read src/app.rs").is_none() && cx.debug_bounds("step-glyph-Read src/lib.rs").is_none(), "closed on arrival");
        let line = cx.debug_bounds("work-row-0").expect("the first turn's working line");
        cx.simulate_click(line.center(), gpui::Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("step-glyph-Read src/app.rs").is_some(), "the line opens its steps");
        assert!(cx.debug_bounds("step-glyph-Read src/lib.rs").is_none(), "the other turn stays closed");
        let shut = view.read_with(cx, |v, _| v.model.items.iter().filter_map(|i| match i { Item::Activity { collapsed, .. } => Some(*collapsed), _ => None }).collect::<Vec<_>>());
        assert_eq!(shut, [false, true], "only the clicked turn opened; the other keeps its state");
    }

    #[gpui::test]
    fn a_stored_reference_draws_as_its_chip_in_a_dm_and_on_the_goal_line(cx: &mut gpui::TestAppContext) {
        use super::super::data::{self as data, Item};
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-refs"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(Draft { name: "Wren".into(), agent: "codex".into(), ..Draft::default() }, None, None).expect("a pilot");
        let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
        {
            let s = api.store.lock().unwrap();
            s.add_message(dm, "user", "text", "[[automation:Routine]] cna you show me an automaiton i could run for pr reviews?").unwrap();
            s.add_message(dm, "assistant", "text", "Here is one you can run with [[automation:Routine]].").unwrap();
        }
        api.goal_set(dm, "[[automation:Routine]] for pr reviews", vec![]).unwrap();
        let key = format!("dm:{}", mate.id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let items = view.read_with(cx, |v, _| v.model.items.clone());
        let at = |f: fn(&Item) -> bool| items.iter().position(f).expect("the row");
        let (mine, theirs) = (at(|i| matches!(i, Item::Bubble { .. })), at(|i| matches!(i, Item::PilotLine { .. })));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        assert!(cx.debug_bounds(sel(format!("ref-{mine}-0-tool"))).is_some(), "the person's bubble draws Routine as its chip");
        assert!(cx.debug_bounds(sel(format!("ref-{theirs}-0-tool"))).is_some(), "the Pilot's answer too");
        // Changed contract: the goal bar belongs in code chats, never over a Pilot's DM. The
        // goal stays on the thread; the DM draws no tray (102's channel tray, in `mod.rs`, is the positive control).
        assert!(view.read_with(cx, |v, _| v.model.goal.is_some()), "the goal is kept");
        assert!(cx.debug_bounds("tray-row").is_none() && cx.debug_bounds("ref-chip-Routine").is_none(), "a Pilot's DM draws no goal bar");
    }

    /// Reactions on DM bubbles (part 7 did channel posts only): the person's bubble and the Pilot's bubble each know
    /// their stored message, and a reaction on the Pilot's reads back from the store as the person's own when the DM
    /// opens again.
    /// Changed contract (686: a DM with one Pilot takes no reactions): that reaction drew as a pill and the
    /// hovered bubble slotted its add-reaction button out beside it; drawn now, neither shows, and Reply still does.
    #[gpui::test]
    fn a_dm_bubble_takes_a_reaction_and_reads_it_back(cx: &mut gpui::TestAppContext) {
        use super::super::data::{self as data, Item};
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-react"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
        {
            let s = api.store.lock().unwrap();
            s.add_message(dm, "user", "text", "Watch the docs site.").unwrap();
            s.add_message(dm, "assistant", "text", "Every morning, from my sandbox.").unwrap();
        }
        let key = format!("dm:{}", mate.id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let at = |items: &[Item], f: fn(&Item) -> bool| items.iter().position(f).expect("the bubble");
        let items = view.read_with(cx, |v, _| v.model.items.clone());
        let (mine, theirs) = (at(&items, |i| matches!(i, Item::Bubble { .. })), at(&items, |i| matches!(i, Item::PilotLine { .. })));
        assert!(matches!(&items[mine], Item::Bubble { id: Some(_), .. }), "the person's bubble knows its message: {items:?}");
        assert!(matches!(&items[theirs], Item::PilotLine { id: Some(_), .. }), "the Pilot's too: {items:?}");
        let eyes = data::REACTIONS[0];
        view.update(cx, |v, cx| v.react(theirs, eyes, cx));
        let again = cx.update(|_, cx| data::source(cx).thread(&key));
        let pills = match &again.items[theirs] {
            Item::PilotLine { reactions, .. } => reactions.iter().map(|r| (r.emoji.to_string(), r.count, r.mine)).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        assert_eq!(pills, [(eyes.to_string(), 1, true)], "read back from the store as the person's own");
        // Drawn: the stored pill stays in the store; the hovered bubble offers Reply and nothing to react with.
        view.update(cx, |v, cx| {
            v.set_items(again.items.clone());
            v.forced.react_hover = Some(theirs);
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        assert!(cx.debug_bounds(sel(format!("reaction-{theirs}-0-mine"))).is_none(), "no pill under the bubble");
        assert!(cx.debug_bounds(sel(format!("react-add-{theirs}"))).is_none(), "no add-reaction button");
        assert!(cx.debug_bounds(sel(format!("reply-{theirs}"))).is_some(), "Reply stays on the hovered bubble");
    }

    /// 686: a Pilot cannot react in its own DM through the thread tool either. The DM draws no
    /// reactions, so one stored there would sit unseen under a quiet "Reacted" row. `thread_post` refuses it in one line
    /// the model reads and stores neither the reaction nor an activity row. Control: the same post into a chat that is
    /// not a DM is stored.
    #[gpui::test]
    fn a_pilot_cannot_react_in_its_own_dm_through_the_thread_tool(cx: &mut gpui::TestAppContext) {
        use super::super::data::{self as data, Item};
        use nova_data::sequence_core::threadtools::{Post, Scope};
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-react-tool"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
        let pilot = nova_data::sequence_core::groupchat::mate_member_id(&mate.id);
        let scope = |thread_id| Scope { thread_id, pilot: pilot.clone(), read_only: false, on_its_own: false };
        let thumbs = |message_id| Post::Reaction { message_id, emoji: "\u{1F44D}".into() };
        {
            let s = api.store.lock().unwrap();
            let msg = s.add_message(dm, "user", "text", "Thanks, that is all.").unwrap();
            let refused = s.tool_thread_post(&scope(dm), thumbs(msg)).expect_err("a Pilot cannot react in its own DM");
            assert!(refused.contains("direct message") && !refused.contains('\n'), "one plain line: {refused}");
            assert!(s.thread_reactions(dm, "me").unwrap().is_empty(), "no reaction is stored");
            assert!(s.thread_activity(dm).unwrap().is_empty(), "and no Reacted row");
            let chat = s.create_thread("Launch", "claude", None).unwrap();
            let line = s.add_message(chat, "user", "text", "Ship it.").unwrap();
            s.tool_thread_post(&scope(chat), thumbs(line)).expect("the control: a chat that is not a DM takes it");
            assert_eq!(s.thread_reactions(chat, "me").unwrap().get(&line).map(Vec::len), Some(1));
        }
        let key = format!("dm:{}", mate.id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let items = view.read_with(cx, |v, _| v.model.items.clone());
        assert!(items.iter().any(|i| matches!(i, Item::Bubble { reactions, .. } if reactions.is_empty())), "the bubble holds none: {items:?}");
        assert!(!items.iter().any(|i| matches!(i, Item::Activity { .. })), "no Reacted row: {items:?}");
    }

    /// The effort picked with a model (part 6 left it unsaved): a DM Pilot's selector saves the model and that level to
    /// its profile, and an old single-agent thread's composer runs its next turns at the picked level.
    #[gpui::test]
    fn the_picked_effort_saves_to_the_pilot_and_the_thread_runs_at_it(cx: &mut gpui::TestAppContext) {
        use super::super::data;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-effort"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        // A model with several levels, and a level that is not its recommended one.
        let reg = Api::list_models();
        let (p, m) = reg.providers.iter().find_map(|p| p.models.iter().find(|m| m.efforts.len() > 1).map(|m| (p.clone(), m.clone()))).expect("a model with levels");
        let name = m.label.clone().unwrap_or(m.name.clone());
        let want = m.efforts.iter().find(|e| Some(*e) != m.recommended.as_ref()).cloned().unwrap();
        let ix = crate::pages::foundations::composer::levels_of(&name).iter().position(|l| l.id.as_ref() == want).expect("the selector offers it");
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let key = format!("dm:{}", mate.id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let pick = keep_handler(&view);
        cx.update(|window, cx| pick(name.clone().into(), "", ix, None, window, cx));
        let saved = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap();
        assert_eq!((saved.agent.as_str(), saved.model.as_deref(), saved.effort.as_deref()), (p.id.as_str(), Some(m.id.as_str()), Some(want.as_str())));
        // An old single-agent thread: the composer's pick sets the model and the level its next turns run at.
        let id = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
        let tkey = crate::real::thread_key(id);
        let (thread, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&tkey), cx));
        let composer = thread.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| c.set_model(name.clone().into(), "", ix, cx));
        let r = thread.read_with(cx, |v, _| v.model.real.clone().unwrap());
        assert_eq!((r.agent.as_str(), r.model.as_deref(), r.effort.as_deref()), (p.id.as_str(), Some(m.id.as_str()), Some(want.as_str())));
    }

    /// A direct thread runs on its Pilot's profile, so the composer's own model chip saves the pick there (not only to
    /// the session), and the direct turn reads that effort; an old single-agent thread's picked effort is stored with
    /// its model switch, so the thread reopened later still runs at it.
    #[gpui::test]
    fn a_direct_threads_model_pick_saves_to_the_profile_and_a_reopened_thread_keeps_its_effort(cx: &mut gpui::TestAppContext) {
        use super::super::data;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-chip-effort"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let reg = Api::list_models();
        let (p, m) = reg.providers.iter().find_map(|p| p.models.iter().find(|m| m.efforts.len() > 1).map(|m| (p.clone(), m.clone()))).expect("a model with levels");
        let name = m.label.clone().unwrap_or(m.name.clone());
        let want = m.efforts.iter().find(|e| Some(*e) != m.recommended.as_ref()).cloned().unwrap();
        let ix = crate::pages::foundations::composer::levels_of(&name).iter().position(|l| l.id.as_ref() == want).expect("the selector offers it");
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let key = format!("dm:{}", mate.id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| c.set_model(name.clone().into(), "", ix, cx));
        cx.run_until_parked();
        let saved = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap();
        assert_eq!((saved.agent.as_str(), saved.model.as_deref(), saved.effort.as_deref()), (p.id.as_str(), Some(m.id.as_str()), Some(want.as_str())), "the composer's pick is the Pilot's");
        let (_, run) = nova_data::seq_shell::teammates::direct_turn(&api.store.lock().unwrap(), &mate.id).expect("a direct turn");
        assert_eq!(run.effort.as_deref(), Some(want.as_str()), "the direct turn runs at the profile's effort");
        // An old single-agent thread: the pick is stored with the switch and read back by the thread opened again.
        let id = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
        let tkey = crate::real::thread_key(id);
        let (thread, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&tkey), cx));
        let composer = thread.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| c.set_model(name.clone().into(), "", ix, cx));
        cx.run_until_parked();
        assert_eq!(api.turn_next_get(id).unwrap().effort.as_deref(), Some(want.as_str()), "stored with the switch");
        let (again, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&tkey), cx));
        assert_eq!(again.read_with(cx, |v, _| v.model.real.as_ref().unwrap().effort.clone()), None, "a fresh view has picked nothing");
        assert_eq!(again.read_with(cx, |v, cx| v.thread_effort(cx)).as_deref(), Some(want.as_str()), "the reopened thread runs at it");
    }

    /// Access is asked for when typing starts in the chat box, not in the middle of a turn.
    /// Typing in a Pilot's chat whose turns would stop to ask brings the access question onto the box before anything
    /// runs. Full access is kept for that thread, so its turns start with the answer, and the question does not come
    /// back. An empty box and a Pilot on Full access are never asked.
    #[gpui::test]
    fn typing_in_a_pilots_chat_asks_for_access_up_front_once(cx: &mut gpui::TestAppContext) {
        use super::super::data;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-access"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
        // Changed contract: a profile that never chose runs on Full access, so the person here chose Auto to be asked.
        let settings = cx.update(|cx| cx.global::<nova_data::Data>().paths.data.join("agent-settings.json"));
        std::fs::write(&settings, r#"{"permission":"auto"}"#).unwrap();
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&format!("dm:{}", mate.id)), cx));
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        };
        let typed = |vcx: &mut gpui::VisualTestContext, view: &gpui::Entity<ThreadView>, text: &'static str| {
            view.update(vcx, |v, cx| v.composer.update(cx, |c, cx| c.set_text(text, cx)));
        };
        draw(vcx);
        assert!(vcx.debug_bounds("access-strip").is_none(), "nothing typed, nothing asked");
        typed(vcx, &view, "look over the site");
        draw(vcx);
        let strip = vcx.debug_bounds("access-strip").expect("typing asks for access on the box");
        let full = vcx.debug_bounds("access-full").expect("Full access is offered");
        assert!(vcx.debug_bounds("access-keep").is_some(), "and keeping the asks");
        assert!(strip.contains(&full.center()), "the answer sits on the question: {full:?} in {strip:?}");
        vcx.simulate_click(full.center(), gpui::Modifiers::none());
        draw(vcx);
        assert_eq!(api.store.lock().unwrap().thread_access(dm), Some(true), "the answer is the thread's");
        let mode = nova_data::seq_shell::turn::thread_turn_mode(&api.store.lock().unwrap(), dm, "claude", Mode::Auto, Some(&mate));
        assert_eq!(mode, Mode::Skip, "its turns start with full access, so nothing asks mid-turn");
        assert!(vcx.debug_bounds("access-strip").is_none(), "answered, it goes");
        typed(vcx, &view, "");
        draw(vcx);
        typed(vcx, &view, "and the blog");
        draw(vcx);
        assert!(vcx.debug_bounds("access-strip").is_none(), "and does not come back");
        let free = api.teammate_save(Draft { name: "Shipper".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let free_dm = api.teammate_dm(free.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
        save(&api, &free.id, Some(free_dm), &Change::Permission(3)).unwrap();
        let (other, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&format!("dm:{}", free.id)), cx));
        typed(vcx, &other, "ship it");
        draw(vcx);
        assert!(vcx.debug_bounds("access-strip").is_none(), "a Pilot on Full access never asks");
        std::fs::remove_file(&settings).unwrap();
        let plain = api.teammate_save(Draft { name: "Wren".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        api.teammate_dm(plain.id.clone(), None).unwrap();
        let (third, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&format!("dm:{}", plain.id)), cx));
        typed(vcx, &third, "tidy the notes");
        draw(vcx);
        assert!(vcx.debug_bounds("access-strip").is_none(), "a Pilot that never chose runs on Full access and never asks");
    }

    /// The Pilot's title menu renames it in place and opens its look and settings; a rename shows at
    /// once and reaches the stored profile, keeping the model it runs on.
    #[gpui::test]
    fn the_title_renames_the_pilot_in_place_and_keeps_its_profile(cx: &mut gpui::TestAppContext) {
        use super::super::data;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-rename"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&format!("dm:{}", mate.id)), cx));
        // Contract change (Good Company BRAND.md 10, Nov 19 2026; was the title's Rename / Change look / Settings menu):
        // Details is where the Pilot is renamed (its name, pressed) and its look changed (its face).
        view.update(cx, |v, cx| {
            v.details_open = true;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("details-name").is_some() && cx.debug_bounds("details-face").is_some(), "Details names and shows the Pilot to press");
        assert_eq!(cx.update(|_, cx| pilot_id(&view, cx)).as_deref(), Some(mate.id.as_str()), "Change look opens this Pilot's editor");
        cx.update(|_, cx| rename(&view, "Scout Prime", cx));
        assert_eq!(view.read_with(cx, |v, _| v.model.name.to_string()), "Scout Prime", "the header shows it at once");
        let stored = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap();
        assert_eq!((stored.name.as_str(), stored.agent.as_str(), stored.model.clone()), ("Scout Prime", "claude", mate.model.clone()), "renamed, nothing else changed");
    }

    /// Contract change (Good Company BRAND.md 5, 10 and 16, Nov 19 2026; was a "Runs on" and Settings
    /// row at the buttons' role): the top bar holds only the room's name, in a 36 high pill with a face 20.
    /// Contract change (Nov 26): the name is BRAND.md 5's screen title, 17 / 500; this pinned 600, heavier than the
    /// table and than DECISIONS' "nothing loud or bold in controls".
    #[test]
    fn the_header_reads_in_one_type() {
        // Contract change (after Reason Machines' font hierarchy): the
        // name is the top bar's title, Reason's 14 / 500 pill name (was the 17 / 500 screen title).
        assert_eq!(HEAD_TITLE, nova_shell::header::TITLE, "the top bar's title");
        assert_eq!((HEAD_TITLE.size, HEAD_TITLE.weight), (14.0, gpui::FontWeight::MEDIUM), "14 / 500");
        assert_eq!((PILL_H, PILL_LEAD), (36.0, 20.0), "a 36 pill, a face 20");
    }

    /// A Pilot set to full access by default must not show Auto when its chat is opened. A new chat with a Pilot
    /// starts on the Pilot's own access: the Autonomy row and its menu say Full access before any settings were opened (the view started on the sample's Auto until then).
    #[gpui::test]
    fn a_new_chat_starts_on_the_pilots_default_access(cx: &mut gpui::TestAppContext) {
        use super::super::data;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-access-default"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        save(&api, &mate.id, None, &Change::Permission(3)).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&format!("dm:{}", mate.id)), cx));
        let now = view.read_with(cx, |v, _| v.prefs.permission);
        assert_eq!(AUTONOMY[now], FULL_ACCESS_WORD, "the chat opens on the Pilot's Full access");
        let ticked = cx.update(|_, cx| autonomy_entries(&view, cx)).into_iter().position(|e| matches!(&e, MenuEntry::Item(i) if i.lead == Lead::Icon("check")));
        assert_eq!(ticked, Some(2), "the menu checks Full access, its third row");
        // Control: a Pilot left on Ask first opens on Ask first, not on Full access.
        let other = api.teammate_save(Draft { name: "Quill".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        save(&api, &other.id, None, &Change::Permission(0)).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&format!("dm:{}", other.id)), cx));
        assert_eq!(view.read_with(cx, |v, _| v.prefs.permission), 0);
    }

    /// The agent's model and effort are not changed in the chat box when the Pilot already has them set up by
    /// default. A Pilot chat's box is the plus, the words and
    /// send: no model tail. The Pilot's model stays in Details, whose Model row still opens the one picker.
    #[gpui::test]
    fn a_pilot_chats_box_carries_no_model_picker(cx: &mut gpui::TestAppContext) {
        use super::super::data;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-no-tail"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&format!("dm:{}", mate.id)), cx));
        let tail = cx.update(|_, cx| view.update(cx, |v, cx| v.tail(cx)));
        assert_eq!(tail, nova_kit::controls::composer::Tail::None, "no model words in a Pilot chat's box");
        assert!(view.read_with(cx, |v, cx| v.composer.read(cx).on_model.is_some()), "Details' Model row keeps its picker");
    }

    /// CM2: the header reads "Runs on <agent>  <model>" ("Agent default" with no pick); its picker lists "Agent default" then
    /// the agent's models and ends with "Save as this Pilot's model"; a pick changes this thread only, the last row stores it.
    #[gpui::test]
    fn the_header_says_where_a_pilot_runs_and_a_pick_is_this_threads_until_saved(cx: &mut gpui::TestAppContext) {
        use super::super::data;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-runs-on"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let claude = Api::list_models().provider("claude").cloned().expect("the claude agent");
        let label = |m: &nova_data::sequence_core::providers::Model| m.label.clone().unwrap_or(m.name.clone());
        let pick = claude.models.first().expect("a model");
        let want = label(pick);
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let model_of = |api: &Api| api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap().model;
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&format!("dm:{}", mate.id)), cx));
        let words = view.read_with(cx, |v, _| runs_on(&v.model));
        assert_eq!((words.agent.as_ref(), words.model.as_ref()), ("Claude Code", AGENT_DEFAULT), "no pick: the agent's default");
        // Contract: the default is named with one tail, "Opus 5.5 (default)".
        let shown = words.shown().to_string();
        assert!(shown.starts_with(want.trim_end_matches(DEFAULT_TAIL)) && shown.ends_with(DEFAULT_TAIL), "no pick: the header names the agent's default model: {shown}");
        assert_eq!(shown.matches(DEFAULT_TAIL).count(), 1, "one tail: {shown}");
        // Orchestrator, Nov 22 (contract change): the Model row opens the app's one model selector, the chat box's, so
        // the rows are its rows; this thread brings "Agent default" and "Save as this Pilot's model" as its hooks.
        let (current, _, hooks) = cx.update(|_, cx| model_picker(&view, cx));
        assert!(current.is_empty() && hooks.at_default, "no pick: the selector checks Agent default");
        assert!(hooks.on_default.is_some() && hooks.on_save.is_some(), "with this thread's two rows");
        let select = |cx: &mut gpui::VisualTestContext, text: &str| {
            let (_, on_pick, hooks) = cx.update(|_, cx| model_picker(&view, cx));
            if text == SAVE_AS_PILOTS {
                let f = hooks.on_save.unwrap();
                cx.update(|w, cx| f(w, cx));
            } else {
                let ids = Some(("claude".to_string(), pick.id.clone()));
                cx.update(|w, cx| on_pick(text.to_string().into(), "", 0, ids, w, cx));
            }
            cx.run_until_parked();
        };
        select(cx, &want);
        let words = view.read_with(cx, |v, _| runs_on(&v.model));
        assert_eq!((words.agent.as_ref(), words.model.as_ref()), ("Claude Code", want.as_str()), "the thread shows its pick");
        assert_eq!(words.shown().as_ref(), want.as_str(), "the header draws the model name only");
        assert_eq!(model_of(&api), None, "a thread-only pick leaves the Pilot alone");
        select(cx, SAVE_AS_PILOTS);
        assert_eq!(model_of(&api).as_deref(), Some(pick.id.as_str()), "the save row stores it on the Pilot");
        let (again, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&format!("dm:{}", mate.id)), cx));
        let words = again.read_with(cx, |v, _| runs_on(&v.model));
        assert_eq!((words.agent.as_ref(), words.model.as_ref()), ("Claude Code", want.as_str()), "a Pilot with a pick shows it");
        assert!(!words.default);
    }

    #[test]
    fn options_keep_the_pilots_own_value_and_labels_read_per_month() {
        assert_eq!(spend_options(Some(75.0)), vec![None, Some(50.0), Some(75.0), Some(150.0)]);
        assert_eq!(spend_options(Some(50.0)).len(), 3);
        assert_eq!((spend_label(None).as_str(), spend_label(Some(150.0)).as_str(), spend_label(Some(12.5)).as_str()), ("Off", "$150 a month", "$12.50 a month"));
        assert_eq!(sandbox_options("Mac mini").last().map(|s| s.as_ref()), Some("Mac mini"));
        assert_eq!(sandbox_options("Cloud").len(), 2);
    }

    /// The panel's choices land on the pilot in the store and read back when it opens again (temp store only).
    #[test]
    fn dm_settings_save_to_the_pilot_and_read_back() {
        let api = nova_data::testing::boot_temp("dm-settings").api;
        let draft = Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() };
        let mate = api.teammate_save(draft, None, None).expect("a pilot");
        let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
        let fresh = load_prefs(&api, &mate, Some(dm));
        assert!(fresh.memory && fresh.spend.is_none() && fresh.sandbox.as_ref() == sandboxes()[0]);
        for c in [Change::Permission(2), Change::Sandbox("Cloud".into()), Change::Spend(Some(150.0)), Change::Memory(false)] {
            save(&api, &mate.id, Some(dm), &c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
        }
        let again = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap();
        assert_eq!(again.pilot.permission, Some(Permission::ReadOnly));
        assert_eq!(again.approval, Some(Mode::Ask), "read only is enforced as Ask");
        let p = load_prefs(&api, &again, Some(dm));
        assert_eq!(p, Prefs { permission: 2, sandbox: "Cloud".into(), spend: Some(150.0), memory: false, ask_before: vec![], notes: 0, tools: vec![] });
        // Back to this computer and no limit: the fields clear.
        save(&api, &mate.id, Some(dm), &Change::Sandbox(sandboxes()[0].into())).unwrap();
        save(&api, &mate.id, Some(dm), &Change::Spend(None)).unwrap();
        let cleared = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap();
        assert_eq!((cleared.pilot.sandbox.as_deref(), cleared.pilot.spend_cap_month_usd), (None, None));
        // The model goes to the profile by its catalogue name.
        let reg = Api::list_models();
        let (p, m) = reg.providers.iter().find_map(|p| p.models.first().map(|m| (p.clone(), m.clone()))).expect("a model in the registry");
        let name = m.label.clone().unwrap_or(m.name.clone());
        save(&api, &mate.id, None, &Change::Model(name.clone().into(), None)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let moved = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap();
        assert_eq!((moved.agent.as_str(), moved.model.as_deref()), (p.id.as_str(), Some(m.id.as_str())));
        assert_eq!(moved.name, "Scout", "the rest of the profile stays");
    }

    /// B10b: the composer menu's last row, on a Pilot's thread, stores the thread's current model on the Pilot through
    /// the header's own store write; a thread with no Pilot gets no such row.
    #[gpui::test]
    fn the_composer_menus_save_row_stores_the_threads_model_on_its_pilot(cx: &mut gpui::TestAppContext) {
        use super::super::data;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-menu-save"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let claude = Api::list_models().provider("claude").cloned().expect("the claude agent");
        let pick = claude.models.first().expect("a model").clone();
        let want = SharedString::from(pick.label.clone().unwrap_or(pick.name.clone()));
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let model_of = |api: &Api| api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap().model;
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&format!("dm:{}", mate.id)), cx));
        cx.update(|_, cx| pick_for_thread(&view, Some(want.clone()), cx));
        let hooks = cx.update(|_, cx| ThreadView::model_hooks(&view.downgrade(), cx));
        let save = hooks.on_save.expect("a Pilot's thread has the save row");
        assert_eq!(model_of(&api), None, "a thread-only pick leaves the Pilot alone");
        cx.update(|w, cx| save(w, cx));
        assert_eq!(model_of(&api).as_deref(), Some(pick.id.as_str()), "the row stores the current model on the Pilot");
        let id = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
        let (plain, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx));
        let none = cx.update(|_, cx| ThreadView::model_hooks(&plain.downgrade(), cx));
        assert!(none.on_save.is_none(), "no Pilot, no row");
    }

    /// B10b: "Agent default" in the menu clears the thread's pick, so its turns pass no model (a Pilot's own model does
    /// not apply either), and the chip then shows the agent's default model in muted text; a real pick makes it plain again.
    #[gpui::test]
    fn agent_default_clears_the_threads_pick_and_the_chip_shows_the_default_muted(cx: &mut gpui::TestAppContext) {
        use super::super::data;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-agent-default"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let claude = Api::list_models().provider("claude").cloned().expect("the claude agent");
        let label = |m: &nova_data::sequence_core::providers::Model| SharedString::from(m.label.clone().unwrap_or(m.name.clone()));
        let (first, other) = (label(&claude.models[0]), label(&claude.models[1]));
        let id = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| c.set_model(other.clone(), "", 0, cx));
        assert_eq!(api.turn_next_get(id).unwrap().model.as_deref(), Some(claude.models[1].id.as_str()), "a model is picked");
        let hooks = cx.update(|_, cx| ThreadView::model_hooks(&view.downgrade(), cx));
        assert!(!hooks.at_default);
        let on_default = hooks.on_default.expect("Agent default is a choice");
        cx.update(|w, cx| on_default("Claude Code".into(), first.clone(), w, cx));
        let next = api.turn_next_get(id).unwrap();
        assert_eq!((next.agent.as_deref(), next.model), (Some("claude"), None), "the pick is cleared, the agent stays");
        assert_eq!(view.read_with(cx, |v, _| v.model.real.as_ref().unwrap().model.clone()), None, "the run passes no model argument");
        assert!(composer.read_with(cx, |c, _| c.chip_muted), "the default's icon shows muted");
        assert!(cx.update(|_, cx| ThreadView::model_hooks(&view.downgrade(), cx)).at_default, "the menu checks Agent default");
        composer.update(cx, |c, cx| c.set_model(other.clone(), "", 0, cx));
        assert!(!composer.read_with(cx, |c, _| c.chip_muted), "a real pick is plain again");
        // A Pilot's direct thread: the cleared pick beats the Pilot's own model.
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), model: Some(claude.models[1].id.clone()), ..Draft::default() }, None, None).expect("a pilot");
        let (dm, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&format!("dm:{}", mate.id)), cx));
        let thread = dm.read_with(cx, |v, _| v.real_thread()).expect("its thread");
        let (_, own) = nova_data::seq_shell::teammates::direct_turn_in(&api.store.lock().unwrap(), &mate.id, Some(thread)).unwrap();
        assert_eq!(own.model.as_deref(), Some(claude.models[1].id.as_str()), "the Pilot's own model before the pick");
        dm.update(cx, |v, cx| v.pick_agent_default("Claude Code".into(), first.clone(), cx));
        let (_, run) = nova_data::seq_shell::teammates::direct_turn_in(&api.store.lock().unwrap(), &mate.id, Some(thread)).unwrap();
        assert_eq!((run.model, run.args), (None, vec![]), "Agent default: no model argument");
    }

    /// 826: a search hit on a one-Pilot DM opens that DM (`Route::Dm`), never its thread as a channel, so nothing to add
    /// a reaction is drawn; the DM reached by its thread key (a route kept from before, a surface) reads as the DM too.
    /// Control: a plain thread's hit opens the channel, which offers reactions.
    #[gpui::test]
    fn a_search_hit_on_a_dm_opens_the_dm_with_nothing_to_react_with(cx: &mut gpui::TestAppContext) {
        use super::super::data::{self as data, Item};
        use nova_shell::Route;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("dm-search-826"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
        let plain = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            s.add_message(dm, "user", "text", "Thanks, that is all zebrafish.").unwrap();
            s.add_message(plain, "user", "text", "More zebrafish in the parser.").unwrap();
        }
        let (_, hits) = crate::chat::search::real_results(&api, "zebrafish", None);
        let go: Vec<Route> = hits.iter().filter_map(|h| h.go.clone()).collect();
        assert!(go.contains(&Route::Dm(mate.id.clone().into())), "the DM's hit opens the DM: {go:?}");
        assert!(!go.contains(&Route::Channel(crate::real::thread_key(dm).into())), "never as a channel: {go:?}");
        assert!(go.contains(&Route::Channel(crate::real::thread_key(plain).into())), "control: a plain thread's hit opens it: {go:?}");
        let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        for (key, is_dm) in [(format!("dm:{}", mate.id), true), (crate::real::thread_key(dm), true), (crate::real::thread_key(plain), false)] {
            let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
            let (one_pilot_dm, ix) = view.read_with(vcx, |v, _| {
                let ix = v.model.items.iter().position(|i| matches!(i, Item::Message { id: Some(_), .. } | Item::Bubble { id: Some(_), .. }));
                (v.model.kind == data::Kind::Dm && v.model.pilot.is_some(), ix)
            });
            assert_eq!(one_pilot_dm, is_dm,"{key} opens as {}", if is_dm { "the DM" } else { "a channel" });
            let ix = ix.unwrap_or_else(|| panic!("{key}: the message is drawn"));
            view.update(vcx, |v, cx| {
                v.forced.react_hover = Some(ix);
                v.reacting = Some(ix);
                cx.notify();
            });
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            for s in [format!("react-add-{ix}"), format!("react-picker-{ix}")] {
                assert_eq!(vcx.debug_bounds(sel(s.clone())).is_some(), !is_dm, "{key}: {s} drawn only outside a one-Pilot DM");
            }
        }
    }
}

#[cfg(test)]
mod rev1093 {
    use super::*;

    /// Reviewer (PR 1093): the row the picker shows for the `opus` alias, picked or saved, keeps `opus`.
    #[gpui::test]
    fn rev1093_the_opus_row_still_runs_opus(cx: &mut gpui::TestAppContext) {
        use super::super::data;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("rev1093"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let claude = Api::list_models().provider("claude").cloned().expect("the claude agent");
        let opus = claude.model("opus").expect("opus").clone();
        let row = SharedString::from(opus.label.clone().unwrap_or(opus.name.clone()));
        // A Pilot saved on the bare alias: re-saving the row it reads as (Save row, or an effort change in the panel).
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), model: Some("opus".into()), ..Draft::default() }, None, None).expect("a pilot");
        save(&api, &mate.id, None, &Change::Model(row.clone(), None)).unwrap();
        let after = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap().model;
        // A thread pick of the same row.
        let id = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&crate::real::thread_key(id)), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| c.set_model(row.clone(), "", 0, cx));
        let picked = api.turn_next_get(id).unwrap().model;
        assert_eq!((after.as_deref(), picked.as_deref()), (Some("opus"), Some("opus")), "row {row:?}: saved, picked");
    }
}
