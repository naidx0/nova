//! A workspace's limits, on its page in Settings, Workspaces: the highest permission any run in it may reach and
//! which agents and tools may run there (the core's `WorkspacePolicy`, which every run of the workspace is capped by).
//! The people who manage the workspace set them; everyone else in it reads them. A plugin's tools arrive through its
//! connector, so Tools allowed covers them; the record's own plugin list is kept as it was stored.

use gpui::{div, App, Div, ElementId, Global, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::sequence_core::approval::Mode;
use nova_data::sequence_core::members::Role as MemberRole;
use nova_data::sequence_core::workspace_policy::WorkspacePolicy;
use nova_data::sequence_core::workspaces::member_key;
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix};
use nova_kit::icons::icon;
use nova_kit::overlays::menu::{Lead, MenuEntry, MenuItem};
use nova_kit::overlays::{self, AnchorSlot, Placement, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_14, sp_5};
use nova_kit::{centered, u, ActiveTheme};

use super::real::ME;
use super::state::ui;
use super::ui::{choice_of, meta, row, open_section};
use crate::pages::foundations::composer::permissions_hint;

pub const TITLE: &str = "Limits";
pub const MODE: &str = "Highest permission";
pub const AGENTS: &str = "Agents allowed";
pub const TOOLS: &str = "Tools allowed";
/// The permissions, least first, in the words the chat box and a Pilot's settings use.
pub const MODES: [Mode; 4] = [Mode::Ask, Mode::Edits, Mode::Auto, Mode::Skip];
const MENU_W: f32 = 240.;

/// Which of the record's two lists a control edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Agents,
    Tools,
}

impl Kind {
    fn slug(self) -> &'static str {
        match self {
            Kind::Agents => "agents",
            Kind::Tools => "tools",
        }
    }
    /// The menu's first row and the control's word when nothing is restricted.
    pub fn any(self) -> &'static str {
        match self {
            Kind::Agents => "Any agent",
            Kind::Tools => "Any tool",
        }
    }
    fn plural(self) -> &'static str {
        match self {
            Kind::Agents => "agents",
            Kind::Tools => "tools",
        }
    }
    fn list(self, p: &WorkspacePolicy) -> &Option<Vec<String>> {
        match self {
            Kind::Agents => &p.allowed_agents,
            Kind::Tools => &p.allowed_connectors,
        }
    }
    fn set(self, p: &mut WorkspacePolicy, list: Option<Vec<String>>) {
        match self {
            Kind::Agents => p.allowed_agents = list,
            Kind::Tools => p.allowed_connectors = list,
        }
    }
    /// Everything of this kind the person has, by (id, name): the agents on this computer, or their tools.
    fn all(self, cx: &mut App) -> Vec<(String, SharedString)> {
        match self {
            Kind::Agents => super::pilots::agents(cx),
            Kind::Tools => match ui(cx).real.as_ref() {
                Some(r) => r.lists.tools.iter().map(|c| (c.id.clone(), c.name.clone())).collect(),
                None => super::data::WORKSPACE_TOOLS.iter().map(|(k, n, _)| (k.trim_start_matches("tool.").to_string(), SharedString::from(*n))).collect(),
            },
        }
    }
}

/// The sample workspace's limits: they change on screen and are kept nowhere.
#[derive(Default)]
struct Sample(Option<WorkspacePolicy>);
impl Global for Sample {}

fn sample(cx: &App) -> WorkspacePolicy {
    cx.try_global::<Sample>().and_then(|s| s.0.clone()).unwrap_or(WorkspacePolicy { highest_mode: Mode::Auto, ..Default::default() })
}

/// What the section shows of one workspace.
#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    pub policy: WorkspacePolicy,
    /// The person manages the workspace, so the rows are controls.
    pub can_set: bool,
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Workspace `ws`'s limits as the person may see them. No record reads as no limit; someone who is not in the
/// workspace reads no limit and sets none.
pub fn read(ws: &str, cx: &mut App) -> Limits {
    let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) else { return Limits { policy: sample(cx), can_set: true } };
    let policy = api.workspace_policy_get(ws.to_string(), ME.to_string()).ok().flatten().unwrap_or_default();
    let can_set = api.store.lock().ok().and_then(|s| s.member(&member_key(ws), ME).ok().flatten()).is_some_and(|m| m.role >= MemberRole::Admin);
    Limits { policy, can_set }
}

/// `list` with `id` switched: off when it was allowed, on when it was not. With no list every one of `all` is allowed,
/// so the first switch keeps the others and drops `id`.
pub fn toggled(list: &Option<Vec<String>>, all: &[String], id: &str) -> Vec<String> {
    match list {
        None => all.iter().filter(|a| !same(a, id)).cloned().collect(),
        Some(l) if l.iter().any(|a| same(a, id)) => l.iter().filter(|a| !same(a, id)).cloned().collect(),
        Some(l) => l.iter().cloned().chain([id.to_string()]).collect(),
    }
}

/// What a list's control says: the kind's "Any" word with no list, "None" for an empty one, up to two names, else
/// their number.
pub fn words(kind: Kind, list: &Option<Vec<String>>, all: &[(String, SharedString)]) -> String {
    let Some(l) = list else { return kind.any().to_string() };
    let name = |id: &String| all.iter().find(|a| same(&a.0, id)).map_or_else(|| id.clone(), |a| a.1.to_string());
    match l.len() {
        0 => "None".to_string(),
        1 | 2 => l.iter().map(name).collect::<Vec<_>>().join(", "),
        n => format!("{n} {}", kind.plural()),
    }
}

/// The rows of a list's menu as (id, name, allowed): everything the person has, then what the record names that this
/// computer does not have (so it can still be taken off).
pub fn options(list: &Option<Vec<String>>, all: &[(String, SharedString)]) -> Vec<(String, SharedString, bool)> {
    let on = |id: &str| list.as_ref().is_none_or(|l| l.iter().any(|a| same(a, id)));
    let mut out: Vec<(String, SharedString, bool)> = all.iter().map(|(id, name)| (id.clone(), name.clone(), on(id))).collect();
    for id in list.iter().flatten() {
        if !all.iter().any(|a| same(&a.0, id)) {
            out.push((id.clone(), SharedString::from(id.clone()), true));
        }
    }
    out
}

/// Writes workspace `ws`'s limits changed by `f`. A refusal (someone who does not manage it) is a toast and nothing
/// is kept.
pub fn write(ws: &str, f: impl FnOnce(&mut WorkspacePolicy), window: &mut Window, cx: &mut App) {
    let mut p = read(ws, cx).policy;
    f(&mut p);
    let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) else {
        cx.set_global(Sample(Some(p)));
        return window.refresh();
    };
    if let Err(e) = api.workspace_policy_set(ws.to_string(), ME.to_string(), p) {
        let why = if e.contains("not_allowed") { "Only the people who manage this workspace can change its limits.".to_string() } else { nova_data::plain_error(&e).0 };
        overlays::toast(Toast::error(why), cx);
    }
    window.refresh();
}

/// The permission named `word` becomes the workspace's highest.
pub fn set_mode(ws: &str, word: &str, window: &mut Window, cx: &mut App) {
    let Some(mode) = MODES.into_iter().find(|m| permissions_hint(*m) == word) else { return };
    write(ws, |p| p.highest_mode = mode, window, cx);
}

/// Switches `id` in the workspace's `kind` list; `None` lifts the list (anything of the kind, new ones too).
pub fn toggle(ws: &str, kind: Kind, id: Option<&str>, window: &mut Window, cx: &mut App) {
    let all: Vec<String> = kind.all(cx).into_iter().map(|a| a.0).collect();
    write(ws, |p| { let next = id.map(|id| toggled(kind.list(p), &all, id)); kind.set(p, next) }, window, cx);
}

/// A list's menu: the "Any" row, then each agent or tool with a tick while it is allowed.
pub fn entries(ws: &SharedString, kind: Kind, list: &Option<Vec<String>>, all: &[(String, SharedString)]) -> Vec<MenuEntry> {
    let tick = |on: bool| if on { Lead::Icon("check") } else { Lead::None };
    let any = ws.clone();
    let mut rows = vec![MenuEntry::Item(MenuItem::new("any", tick(list.is_none()), kind.any()).hint("New ones too").on_select(move |w, cx| toggle(&any, kind, None, w, cx)))];
    let each = options(list, all);
    if !each.is_empty() {
        rows.push(MenuEntry::Divider);
    }
    for (i, (id, name, on)) in each.into_iter().enumerate() {
        let ws = ws.clone();
        rows.push(MenuEntry::Item(MenuItem::new(format!("o{i}"), tick(on), name).on_select(move |w, cx| toggle(&ws, kind, Some(&id), w, cx))));
    }
    rows
}

/// A list's control: the words in a select's box; a click opens the menu under it. Selector `ws-limit-{kind}-pick`,
/// menu `ws-limit-{kind}-menu`.
fn pick(ws: &SharedString, kind: Kind, list: &Option<Vec<String>>, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let all = kind.all(cx);
    let slug = kind.slug();
    let eid = ElementId::Name(format!("ws-limit-{slug}-pick").into());
    let hs = hover_state(eid.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let slot = AnchorSlot::new();
    let (at, ws, shown, menu) = (slot.clone(), ws.clone(), list.clone(), format!("ws-limit-{slug}-menu"));
    let rows = all.clone();
    div().debug_selector(move || format!("ws-limit-{slug}-pick")).relative().flex_none().child(
        div()
            .id(eid)
            .h(u(sp_14))
            .px(u(sp_5))
            .gap(u(6.))
            .flex()
            .items_center()
            .rounded(u(nova_kit::units::radius::ROW))
            .bg(mix(gpui::transparent_black(), t.hover, h))
            .border(nova_kit::units::hair(0.5))
            .border_color(t.border_control)
            .cursor_pointer()
            .on_hover(fade_listener(hs))
            .on_click(move |_, w, cx| {
                let Some(anchor) = at.rect(cx) else { return };
                overlays::open_menu(menu.clone(), anchor, Placement::MENU, MENU_W, entries(&ws, kind, &shown, &rows), None, None, w, cx);
            })
            .child(slot.probe())
            .child(label(words(kind, list, &all), Role::SECONDARY, t.text1).debug_selector(move || format!("ws-limit-{slug}-words")))
            .child(centered(8., 8.).child(icon("chevron-down", 12., t.text1))),
    )
}

/// The Limits section of workspace `ws` (named `name`): controls for the people who manage it, the same words as
/// plain text for everyone else, with a line saying who sets them.
pub fn limits_section(ws: &SharedString, name: &SharedString, window: &mut Window, cx: &mut App) -> Div {
    let l = read(ws, cx);
    let who = (!l.can_set).then(|| meta(format!("Set by the people who manage {name}"), cx).debug_selector(|| "ws-limits-who".into()).into_any_element());
    let mode_word = permissions_hint(l.policy.highest_mode);
    let mode = row("ws-limit-mode", MODE).flush().role(Role::BODY);
    let mode = if l.can_set {
        let ws = ws.clone();
        let options = MODES.iter().map(|m| SharedString::from(permissions_hint(*m))).collect();
        mode.right(div().debug_selector(|| "ws-limit-mode-pick".into()).flex_none().child(choice_of("limit-mode", mode_word, options).on_pick(move |word, w, cx| set_mode(&ws, &word, w, cx))))
    } else {
        mode.right(meta(mode_word, cx).debug_selector(|| "ws-limit-mode-read".into()))
    };
    let mut card = open_section(TITLE, who, cx).debug_selector(|| "ws-limits".into()).child(mode);
    for (i, (kind, title)) in [(Kind::Agents, AGENTS), (Kind::Tools, TOOLS)].into_iter().enumerate() {
        let list = kind.list(&l.policy).clone();
        let r = row(ElementId::Name(format!("ws-limit-{}", kind.slug()).into()), title).flush().role(Role::BODY).last(i == 1);
        card = card.child(if l.can_set {
            r.right(pick(ws, kind, &list, window, cx))
        } else {
            let all = kind.all(cx);
            let slug = kind.slug();
            r.right(meta(words(kind, &list, &all), cx).debug_selector(move || format!("ws-limit-{slug}-read")))
        });
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nova_shell::{Chrome, Route};

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// The first switch under "any" keeps the others; a second switch takes it off or puts it back; letter case in a
    /// stored id does not make a second entry.
    #[test]
    fn a_switch_turns_one_name_and_keeps_the_rest() {
        let all = ids(&["claude", "codex", "gemini"]);
        assert_eq!(toggled(&None, &all, "codex"), ["claude", "gemini"]);
        assert_eq!(toggled(&Some(ids(&["claude", "gemini"])), &all, "gemini"), ["claude"]);
        assert_eq!(toggled(&Some(ids(&["claude"])), &all, "codex"), ["claude", "codex"]);
        assert_eq!(toggled(&Some(ids(&["Claude"])), &all, "claude"), Vec::<String>::new());
        assert!(toggled(&None, &[], "codex").is_empty());
    }

    #[test]
    fn the_control_says_any_none_the_names_or_their_number() {
        let all: Vec<(String, SharedString)> = vec![("claude".into(), "Claude Code".into()), ("codex".into(), "Codex".into()), ("gemini".into(), "Gemini CLI".into())];
        assert_eq!(words(Kind::Agents, &None, &all), "Any agent");
        assert_eq!(words(Kind::Tools, &None, &all), "Any tool");
        assert_eq!(words(Kind::Agents, &Some(vec![]), &all), "None");
        assert_eq!(words(Kind::Agents, &Some(ids(&["codex"])), &all), "Codex");
        assert_eq!(words(Kind::Agents, &Some(ids(&["claude", "grok"])), &all), "Claude Code, grok");
        assert_eq!(words(Kind::Agents, &Some(ids(&["claude", "codex", "gemini"])), &all), "3 agents");
        assert_eq!(words(Kind::Tools, &Some(ids(&["a", "b", "c", "d"])), &all), "4 tools");
    }

    /// The menu lists what the person has, ticked while allowed, and keeps a stored name this computer lacks.
    #[test]
    fn the_menu_ticks_what_is_allowed_and_keeps_a_name_this_computer_lacks() {
        let all: Vec<(String, SharedString)> = vec![("claude".into(), "Claude Code".into()), ("codex".into(), "Codex".into())];
        let on = |list: &Option<Vec<String>>| options(list, &all).into_iter().map(|o| (o.0, o.2)).collect::<Vec<_>>();
        assert_eq!(on(&None), [("claude".to_string(), true), ("codex".to_string(), true)]);
        assert_eq!(on(&Some(ids(&["codex", "grok"]))), [("claude".to_string(), false), ("codex".to_string(), true), ("grok".to_string(), true)]);
        assert_eq!(entries(&"w".into(), Kind::Agents, &None, &all).len(), 4, "any, a divider, two agents");
        assert_eq!(entries(&"w".into(), Kind::Agents, &None, &[]).len(), 1, "with nothing to list, only the any row");
    }

    /// The app on a temp store with Settings, Workspaces open on workspace `ws`.
    fn open<'a>(cx: &'a mut TestAppContext, ws: &str) -> &'a mut VisualTestContext {
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage(format!("workspaces/{ws}").into()), Chrome::Mac));
        // Tall enough that Limits, under the workspace's Rules card, is on screen for a click.
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
        vcx.run_until_parked();
        vcx
    }

    fn boot(cx: &mut TestAppContext, tag: &str) -> std::sync::Arc<nova_data::seq_shell::Api> {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp(tag);
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        cx.update(|cx| nova_data::api(cx).expect("the temp store"))
    }

    /// A workspace the person made: the section's controls write the workspace's record, which the run path reads.
    #[gpui::test]
    fn a_manager_sets_the_highest_permission_and_the_lists(cx: &mut TestAppContext) {
        let api = boot(cx, "ws-limits-set");
        let ws = api.workspaces_create("Acme".into(), ME.into()).unwrap().id;
        assert_eq!(api.workspace_policy_get(ws.clone(), ME.into()).unwrap(), None, "nothing is set to begin with");
        let vcx = open(cx, &ws);
        assert!(vcx.debug_bounds("ws-limits").is_some(), "the section draws");
        assert!(vcx.debug_bounds("ws-limits-who").is_none(), "a manager is not told who sets them");
        // No grey line under Highest permission: it was too much. The row is its title.
        assert!(vcx.debug_bounds("ws-limit-mode-title").is_some() && vcx.debug_bounds("ws-limit-mode-detail").is_none(), "no second line under Highest permission");
        for sel in ["ws-limit-mode-pick", "ws-limit-agents-pick", "ws-limit-tools-pick"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{sel} is a control");
        }
        // The highest permission.
        vcx.update(|w, cx| set_mode(&ws, "Ask first", w, cx));
        assert_eq!(api.workspace_policy_get(ws.clone(), ME.into()).unwrap().unwrap().highest_mode, Mode::Ask);
        vcx.update(|w, cx| set_mode(&ws, "no such word", w, cx));
        assert_eq!(api.workspace_policy_get(ws.clone(), ME.into()).unwrap().unwrap().highest_mode, Mode::Ask, "a word that is no permission writes nothing");
        // The agents' menu opens under its control, and its Any row is there to pick.
        let b = vcx.debug_bounds("ws-limit-agents-pick").unwrap();
        vcx.simulate_click(b.center(), Modifiers::none());
        for _ in 0..3 {
            vcx.run_until_parked();
            vcx.update(|w, _| w.refresh());
        }
        vcx.run_until_parked();
        assert!(vcx.update(|_, cx| overlays::is_open("ws-limit-agents-menu", cx)), "the menu is open");
        assert!(vcx.debug_bounds("ws-limit-agents-menu-any").is_some(), "its Any row is drawn");
        vcx.update(overlays::close);
        // A switch on a named agent restricts the list; Any lifts it. The mode set before stays.
        vcx.update(|w, cx| toggle(&ws, Kind::Agents, Some("codex"), w, cx));
        let p = api.workspace_policy_get(ws.clone(), ME.into()).unwrap().unwrap();
        assert!(p.allowed_agents.as_ref().is_some_and(|l| !l.iter().any(|a| a == "codex")), "codex is off the list: {:?}", p.allowed_agents);
        assert!(p.agent_denial("codex").is_some(), "and the run path's check now refuses it");
        assert_eq!(p.highest_mode, Mode::Ask, "the other fields are kept");
        vcx.update(|w, cx| toggle(&ws, Kind::Agents, Some("codex"), w, cx));
        assert!(api.workspace_policy_get(ws.clone(), ME.into()).unwrap().unwrap().agent_denial("codex").is_none(), "a second switch allows it again");
        vcx.update(|w, cx| toggle(&ws, Kind::Agents, None, w, cx));
        assert_eq!(api.workspace_policy_get(ws.clone(), ME.into()).unwrap().unwrap().allowed_agents, None, "Any lifts the list");
        vcx.update(|w, cx| toggle(&ws, Kind::Tools, Some("github"), w, cx));
        let p = api.workspace_policy_get(ws.clone(), ME.into()).unwrap().unwrap();
        assert!(p.allowed_connectors.is_some() && p.allowed_agents.is_none(), "the tools list is its own: {p:?}");
        assert!(p.connector_denial("github", None).is_some(), "a tool taken off is refused");
    }

    /// Someone in the workspace who does not manage it reads the limits as text, with who sets them, and a write of
    /// theirs is refused and keeps nothing.
    #[gpui::test]
    fn a_member_reads_the_limits_and_cannot_change_them(cx: &mut TestAppContext) {
        let api = boot(cx, "ws-limits-read");
        let ws = {
            let s = api.store.lock().unwrap();
            let ws = s.create_workspace("Theirs", "ana").unwrap().id;
            let net = nova_data::sequence_core::members::Loopback::default();
            let inv = s.workspace_invite(&net, &ws, "ana", ME, MemberRole::Member).unwrap();
            s.accept_invite(&net, &inv.code, ME, "Me", &[]).unwrap();
            s.set_workspace_policy(&ws, "ana", &WorkspacePolicy { highest_mode: Mode::Edits, allowed_agents: Some(vec!["claude".into()]), ..Default::default() }).unwrap();
            ws
        };
        let vcx = open(cx, &ws);
        assert!(vcx.debug_bounds("ws-limits-who").is_some(), "the section says who sets the limits");
        for sel in ["ws-limit-mode-read", "ws-limit-agents-read", "ws-limit-tools-read"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{sel} is plain text");
        }
        for sel in ["ws-limit-mode-pick", "ws-limit-agents-pick", "ws-limit-tools-pick"] {
            assert!(vcx.debug_bounds(sel).is_none(), "{sel}: no control for a member");
        }
        let l = vcx.update(|_, cx| read(&ws, cx));
        assert_eq!((l.can_set, l.policy.highest_mode), (false, Mode::Edits));
        let before = api.workspace_policy_get(ws.clone(), ME.into()).unwrap();
        vcx.update(|w, cx| set_mode(&ws, "Full access", w, cx));
        assert_eq!(api.workspace_policy_get(ws.clone(), ME.into()).unwrap(), before, "the core refuses the write");
        let said = vcx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        assert!(said.iter().any(|t| t.contains("Only the people who manage this workspace")), "and the page says why: {said:?}");
    }
}
