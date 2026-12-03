//! The composer's model picker, layered as T3 Code's is: provider, favourites, models, reasoning levels, and at the
//! bottom the permission access modes. On the left
//! a rail: the Favourites star, then each connected agent's logo ("narrow stuff down by provider first"). Beside it the
//! search over the chosen agent's current models; their older generations wait behind one "Older models" row at the
//! end, and the highlighted model's own description sits under them. On the right the highlighted model's reasoning
//! levels (a stepped slider under the list where the window is too narrow for the column). Under it all a bar with the
//! access button, whose popover holds the agent's own levels. The picker sizes itself to the room the window gives it:
//! its list, rail and column scroll inside, and its bar is always whole.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, AppContext as _, Context, ElementId, Entity, InteractiveElement, IntoElement, KeyDownEvent, MouseMoveEvent, ParentElement, Pixels, Point,
    Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{kbd, menu::HINT, menu_row, rule_h, rule_v, Slider};
use nova_kit::icons::icon;
use nova_kit::overlays::input::{query_line, Query};
use nova_kit::overlays::menu::{lead, Lead};
use nova_kit::overlays::{self, Overlay, Placement, Rect};
use nova_kit::typeface::{label, scaled, Role};
use nova_kit::units::sp_2;
use nova_kit::{u, ActiveTheme};

use nova_data::seq_shell::agents::{levels_of, nearest_level, AccessLevel};

use super::composer::{fresh_models, level_icon, levels_of as effort_levels_of, model_providers, pref_id, shared_picker, OnPick, Picker, SELECTOR_ID};
use super::data::{model_notes, older_flags, ModelProvider};

/// The list's one line while no provider is added.
pub const NOTHING_TO_PICK: &str = "No models to pick yet";

thread_local! {
    static STAGE_EFFORT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static STAGE_ACCESS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A scene's next menu opens with the keys in the reasoning levels (the column, or the slider in a narrow window).
pub fn stage_effort_flyout() {
    STAGE_EFFORT.with(|s| s.set(true));
}

/// A scene's next menu opens with its access popover out (b10f), as a press on the bar's access button does.
pub fn stage_access_pop() {
    STAGE_ACCESS.with(|s| s.set(true));
}

/// Makes an agent and a model the default.
pub type OnDefault = Rc<dyn Fn(SharedString, SharedString, &mut Window, &mut App)>;

/// What an owner adds to the menu beyond the pick it hears: a Pilot's thread ends with "Save as this Pilot's model".
#[derive(Clone, Default)]
pub struct Hooks {
    pub on_save: Option<nova_kit::controls::Callback>,
    /// "Agent default" is a choice of its own: the owner hears the agent's name and its default model's, and clears its pick.
    pub on_default: Option<OnDefault>,
    /// The thread is on the agent's default now: the check sits on that row, not on a model.
    pub at_default: bool,
    /// The thread's own agent and model ids: the menu opens on that row, not the first row reading `current` (1117).
    pub ids: super::composer::Ids,
    /// The owner's own effort level (its id) for the thread's model: the levels check it, not the saved preference.
    pub level: Option<SharedString>,
    /// The box's access: the bar's button and its popover of the levels the chosen model's agent's CLI has. None: no
    /// access (a Pilot's model).
    pub access: Option<Access>,
    /// Agents (their kinds) offered although Nova holds no signed-in account for them yet: the first run offers every
    /// provider it lists, and a pick from one leads into its own sign-in.
    pub offer: Option<Rc<std::collections::BTreeSet<String>>>,
}

/// The access section's owner (T3 Code's runtime modes in its picker; "you choose them at the model picker").
#[derive(Clone)]
#[allow(clippy::type_complexity)] // one-off signatures, an alias would not be reused
pub struct Access {
    /// The level a run on an agent (its kind) takes now; none where its mode is no level of the agent's (Ask a
    /// setting holds).
    pub now: Rc<dyn Fn(&str, &App) -> Option<&'static AccessLevel>>,
    /// An agent takes a level: pressed, or carried to the picked model's agent (its nearest where it lacks the one asked for).
    pub set: Rc<dyn Fn(&str, &'static AccessLevel, &mut Window, &mut App)>,
}

/// The rail: its logos and the gear at its foot (T3 Code's provider sidebar).
const RAIL_W: f32 = 44.0;
/// A rail item: a logo centred in a square a row high.
const RAIL_ITEM: f32 = 32.0;
const RAIL_LOGO: f32 = 18.0;
const RAIL_GAP: f32 = 4.0;
/// How much of the next agent's square peeks out under the rail's fold fade where more agents are under it.
const RAIL_PEEK: f32 = 16.0;
/// The short rule under the Favourites star, setting it apart from the agents.
const RAIL_RULE_W: f32 = 20.0;
const RAIL_ITEM_RADIUS: f32 = 8.0;
/// The list's width at the default text size: a model's name with its star, number key and check.
const LIST_W: f32 = 276.0;
/// The reasoning column's width: "Reasoning" and the model's name over it, a level with its Default tag and check.
const COL_W: f32 = 164.0;
/// The narrow menu (a window with no room for the reasoning column): the rail and the list.
pub const MENU_W: f32 = RAIL_W + LIST_W;
/// The menu's natural height (BRAND, Model menu: 420 at most); a window with less room gets a shorter menu.
const NAT_H: f32 = 420.0;
/// The fewest model rows the menu stands at (coordinator, Nov 30: "never below about 5 model rows plus the footer"):
/// where neither side of the box has that room, it is shorter, never over the box.
pub const MIN_ROWS: usize = 5;
/// The kit's rule under the search line, over the description and over the bar: half a CSS px, one device pixel at
/// least.
fn rule() -> f32 {
    f32::from(nova_kit::units::hair(0.5)) / nova_kit::units::zoom()
}
/// The search line on top: Reason's, a little over a row; the column's header shares its line.
const SEARCH_H: f32 = 36.0;
/// The bar under it all: the access button, Save or Connect.
const BAR_H: f32 = 44.0;
/// A bar button and the access popover's segments: the kit's pick pills.
const BAR_BTN_H: f32 = nova_kit::controls::segmented::PICK_H;
/// A bar button's side padding, the words inside its pill.
const BAR_BTN_PAD: f32 = 10.0;
/// The bar's side inset: the menu's padding and the 2 that sets the access button under the list's row ends.
const BAR_INSET: f32 = 8.0;
/// The access glyphs, the size a pick pill draws its icon at.
const PICK_ICON: f32 = nova_kit::controls::segmented::PICK_ICON;
const PAD: f32 = 6.0;
const ROW: f32 = nova_kit::controls::menu::ROW_H;
/// The description under the list: two lines of its words at most, never cut mid-word.
const DESC_H: f32 = 48.0;
/// A check's slot at a row's end, kept on every row so the number keys line up.
const CHECK: f32 = 14.0;
/// The access popover: a level's row, its word with "Default" and the check, and its one line under the word whole at
/// the default text size (it wraps at a larger one).
const POP_W: f32 = 412.0;
/// The access list's "Access" label over its levels (the kit's menu label).
const ACCESS_HEAD_H: f32 = 28.0;
/// The narrow slider's card inset.
const POP_PAD: f32 = 12.0;
/// The slider's thumb overhang (the kit's `Slider` is its track and this much more).
const THUMB: f32 = 17.0;
/// How long the pointer rests on a row it crossed on its way to the column before that row takes the column (a wait,
/// not a motion).
const PATH_REST: Duration = Duration::from_millis(300);
/// How many of the listed models take a number shortcut (cmd-1 to cmd-9).
const NUMBERED: usize = 9;
/// A search's group header: an agent's logo and name.
const HEAD_LOGO: f32 = 16.0;
const HEAD_H: f32 = 28.0;
const HEAD_GAP: f32 = sp_2;

/// The menu's width with the reasoning column, after the text size.
fn wide_w() -> f32 {
    RAIL_W + scaled(LIST_W) + scaled(COL_W)
}

/// The menu's width without the column (a narrow window), after the text size.
pub fn menu_w() -> f32 {
    RAIL_W + scaled(LIST_W)
}

/// The agent a provider's models run on, by the name people know it.
pub fn agent_label(provider: &str) -> String {
    match nova_kit::catalog::Provider::parse(provider) {
        Some(nova_kit::catalog::Provider::Anthropic) => "Claude Code".into(),
        Some(nova_kit::catalog::Provider::OpenAI) => "Codex".into(),
        _ => provider.to_string(),
    }
}

/// A real thread's model label by registry id or name ("sonnet" or "Claude Sonnet" -> "Sonnet 5.5"):
/// the composer prints no name (363) but the menu opens on it and its icon derives from it.
pub fn model_label(model_id: &str) -> Option<SharedString> {
    use nova_data::sequence_core::providers::{registry, Registry};
    let merged;
    let reg: &Registry = if nova_data::current().is_some() {
        merged = list_models();
        &merged
    } else {
        registry()
    };
    // A custom model (Settings > Providers) reads as the name it was given.
    label_in(reg, model_id).or_else(|| crate::pages::settings::providers::custom_models().into_iter().find(|c| c.id == model_id).map(|c| c.name.into()))
}

/// [`model_label`] in a registry already read.
pub fn label_in(reg: &nova_data::sequence_core::providers::Registry, model_id: &str) -> Option<SharedString> {
    let m = reg.providers.iter().flat_map(|p| p.models.iter()).find(|m| m.id == model_id || m.name == model_id)?;
    Some(m.label.clone().unwrap_or_else(|| m.name.clone()).into())
}

thread_local! {
    static REGISTRY_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The person's model registry, read from the models cache now; each read is counted on this thread.
pub fn list_models() -> nova_data::sequence_core::providers::Registry {
    REGISTRY_READS.with(|n| n.set(n.get() + 1));
    nova_data::Api::list_models()
}

/// How many times [`list_models`] read the models cache on this thread (tests: the Models fold-out reads it once per
/// open, not on every redraw).
pub fn registry_reads() -> usize {
    REGISTRY_READS.with(|n| n.get())
}

/// What the rail has chosen: the favourites, or one agent's models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Favourites,
    Agent(usize),
}

/// Where the keys are: Tab and Shift-Tab, Left and Right move between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Zone {
    Rail,
    List,
    Reasoning,
    Bar,
}

impl Zone {
    fn word(self) -> &'static str {
        match self {
            Zone::Rail => "rail",
            Zone::List => "list",
            Zone::Reasoning => "reasoning",
            Zone::Bar => "bar",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    /// A model row: its provider and its place in that provider's list.
    Model(usize, usize),
    /// The "Older models" row of an agent's list.
    Older(usize),
}

pub struct ModelMenu {
    picker: Entity<Picker>,
    on_pick: OnPick,
    hooks: Hooks,
    /// The current choice: its provider, model and effort level.
    agent: usize,
    model: usize,
    effort: usize,
    tab: Tab,
    favs: BTreeSet<SharedString>,
    /// Settings' starred, hidden and switched-off ids (1034, R10n), as the shared picker read them on open.
    starred: BTreeSet<String>,
    hidden: BTreeSet<String>,
    /// Settings' model order (1034).
    order: Vec<String>,
    /// The stars as the menu opened: a list keeps its order while it is open, so a star pressed moves no row.
    stars_open: BTreeSet<String>,
    favs_open: BTreeSet<SharedString>,
    /// Each provider's models that a newer one of their family replaces ([`older_flags`]), row for row.
    older: Vec<Vec<bool>>,
    /// Each provider's models' one line from the CLI ([`model_notes`]), row for row; empty where it gives none.
    notes: Vec<Vec<SharedString>>,
    /// The agents whose older models are shown.
    expanded: BTreeSet<usize>,
    hl: Option<Row>,
    /// The model the reasoning levels, the description and the access are for: the highlighted model, the current one
    /// on open.
    target: (usize, usize),
    /// A level stepped with the keys or the slider for the target, before a pick.
    level_sel: Option<usize>,
    zone: Zone,
    /// The access popover is open over the bar's button.
    pop: bool,
    query: Query,
    scroll: ScrollHandle,
    /// The reasoning column's scroll: its fold fades where more levels are under it.
    levels_scroll: ScrollHandle,
    /// The access list's scroll, where the menu is too short for every level.
    access_scroll: ScrollHandle,
    /// The keys moved the highlight: the list scrolls it into view on the next draw.
    reveal: bool,
    /// The pointer or the keys have moved: the highlight is drawn. On open the chosen row wears only its check.
    keyed: bool,
    rail: ScrollHandle,
    reveal_tab: bool,
    /// The model row under the pointer: it alone shows its star.
    pointed: Option<(usize, usize)>,
    /// The keys moved the highlight last (not the pointer): the highlighted row shows its star too.
    by_keys: bool,
    /// Where the pointer was when the highlight last followed it, in window pixels: a move from there into the reasoning
    /// column keeps the highlight (the submenu's safe triangle), so a path to a level never changes its model.
    aim: Option<Point<Pixels>>,
    /// The row the pointer crossed on its way to the column: it takes the highlight if the pointer rests there.
    pending: Option<Row>,
    /// Where the owner anchored the menu: its height is the room the window gives it on the side it opens to.
    anchor: Rect,
    placement: Placement,
    col_slot: overlays::AnchorSlot,
    button_slot: overlays::AnchorSlot,
    /// The access pressed in this menu: it, not the box's own, is carried to the model picked.
    access_pick: Option<&'static AccessLevel>,
    /// The box's own agent's level, read once while the menu is open (it draws every frame of its motion).
    access_now: std::cell::OnceCell<Option<&'static AccessLevel>>,
    /// The focus the open menu types and keys through (the overlay layer's), as it was before the access popover
    /// opened: a press on a popover segment hands it back, so typing still searches and a digit never picks a level.
    home: Option<gpui::FocusHandle>,
    /// The bar's button the keys are on, from its start (clamped to the last: the access button where there is one).
    bar_key: usize,
}

impl ModelMenu {
    fn new(picker: Entity<Picker>, on_pick: OnPick, hooks: Hooks, cx: &App) -> Self {
        let p = picker.read(cx);
        let (agent, model, effort, favs) = (p.choice.provider, p.choice.model, p.choice.effort, p.choice.favourites.clone());
        let (starred, hidden, order) = (p.starred.clone(), p.hidden.clone(), p.order.clone());
        Self {
            picker,
            on_pick,
            hooks,
            agent,
            model,
            effort,
            tab: Tab::Agent(agent),
            stars_open: starred.clone(),
            favs_open: favs.clone(),
            favs,
            starred,
            hidden,
            order,
            older: Vec::new(),
            notes: Vec::new(),
            expanded: BTreeSet::new(),
            hl: Some(Row::Model(agent, model)),
            target: (agent, model),
            level_sel: None,
            zone: Zone::List,
            pop: false,
            query: Query::default(),
            scroll: ScrollHandle::new(),
            levels_scroll: ScrollHandle::new(),
            access_scroll: ScrollHandle::new(),
            reveal: true,
            keyed: false,
            rail: ScrollHandle::new(),
            reveal_tab: true,
            pointed: None,
            by_keys: false,
            aim: None,
            pending: None,
            anchor: Rect::default(),
            placement: Placement::MENU,
            col_slot: overlays::AnchorSlot::new(),
            button_slot: overlays::AnchorSlot::new(),
            access_pick: None,
            access_now: std::cell::OnceCell::new(),
            home: None,
            bar_key: usize::MAX,
        }
    }

    /// Agent `pi`'s kind ("claude", "pi"); sample data names none, so its provider's name stands in.
    fn kind_of(providers: &[ModelProvider], pi: usize) -> String {
        providers.get(pi).map(|p| if p.agent.is_empty() { p.name.to_lowercase() } else { p.agent.to_string() }).unwrap_or_default()
    }

    /// The access asked for: the one pressed here, else the level the box's own agent runs at now.
    fn wanted(&self, providers: &[ModelProvider], cx: &App) -> Option<&'static AccessLevel> {
        let a = self.hooks.access.as_ref()?;
        self.access_pick.or_else(|| *self.access_now.get_or_init(|| (a.now)(&Self::kind_of(providers, self.agent), cx)))
    }

    /// The level agent `pi`'s runs take: the one asked for, or its nearest where the agent's CLI lacks it. None: Ask, the
    /// floor a setting holds, which is no pick of the menu's and is never moved.
    fn access_for(&self, providers: &[ModelProvider], pi: usize, cx: &App) -> Option<&'static AccessLevel> {
        Some(nearest_level(self.wanted(providers, cx)?, &Self::kind_of(providers, pi)))
    }

    /// A press on an access segment: the target model's agent takes it now, and a model picked after takes it too.
    fn press_access(&mut self, level: &'static AccessLevel, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.hooks.access.clone() else { return };
        let kind = Self::kind_of(&model_providers(cx.theme().text1), self.target.0);
        self.access_pick = Some(level);
        self.zone = Zone::Bar;
        (a.set)(&kind, level, window, cx);
        if let Some(home) = self.home.clone() {
            window.focus(&home, cx);
        }
        cx.notify();
    }

    /// The choice's provider may not be added (or switched off); the menu opens on the first model
    /// that is offered, and never lists or ticks the other. A starred choice opens on the favourites, an older one with
    /// its agent's older models shown.
    fn open_on_offered(&mut self, cx: &App) {
        let providers = model_providers(cx.theme().text1);
        let at_default = self.hooks.at_default || self.model == 0;
        if let Some(twin) = providers.get(self.agent).and_then(default_twin).filter(|_| at_default) {
            self.hl = Some(Row::Model(self.agent, twin));
            self.target = (self.agent, twin);
        }
        if self.providers_off(&providers, self.agent, cx) {
            if let Some(&first) = self.offered(&providers, cx).first() {
                self.tab = Tab::Agent(first);
            }
            self.land_on_first(&providers, cx);
            return;
        }
        let (pi, mi) = self.target;
        if providers.get(pi).is_some_and(|p| mi < p.models.len() && self.starred_row(p, mi)) {
            self.tab = Tab::Favourites;
        } else if self.is_older(pi, mi) {
            self.expanded.insert(pi);
        }
    }

    /// Model `at` is an older generation of its agent's list.
    fn is_older(&self, pi: usize, mi: usize) -> bool {
        self.older.get(pi).and_then(|v| v.get(mi)).copied().unwrap_or(false)
    }

    /// The rail chose `tab`: its list shows, on the current model's row when it holds it, else its first; nothing is
    /// picked.
    fn choose_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let providers = model_providers(cx.theme().text1);
        if self.tab == tab || (tab == Tab::Favourites && self.favourites(&providers, cx).is_empty()) {
            return;
        }
        self.tab = tab;
        self.reveal_tab = true;
        let rows = self.rows(&providers, cx);
        let current = Row::Model(self.agent, self.model);
        self.hl = if rows.contains(&current) { Some(current) } else { rows.iter().copied().find(|r| matches!(r, Row::Model(..))) };
        if let Some(Row::Model(p, m)) = self.hl {
            self.target = (p, m);
        }
        self.level_sel = None;
        self.keyed = false;
        self.scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        self.reveal = true;
        cx.notify();
    }

    /// Provider `pi` is not offered: not added, or switched off (the Favourites slot 0 never lists models of its own).
    fn providers_off(&self, providers: &[ModelProvider], pi: usize, cx: &App) -> bool {
        pi == 0 || providers.get(pi).is_none_or(|p| self.off(p, cx))
    }

    /// No provider is added and on: nothing to pick yet, and the bar is the box's way to add one.
    fn none_added(&self, providers: &[ModelProvider], cx: &App) -> bool {
        self.offered(providers, cx).is_empty()
    }

    fn off(&self, p: &ModelProvider, cx: &App) -> bool {
        self.picker.read(cx).is_off(p)
    }

    /// Every provider Settings has switched on that is connected, in the registry's order.
    fn offered(&self, providers: &[ModelProvider], cx: &App) -> Vec<usize> {
        (1..providers.len()).filter(|&pi| !self.off(&providers[pi], cx)).collect()
    }

    fn starred_row(&self, p: &ModelProvider, mi: usize) -> bool {
        self.starred.contains(pref_id(p, mi)) || self.favs.contains(&p.models[mi].0)
    }

    /// Starred when the menu opened: what orders a list while it is open.
    fn starred_then(&self, p: &ModelProvider, mi: usize) -> bool {
        self.stars_open.contains(pref_id(p, mi)) || self.favs_open.contains(&p.models[mi].0)
    }

    /// Provider `pi`'s models, starred first, each in Settings' order; hidden ones are not offered (1034).
    fn order_of(&self, providers: &[ModelProvider], pi: usize) -> Vec<usize> {
        let Some(p) = providers.get(pi) else { return Vec::new() };
        let folded = default_twin(p).map(|_| 0);
        let mut ix: Vec<usize> = (0..p.models.len()).filter(|&i| Some(i) != folded && !self.hidden.contains(pref_id(p, i))).collect();
        let rank = |i| crate::pages::settings::providers::rank(&self.order, pref_id(p, i));
        nova_data::sequence_core::sort::by_key(&mut ix, |&i| (!self.stars_open.contains(pref_id(p, i)), !self.favs_open.contains(&p.models[i].0), rank(i)));
        ix
    }

    /// The starred models of every offered agent, agent by agent ("make favourites... and they just show up simply").
    fn favourites(&self, providers: &[ModelProvider], cx: &App) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for pi in self.offered(providers, cx) {
            out.extend(self.order_of(providers, pi).into_iter().filter(|&mi| self.starred_row(&providers[pi], mi)).map(|mi| (pi, mi)));
        }
        out
    }

    /// The rows the list draws, top to bottom. Searching, every offered agent's matches of every generation, agent by
    /// agent (a name shows once, on its first agent's row). Browsing, the rail's choice: the favourites, or the agent's
    /// current models, then its "Older models" row and, opened, its older ones (a favourite never hides there).
    fn rows(&self, providers: &[ModelProvider], cx: &App) -> Vec<Row> {
        let q = self.query.text.trim().to_lowercase();
        if !q.is_empty() {
            let mut out = Vec::new();
            let mut names: Vec<&SharedString> = Vec::new();
            for pi in self.offered(providers, cx) {
                let p = &providers[pi];
                for mi in self.order_of(providers, pi) {
                    let name = &p.models[mi].0;
                    if (name.to_lowercase().contains(&q) || p.name.to_lowercase().contains(&q) || agent_label(&p.name).to_lowercase().contains(&q)) && !names.contains(&name) {
                        names.push(name);
                        out.push(Row::Model(pi, mi));
                    }
                }
            }
            return out;
        }
        match self.tab {
            Tab::Favourites => self.favourites(providers, cx).into_iter().map(|(p, m)| Row::Model(p, m)).collect(),
            Tab::Agent(pi) if self.providers_off(providers, pi, cx) => Vec::new(),
            Tab::Agent(pi) => {
                let (now, old): (Vec<usize>, Vec<usize>) = self.order_of(providers, pi).into_iter().partition(|&mi| !self.is_older(pi, mi) || self.starred_then(&providers[pi], mi));
                let mut out: Vec<Row> = now.into_iter().map(|mi| Row::Model(pi, mi)).collect();
                if !old.is_empty() {
                    out.push(Row::Older(pi));
                    if self.expanded.contains(&pi) {
                        out.extend(old.into_iter().map(|mi| Row::Model(pi, mi)));
                    }
                }
                out
            }
        }
    }

    /// The model rows the list draws, top to bottom (the number keys count these).
    fn listed(&self, providers: &[ModelProvider], cx: &App) -> Vec<(usize, usize)> {
        self.rows(providers, cx).into_iter().filter_map(|r| if let Row::Model(p, m) = r { Some((p, m)) } else { None }).collect()
    }

    /// The rail's choices the keys walk: the favourites while there are any, then the offered agents.
    fn tabs(&self, providers: &[ModelProvider], cx: &App) -> Vec<Tab> {
        let favs = (!self.favourites(providers, cx).is_empty()).then_some(Tab::Favourites);
        favs.into_iter().chain(self.offered(providers, cx).into_iter().map(Tab::Agent)).collect()
    }

    fn name_at(providers: &[ModelProvider], at: (usize, usize)) -> SharedString {
        providers.get(at.0).and_then(|p| p.models.get(at.1)).map(|m| m.0.clone()).unwrap_or_default()
    }

    /// A row's name as drawn: the agent's default entry reads as its model ("Opus 5.5 (default)" is "Opus 5.5").
    fn shown_at(providers: &[ModelProvider], at: (usize, usize)) -> SharedString {
        let name = Self::name_at(providers, at);
        name.strip_suffix(crate::chat::dm::DEFAULT_TAIL).map(|n| SharedString::from(n.to_string())).unwrap_or(name)
    }

    fn levels_at(providers: &[ModelProvider], at: (usize, usize)) -> Vec<super::composer::Level> {
        effort_levels_of(&Self::name_at(providers, at))
    }

    /// The target's levels; none for a provider that is not offered.
    fn target_levels(&self, providers: &[ModelProvider], cx: &App) -> Vec<super::composer::Level> {
        if self.providers_off(providers, self.target.0, cx) {
            Vec::new()
        } else {
            Self::levels_at(providers, self.target)
        }
    }

    /// The level a pick of `at` lands on: the one stepped for it, else the current level by name, else the recommended one.
    fn level_for(&self, at: (usize, usize), providers: &[ModelProvider]) -> usize {
        if let Some(n) = self.level_sel.filter(|_| self.target == at) {
            return n;
        }
        if at == (self.agent, self.model) {
            return self.effort;
        }
        let now = Self::levels_at(providers, (self.agent, self.model)).get(self.effort).map(|l| l.id.clone());
        let levels = Self::levels_at(providers, at);
        now.and_then(|id| levels.iter().position(|l| l.id == id)).or_else(|| levels.iter().position(|l| l.recommended)).unwrap_or_else(|| self.effort.min(levels.len().saturating_sub(1)))
    }

    /// Closes the menu and tells the owner the choice.
    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (agent, model, effort) = (self.agent, self.model, self.effort);
        self.picker.update(cx, |p, _| {
            p.pick(agent, model);
            p.choice.effort = effort;
        });
        let providers = model_providers(cx.theme().text1);
        let name = Self::name_at(&providers, (agent, model));
        let icon = nova_kit::catalog::model_icon(&name).unwrap_or("");
        let ids = self.picker.read(cx).ids_of((agent, model), &providers);
        // The access goes with the pick: the picked model's agent takes the level asked for, or its nearest.
        let carried = self.hooks.access.clone().zip(self.access_for(&providers, agent, cx));
        let f = self.on_pick.clone();
        overlays::close(window, cx);
        if let Some((a, got)) = carried {
            (a.set)(&Self::kind_of(&providers, agent), got, window, cx);
        }
        f(name, icon, effort, ids, window, cx);
    }

    /// Picks model `at` at `level` and closes.
    fn pick_at(&mut self, at: (usize, usize), level: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.follows_default(at, cx) {
            self.target = at;
            self.level_sel = Some(level);
            return self.pick_default(window, cx);
        }
        (self.agent, self.model, self.effort) = (at.0, at.1, level);
        self.finish(window, cx);
    }

    fn pick_model(&mut self, at: (usize, usize), window: &mut Window, cx: &mut Context<Self>) {
        let providers = model_providers(cx.theme().text1);
        let level = self.level_for(at, &providers);
        self.pick_at(at, level, window, cx);
    }

    /// Row `at` is the thread's agent's Default-tagged model and the owner keeps "no pick" of its own: a press there
    /// follows the agent's default (the old "Agent default" row's choice), not a pinned model.
    fn follows_default(&self, at: (usize, usize), cx: &App) -> bool {
        self.hooks.on_default.is_some() && at.0 == self.agent && model_providers(cx.theme().text1).get(at.0).and_then(default_row_of) == Some(at.1)
    }

    /// The owner clears the thread's pick and hears the agent and its default model.
    fn pick_default(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.hooks.on_default.clone() else { return };
        let providers = model_providers(cx.theme().text1);
        let Some(row) = providers.get(self.agent).and_then(default_row_of) else { return };
        let at = (self.agent, row);
        let level = self.level_for(at, &providers);
        self.picker.update(cx, |p, _| {
            p.pick(at.0, at.1);
            p.choice.effort = level;
        });
        let agent = providers.get(at.0).map(|p| agent_label(&p.name)).unwrap_or_default();
        let name = Self::shown_at(&providers, at);
        overlays::close(window, cx);
        f(agent.into(), name, window, cx);
    }

    /// A level of the column: the target model at that level, closing the menu.
    fn pick_level(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.target;
        self.pick_at(at, n, window, cx);
    }

    fn manage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        overlays::close(window, cx);
        crate::pages::settings::navigate(nova_shell::Route::SettingsPage("providers".into()), window, cx);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = self.hooks.on_save.clone() {
            overlays::close(window, cx);
            f(window, cx);
        }
    }

    /// Enter on a row, or a press: a model picks it and closes; the Older models row opens or closes its models.
    fn act(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        match row {
            Row::Model(p, m) => self.pick_model((p, m), window, cx),
            Row::Older(pi) => self.toggle_older(pi, cx),
        }
        cx.notify();
    }

    /// Opens or closes agent `pi`'s older models, in place under their row; the highlight goes to that row.
    fn toggle_older(&mut self, pi: usize, cx: &mut Context<Self>) {
        if !self.expanded.remove(&pi) {
            self.expanded.insert(pi);
        }
        self.hl = Some(Row::Older(pi));
        cx.notify();
    }

    /// The highlight lands on `row` (the pointer rested there or the keys moved): a model takes the column.
    fn light(&mut self, row: Row, cx: &mut Context<Self>) {
        self.pending = None;
        self.keyed = true;
        if self.hl != Some(row) {
            self.hl = Some(row);
            if let Row::Model(p, m) = row {
                if self.target != (p, m) {
                    self.target = (p, m);
                    self.level_sel = None;
                }
            }
            cx.notify();
        }
    }

    /// The pointer moved over `row`, at `at` (window pixels). It takes the highlight, unless the move heads for the
    /// reasoning column from the highlighted row (inside the triangle from where the pointer was to the column's near
    /// edge): then the highlight holds, and the row takes it only if the pointer rests there.
    fn pointer_on(&mut self, row: Row, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.by_keys = false;
        if self.zone != Zone::Bar {
            self.zone = Zone::List;
        }
        if self.hl == Some(row) && self.keyed {
            self.aim = Some(at);
            self.pending = None;
            return;
        }
        if self.keyed && self.heading(at) {
            self.aim = Some(at);
            self.settle(row, at, cx);
            return;
        }
        self.aim = Some(at);
        self.light(row, cx);
    }

    /// The move from the last place the pointer was to `at` heads for the reasoning column.
    fn heading(&self, at: Point<Pixels>) -> bool {
        let (Some(a), Some(col)) = (self.aim, self.col_slot.pixels()) else { return false };
        let (dx, mx) = (f32::from(col.left() - a.x), f32::from(at.x - a.x));
        if dx <= 0. || mx <= 0. {
            return false;
        }
        let slope = |y: Pixels| f32::from(y - a.y) / dx;
        let s = f32::from(at.y - a.y) / mx;
        s >= slope(col.top()) && s <= slope(col.bottom())
    }

    /// The pointer crossed `row` heading for the column: if it rests there, the row takes the highlight.
    fn settle(&mut self, row: Row, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.pending = Some(row);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATH_REST).await;
            this.update(cx, |v, cx| {
                if v.pending == Some(row) && v.aim == Some(at) {
                    v.light(row, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The pointer came onto (or left) model row `at`: the row under it shows its star.
    fn point(&mut self, at: (usize, usize), on: bool, cx: &mut Context<Self>) {
        let was = self.pointed;
        if on {
            self.pointed = Some(at);
        } else if self.pointed == Some(at) {
            self.pointed = None;
        }
        if self.pointed != was {
            cx.notify();
        }
    }

    /// Steps the target's level by `by`, wrapping (the column's Up and Down, the slider's Left and Right).
    fn step_level(&mut self, by: i32, providers: &[ModelProvider], cx: &App) {
        let n = self.target_levels(providers, cx).len();
        if n == 0 {
            return;
        }
        let now = self.level_for(self.target, providers) as i32;
        self.level_sel = Some((now + by).rem_euclid(n as i32) as usize);
    }

    fn star(&mut self, at: (usize, usize), cx: &mut Context<Self>) {
        let providers = model_providers(cx.theme().text1);
        let Some(p) = providers.get(at.0) else { return };
        let id = pref_id(p, at.1).to_string();
        if !self.starred.remove(&id) {
            self.starred.insert(id.clone());
        }
        let name = p.models[at.1].0.clone();
        if !self.starred.contains(&id) {
            self.favs.remove(&name);
        }
        let (starred, favs) = (self.starred.clone(), self.favs.clone());
        self.picker.update(cx, |p, _| {
            p.starred = starred;
            p.choice.favourites = favs;
        });
        crate::pages::settings::providers::toggle_star(&id, cx);
        // The last favourite unstarred while the star is chosen: the list goes back to the agent.
        if self.tab == Tab::Favourites && self.favourites(&providers, cx).is_empty() {
            self.tab = Tab::Agent(at.0);
        }
        cx.notify();
    }

    /// What the bar holds: the access button (the target's agent offered), else Save (a Pilot's model), else Connect
    /// (nothing added).
    /// The bar's buttons, start to end: Connect alone with no agent added; else Save on a Pilot's thread, then the
    /// access button where the box's turns take one.
    fn bar_actions(&self, providers: &[ModelProvider], cx: &App) -> Vec<BarAction> {
        if self.none_added(providers, cx) {
            return vec![BarAction::Connect];
        }
        let save = self.hooks.on_save.is_some().then_some(BarAction::Save);
        let access = (self.hooks.access.is_some() && !self.providers_off(providers, self.target.0, cx)).then_some(BarAction::Access);
        save.into_iter().chain(access).collect()
    }

    /// The bar's button the keys are on.
    fn bar_action(&self, providers: &[ModelProvider], cx: &App) -> Option<BarAction> {
        let all = self.bar_actions(providers, cx);
        all.get(self.bar_key.min(all.len().saturating_sub(1))).copied()
    }

    /// The zones the keys visit in order: the rail, the list, the levels (while the target has any), the bar (while it
    /// holds something).
    fn zones(&self, providers: &[ModelProvider], cx: &App) -> Vec<Zone> {
        let mut z = vec![Zone::Rail, Zone::List];
        if !self.target_levels(providers, cx).is_empty() {
            z.push(Zone::Reasoning);
        }
        if self.bar_action(providers, cx).is_some() {
            z.push(Zone::Bar);
        }
        z
    }

    fn step_zone(&mut self, by: i32, providers: &[ModelProvider], cx: &App) {
        let z = self.zones(providers, cx);
        let at = z.iter().position(|&x| x == self.zone).unwrap_or(1) as i32;
        self.zone = z[(at + by).rem_euclid(z.len() as i32) as usize];
        self.pop = false;
        if self.zone == Zone::Reasoning {
            self.level_sel = Some(self.level_for(self.target, providers));
        }
    }

    /// The keys. Tab and Shift-Tab (and Left and Right) move between the rail, the list, the reasoning levels and the
    /// bar. Up and Down: in the rail they choose the agent and the list follows; in the list they move the highlight and
    /// the column follows; in the column they step its levels (Left and Right step the narrow slider). Enter: the rail
    /// goes into the list; a model picks it and closes; the Older models row opens it; a level picks the target at it;
    /// the bar presses its button. cmd-1 to cmd-9 pick a listed model. Escape closes the access popover, then clears a
    /// search, and a third is left to the overlay, which closes the menu. Typing searches. True when the key was used.
    pub fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let providers = model_providers(cx.theme().text1);
        let k = ev.keystroke.key.as_str();
        let shift = ev.keystroke.modifiers.shift;
        self.keyed = true;
        self.by_keys = true;
        // cmd-1 to cmd-9 (Ctrl elsewhere) pick the listed model with that number and close (T3 Code's Ctrl+N).
        if ev.keystroke.modifiers.secondary(cx) && !shift {
            if let Some(n) = k.parse::<usize>().ok().filter(|n| (1..=NUMBERED).contains(n)) {
                if let Some(&(pi, mi)) = self.listed(&providers, cx).get(n - 1) {
                    self.act(Row::Model(pi, mi), window, cx);
                }
                return true;
            }
        }
        let narrow = self.narrow(cx);
        let rows = self.rows(&providers, cx);
        match (k, self.zone) {
            ("escape", _) if self.pop => self.pop = false,
            ("escape", _) if !self.query.text.is_empty() => {
                self.query = Query::default();
                self.land_on_first(&providers, cx);
            }
            ("tab", _) => self.step_zone(if shift { -1 } else { 1 }, &providers, cx),
            ("up" | "down", Zone::Bar) if self.pop && !levels_of(&Self::kind_of(&providers, self.target.0)).is_empty() => {
                let levels = levels_of(&Self::kind_of(&providers, self.target.0));
                let on = self.access_for(&providers, self.target.0, cx).and_then(|l| levels.iter().position(|x| x == l)).unwrap_or(0) as i32;
                let next = (on + if k == "down" { 1 } else { -1 }).clamp(0, levels.len() as i32 - 1) as usize;
                if let Some(level) = levels.get(next) {
                    self.press_access(level, window, cx);
                }
            }
            ("enter", Zone::Bar) => match self.bar_action(&providers, cx) {
                Some(BarAction::Access) => self.pop = !self.pop,
                Some(BarAction::Save) => self.save(window, cx),
                Some(BarAction::Connect) => self.manage(window, cx),
                None => return false,
            },
            ("left" | "right", Zone::Bar) if !self.pop => {
                let n = self.bar_actions(&providers, cx).len();
                let at = self.bar_key.min(n.saturating_sub(1));
                self.bar_key = if k == "right" { (at + 1).min(n.saturating_sub(1)) } else { at.saturating_sub(1) };
            }
            ("up", Zone::Bar) => self.zone = Zone::List,
            ("left" | "right", Zone::Reasoning) if narrow => self.step_level(if k == "right" { 1 } else { -1 }, &providers, cx),
            ("up", Zone::Reasoning) if narrow => self.zone = Zone::List,
            ("down", Zone::Reasoning) if narrow => {}
            ("up" | "down", Zone::Reasoning) => self.step_level(if k == "down" { 1 } else { -1 }, &providers, cx),
            ("left", Zone::Reasoning) => self.zone = Zone::List,
            ("enter", Zone::Reasoning) => {
                let n = self.level_for(self.target, &providers);
                self.pick_level(n, window, cx);
            }
            ("up" | "down", Zone::Rail) => {
                let tabs = self.tabs(&providers, cx);
                if !tabs.is_empty() {
                    let at = tabs.iter().position(|&t| t == self.tab).unwrap_or(0) as i32;
                    let next = tabs[(at + if k == "down" { 1 } else { -1 }).rem_euclid(tabs.len() as i32) as usize];
                    self.choose_tab(next, cx);
                    self.keyed = true;
                }
            }
            ("enter" | "right", Zone::Rail) => self.zone = Zone::List,
            ("up" | "down", Zone::List) => {
                if !rows.is_empty() {
                    let at = self.hl.and_then(|h| rows.iter().position(|r| *r == h));
                    let step = if k == "down" { 1 } else { -1 };
                    let next = at.map_or(0, |i| (i as i32 + step).rem_euclid(rows.len() as i32) as usize);
                    self.light(rows[next], cx);
                    self.reveal = true;
                }
            }
            ("left", Zone::List) => self.zone = Zone::Rail,
            ("right", Zone::List) if !self.target_levels(&providers, cx).is_empty() => self.step_zone(1, &providers, cx),
            ("right", Zone::List) => {}
            ("enter", Zone::List) => match self.hl {
                Some(row) => self.act(row, window, cx),
                None => return false,
            },
            _ => {
                if !self.query.apply(ev, cx) {
                    return false;
                }
                self.zone = Zone::List;
                self.land_on_first(&providers, cx);
            }
        }
        cx.notify();
        true
    }

    /// After the list changed under a search: the keys and the column land on its first model.
    fn land_on_first(&mut self, providers: &[ModelProvider], cx: &App) {
        let rows = self.rows(providers, cx);
        self.hl = rows.iter().copied().find(|r| matches!(r, Row::Model(..))).or_else(|| rows.first().copied());
        if let Some(Row::Model(p, m)) = self.hl {
            self.target = (p, m);
        }
        self.level_sel = None;
        self.reveal = true;
        self.scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
    }

    pub fn type_text(&mut self, s: &str, cx: &mut Context<Self>) {
        let providers = model_providers(cx.theme().text1);
        if self.query.insert(s) {
            self.zone = Zone::List;
            self.keyed = true;
            self.land_on_first(&providers, cx);
            cx.notify();
        }
    }

    /// The window has no room for the reasoning column beside the list: the levels fold into a slider under it.
    fn narrow(&self, cx: &mut App) -> bool {
        let (lw, _) = overlays::layer_size(cx);
        lw > 0. && lw - 2. * self.placement.margin < wide_w()
    }

    /// The menu's size and whether its description shows: wide or narrow, and as tall as its natural height where the
    /// window has the room on the side it opens to, else as tall as that room (the layer's own rule, `place_cut`, so the
    /// layer never cuts it), in whole rows ([`fit_h`]).
    fn size(&self, cx: &mut App) -> (f32, f32, bool) {
        let w = if self.narrow(cx) { menu_w() } else { wide_w() };
        let (lw, lh) = overlays::layer_size(cx);
        if lw <= 0. || lh <= 0. {
            let (h, desc) = fit_h(NAT_H);
            return (w, h, desc);
        }
        let (r, _) = nova_kit::overlays::place::place_cut(self.anchor, w, NAT_H, Rect::new(0., 0., lw, lh), self.placement);
        let (h, desc) = fit_h(r.h);
        (w, h, desc)
    }
}

/// More of a column is under its fold.
fn more(s: &ScrollHandle) -> bool {
    -f32::from(s.offset().y) < f32::from(s.max_offset().y) - 0.5
}

/// The kit's fold fade over a column's foot, on the menu's own fill (the layer's `overlay-more-fade`).
fn fade(t: &nova_kit::Theme, sel: &'static str) -> gpui::Div {
    overlays::fold_fade(t.raised).debug_selector(move || sel.into()).absolute().left_0().bottom_0()
}

/// The menu's height outside its rows: the search line, the list's top inset, the description when it has room, the bar,
/// and their rules.
fn frame_h(desc: bool) -> f32 {
    SEARCH_H + rule() + PAD + if desc { rule() + DESC_H } else { 0.0 } + rule() + BAR_H
}

/// The shortest menu that holds [`MIN_ROWS`] rows (the description gives way first).
pub fn min_h() -> f32 {
    frame_h(false) + MIN_ROWS as f32 * ROW
}

/// The height the menu takes in `room`, and whether its description shows: whole rows only (no column cuts a row), the
/// description where [`MIN_ROWS`] rows still fit beside it, at most the natural height.
fn fit_h(room: f32) -> (f32, bool) {
    let room = room.min(NAT_H);
    let desc = room >= frame_h(true) + MIN_ROWS as f32 * ROW;
    let rows = ((room - frame_h(desc)) / ROW).floor().max(1.0);
    (frame_h(desc) + rows * ROW, desc)
}

/// Where the picker opens from its model button, the standard popover placement: the button's own span across the
/// box's `dock` (the box with what stands on it) on the side with more room, where that side holds [`min_h`]; else across
/// the `input` alone (it may stand over the switch or the line by the box, never over the box); else the side with more
/// room there, shorter. Returns the anchor and the side.
pub fn place_over(button: Rect, dock: Option<Rect>, input: Option<Rect>, layer: (f32, f32), p: Placement) -> (Rect, overlays::Side) {
    use overlays::Side;
    let room = |span: Rect| (span.y - p.gap - p.margin, layer.1 - span.bottom() - p.gap - p.margin);
    let at = |span: Rect| Rect::new(button.x, span.y, button.w, span.h);
    let roomier = |span: Rect| {
        let (up, down) = room(span);
        if down > up { (Side::Bottom, down) } else { (Side::Top, up) }
    };
    for span in [dock, input].into_iter().flatten() {
        let (side, r) = roomier(span);
        if r >= min_h() {
            return (at(span), side);
        }
    }
    match input.or(dock) {
        Some(span) => (at(span), roomier(span).0),
        None => (button, p.side),
    }
}

/// What the bar's one button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarAction {
    Access,
    Save,
    Connect,
}

/// The registry's "(default)" entry (its first, "Opus 5.5 (default)") names a model that has its own row ("Opus 5.5"):
/// that row's index. The entry is folded into it, so a model is listed once.
fn default_twin(p: &ModelProvider) -> Option<usize> {
    let first = p.models.first()?.0.strip_suffix(crate::chat::dm::DEFAULT_TAIL)?;
    p.models.iter().skip(1).position(|m| m.0.as_ref() == first).map(|i| i + 1)
}

/// The row of the model an agent runs by default (`dm::default_model_word`): the default entry's twin, else the first
/// model. A thread on its agent's default is checked there.
fn default_row_of(p: &ModelProvider) -> Option<usize> {
    default_twin(p).or_else(|| (!p.models.is_empty()).then_some(0))
}

/// A provider's mark: its logo in the theme's logo tint.
fn provider_lead(p: &ModelProvider, size: f32, t: &nova_kit::Theme) -> gpui::AnyElement {
    match nova_kit::catalog::Provider::parse(&p.name).or_else(|| nova_kit::catalog::Provider::parse(&p.agent)) {
        Some(k) => lead(&Lead::Tinted(k.icon(), k.tint(t)), size, t.text1, t),
        None => lead(&p.lead, size, t.text1, t),
    }
}

/// An access level's one line in the popover: what the agent's CLI does at it ([`seq_providers::claude::permission_mode`],
/// [`seq_providers::codex::thread_start_params`]; the hub judges each call by the level's mode).
pub fn access_note(level: &AccessLevel) -> &'static str {
    match level.id {
        "skip" => "Runs commands and edits without asking.",
        "auto" => nova_data::sequence_core::approval::AUTO_ASKS,
        "edits" => "Edits files in the folder, asks before commands.",
        "plan" => "Reads and plans, asks before it changes anything.",
        "read-only" => "Reads, asks before each edit or command.",
        _ => "",
    }
}

/// Wraps `child` in one debug selector per name, outermost first (a test finds the element by any of them).
fn named(names: Vec<String>, child: impl IntoElement) -> gpui::AnyElement {
    let mut el = child.into_any_element();
    for n in names.into_iter().rev() {
        el = div().flex_none().debug_selector(move || n).child(el).into_any_element();
    }
    el
}

impl ModelMenu {
    /// The rail: the Favourites star, a short rule, each offered agent's logo (its name on hover), the chosen one on
    /// the selected fill; Settings' gear at its foot. `body_h`: the rail's whole height, search line and all.
    fn rail(&mut self, providers: &[ModelProvider], body_h: f32, cx: &mut Context<Self>) -> gpui::Div {
        let t = cx.theme().clone();
        let me = cx.entity();
        let offered = self.offered(providers, cx);
        let has_favs = !self.favourites(providers, cx).is_empty();
        let keys_here = self.zone == Zone::Rail && self.keyed;
        // Whole items only: the star and its rule, then as many agents as the room over the gear's slot holds whole.
        // Where more are offered, the fold under the last whole one shows the next one's top under the fade
        // (coordinator, Nov 30, b6): the whole ones stay clear of it, and a fold too thin for that costs one slot.
        let pitch = RAIL_ITEM + RAIL_GAP;
        let head = PAD + RAIL_ITEM + 2.0 * RAIL_GAP + rule();
        let foot = if self.none_added(providers, cx) { 0.0 } else { RAIL_ITEM + PAD };
        let room = body_h - foot;
        let mut whole = ((room - head + RAIL_GAP) / pitch).floor().max(0.0);
        let over = offered.len() as f32 > whole;
        if over && whole > 1.0 && room - (head + whole * pitch - RAIL_GAP) < RAIL_GAP + RAIL_PEEK {
            whole -= 1.0;
        }
        let rail_h = (head + whole * pitch - RAIL_GAP).min(room).max(0.0);
        let view_h = if over { (rail_h + RAIL_GAP + RAIL_PEEK).min(room) } else { rail_h };
        if std::mem::replace(&mut self.reveal_tab, false) {
            if let Tab::Agent(pi) = self.tab {
                if let Some(i) = offered.iter().position(|&p| p == pi) {
                    // The open agent stands whole over the fold: in the last whole slot at most, the rail moved by
                    // whole slots.
                    let past = (i as f32 + 1.0 - whole).max(0.0) * pitch;
                    self.rail.set_offset(gpui::point(gpui::px(0.), -u(past)));
                }
            }
        }
        let item = |id: String, on: bool, live: bool, tip: String, face: gpui::AnyElement, tab: Tab| {
            let m = me.clone();
            div()
                .id(ElementId::Name(id.into()))
                .flex_none()
                .size(u(RAIL_ITEM))
                .rounded(u(RAIL_ITEM_RADIUS))
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| d.bg(t.selected))
                .when(on && keys_here, |d| d.border(nova_kit::units::hair(0.5)).border_color(t.border_strong))
                .when(live && !on, |d| d.cursor_pointer().hover(|s| s.bg(t.hover_raised)))
                .when(live, |d| {
                    d.tooltip(nova_kit::overlays::Tooltip::text(tip)).on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        m.update(cx, |v, cx| v.choose_tab(tab, cx))
                    })
                })
                .child(face)
        };
        let fav_on = self.tab == Tab::Favourites && self.query.is_empty();
        let star_ink = if fav_on { t.text1 } else if has_favs { t.text2 } else { t.text3 };
        let star = item("model-menu-rail-fav".into(), fav_on, has_favs, "Favourites".into(), icon(if fav_on { "star-filled" } else { "star" }, RAIL_LOGO, star_ink).into_any_element(), Tab::Favourites);
        let mut list = div()
            .id("model-menu-rail-list")
            .debug_selector(|| "model-menu-rail-list".into())
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.rail)
            .pt(u(PAD))
            .flex()
            .flex_col()
            .items_center()
            .gap(u(RAIL_GAP))
            .child(named(vec!["model-menu-tab-Favourites".into(), format!("model-menu-tab-Favourites:{}", if fav_on { "on" } else { "off" })], star))
            .child(div().flex_none().w(u(RAIL_RULE_W)).child(rule_h(cx)));
        for pi in offered {
            let p = &providers[pi];
            let agent = agent_label(&p.name);
            let on = self.tab == Tab::Agent(pi) && self.query.is_empty();
            let logo = named(vec![format!("model-menu-logo-{agent}")], provider_lead(p, RAIL_LOGO, &t));
            let it = item(format!("model-menu-rail-{pi}"), on, true, agent.clone(), logo, Tab::Agent(pi));
            list = list.child(named(vec![format!("model-menu-tab-{agent}"), format!("model-menu-tab-{agent}:{}", if on { "on" } else { "off" }), format!("model-menu-group-{agent}")], it));
        }
        let gear = (!self.none_added(providers, cx)).then(|| {
            let m = me.clone();
            let g = div()
                .id("model-menu-manage-btn")
                .flex_none()
                .size(u(RAIL_ITEM))
                .rounded(u(RAIL_ITEM_RADIUS))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(t.hover_raised))
                .tooltip(nova_kit::overlays::Tooltip::text("Settings"))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    m.update(cx, |v, cx| v.manage(window, cx))
                })
                .child(icon("settings", nova_kit::controls::menu::GLYPH, t.text3));
            div().flex_none().pb(u(PAD)).child(named(vec!["model-menu-manage".into()], g))
        });
        div()
            .flex_none()
            .w(u(RAIL_W))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .debug_selector(|| "model-menu-rail".into())
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_between()
                    .debug_selector(|| "model-menu-agents".into())
                    .child(div().flex_none().w_full().h(u(view_h)).relative().child(list).children((over && more(&self.rail)).then(|| fade(&t, "model-menu-more-fade:rail").h(u(view_h - rail_h)))))
                    .children(gear),
            )
    }

    /// The bar's access button: the level the target's agent runs at, its icon and a chevron.
    fn access_button(&self, providers: &[ModelProvider], cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = cx.theme().clone();
        let m = cx.entity();
        let level = self.access_for(providers, self.target.0, cx);
        let word = level.map(|l| l.word).unwrap_or(crate::pages::settings::data::ASK_FIRST_WORD);
        let btn = div()
            .id("model-menu-access-btn")
            .relative()
            .flex_none()
            .h(u(BAR_BTN_H))
            .px(u(BAR_BTN_PAD))
            .rounded(u(BAR_BTN_H / 2.))
            .flex()
            .items_center()
            .gap(u(6.))
            .cursor_pointer()
            .when(self.pop, |d| d.bg(t.selected))
            .when(!self.pop, |d| d.hover(|s| s.bg(t.hover_raised)))
            .when(self.zone == Zone::Bar && self.keyed && !self.pop && self.bar_action(providers, cx) == Some(BarAction::Access), |d| d.bg(t.hover_raised))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                m.update(cx, |v, cx| {
                    v.pop = !v.pop;
                    v.zone = Zone::Bar;
                    v.bar_key = usize::MAX;
                    cx.notify();
                })
            })
            .children(level.map(|l| icon(level_icon(l), PICK_ICON, t.text2)))
            .child(label(word, Role::SECONDARY, t.text1).whitespace_nowrap())
            .child(icon(if self.pop { "chevron-down" } else { "chevron-up" }, 12., t.text3))
            .child(self.button_slot.probe());
        named(vec!["model-menu-access".into(), format!("model-menu-access:{word}")], btn)
    }

    /// The access popover over the bar's button, a short labelled list as T3 Code's access choice and the Reasoning
    /// column: the target's agent's own levels, each its icon and word with its one line under the word, "Default" on
    /// the level the agent's runs take with nothing picked (the box's mode on that agent), a check on the level it runs
    /// at. A press sets it at once and keeps the popover open.
    fn access_popover(&self, providers: &[ModelProvider], menu_h: f32, window: &Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if !self.pop || self.hooks.access.is_none() || self.providers_off(providers, self.target.0, cx) {
            return None;
        }
        let t = cx.theme().clone();
        let me = cx.entity();
        let kind = Self::kind_of(providers, self.target.0);
        let lit = self.access_for(providers, self.target.0, cx);
        let default = nova_data::seq_shell::agents::run_access(&kind, crate::chat::turn::box_mode(cx), None);
        let mut list = div().debug_selector(|| "model-menu-access-list".into()).flex().flex_col();
        for l in levels_of(&kind) {
            let on = Some(l) == lit;
            let state = if on { "on" } else { "off" };
            let m = me.clone();
            let tag = (Some(l) == default).then(|| named(vec![format!("model-menu-access-default-{}", l.word)], label("Default", HINT, t.text3)));
            let tick = on.then(|| named(vec![format!("model-menu-access-check-{}", l.word)], icon("check", CHECK, t.text1)));
            let word = named(vec![format!("model-menu-access-word-{}", l.word)], label(l.word, nova_kit::controls::menu::TEXT, t.text1).whitespace_nowrap());
            let head = div().flex().items_center().gap(u(8.)).child(div().flex_1().min_w(gpui::px(0.)).flex().child(word)).children(tag).child(div().flex_none().w(u(CHECK)).children(tick));
            let note = access_note(l);
            // As wide as the row's words: GPUI wraps text only at a width it is given, so the line takes the row's.
            let line = (!note.is_empty()).then(|| label(note, HINT, t.text3).w_full().whitespace_normal().debug_selector(move || format!("model-menu-access-note-{}", l.word)));
            let glyph = named(vec![format!("model-menu-access-icon-{}", l.word)], icon(level_icon(l), nova_kit::controls::menu::GLYPH, if on { t.text1 } else { t.text2 }));
            let row = menu_row(ElementId::Name(format!("model-menu-access-row-{}", l.id).into()), l.word, cx)
                .leading(glyph)
                .text(nova_kit::controls::card::title_detail(head, line))
                .grow()
                .highlighted(on && self.zone == Zone::Bar && self.keyed)
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    m.update(cx, |v, cx| v.press_access(l, window, cx))
                });
            list = list.child(named(vec![format!("model-menu-access-{}", l.word), format!("model-menu-access-{}:{state}", l.word)], row));
        }
        // Over the button inside the menu, its right edge on the button's, its foot a step over it: never past the menu,
        // so never over what the menu stands clear of; as tall as the menu over the bar at most, its levels scrolling.
        let foot = (BAR_H + BAR_BTN_H) / 2.0 + sp_2;
        // Whole rows only where the room is short: a level's row is its word's line and its own line under it, as many
        // lines as that wraps to in the row's text column (the popover less its padding, the glyph's start and the end).
        use nova_kit::controls::menu::{GROW_PAD, HINT_R, TEXT, TEXT_X};
        let column = POP_W - 2.0 * PAD - TEXT_X - HINT_R;
        let row_h = |l: &AccessLevel| {
            let lines = nova_kit::typeface::wrapped_lines(access_note(l), HINT, column, window) as f32;
            let note = if lines > 0.0 { nova_kit::controls::card::DETAIL_GAP + lines * nova_kit::typeface::line_px(HINT) } else { 0.0 };
            2.0 * GROW_PAD + nova_kit::typeface::line_px(TEXT) + note
        };
        let room = menu_h - foot - PAD - 2.0 * PAD - ACCESS_HEAD_H;
        let heights: Vec<f32> = levels_of(&kind).iter().map(row_h).collect();
        let mut shown = 0.0;
        let mut whole = 0;
        for h in &heights {
            if whole > 0 && shown + h > room {
                break;
            }
            shown += h;
            whole += 1;
        }
        let cut = whole < heights.len();
        let close = me.clone();
        let panel = nova_kit::controls::popover(cx)
            .id("model-menu-access-pop")
            .debug_selector(|| "model-menu-access-pop".into())
            .w(u(POP_W))
            .p(u(PAD))
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down_out(move |ev, _, cx| {
                close.update(cx, |v, cx| {
                    if !v.button_slot.pixels().is_some_and(|b| b.contains(&ev.position)) {
                        v.pop = false;
                        cx.notify();
                    }
                })
            })
            .child(nova_kit::controls::menu::menu_label("Access", cx))
            .absolute()
            .right(u(BAR_INSET))
            .bottom(u(foot))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .when(cut, |d| d.h(u(shown)))
                    .child(div().id("model-menu-access-scroll").debug_selector(|| "model-menu-access-scroll".into()).size_full().overflow_y_scroll().track_scroll(&self.access_scroll).child(list))
                    .children((cut && more(&self.access_scroll)).then(|| fade(&t, "model-menu-more-fade:access"))),
            );
        Some(panel.into_any_element())
    }
}

impl Render for ModelMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.pop {
            self.home = window.focused(cx);
        }
        let t = cx.theme().clone();
        let providers = model_providers(t.text1);
        let me = cx.entity();
        let (w, h, desc_room) = self.size(cx);
        let narrow = self.narrow(cx);
        // The columns' rows: the list's under the search line (and over the description's room), the levels' the
        // column's whole height; each holds whole rows only.
        let body_h = h - SEARCH_H - 2.0 * rule() - BAR_H;
        let list_h = body_h - if desc_room { rule() + DESC_H } else { 0.0 };
        let col_h = PAD + ((body_h - PAD) / ROW).floor() * ROW;
        let fade = |sel: &'static str| fade(&t, sel);
        let none_added = self.none_added(&providers, cx);
        let rows = self.rows(&providers, cx);
        let listed: Vec<(usize, usize)> = rows.iter().filter_map(|r| if let Row::Model(p, m) = *r { Some((p, m)) } else { None }).collect();
        let levels = self.target_levels(&providers, cx);
        let lit_level = self.level_for(self.target, &providers);
        // The column's place stays while any listed model has levels, so the menu keeps its size as the highlight moves;
        // a list with none (Cursor, Gemini) takes the width.
        let column = !narrow && listed.iter().any(|&at| !Self::levels_at(&providers, at).is_empty());
        let check = || icon("check", CHECK, t.text1);
        let hint = |s: SharedString| label(s, HINT, t.text3);

        // Search sits on the rows' own lines: its glyph where a row's glyph is, its words where a row's are.
        let search = div()
            .flex_1()
            .min_w(gpui::px(0.))
            .h(u(SEARCH_H))
            .px(u(PAD + nova_kit::controls::menu::GLYPH_X))
            .flex()
            .items_center()
            .gap(u(nova_kit::controls::menu::TEXT_X - nova_kit::controls::menu::GLYPH_X - nova_kit::controls::menu::GLYPH))
            .debug_selector(|| "model-menu-search".into())
            .child(nova_kit::center::centered(nova_kit::controls::menu::GLYPH, nova_kit::controls::menu::GLYPH).child(icon("search", 14., t.text3)))
            .child(query_line(&self.query, "Search models", Role::BODY, t.text1, t.text3, true));
        let target_name = Self::shown_at(&providers, self.target);
        let head = (column && !levels.is_empty()).then(|| {
            let sel = format!("model-menu-reasoning-model:{target_name}");
            div()
                .flex_none()
                .w(u(scaled(COL_W)))
                .h(u(SEARCH_H))
                .px(u(PAD + nova_kit::controls::menu::GLYPH_X))
                .flex()
                .items_center()
                .justify_between()
                .gap(u(8.))
                .child(label("Reasoning", Role::LABEL, t.text3).whitespace_nowrap())
                .child(div().min_w(gpui::px(0.)).overflow_hidden().debug_selector(move || sel).child(label(target_name.clone(), Role::LABEL, t.text3).whitespace_nowrap().text_ellipsis()))
        });
        let head = head.map(|h| h.into_any_element()).or_else(|| column.then(|| div().flex_none().w(u(scaled(COL_W))).into_any_element()));

        // The list.
        let mut list = div().id("model-menu-list").debug_selector(|| "model-menu-list".into()).size_full().overflow_y_scroll().track_scroll(&self.scroll).px(u(PAD)).pt(u(PAD)).flex().flex_col();
        let mut ix = 0usize;
        let mut reveal_at = None;
        let mut group = None;
        let mut n = 0usize;
        let searching = !self.query.is_empty();
        let favs_tab = self.tab == Tab::Favourites && !searching;
        for row in &rows {
            let (pi, mi) = match *row {
                Row::Older(pi) => {
                    let open = self.expanded.contains(&pi);
                    let lit = self.keyed && self.hl == Some(*row);
                    let (m, h) = (me.clone(), me.clone());
                    let r = menu_row("model-menu-older-row", "Older models", cx)
                        .text(label("Older models", nova_kit::controls::menu::TEXT, t.text3))
                        .hint(icon(if open { "chevron-up" } else { "chevron-down" }, 12., t.text3))
                        .highlighted(lit)
                        .on_click(move |_, _, cx| m.update(cx, |v, cx| v.toggle_older(pi, cx)));
                    if self.hl == Some(*row) {
                        reveal_at = Some(ix);
                    }
                    let wrap = div().id("model-menu-older-at").flex_none().on_mouse_move(move |e: &MouseMoveEvent, _, cx| h.update(cx, |v, cx| v.pointer_on(Row::Older(pi), e.position, cx)));
                    list = list.child(named(vec!["model-menu-older".into(), format!("model-menu-older:{}", if open { "open" } else { "closed" })], wrap.child(r)));
                    ix += 1;
                    continue;
                }
                Row::Model(pi, mi) => (pi, mi),
            };
            let p = &providers[pi];
            if searching && group != Some(pi) {
                group = Some(pi);
                let agent = agent_label(&p.name);
                let head = div()
                    .h(u(HEAD_H))
                    .px(u(nova_kit::controls::menu::GLYPH_X))
                    .when(ix > 0, |d| d.mt(u(HEAD_GAP)))
                    .flex()
                    .items_center()
                    .gap(u(sp_2))
                    .child(named(vec![format!("model-menu-logo-{agent}")], provider_lead(p, HEAD_LOGO, &t)))
                    .child(label(agent.clone(), Role::LABEL, t.text3));
                list = list.child(named(vec![format!("model-menu-group-{agent}")], head));
                ix += 1;
            }
            // One row per model (the owner's review): the agent's default is its model's own row, not a row of its own.
            let tagged = default_row_of(p) == Some(mi);
            let name = Self::shown_at(&providers, (pi, mi));
            let on_default = self.hooks.at_default || (self.model == 0 && default_twin(p).is_some());
            let current = pi == self.agent && if on_default { tagged } else { mi == self.model } && self.picker.read(cx).ticked;
            let lit = self.keyed && self.hl == Some(*row);
            let hot = self.pointed == Some((pi, mi)) || (lit && self.by_keys);
            let starred = self.starred_row(p, mi);
            let (m, h, s, pt) = (me.clone(), me.clone(), me.clone(), me.clone());
            let star = div()
                .id(ElementId::Name(format!("model-menu-star-{pi}-{mi}").into()))
                .flex_none()
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    s.update(cx, |v, cx| v.star((pi, mi), cx));
                })
                .child(icon(if starred { "star-filled" } else { "star" }, 12., if starred { t.text1 } else { t.text3 }));
            let mut end = div().flex().items_center().gap(u(8.));
            if hot {
                end = end.child(named(vec![format!("model-menu-star-{name}")], star));
            }
            // The first nine take cmd-1 to cmd-9 (T3 Code's Ctrl+N, Codex's cmd-N), on every row.
            if n < NUMBERED {
                let key = nova_kit::keys::shortcut(&format!("cmd-{}", n + 1));
                end = end.child(named(vec![format!("model-menu-key-{}:{key}", n + 1)], kbd(key, cx)));
            }
            n += 1;
            // Reason's chosen row: a check at the row's end, no fill; every row keeps the check's slot.
            let end = end.child(div().flex_none().w(u(CHECK)).children(current.then(|| div().debug_selector(|| "model-menu-tick".into()).child(check()))));
            let mut r = menu_row(ElementId::Name(format!("model-menu-{pi}-{mi}").into()), name.clone(), cx)
                .hint(end)
                .highlighted(lit)
                .on_click(move |_, window, cx| m.update(cx, |v, cx| v.act(Row::Model(pi, mi), window, cx)));
            let mut names = vec![format!("model-menu-row-{name}"), format!("model-menu-row-{}:{name}", agent_label(&p.name))];
            if favs_tab {
                // A favourite is led by its agent's logo, since favourites span agents.
                r = r.leading(named(vec![format!("model-menu-fav-logo-{name}")], provider_lead(p, nova_kit::controls::menu::GLYPH, &t)));
                names.insert(0, format!("model-menu-fav-{name}"));
            }
            if self.hl == Some(*row) {
                reveal_at = Some(ix);
            }
            let wrap = div()
                .id(ElementId::Name(format!("model-menu-at-{pi}-{mi}").into()))
                .flex_none()
                .on_hover(move |on, _, cx| pt.update(cx, |v, cx| v.point((pi, mi), *on, cx)))
                .on_mouse_move(move |e: &MouseMoveEvent, _, cx| h.update(cx, |v, cx| v.pointer_on(Row::Model(pi, mi), e.position, cx)));
            list = list.child(named(names, wrap.child(r)));
            ix += 1;
        }
        if listed.is_empty() && !rows.iter().any(|r| matches!(r, Row::Older(_))) {
            let (empty, sel) = if none_added { (NOTHING_TO_PICK, "model-menu-nothing") } else { ("No models", "model-menu-empty") };
            list = list.child(div().debug_selector(move || sel.into()).h(u(ROW)).pl(u(nova_kit::controls::menu::GLYPH_X)).flex().items_center().child(label(empty, Role::SECONDARY, t.text3)));
        }
        if std::mem::replace(&mut self.reveal, false) {
            if let Some(i) = reveal_at {
                self.scroll.scroll_to_item(i);
            }
        }
        let list: gpui::AnyElement = if favs_tab {
            div().size_full().flex().flex_col().debug_selector(|| "model-menu-favourites".into()).child(list).into_any_element()
        } else {
            list.into_any_element()
        };
        // Whole rows tall; a list with more under its last row says so with the fold's fade.
        let list = div()
            .relative()
            .map(|d| if narrow { d.flex_1().min_h(gpui::px(0.)) } else { d.flex_none().h(u(list_h)) })
            .child(list)
            .children(more(&self.scroll).then(|| fade("model-menu-more-fade:list")));

        // The reasoning levels: the column beside the list, or the slider under it in a narrow window.
        let effort_label = levels.get(lit_level).map(|l| l.label.to_string()).unwrap_or_default();
        let levels_col = (column && !levels.is_empty()).then(|| {
            let mut col = div().id("model-menu-levels").debug_selector(|| "model-menu-levels".into()).size_full().overflow_y_scroll().track_scroll(&self.levels_scroll).px(u(PAD)).pt(u(PAD)).flex().flex_col();
            for (k, l) in levels.iter().enumerate() {
                let on = k == lit_level;
                let m = me.clone();
                let tag = l.recommended.then(|| named(vec![format!("model-menu-level-default-{}", l.label)], hint("Default".into())));
                let end = div().flex().items_center().gap(u(8.)).children(tag).child(div().flex_none().w(u(CHECK)).children(on.then(check)));
                let r = menu_row(ElementId::Name(format!("model-menu-level-{k}").into()), l.label.clone(), cx)
                    .hint(end)
                    .highlighted(on && self.zone == Zone::Reasoning && self.keyed)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        m.update(cx, |v, cx| v.pick_level(k, window, cx))
                    });
                col = col.child(named(vec![format!("model-menu-level-{}", l.label), format!("model-menu-level-{}:{}", l.label, if on { "on" } else { "off" })], r));
            }
            let lit = format!("model-menu-effort:{effort_label}");
            let cut = more(&self.levels_scroll).then(|| fade("model-menu-more-fade:levels"));
            div().w_full().h(u(col_h)).relative().debug_selector(|| "model-menu-reasoning".into()).child(div().size_full().debug_selector(|| "model-menu-effort".into()).child(div().size_full().debug_selector(move || lit).child(col))).children(cut)
        });
        let slider = (narrow && !levels.is_empty()).then(|| {
            let steps = levels.len().saturating_sub(1);
            let value = if steps == 0 { 0. } else { lit_level as f32 / steps as f32 };
            let tag = levels.get(lit_level).is_some_and(|l| l.recommended).then(|| hint("Default".into()));
            let top = div()
                .flex()
                .items_center()
                .justify_between()
                .child(label("Reasoning", Role::LABEL, t.text3))
                .child(div().flex().items_center().gap(u(8.)).children(tag).child(label(effort_label.clone(), Role::SECONDARY, t.text1)));
            let track = scaled(LIST_W) - 4. * PAD - 2. * POP_PAD - THUMB;
            let names: Vec<SharedString> = levels.iter().map(|l| l.label.clone()).collect();
            let m = me.clone();
            let (tp, tm) = self.target;
            let bar = (steps > 0).then(|| {
                let names = names.clone();
                Slider::new(ElementId::Name(format!("model-menu-slider-{tp}-{tm}-{lit_level}").into()), value, steps as u32, track)
                    .format(move |v| names.get((v * steps as f32).round() as usize).cloned().unwrap_or_default())
                    .on_change(move |v, _, cx| {
                        m.update(cx, |menu, cx| {
                            menu.level_sel = Some((v * steps as f32).round() as usize);
                            menu.zone = Zone::Reasoning;
                            cx.notify();
                        })
                    })
            });
            let card = div()
                .mx(u(PAD))
                .mb(u(PAD))
                .p(u(POP_PAD))
                .rounded(u(nova_kit::units::radius::CARD))
                .bg(t.fill)
                .when(self.zone == Zone::Reasoning && self.keyed, |d| d.border(nova_kit::units::hair(0.5)).border_color(t.border_strong))
                .flex()
                .flex_col()
                .gap(u(8.))
                .child(top)
                .children(bar);
            named(vec!["model-menu-reasoning-slider".into(), "model-menu-effort".into(), format!("model-menu-effort:{effort_label}")], card)
        });

        // The target's own line from its CLI, under the list; its place is kept while any listed model has one.
        let note = self.notes.get(self.target.0).and_then(|v| v.get(self.target.1)).cloned().unwrap_or_default();
        let any_note = listed.iter().any(|&(p, m)| self.notes.get(p).and_then(|v| v.get(m)).is_some_and(|s| !s.is_empty()));
        let desc = (any_note && desc_room).then(|| {
            let line = (!note.is_empty()).then(|| {
                let sel = format!("model-menu-desc:{note}");
                named(vec!["model-menu-desc".into(), sel], label(note.clone(), Role::SECONDARY, t.text3).line_clamp(2))
            });
            div().flex_none().h(u(DESC_H)).px(u(PAD + nova_kit::controls::menu::GLYPH_X)).py(u(PAD)).overflow_hidden().children(line)
        });

        let list_col = div().flex_1().min_w(gpui::px(0.)).flex().flex_col().child(list).children(slider).children(desc.map(|d| div().flex_none().child(rule_h(cx)).child(d)));
        let content = div().flex_1().min_h(gpui::px(0.)).flex().relative().child(list_col).children(column.then(|| {
            div().flex_none().w(u(scaled(COL_W))).h_full().relative().children(levels_col).child(self.col_slot.probe())
        }));
        let main = div()
            .flex_1()
            .min_w(gpui::px(0.))
            .h_full()
            .relative()
            .flex()
            .flex_col()
            .child(div().flex_none().flex().child(search).children(head))
            .child(rule_h(cx))
            .child(content)
            .children(column.then(|| div().absolute().top_0().bottom_0().right(u(scaled(COL_W))).child(rule_v(cx).h_full())));
        // The rail stands beside the search line too: its height is the body's, over the bar.
        let rail_h = h - if self.bar_actions(&providers, cx).is_empty() { 0.0 } else { rule() + BAR_H };
        let rail = self.rail(&providers, rail_h, cx);
        let body = div().flex_1().min_h(gpui::px(0.)).flex().relative().child(rail).child(main).child(div().absolute().top_0().bottom_0().left(u(RAIL_W)).child(rule_v(cx).h_full()));

        // The bar: the access button, Save, or Connect.
        let actions = self.bar_actions(&providers, cx);
        let keyed_bar = (self.zone == Zone::Bar && self.keyed).then(|| self.bar_action(&providers, cx)).flatten();
        let bar = (!actions.is_empty()).then(|| {
            let quiet = |id: &'static str, words: &'static str, sel: &'static str, label_sel: &'static str, what: BarAction| {
                let lit = keyed_bar == Some(what);
                let b = div()
                    .id(id)
                    .flex_none()
                    .h(u(BAR_BTN_H))
                    .px(u(BAR_BTN_PAD))
                    .rounded(u(BAR_BTN_H / 2.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .when(lit, |d| d.bg(t.hover_raised))
                    .hover(|s| s.bg(t.hover_raised))
                    .child(div().debug_selector(move || label_sel.into()).child(label(words, Role::SECONDARY, t.text1).whitespace_nowrap()));
                (b, sel)
            };
            let els = actions.iter().map(|&what| -> gpui::AnyElement {
                let m = me.clone();
                match what {
                    BarAction::Access => self.access_button(&providers, cx),
                    BarAction::Save => {
                        let (b, sel) = quiet("model-menu-save-btn", crate::chat::dm::SAVE_AS_PILOTS, "model-menu-save", "model-menu-save-label", what);
                        named(vec![sel.into()], b.on_click(move |_, window, cx| m.update(cx, |v, cx| v.save(window, cx))))
                    }
                    BarAction::Connect => {
                        let (b, sel) = quiet("model-menu-connect-btn", crate::chat::CONNECT_PROVIDER, "model-menu-connect", "model-menu-connect-label", what);
                        named(vec![sel.into()], b.on_click(move |_, window, cx| m.update(cx, |v, cx| v.manage(window, cx))))
                    }
                }
            }).collect::<Vec<_>>();
            // The access button stands at the end, under the box's model words, with Save at the start beside it; Save
            // or Connect alone, the bar's one press, centred.
            let alone = !actions.contains(&BarAction::Access);
            let row = div().debug_selector(|| "model-menu-bar".into()).h(u(BAR_H)).px(u(BAR_INSET)).flex().items_center();
            let row = if alone { row.justify_center() } else if actions.len() > 1 { row.justify_between() } else { row.justify_end() };
            div().flex_none().child(rule_h(cx)).child(row.children(els))
        });
        let pop = self.access_popover(&providers, h, window, cx);
        let zone = format!("model-menu-zone:{}", self.zone.word());
        div()
            .relative()
            .w(u(w))
            .h(u(h))
            .flex()
            .flex_col()
            .debug_selector(|| "model-menu".into())
            .child(div().absolute().top_0().left_0().size_full().debug_selector(move || zone))
            .child(body)
            .children(bar)
            // The access levels paint over the menu's own rows: a layer of their own, as the shell's over the page.
            .children(pop.is_some().then(|| div().absolute().top_0().left_0().size_full().debug_selector(|| "overlay-layer".into())))
            .children(pop)
    }
}

/// Opens the model menu at `anchor`, pointed at `current`; `on_pick` hears the final choice and focus returns to
/// `restore`.
pub fn open(anchor: Rect, placement: Placement, current: &str, on_pick: OnPick, restore: Option<gpui::FocusHandle>, window: &mut Window, cx: &mut App) {
    open_with(anchor, placement, current, on_pick, Hooks::default(), restore, window, cx);
}

/// [`open`] with the owner's extra rows.
#[allow(clippy::too_many_arguments)]
pub fn open_with(anchor: Rect, placement: Placement, current: &str, on_pick: OnPick, hooks: Hooks, restore: Option<gpui::FocusHandle>, window: &mut Window, cx: &mut App) {
    fresh_models();
    let pick = shared_picker(cx);
    let providers = model_providers(cx.theme().text1);
    pick.update(cx, |p, cx| {
        p.read_prefs(cx);
        if let (Some(offer), Some(connected)) = (&hooks.offer, p.connected.as_mut()) {
            connected.extend(offer.iter().cloned());
        }
        p.select_current(current, hooks.ids.clone(), &providers);
        if let Some(id) = &hooks.level {
            if let Some(at) = effort_levels_of(&p.model_name(&providers)).iter().position(|l| &l.id == id) {
                p.choice.effort = at;
            }
        }
        p.query = Query::default();
    });
    let menu = cx.new(|cx| {
        let mut m = ModelMenu::new(pick, on_pick, hooks, cx);
        (m.anchor, m.placement) = (anchor, placement);
        // Read once per open, row for row with the list: which models are older, and each one's line.
        m.older = providers.iter().map(|p| older_flags(&p.models.iter().map(|m| m.0.as_ref()).collect::<Vec<_>>())).collect();
        m.notes = model_notes(&providers);
        m.open_on_offered(cx);
        m
    });
    if STAGE_EFFORT.with(|s| s.replace(false)) {
        menu.update(cx, |m, cx| {
            let providers = model_providers(cx.theme().text1);
            if !m.target_levels(&providers, cx).is_empty() {
                m.zone = Zone::Reasoning;
                m.level_sel = Some(m.level_for(m.target, &providers));
                m.keyed = true;
            }
        });
    }
    if STAGE_ACCESS.with(|s| s.replace(false)) {
        menu.update(cx, |m, _| {
            m.pop = true;
            m.zone = Zone::Bar;
        });
    }
    let (draw, keys, typed) = (menu.clone(), menu.clone(), menu);
    let mut o = Overlay::popover(SELECTOR_ID, anchor, placement, move |_, _| draw.clone().into_any_element())
        .on_text(move |s, _, cx| typed.update(cx, |m, cx| m.type_text(s, cx)))
        .on_key(move |ev, window, cx| keys.update(cx, |m, cx| m.key(ev, window, cx)));
    if let Some(h) = restore {
        o = o.restore_to(h);
    }
    overlays::open(o, window, cx);
}

#[cfg(test)]
mod rev1218 {
    use super::*;
    use nova_kit::overlays::menu::Lead;

    /// Reviewer probe: the composer chip's model menu (B10, shares the one Picker) must not offer a model hidden in
    /// Settings, and lists a Settings-starred one first.
    #[gpui::test]
    fn chip_menu_obeys_settings_stars_and_hides(cx: &mut gpui::TestAppContext) {
        let m = |n: &str| (SharedString::from(n.to_string()), SharedString::default());
        let ps = vec![
            ModelProvider { name: "Favourites".into(), lead: Lead::None, models: vec![], agent: "".into(), ids: vec![] },
            ModelProvider {
                name: "Anthropic".into(),
                lead: Lead::None,
                models: vec![m("Opus 5.5"), m("Sonnet 5.5"), m("Haiku 5.5")],
                agent: "claude".into(),
                ids: vec!["claude-opus-5-5".into(), "claude-sonnet-5-5".into(), "claude-haiku-5-5".into()],
            },
        ];
        let order = cx.update(|cx| {
            let pick = cx.new(|_| {
                let mut p = Picker::new(false);
                p.starred = ["claude-haiku-5-5".to_string()].into();
                p.hidden = ["claude-sonnet-5-5".to_string()].into();
                p
            });
            let on_pick: OnPick = Rc::new(|_, _, _, _, _, _| {});
            let menu = ModelMenu::new(pick, on_pick, Hooks::default(), cx);
            menu.order_of(&ps, 1)
        });
        assert_eq!(order, vec![2, 0], "chip menu: Haiku (starred) first, Sonnet (hidden) not offered");
    }

    /// 1034: the chip menu lists the agent's models in Settings' order, stars still first.
    #[gpui::test]
    fn chip_menu_follows_settings_order(cx: &mut gpui::TestAppContext) {
        let m = |n: &str| (SharedString::from(n.to_string()), SharedString::default());
        let ps = vec![
            ModelProvider { name: "Favourites".into(), lead: Lead::None, models: vec![], agent: "".into(), ids: vec![] },
            ModelProvider {
                name: "Anthropic".into(),
                lead: Lead::None,
                models: vec![m("Opus 5.5"), m("Sonnet 5.5"), m("Haiku 5.5")],
                agent: "claude".into(),
                ids: vec!["claude-opus-5-5".into(), "claude-sonnet-5-5".into(), "claude-haiku-5-5".into()],
            },
        ];
        let order = cx.update(|cx| {
            let pick = cx.new(|_| {
                let mut p = Picker::new(false);
                p.order = vec!["claude-haiku-5-5".into(), "claude-opus-5-5".into()];
                p.starred = ["claude-sonnet-5-5".to_string()].into();
                p.choice.favourites.clear();
                p
            });
            let on_pick: OnPick = Rc::new(|_, _, _, _, _, _| {});
            let menu = ModelMenu::new(pick, on_pick, Hooks::default(), cx);
            menu.order_of(&ps, 1)
        });
        assert_eq!(order, vec![1, 2, 0], "Sonnet (starred), then Haiku and Opus in Settings' order");
    }

    /// Multiple providers, not just Claude Code and Codex. Contract change (a star for favourites beside the agents, a
    /// more layered menu; was a sideways row of tabs):
    /// on the real registry every agent it lists (Claude Code, Codex, OpenCode, Gemini, Cursor and more) is a logo in
    /// the rail; the rail never spills out of the menu, it scrolls, and an agent at its far end is in reach.
    #[gpui::test]
    fn the_rail_scrolls_within_the_menu_for_every_registry_agent(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("menu-r6-agents"), cx));
        let (_view, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let frames = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                });
                cx.run_until_parked();
            }
        };
        cx.update(|w, cx| {
            let (lw, lh) = overlays::layer_size(cx);
            open_with(Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0), Placement::MENU, "Opus 5.5", Rc::new(|_, _, _, _, _, _| {}), Hooks::default(), None, w, cx);
            // Every registry agent offered, as for a person with all of them connected.
            shared_picker(cx).update(cx, |p, _| p.connected = None);
        });
        frames(cx);
        let at = |cx: &mut gpui::VisualTestContext, s: &str| cx.debug_bounds(Box::leak(s.to_string().into_boxed_str()));
        let providers = cx.update(|_, cx| model_providers(cx.theme().text1));
        let agents: Vec<String> = providers.iter().skip(1).map(|p| agent_label(&p.name)).filter(|a| at(cx, &format!("model-menu-logo-{a}")).is_some()).collect();
        assert!(agents.len() >= 5, "control: five or more registry agents offered: {agents:?}");
        let menu = at(cx, "model-menu").expect("the menu");
        let rail = at(cx, "model-menu-rail").expect("the rail");
        assert!(rail.top() >= menu.top() - gpui::px(0.5) && rail.bottom() <= menu.bottom() + gpui::px(0.5), "the rail stays in the menu: {rail:?} in {menu:?}");
        // The far agent: the pointer scrolls the rail's list to it (a wheel over it), then presses it.
        let last = agents.last().unwrap().clone();
        let list = at(cx, "model-menu-rail-list").expect("the rail's list");
        let whole = |tab: gpui::Bounds<gpui::Pixels>| tab.top() >= list.top() - gpui::px(0.5) && tab.bottom() <= list.bottom() + gpui::px(0.5);
        for _ in 0..8 {
            let tab = at(cx, &format!("model-menu-tab-{last}")).expect("the last agent");
            if whole(tab) {
                break;
            }
            cx.simulate_event(gpui::ScrollEvent { position: list.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-120.))), ..Default::default() });
            frames(cx);
        }
        let tab = at(cx, &format!("model-menu-tab-{last}")).expect("the last agent");
        assert!(whole(tab), "the rail scrolls its far agent into reach: {tab:?} in {list:?}");
        cx.simulate_click(tab.center(), gpui::Modifiers::none());
        frames(cx);
        let on = at(cx, &format!("model-menu-tab-{last}:on")).expect("the last agent is chosen");
        let rail = at(cx, "model-menu-rail").expect("the rail");
        assert!(on.top() >= rail.top() - gpui::px(0.5) && on.bottom() <= rail.bottom() + gpui::px(0.5), "the chosen agent is in view: {on:?} in {rail:?}");
    }

    /// With no provider added the menu once listed and ticked Claude's models (the shown provider was
    /// the current choice's, connected or not). It offers no provider's models and no tick, says there is nothing to pick
    /// yet, and its bar is the box's own way on. With one provider added, only that provider's models are listed.
    #[gpui::test]
    fn the_menu_offers_only_added_providers_models(cx: &mut gpui::TestAppContext) {
        use crate::pages::settings::clis;
        cx.update(nova_kit::init);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("menu-k10-added"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        for p in api.accounts_list().unwrap() {
            for a in p.accounts {
                api.accounts_remove(&a.id).unwrap();
            }
        }
        let (_view, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let open = |cx: &mut gpui::VisualTestContext| {
            cx.update(|w, cx| {
                overlays::close(w, cx);
                let (lw, lh) = overlays::layer_size(cx);
                let hooks = Hooks { ids: Some(("claude".into(), "claude-opus-5-5".into())), ..Default::default() };
                open_with(Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0), Placement::MENU, "Opus 5.5", Rc::new(|_, _, _, _, _, _| {}), hooks, None, w, cx);
            });
            for _ in 0..3 {
                cx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                });
                cx.run_until_parked();
            }
        };
        open(cx);
        assert!(cx.debug_bounds("model-menu").is_some(), "the menu is open");
        assert!(cx.debug_bounds("model-menu-row-Opus 5.5").is_none(), "no Claude model is offered with nothing added");
        assert!(cx.debug_bounds("model-menu-tick").is_none(), "nothing is ticked");
        assert!(cx.debug_bounds("model-menu-default").is_none() && cx.debug_bounds("model-menu-reasoning").is_none(), "no default row or levels of a provider that is not added");
        assert!(cx.debug_bounds("model-menu-nothing").is_some(), "it says there is nothing to pick yet");
        assert!(cx.debug_bounds("model-menu-connect").is_some(), "its bar is the box's Connect a provider");

        api.accounts_add("codex", "Work", nova_data::seq_shell::accounts::NewAccount::CliSignIn).unwrap();
        cx.update(|_, cx| {
            clis::set(cx, vec![clis::Cli { kind: "codex".into(), name: "Codex".into(), path: Some("/x/codex".into()), version: None, sign_in: clis::SignIn::SignedIn, account: None, env: vec![], cwd: None, install: None }]);
        });
        let codex = cx.update(|_, cx| super::super::data::model_providers(cx.theme().text1)).into_iter().find(|p| p.agent.as_ref() == "codex").and_then(|p| p.models.first().map(|m| m.0.to_string())).expect("the registry lists Codex");
        open(cx);
        assert!(cx.debug_bounds("model-menu-row-Opus 5.5").is_none(), "Claude is still not added");
        assert!(cx.debug_bounds("model-menu-tick").is_none(), "the thread's model is not listed, so nothing is ticked");
        assert!(cx.debug_bounds(Box::leak(format!("model-menu-row-{codex}").into_boxed_str())).is_some(), "the added provider's models are listed");
        assert!(cx.debug_bounds("model-menu-nothing").is_none() && cx.debug_bounds("model-menu-connect").is_none() && cx.debug_bounds("model-menu-manage").is_some());
    }
}
