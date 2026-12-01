//! The composer's "+" menus: the Add menu (002) and the menu with the model selector (013).
//!
//! 002 and 013 draw different items for the same "+" button (COMPONENTS D, disagreement). Both are
//! built here; `open_add_menu` takes the variant. The model selector (COMPONENTS D "Model
//! selector", 440 x 244) opens beside the menu from the "Model" row: search, providers on the
//! left (150), models on the right with the effort control under the selected model, and a star
//! to favourite a model.
//!
//! The chat lane owns the composer: its "+" opens `open_menu_at` at the button (chat::view::open_add_menu,
//! which wires Attach, Mention, Screenshot, Image and Set a goal to the composer).

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, AppContext, Context, ElementId, Entity, Global, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{mix, Segmented};
use nova_kit::overlays::input::{query_line, Query};
use nova_kit::overlays::menu::{self, hover_fill, lead, row_mix};
use nova_kit::overlays::{self, glyph, Align, Lead, Menu, MenuEntry, MenuItem, Overlay, Placement, Rect, Side};
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_3};

use super::data::{shortcut, ModelProvider};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const KBD_BADGE_H: f32 = 16.;
const PICKER_SEARCH_H: f32 = 37.;
const PICKER_ROW_PAD_Y: f32 = 4.;
const PICKER_TAB_H: f32 = 28.;
const PICKER_MODEL_ROW_H: f32 = 30.;
const PICKER_HEAD_H: f32 = 36.;
const PICKER_HEAD_PAD_X: f32 = 6.;
const PICKER_EMPTY_H: f32 = 30.;
const PICKER_EMPTY_PAD_L: f32 = 10.;

thread_local! {
    /// The model list as last read, by the text colour its leads are tinted with: one read per opening of the "+" menu or
    /// the selector (each used to read the registry two or three times per click and again on every frame).
    static PROVIDERS: std::cell::RefCell<Option<(gpui::Hsla, std::rc::Rc<Vec<ModelProvider>>)>> = const { std::cell::RefCell::new(None) };
    static MODEL_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The model list, read once and kept until the next opening asks for a fresh one.
pub(crate) fn model_providers(text1: gpui::Hsla) -> std::rc::Rc<Vec<ModelProvider>> {
    if let Some(hit) = PROVIDERS.with(|p| p.borrow().as_ref().filter(|(c, _)| *c == text1).map(|(_, v)| v.clone())) {
        return hit;
    }
    MODEL_READS.with(|n| n.set(n.get() + 1));
    let fresh = std::rc::Rc::new(super::data::model_providers(text1));
    PROVIDERS.with(|p| *p.borrow_mut() = Some((text1, fresh.clone())));
    fresh
}

/// Drops the kept model list so the next read sees the registry as it is now (a menu or the selector opening).
pub(super) fn fresh_models() {
    PROVIDERS.with(|p| *p.borrow_mut() = None);
}

/// How many times the model registry was read on this thread (a test counts reads per click).
pub fn model_reads() -> usize {
    MODEL_READS.with(|n| n.get())
}

pub const ID: &str = "composer-add";

/// Which reference's item set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// 002: Add: Attach, Mention, Set a goal | Permissions (Max, Nov 25 walk: Attach files first).
    Add,
    /// A thread's "+": Attach, Mention, Set a goal; the model is under the box, never here (Max, Nov 25 walk).
    Thread,
    /// 013: Attach, Mention, Model, Set a goal, Sandbox.
    WithModel,
}

/// A picked row's agent and model id (registry ids); `None` on sample data.
pub type Ids = Option<(String, String)>;

/// Runs when the person picks a model: its name, its chip icon, the effort and the row's own ids (1102).
pub type OnPick = Rc<dyn Fn(SharedString, &'static str, usize, Ids, &mut Window, &mut App)>;

/// The chosen model, kept for the session (GAPS: `model_favourites_get/set`, per-chat choice).
pub struct ModelChoice {
    pub provider: usize,
    pub model: usize,
    pub effort: usize,
    pub favourites: BTreeSet<SharedString>,
}

impl Default for ModelChoice {
    fn default() -> Self {
        Self { provider: 1, model: 1, effort: 2, favourites: BTreeSet::new() }
    }
}

struct Choice(Entity<Picker>);
impl Global for Choice {}

pub struct Picker {
    pub choice: ModelChoice,
    /// The provider shown on the left (follows the choice until clicked).
    pub showing: usize,
    pub query: Query,
    mac: bool,
    /// Who hears a pick (the composer or DM settings that opened the selector).
    on_pick: Option<OnPick>,
    /// The model list scrolls inside the selector; opening it brings the chosen model into view.
    pub list_scroll: ScrollHandle,
    /// The row the selector opened on (`select_named`'s match, else the last choice): its text may stand for a twin row
    /// (two rows reading the same) or an empty chip, so a report on it sends no ids and the owner's keep-current rule runs.
    opened: Option<(usize, usize)>,
    /// Model ids starred and hidden in Settings > Providers (1034): starred rows list first, hidden ones are not offered.
    pub starred: BTreeSet<String>,
    pub hidden: BTreeSet<String>,
    /// The person's model order from Settings (1034): each provider's models list in it.
    pub order: Vec<String>,
    /// Providers turned off in Settings > Providers (R10n): neither their rail row nor their models are offered.
    pub off: BTreeSet<String>,
    /// The providers that can start a turn now, by kind (Max Nov 22, T3 Code's rule): only these are offered. Signed
    /// out, expired, or not checked yet, a provider is left out; Settings > Providers is where it is fixed. Every
    /// picker the app builds reads it before its first draw ([`Self::read_prefs`]); `None` (a bare `Picker::new` in a
    /// unit test) filters nothing.
    pub connected: Option<BTreeSet<String>>,
    /// False when the thread's model is not a listed row: the menu ticks no row rather than the last one picked
    /// anywhere (walk 1739 K4).
    pub ticked: bool,
}

impl Picker {
    pub fn new(mac: bool) -> Self {
        let choice = ModelChoice::default();
        Self { showing: choice.provider, choice, query: Query::default(), mac, on_pick: None, list_scroll: ScrollHandle::new(), opened: None, starred: BTreeSet::new(), hidden: BTreeSet::new(), order: Vec::new(), off: BTreeSet::new(), connected: None, ticked: true }
    }

    /// The models listed on the right: the shown provider's, Favourites' or every match of the query.
    /// A name shows once: across providers (search, Favourites) the first provider's row stands.
    pub fn listed(&self, providers: &[ModelProvider]) -> Vec<(usize, usize)> {
        let q = self.query.text.trim().to_lowercase();
        let mut out = Vec::new();
        let mut names: Vec<&SharedString> = Vec::new();
        for (pi, p) in providers.iter().enumerate() {
            if self.is_off(p) {
                continue;
            }
            for (mi, (name, _)) in p.models.iter().enumerate() {
                let id = pref_id(p, mi);
                let show = if self.hidden.contains(id) {
                    false
                } else if !q.is_empty() {
                    name.to_lowercase().contains(&q)
                } else if self.showing == 0 {
                    self.choice.favourites.contains(name) || self.starred.contains(id)
                } else {
                    pi == self.showing
                };
                if show && !names.contains(&name) {
                    names.push(name);
                    out.push((pi, mi));
                }
            }
        }
        // Starred first, then by provider in the person's order (the sort is stable).
        let rank = crate::pages::settings::providers::rank;
        nova_data::sequence_core::sort::by_key(&mut out, |&(pi, mi)| (!self.starred.contains(pref_id(&providers[pi], mi)), pi, rank(&self.order, pref_id(&providers[pi], mi))));
        out
    }

    /// Reads Settings' starred and hidden model ids, and which providers are switched off or not connected, again
    /// (Settings may have changed them since the last open).
    pub(super) fn read_prefs(&mut self, cx: &mut App) {
        self.connected = Some(crate::pages::settings::providers::connected_kinds(cx));
        let ids = crate::pages::settings::providers::stored_ids;
        self.starred = ids(crate::pages::settings::providers::STARRED_KEY);
        self.hidden = ids(crate::pages::settings::providers::HIDDEN_KEY);
        self.order = crate::pages::settings::providers::stored_order();
        self.off = ids(crate::pages::settings::providers::OFF_KEY);
    }

    /// Whether `p`'s provider is not offered: Settings turned it off, or it is not connected (Favourites, with no agent
    /// id, never is). Sample data carries no agent id: there the provider's display name stands for it.
    pub fn is_off(&self, p: &ModelProvider) -> bool {
        use crate::pages::settings::providers::provider_name;
        if p.name.as_ref() == "Favourites" && p.agent.is_empty() {
            return false;
        }
        let is = |k: &String| if p.agent.is_empty() { provider_name(k) == p.name.as_ref() } else { k == p.agent.as_ref() };
        self.off.iter().any(is) || self.connected.as_ref().is_some_and(|c| !c.iter().any(is))
    }

    /// Scrolls the list so the chosen model is in view (the next layout applies it).
    fn reveal_choice(&self, providers: &[ModelProvider]) {
        if let Some(i) = self.listed(providers).iter().position(|&(p, m)| p == self.choice.provider && m == self.choice.model) {
            self.list_scroll.scroll_to_item(i);
        }
    }

    pub fn pick(&mut self, provider: usize, model: usize) {
        self.choice.provider = provider;
        self.choice.model = model;
    }

    /// Picks a model and keeps the effort level by name where the new model has it; else its recommended level, else
    /// the nearest one it offers.
    pub fn pick_keeping(&mut self, provider: usize, model: usize, providers: &[ModelProvider]) {
        let before = levels_of(&self.model_name(providers)).get(self.choice.effort).map(|l| l.id.clone());
        self.pick(provider, model);
        let levels = levels_of(&self.model_name(providers));
        self.choice.effort = before
            .and_then(|id| levels.iter().position(|l| l.id == id))
            .or_else(|| levels.iter().position(|l| l.recommended))
            .unwrap_or_else(|| self.choice.effort.min(levels.len().saturating_sub(1)));
    }

    /// Points the selector at the row whose ids are `ids` (the thread's own agent and model, 1117: a twin row reading the
    /// same name is another row); with no ids, or none matching, at the model called `name`.
    pub fn select_current(&mut self, name: &str, ids: Ids, providers: &[ModelProvider]) {
        let row = |p: &ModelProvider, id: &(String, String)| (0..p.models.len()).find(|&mi| p.ids_of(mi).as_ref() == Some(id));
        let at = ids.and_then(|id| providers.iter().enumerate().skip(1).find_map(|(pi, p)| row(p, &id).map(|mi| (pi, mi))));
        let Some((pi, mi)) = at else { return self.select_named(name, providers) };
        self.ticked = true;
        self.pick_keeping(pi, mi, providers);
        self.showing = pi;
        self.reveal_choice(providers);
        self.opened = Some((pi, mi));
    }

    /// Points the selector at the model called `name` (the chip's current one); a chip that ends in one of that model's
    /// effort levels ("Opus 5.5 High") selects the level too.
    pub fn select_named(&mut self, name: &str, providers: &[ModelProvider]) {
        let find = |n: &str| providers.iter().enumerate().skip(1).find_map(|(pi, p)| p.models.iter().position(|m| m.0 == n).map(|mi| (pi, mi)));
        let (at, level) = match find(name) {
            Some(at) => (Some(at), None),
            None => match name.rsplit_once(' ') {
                Some((model, word)) => (find(model), levels_of(model).iter().position(|l| l.label.eq_ignore_ascii_case(word) || l.id.eq_ignore_ascii_case(word))),
                None => (None, None),
            },
        };
        self.ticked = at.is_some() || name.trim().is_empty();
        if let Some((pi, mi)) = at {
            self.pick_keeping(pi, mi, providers);
            if let Some(l) = level {
                self.choice.effort = l;
            }
            self.showing = pi;
            self.reveal_choice(providers);
        }
        self.opened = Some((self.choice.provider, self.choice.model));
    }

    /// Up and Down move the choice through the listed models (wrapping).
    pub fn step(&mut self, by: i32, providers: &[ModelProvider]) {
        let listed = self.listed(providers);
        if listed.is_empty() {
            return;
        }
        let at = listed.iter().position(|&(p, m)| p == self.choice.provider && m == self.choice.model);
        let next = match at {
            None => 0,
            Some(i) => (i as i32 + by).rem_euclid(listed.len() as i32) as usize,
        };
        let (p, m) = listed[next];
        self.pick_keeping(p, m, providers);
        self.list_scroll.scroll_to_item(next);
    }

    /// What to tell the owner about the current choice (click or Enter).
    fn report_args(&self, text1: gpui::Hsla) -> Option<(OnPick, SharedString, &'static str, usize, Ids)> {
        let providers = model_providers(text1);
        let name = self.model_name(&providers);
        let icon = nova_kit::catalog::model_icon(&name).unwrap_or("");
        let ids = self.ids_of((self.choice.provider, self.choice.model), &providers);
        self.on_pick.clone().map(|f| (f, name, icon, self.choice.effort, ids))
    }

    /// The ids a report on row `at` carries: none for the row the selector opened on (not newly picked).
    pub fn ids_of(&self, at: (usize, usize), providers: &[ModelProvider]) -> Ids {
        if self.opened == Some(at) {
            return None;
        }
        providers.get(at.0).and_then(|p| p.ids_of(at.1))
    }

    pub fn toggle_favourite(&mut self, name: &SharedString) {
        if !self.choice.favourites.remove(name) {
            self.choice.favourites.insert(name.clone());
        }
    }

    pub fn model_name(&self, providers: &[ModelProvider]) -> SharedString {
        providers.get(self.choice.provider).and_then(|p| p.models.get(self.choice.model)).map(|m| m.0.clone()).unwrap_or_default()
    }
}

/// The id Settings stars or hides row `mi` by: its registry model id, or its name on sample data.
pub(super) fn pref_id(p: &ModelProvider, mi: usize) -> &str {
    p.ids.get(mi).map_or(p.models[mi].0.as_ref(), |s| s.as_ref())
}

fn picker(mac: bool, cx: &mut App) -> Entity<Picker> {
    if let Some(c) = cx.try_global::<Choice>() {
        return c.0.clone();
    }
    let e = cx.new(|cx| {
        let mut p = Picker::new(mac);
        p.read_prefs(cx);
        p
    });
    cx.set_global(Choice(e.clone()));
    e
}

/// The composer pill's rectangle on a page whose body starts at the sidebar (layer CSS px): 720
/// wide, centred in the body, 22 above the bottom.
pub fn composer_rect(layer_w: f32, layer_h: f32) -> Rect {
    let body_left = nova_kit::units::SIDEBAR_W + 1.0;
    let x = body_left + ((layer_w - body_left - nova_kit::units::CHAT_COLUMN) / 2.0).floor();
    let h = nova_kit::controls::composer::PILL_H;
    Rect::new(x, layer_h - 22.0 - h, nova_kit::units::CHAT_COLUMN, h)
}

/// The composer's "+" button as the real channel box (scene 102) draws it: SEND_D square, EDGE in from the box's left
/// and its foot. The box is the chat column centred in the pane right of the sidebar and its 1 px rule, its foot
/// COMPOSER_FOOT over the floor (walk r6: the old frame's 280 sidebar and 22 foot put the + menu 10.5 over the
/// real + instead of 5.5).
pub fn plus_rect(layer_w: f32, layer_h: f32) -> Rect {
    use nova_kit::controls::composer::{EDGE, SEND_D};
    let body_left = nova_kit::units::sidebar_default_w(layer_w) + 1.0;
    let x = body_left + (layer_w - body_left - nova_kit::units::CHAT_COLUMN) / 2.0;
    let foot = layer_h - crate::chat::view::COMPOSER_FOOT;
    Rect::new(x + EDGE, foot - EDGE - SEND_D, SEND_D, SEND_D)
}

/// The "+" menu's Permissions hint: the mode a composer turn runs in, in the Pilot settings' words (ticket 1042; it read
/// the retired wording whatever was set; Nov 25 walk: Auto and Full access, DECISIONS "Approvals").
pub fn permissions_hint(mode: nova_data::sequence_core::approval::Mode) -> &'static str {
    use nova_data::sequence_core::approval::Mode;
    match mode {
        Mode::Ask => crate::pages::settings::data::ASK_FIRST_WORD,
        Mode::Edits => "Accept edits",
        Mode::Auto => crate::pages::settings::data::AUTO_WORD,
        Mode::Skip => crate::pages::settings::data::FULL_ACCESS_WORD,
    }
}

/// A mode's icon, as the access menu, the people menu and a peer's mode mark draw it: Ask first is the shield, Auto the
/// shield with its check, Full access the bolt (the hand is Take over's only).
pub fn access_icon(mode: nova_data::sequence_core::approval::Mode) -> &'static str {
    use nova_data::sequence_core::approval::Mode;
    match mode {
        Mode::Ask => "shield",
        Mode::Edits => "pencil",
        Mode::Auto => "shield-check",
        Mode::Skip => "zap",
    }
}

/// An access level's icon: its mode's, Claude Code's Plan a notepad and Codex's Read only the eye a read only Pilot has.
pub fn level_icon(level: &nova_data::seq_shell::agents::AccessLevel) -> &'static str {
    match level.id {
        "plan" => "notepad",
        "read-only" => "eye",
        _ => access_icon(level.mode),
    }
}

/// Opens the "+" menu above the composer's "+" button `plus` (002: 9.5 right of the button's left
/// edge, 5.5 above its top, overlapping the pill's edge).
pub fn open_add_menu(variant: Variant, plus: Rect, mac: bool, window: &mut Window, cx: &mut App) {
    let placement = Placement::new(Side::Top, Align::Start).gap(5.5).shift(9.5);
    open_menu_at(variant, plus, placement, mac, None, window, cx);
}

pub fn open_menu_at(variant: Variant, anchor: Rect, placement: Placement, mac: bool, restore: Option<gpui::FocusHandle>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
    fresh_models();
    let pick = picker(mac, cx);
    pick.update(cx, |p, cx| p.read_prefs(cx));
    let providers = model_providers(cx.theme().text1);
    let current = pick.read(cx).model_name(&providers);
    let item = |id: &str, glyph: &'static str, text: &str| MenuItem::new(id.to_string(), Lead::Icon(glyph), text.to_string());
    let entries = match variant {
        Variant::Add => vec![
            MenuEntry::Label("Add".into()),
            // Audit ui-r4 #12: no "@" at its right end; it read as a stray grey dot, the only row with one.
            // Attach files leads (Max, Nov 25 walk). Images come in through it; no Screenshot or Sandbox here (ticket 1043).
            MenuEntry::Item(item("attach", "paperclip", "Attach files")),
            MenuEntry::Item(item("mention", "at", "Mention a pilot")),
            // Goals run in a Pilot's DM too, not only in channel threads (owner, Nov 15 night).
            MenuEntry::Item(item("goal", "goal", "Set a goal").on_select(|w, cx| {
                super::goal::open_for_window("", None, w, cx);
            })),
        ],
        Variant::Thread => vec![
            MenuEntry::Item(item("attach", "paperclip", "Attach files")),
            MenuEntry::Item(item("mention", "at", "Mention a pilot")),
            MenuEntry::Item(item("goal", "goal", "Set a goal").on_select(|w, cx| {
                super::goal::open_for_window("", None, w, cx);
            })),
        ],
        Variant::WithModel => {
            let pick2 = pick.clone();
            vec![
                MenuEntry::Item(item("attach", "paperclip", "Attach files")),
                MenuEntry::Item(item("mention", "at", "Mention a pilot")),
                MenuEntry::Item(
                    MenuItem::new("model", providers[pick.read(cx).choice.provider].lead.clone(), "Model")
                        .hint(current)
                        .submenu(move |_, _| pick2.clone().into_any_element()),
                ),
                // Set a goal opens the goal editor for the thread on screen (a caller may run its own).
                MenuEntry::Item(item("goal", "goal", "Set a goal").on_select(|w, cx| {
                    super::goal::open_for_window("", None, w, cx);
                })),
            ]
        }
    };
    let width = if variant == Variant::Add { 250.0 } else { 240.0 };
    // The Model submenu's panel is the selector plus its 0.5 outline each side (Max, Nov 23 2026, 01.png: the kit's
    // stock 440 panel cut a 480 selector, so the chosen row, the effort strip and ⌘M stuck out past its edge).
    let m = cx.new(|_| {
        let mut m = Menu::new(ID, width, entries);
        m.sub_size = SELECTOR_FRAME;
        m
    });
    let (draw, keys) = (m.clone(), m.clone());
    let (pick_keys, pick_text, menu_text) = (pick.clone(), pick.clone(), m.clone());
    let mut o = Overlay::popover(ID, anchor, placement, move |window, cx| {
            // Keep the "Model" hint on the current choice, where the menu has the row.
            if variant == Variant::WithModel {
                let name = pick.read(cx).model_name(&model_providers(cx.theme().text1));
                draw.update(cx, |m, _| {
                    if let Some(MenuEntry::Item(it)) = m.entries.iter_mut().find(|e| matches!(e, MenuEntry::Item(it) if it.id == "model")) {
                        it.hint = Some(name);
                    }
                });
            }
            menu::render(&draw, window, cx).into_any_element()
        })
        .on_key(move |ev, window, cx| {
            // With the model selector open, typing goes to its search.
            let model_open = {
                let m = keys.read(cx);
                m.sub_open.is_some_and(|i| matches!(m.entries.get(i), Some(MenuEntry::Item(it)) if it.id == "model"))
            };
            if model_open && pick_keys.update(cx, |p, cx| p.key(ev, window, cx)) {
                window.refresh();
                return true;
            }
            menu::handle_key(&keys, ev, window, cx)
        });
    // With the model selector open, typing goes to its search.
    o = o.on_text(move |s, _, cx| {
        let m = menu_text.read(cx);
        if m.sub_open.is_some_and(|i| matches!(m.entries.get(i), Some(MenuEntry::Item(it)) if it.id == "model")) {
            pick_text.update(cx, |p, cx| p.type_text(s, cx));
        }
    });
    if let Some(h) = restore {
        o = o.restore_to(h);
    }
    overlays::open(o, window, cx);
    m
}

impl Picker {
    /// Keys while the selector is open: Up and Down move the choice, Enter picks it, the rest types
    /// into the search. Returns true when it used the key.
    pub fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let providers = model_providers(cx.theme().text1);
        match ev.keystroke.key.as_str() {
            "down" | "up" => {
                self.step(if ev.keystroke.key == "down" { 1 } else { -1 }, &providers);
                cx.notify();
                return true;
            }
            "enter" if self.on_pick.is_some() => {
                overlays::close(window, cx);
                if let Some((f, name, icon, effort, ids)) = self.report_args(cx.theme().text1) {
                    f(name, icon, effort, ids, window, cx);
                }
                return true;
            }
            _ => {}
        }
        let used = self.query.apply(ev, cx);
        if used {
            cx.notify();
        }
        used
    }

    /// Typed text goes to the search.
    pub fn type_text(&mut self, s: &str, cx: &mut Context<Self>) {
        if self.query.insert(s) {
            cx.notify();
        }
    }
}

pub const SELECTOR_ID: &str = "model-selector";

/// One effort level a model offers: the registry's id ("xhigh"), its short label ("Extra"), and whether it is the
/// model's recommended one.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub id: SharedString,
    pub label: SharedString,
    pub recommended: bool,
}

/// The effort levels of the model the selector calls `name`, from the provider registry (the person's merged one on
/// real data, the shipped one in scenes): the model by its label, name or id; else the registry model whose label starts
/// with it ("Opus 5.5" is "Opus 5.5 1M"); else the first of its family (the first word: "Sonnet 5.5" takes Sonnet's).
/// Empty for a model that takes no level (Haiku 5.5, Gemini): the selector then shows no effort control.
pub fn levels_of(name: &str) -> Vec<Level> {
    use nova_data::sequence_core::providers::{registry, Registry};
    let merged;
    let reg: &Registry = if nova_data::current().is_some() {
        merged = nova_data::Api::list_models();
        &merged
    } else {
        registry()
    };
    let n = name.trim().to_lowercase();
    if n.is_empty() {
        return Vec::new();
    }
    let models = || reg.providers.iter().flat_map(|p| p.models.iter());
    let label = |m: &nova_data::sequence_core::providers::Model| m.label.clone().unwrap_or_else(|| m.name.clone()).to_lowercase();
    let family = n.split_whitespace().next().unwrap_or_default().to_string();
    let exact = models().find(|m| label(m) == n || m.name.to_lowercase() == n || m.id.to_lowercase() == n);
    // A custom model (Settings > Providers) takes the levels it was given; a registry model's own name always wins, so
    // a custom one never takes over a real model's levels (PR 1245 review).
    if exact.is_none() {
        if let Some(c) = crate::pages::settings::providers::custom_models().into_iter().find(|c| c.name.to_lowercase() == n || c.id.to_lowercase() == n) {
            let level = |e: &String| Level { id: e.clone().into(), label: reg.effort_labels.get(e).cloned().unwrap_or_else(|| e.clone()).into(), recommended: false };
            return c.efforts.iter().map(level).collect();
        }
    }
    let found = exact
        .or_else(|| models().find(|m| label(m).starts_with(&format!("{n} "))))
        .or_else(|| models().find(|m| label(m).split_whitespace().next() == Some(family.as_str())));
    found
        .map(|m| {
            m.efforts
                .iter()
                .map(|e| Level {
                    id: e.clone().into(),
                    label: reg.effort_labels.get(e).cloned().unwrap_or_else(|| e.clone()).into(),
                    recommended: m.recommended.as_deref() == Some(e.as_str()),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The app's one model selector as its own popover (the composer's model chip, DM settings),
/// pointed at `current`; `on_pick` hears the choice and focus returns to `restore`.
pub fn open_model_selector(anchor: Rect, placement: Placement, current: &str, on_pick: OnPick, restore: Option<gpui::FocusHandle>, window: &mut Window, cx: &mut App) {
    super::model_menu::open(anchor, placement, current, on_pick, restore, window, cx);
}

/// The app's one model selector (shared, so the choice and the stars are the same everywhere).
pub fn shared_picker(cx: &mut App) -> Entity<Picker> {
    picker(nova_kit::keys::is_mac(), cx)
}

/// Points the selector at `current` and hands its picks to `on_pick` (the 013 Add menu's Model
/// submenu, DM settings).
pub fn point_at(current: &str, f: OnPick, cx: &mut App) -> Entity<Picker> {
    point_at_ids(current, None, f, cx)
}

/// [`point_at`] on the row with the thread's own `ids` when they are known (1117).
pub fn point_at_ids(current: &str, ids: Ids, f: OnPick, cx: &mut App) -> Entity<Picker> {
    let pick = picker(nova_kit::keys::is_mac(), cx);
    let providers = model_providers(cx.theme().text1);
    pick.update(cx, |p, cx| {
        p.read_prefs(cx);
        p.select_current(current, ids, &providers);
        p.on_pick = Some(f);
    });
    pick
}

/// Model selector geometry (013): 480 x 244 inside its outline.
pub const SELECTOR_W: f32 = 480.0;
pub const SELECTOR_H: f32 = 244.0;
/// The panel that holds the selector: the selector and a 0.5 px outline on each side.
pub const SELECTOR_FRAME: (f32, f32) = (SELECTOR_W + 1.0, SELECTOR_H + 1.0);
const LEFT_W: f32 = 150.0;
/// The effort strip's room: the list pane less its hairline, padding, the row's inset and the track's own padding.
const EFFORT_W: f32 = SELECTOR_W - LEFT_W - 1.0 - 2.0 * sp_3 - 12.0 - 4.0;

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let providers = model_providers(t.text1);
        let me = cx.entity();
        let kbd = div()
            .debug_selector(|| "model-search-kbd".into())
            .h(u(KBD_BADGE_H))
            .px(u(sp_3))
            .flex()
            .items_center()
            .rounded(u(4.))
            .border(nova_kit::units::hair(0.5))
            .border_color(t.border_card)
            .child(label(shortcut("M", self.mac), Role::META, t.text3));
        let search = div()
            .relative()
            .h(u(PICKER_SEARCH_H))
            .border_b(u(1.))
            .border_color(t.hairline)
            .child(div().absolute().left(u(12.5)).top_0().h_full().flex().items_center().child(glyph("search", 12., t.text1)))
            .child(div().absolute().left(u(34.)).top_0().h_full().flex().items_center().child(query_line(&self.query, "Search models", Role::SECONDARY, t.text1, t.text3, false)))
            .child(div().absolute().right(u(13.)).top_0().h_full().flex().items_center().child(kbd));

        let searching = !self.query.is_empty();
        let mut left = div()
            .id("model-providers")
            .w(u(LEFT_W))
            .h_full()
            .min_h(gpui::px(0.))
            .overflow_y_scroll()
            .border_r(u(1.))
            .border_color(t.hairline)
            .px(u(sp_3))
            .py(u(PICKER_ROW_PAD_Y))
            .flex()
            .flex_col();
        for (pi, p) in providers.iter().enumerate() {
            if self.is_off(p) {
                continue;
            }
            let id = ElementId::Name(format!("model-provider-{pi}").into());
            let lit = !searching && self.showing == pi;
            let k = row_mix(id.clone(), lit, window, cx);
            let me = me.clone();
            left = left.child(
                div()
                    .id(id)
                    .relative()
                    .flex_none()
                    .h(u(PICKER_TAB_H))
                    .rounded(u(nova_kit::controls::menu::ROW_RADIUS))
                    .bg(mix(gpui::transparent_black(), hover_fill(&t), k))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        me.update(cx, |p, cx| {
                            p.showing = pi;
                            p.query = Query::default();
                            cx.notify();
                        });
                        window.refresh();
                    })
                    .child(div().absolute().left(u(9.)).top_0().h_full().flex().items_center().child(lead(&p.lead, 14., t.text1, &t)))
                    .child(div().absolute().left(u(32.5)).top_0().h_full().flex().items_center().child(label(p.name.clone(), Role::SECONDARY, t.text1))),
            );
        }

        // The list scrolls inside the selector, never past its edge.
        let mut right = div()
            .id("model-list")
            .debug_selector(|| "model-list".into())
            .flex_1()
            .h_full()
            .min_w(gpui::px(0.))
            .min_h(gpui::px(0.))
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .px(u(sp_3))
            .py(u(PICKER_ROW_PAD_Y))
            .flex()
            .flex_col();
        let listed = self.listed(&providers);
        for (pi, mi) in listed.iter().copied() {
            let (name, ctx) = providers[pi].models[mi].clone();
            let chosen = self.choice.provider == pi && self.choice.model == mi;
            let id = ElementId::Name(format!("model-{pi}-{mi}").into());
            let k = row_mix(id.clone(), chosen, window, cx);
            let fav = self.choice.favourites.contains(&name);
            let (me_pick, me_star, fav_name) = (me.clone(), me.clone(), name.clone());
            let sel = format!("model-row-{name}");
            let row = div()
                    .id(id)
                    .debug_selector(move || sel)
                    .relative()
                    .flex_none()
                    .h(u(PICKER_MODEL_ROW_H))
                    .rounded(u(nova_kit::controls::menu::ROW_RADIUS))
                    .bg(mix(gpui::transparent_black(), hover_fill(&t), k))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        me_pick.update(cx, |p, cx| {
                            p.pick_keeping(pi, mi, &model_providers(cx.theme().text1));
                            cx.notify();
                        });
                        // A pick reported to an owner closes the selector (the 013 submenu stays), unless the model has
                        // effort levels: then it waits on its effort row (owner, Nov 5 2026: it auto-exited) and an
                        // effort pick, Escape or a click outside closes it.
                        let waits = !levels_of(&me_pick.read(cx).model_name(&model_providers(cx.theme().text1))).is_empty();
                        if me_pick.read(cx).on_pick.is_some() && !waits && overlays::is_open(SELECTOR_ID, cx) {
                            overlays::close(window, cx);
                        }
                        let args = me_pick.read(cx).report_args(cx.theme().text1);
                        if let Some((f, name, icon, effort, ids)) = args {
                            f(name, icon, effort, ids, window, cx);
                        }
                        window.refresh();
                    })
                    .child(div().absolute().left(u(10.)).top_0().h_full().flex().items_center().child(label(name.clone(), Role::BODY, t.text1)))
                    .child(div().absolute().right(u(32.)).top_0().h_full().flex().items_center().child(label(ctx, Role::META, t.text3)))
                    .child(
                        div()
                            .id(ElementId::Name(format!("model-star-{pi}-{mi}").into()))
                            .absolute()
                            .right(u(4.))
                            .top(u(3.))
                            .size(u(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                me_star.update(cx, |p, cx| {
                                    p.toggle_favourite(&fav_name);
                                    cx.notify();
                                });
                                window.refresh();
                            })
                            .child(if fav { glyph("star-filled", 12., gpui::rgb(0xe5a50a).into()) } else { glyph("star", 12., t.text3) }),
                    );
            let levels = if chosen { levels_of(&name) } else { Vec::new() };
            if chosen && !levels.is_empty() {
                // 013: the effort control sits right under the chosen model's row, with it in the list
                // (it scrolls with its model). Its segments are this model's own levels from the registry.
                let me_effort = me.clone();
                // 1035: the segments share the list's whole width, so every label ("Medium") sits clear in its own.
                let seg_w = (EFFORT_W / levels.len() as f32).min(72.0).floor();
                let labels: Vec<SharedString> = levels.iter().map(|l| l.label.clone()).collect();
                let at = self.choice.effort.min(levels.len() - 1);
                right = right.child(
                    div()
                        .id("model-chosen")
                        .debug_selector(|| "model-chosen".into())
                        .flex_none()
                        .flex()
                        .flex_col()
                        .child(row)
                        .child(
                            div().h(u(PICKER_HEAD_H)).px(u(PICKER_HEAD_PAD_X)).flex().items_center().child(
                                Segmented::view("model-effort", labels, at).segment_width(seg_w).on_change(move |i, window, cx| {
                                    me_effort.update(cx, |p, cx| {
                                        p.choice.effort = i;
                                        cx.notify();
                                    });
                                    // The effort is the last choice: report it and close an open selector.
                                    if me_effort.read(cx).on_pick.is_some() && overlays::is_open(SELECTOR_ID, cx) {
                                        overlays::close(window, cx);
                                    }
                                    let args = me_effort.read(cx).report_args(cx.theme().text1);
                                    if let Some((f, name, icon, effort, ids)) = args {
                                        f(name, icon, effort, ids, window, cx);
                                    }
                                    window.refresh();
                                }),
                            ),
                        ),
                );
            } else {
                right = right.child(row);
            }
        }
        // An empty Favourites draws nothing; a search that matches nothing says so.
        if listed.is_empty() && searching {
            right = right.child(div().debug_selector(|| "model-empty".into()).h(u(PICKER_EMPTY_H)).pl(u(PICKER_EMPTY_PAD_L)).flex().items_center().child(label("No models", Role::SECONDARY, t.text3)));
        }

        // The selector is never taller than the window leaves room for (its lists scroll instead).
        let (_, layer_h) = overlays::layer_size(cx);
        let height = if layer_h > 0.0 { SELECTOR_H.min(layer_h - 16.0).max(120.0) } else { SELECTOR_H };
        div()
            .debug_selector(|| "model-selector".into())
            .w(u(SELECTOR_W))
            .h(u(height))
            .flex()
            .flex_col()
            .child(search)
            .child(div().flex_1().min_h(gpui::px(0.)).flex().flex_row().child(left).child(right))
            .when(false, |d| d)
    }
}

#[cfg(test)]
mod tests {
    use super::super::data::EFFORTS;
    use super::*;

    fn providers() -> Vec<ModelProvider> {
        super::super::data::model_providers(gpui::black())
    }

    #[test]
    fn a_model_shows_once() {
        use super::super::data::unique;
        let m = |n: &str, c: &str| (SharedString::from(n.to_string()), SharedString::from(c.to_string()));
        let models = unique([m("Sonnet 5.5", ""), m("Opus 5.5", "1M"), m("Sonnet 5.5", "1M"), m("Opus 5.5", "200K")]);
        assert_eq!(models, [m("Sonnet 5.5", "1M"), m("Opus 5.5", "1M")], "one row each, the first one's place");
        // The same name under two providers lists once in search and in Favourites.
        let both = vec![
            ModelProvider { name: "Favourites".into(), lead: Lead::None, models: vec![], agent: "".into(), ids: vec![] },
            ModelProvider { name: "Anthropic".into(), lead: Lead::None, models: vec![m("Sonnet 5.5", "1M")], agent: "".into(), ids: vec![] },
            ModelProvider { name: "Cursor".into(), lead: Lead::None, models: vec![m("Sonnet 5.5", "1M"), m("Composer 2", "")], agent: "".into(), ids: vec![] },
        ];
        let mut p = Picker::new(false);
        p.query = Query::new("son");
        assert_eq!(p.listed(&both), [(1, 0)]);
        p.query = Query::default();
        p.showing = 0;
        p.choice.favourites = ["Sonnet 5.5".into()].into();
        assert_eq!(p.listed(&both), [(1, 0)]);
        p.showing = 2;
        assert_eq!(p.listed(&both).len(), 2, "a provider's own list keeps all of its models");
    }

    /// 1035: the effort strip is solid and roomy: five levels at 60 x 27 each (it was 52 wide, too narrow for "Medium"),
    /// every segment inside the list, none narrower than 56.
    #[gpui::test]
    fn the_effort_strip_gives_every_level_a_comfortable_target(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let (_v, cx) = cx.add_window_view(|_, cx| {
            let mut p = Picker::new(true);
            p.select_named("Sonnet 5.5", &model_providers(cx.theme().text1));
            p
        });
        draw_frames(cx);
        let list = cx.debug_bounds("model-list").expect("the model list");
        let n = levels_of("Sonnet 5.5").len();
        assert_eq!(n, 5);
        for i in 0..n {
            let seg = cx.debug_bounds(Box::leak(format!("model-effort-seg{i}").into_boxed_str())).expect("segment");
            assert!(f32::from(seg.size.width) >= 56.0 && f32::from(seg.size.height) >= 27.0, "segment {i}: {:?}", seg.size);
            assert!(seg.right() <= list.right(), "segment {i} inside the list");
        }
    }

    /// Audit ui-r4 #12 (002): no "+" row says something at its right end; "Mention a pilot" carried an "@" that read as
    /// a stray grey dot, and Permissions left with its dead row (Nov 27 walk).
    #[gpui::test]
    fn the_add_menu_has_no_stray_hint(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let (_view, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let m = cx.update(|w, cx| {
            let (lw, lh) = overlays::layer_size(cx);
            let placement = Placement::new(Side::Top, Align::Start).gap(5.5).shift(9.5);
            super::open_menu_at(super::Variant::Add, super::plus_rect(lw, lh), placement, true, None, w, cx)
        });
        let hinted: Vec<String> = m.read_with(cx, |m, _| {
            m.entries.iter().filter_map(|e| match e { MenuEntry::Item(it) if it.hint.is_some() => Some(it.id.to_string()), _ => None }).collect()
        });
        assert!(hinted.is_empty(), "no row carries a hint: {hinted:?}");
    }

    /// Max, Nov 23 2026 (01.png, real providers): in the "+" menu's Model submenu the chosen row, its effort strip, the
    /// right column and ⌘M all sit inside the panel. The panel was the kit's stock 440 around a 480 selector.
    #[gpui::test]
    fn the_model_submenu_holds_the_whole_selector(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let (_view, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let m = cx.update(|w, cx| {
            shared_picker(cx).update(cx, |p, cx| p.select_named("Opus 5.5", &model_providers(cx.theme().text1)));
            let (lw, lh) = overlays::layer_size(cx);
            let placement = Placement::new(Side::Top, Align::Start).gap(5.5).shift(9.5);
            super::open_menu_at(super::Variant::WithModel, super::plus_rect(lw, lh), placement, true, None, w, cx)
        });
        cx.update(|_, cx| {
            m.update(cx, |m, _| {
                m.sub_open = m.entries.iter().position(|e| matches!(e, MenuEntry::Item(it) if it.id == "model"));
            })
        });
        draw_frames(cx);
        // Read at rest: since walk r3 PO the submenu grows from its row as it opens, its content pinned at its place.
        nova_kit::motion::skip_ahead(std::time::Duration::from_secs(1));
        draw_frames(cx);
        let panel = cx.debug_bounds("submenu").expect("the Model submenu is open");
        let inside = |what: &str, b: gpui::Bounds<gpui::Pixels>| {
            assert!(
                b.left() >= panel.left() && b.right() <= panel.right() && b.top() >= panel.top(),
                "{what} {b:?} sticks out of the panel {panel:?}"
            );
        };
        for s in ["model-selector", "model-search-kbd", "model-chosen", "model-effort-seg0"] {
            inside(s, cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn")));
        }
        let names: Vec<String> = model_providers(gpui::black())[cx.update(|_, cx| shared_picker(cx).read(cx).showing)]
            .models
            .iter()
            .map(|(n, _)| n.to_string())
            .collect();
        for n in names.iter().take(3) {
            let sel: &'static str = Box::leak(format!("model-row-{n}").into_boxed_str());
            inside(sel, cx.debug_bounds(sel).unwrap_or_else(|| panic!("{n}'s row is drawn")));
        }
    }

    /// Opens the selector on `current` the way the chat's composer chip does, with an owner that records each report.
    /// Owner (Nov 15 night): goals work inside a Pilot's DM, not only in channel threads. The DM's "+" menu offers
    /// Set a goal, and the composer's goal in a Pilot DM becomes the DM's goal tray.
    #[gpui::test]
    fn a_pilot_dm_sets_a_goal_from_its_plus_menu(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let m = cx.update(|w, cx| {
            let (lw, lh) = overlays::layer_size(cx);
            let placement = Placement::new(Side::Top, Align::Start).gap(5.5).shift(9.5);
            super::open_menu_at(super::Variant::Add, super::plus_rect(lw, lh), placement, true, None, w, cx)
        });
        let ids: Vec<String> = cx.update(|_, cx| m.read(cx).entries.iter().filter_map(|e| match e { MenuEntry::Item(it) => Some(it.id.to_string()), _ => None }).collect());
        assert!(ids.iter().any(|i| i == "goal"), "the DM's + menu sets a goal: {ids:?}");
        let (view, cx) = cx.add_window_view(|_, cx| { use crate::chat::data::ChatSource; crate::chat::view::ThreadView::new(crate::chat::data::Fixtures.thread("dm:Lead"), cx) });
        view.update(cx, |v, cx| {
            v.model.goal = None;
            v.composer.update(cx, |c, cx| {
                c.set_text("Ship the signup fix", cx);
                c.set_goal(cx);
            });
        });
        cx.run_until_parked();
        let goal = view.read_with(cx, |v, _| v.model.goal.as_ref().map(|g| g.title.to_string()));
        assert_eq!(goal.as_deref(), Some("Ship the signup fix"), "the ask became the DM's goal");
        assert!(view.read_with(cx, |v, _| v.model.kind.direct() && v.tray_open), "a DM, its goal tray open");
    }

    fn open_selector_on<'a>(current: &'static str, cx: &'a mut gpui::TestAppContext) -> (&'a mut gpui::VisualTestContext, std::rc::Rc<std::cell::RefCell<Vec<(String, usize)>>>) {
        open_selector_with(current, super::super::model_menu::Hooks::default(), cx)
    }

    fn open_selector_with<'a>(current: &'static str, hooks: super::super::model_menu::Hooks, cx: &'a mut gpui::TestAppContext) -> (&'a mut gpui::VisualTestContext, std::rc::Rc<std::cell::RefCell<Vec<(String, usize)>>>) {
        cx.update(nova_kit::init);
        let (_view, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = heard.clone();
        let on_pick: OnPick = std::rc::Rc::new(move |name, _, effort, _, _, _| sink.borrow_mut().push((name.to_string(), effort)));
        cx.update(|w, cx| {
            let (lw, lh) = overlays::layer_size(cx);
            let anchor = Rect::new(lw - 300.0, lh - 60.0, 120.0, 28.0);
            super::super::model_menu::open_with(anchor, Placement::new(Side::Top, Align::End).gap(8.0), current, on_pick, hooks, None, w, cx);
        });
        draw_frames(cx);
        (cx, heard)
    }

    fn draw_frames(cx: &mut gpui::VisualTestContext) {
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    }

    /// B10: the menu lists "Agent default" then the provider's models with a check on the current one, under the
    /// provider's header, the effort pills under the chosen one; a model pick closes it in one click and reports the
    /// model with its kept effort.
    #[gpui::test]
    fn a_model_pick_closes_the_menu_in_one_click(cx: &mut gpui::TestAppContext) {
        let (cx, heard) = open_selector_on("Sonnet 5.5", cx);
        // Contract change (one row per model; the picker repeated Opus 5.5 three times): no "Agent default" row. Contract
        // change ("I'm seeing Sonnet and it's Default High, High"): no Default word on the default model's row either.
        assert!(cx.debug_bounds("model-menu-default").is_none() && cx.debug_bounds("model-menu-default-tag-Opus 5.5").is_none());
        assert!(cx.debug_bounds("model-menu-row-Opus 5.5 (default)").is_none(), "the registry's default entry is folded into Opus 5.5");
        // The owner ("I don't like the effort picker under the model, I'd like to pop it to the right."): no levels under
        // the row. Contract change (Max: "provider favorites models reasoning levels"; was a flyout): they are the
        // menu's own column, right of the list.
        let (list, effort) = (cx.debug_bounds("model-menu-list").expect("the list"), cx.debug_bounds("model-menu-effort").expect("the levels"));
        assert!(cx.debug_bounds("model-menu-group-Claude Code").is_some() && effort.left() >= list.right() - gpui::px(0.5), "the levels right of the list: {effort:?} {list:?}");
        assert!(cx.debug_bounds("model-selector").is_none(), "the old provider and model double list is gone");
        let row = cx.debug_bounds("model-menu-row-Opus 5.5").expect("Opus 5.5 is listed").center();
        cx.simulate_click(row, gpui::Modifiers::none());
        draw_frames(cx);
        assert!(!cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "one click closes it");
        assert_eq!(heard.borrow().last(), Some(&("Opus 5.5".to_string(), 2)), "Opus 5.5 at the kept High");
    }

    /// B10b: following the agent's default is a choice of its own: it closes the menu, tells the owner the agent and its
    /// default model, and never reports a model pick. Contract change (one row per model, the default a
    /// quiet tag on its row): the choice is the Default-tagged model's own row, which wears the check while the thread
    /// is on it; there is no separate "Agent default" row.
    #[gpui::test]
    fn agent_default_is_its_own_choice_with_the_check_on_its_row(cx: &mut gpui::TestAppContext) {
        let heard_default = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(String, String)>::new()));
        let sink = heard_default.clone();
        let hooks = super::super::model_menu::Hooks {
            on_default: Some(std::rc::Rc::new(move |agent, model, _, _| sink.borrow_mut().push((agent.to_string(), model.to_string())))),
            at_default: true,
            ..Default::default()
        };
        let (cx, heard) = open_selector_with("Sonnet 5.5", hooks, cx);
        assert_eq!(cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), true);
        assert!(cx.debug_bounds("model-menu-default").is_none(), "no row of its own");
        let tagged = cx.debug_bounds("model-menu-row-Opus 5.5").expect("the default model's row");
        let tick = cx.debug_bounds("model-menu-tick").expect("a check");
        assert!(tagged.contains(&tick.center()), "the check is on the Default-tagged row: {tagged:?} {tick:?}");
        let row = tagged.center();
        cx.simulate_click(row, gpui::Modifiers::none());
        draw_frames(cx);
        assert!(!cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "one click closes it");
        assert!(heard.borrow().is_empty(), "no model pick is reported");
        assert_eq!(heard_default.borrow().as_slice(), [("Claude Code".to_string(), "Opus 5.5".to_string())], "the agent and its default model");
    }

    /// 1035. Contract change (the picker redo, Nov 28): one column of search, a provider's header, its models with the
    /// effort pills under the chosen one, Settings and "Save as this Pilot's model", top to bottom. Save closes it,
    /// centred under the choices (its label's centre within 1 px). Contract change (Max: "provider favorites models
    /// reasoning levels and then to the bottom"): search on top, the agents a rail left of the models with Settings at
    /// its foot, the levels right of them, and Save in the bar under it all, still centred.
    #[gpui::test]
    fn the_menu_lays_out_search_providers_effort_settings_and_centres_save(cx: &mut gpui::TestAppContext) {
        let hooks = super::super::model_menu::Hooks { on_save: Some(std::rc::Rc::new(|_, _| {})), ..Default::default() };
        let (cx, _) = open_selector_with("Sonnet 5.5", hooks, cx);
        let at = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s}"));
        let (search, agent, model, manage, save) = (at(cx, "model-menu-search"), at(cx, "model-menu-group-Claude Code"), at(cx, "model-menu-row-Sonnet 5.5"), at(cx, "model-menu-manage"), at(cx, "model-menu-save"));
        let effort = at(cx, "model-menu-effort");
        assert!(search.bottom() <= model.top() && agent.right() <= model.left() && model.right() <= effort.left() + gpui::px(0.5), "search on top, then the agent, its model and its levels left to right");
        assert!(manage.left() < model.left() && manage.top() >= agent.bottom(), "Settings at the rail's foot");
        assert!(model.bottom() <= save.top() && manage.bottom() <= save.top() && effort.bottom() <= save.top(), "Save under it all");
        let (menu, text) = (at(cx, "model-menu"), at(cx, "model-menu-save-label"));
        let off = (f32::from(text.center().x) - f32::from(menu.center().x)).abs();
        assert!(off <= 1.0, "Save is centred: {off} px off");
    }

    /// B10: the effort strip shows the model's own levels inline; a level closes the menu and reports model and level.
    #[gpui::test]
    fn an_effort_pick_in_the_strip_closes_the_menu(cx: &mut gpui::TestAppContext) {
        let (cx, heard) = open_selector_on("Sonnet 5.5", cx);
        let words: Vec<String> = levels_of("Sonnet 5.5").iter().map(|l| l.label.to_string()).collect();
        assert_eq!(words, ["Low", "Medium", "High", "Extra", "Max"]);
        // Contract change (Max: "provider favorites models reasoning levels"; was a flyout Right opened): the levels are
        // the menu's own column, there on open.
        for w in &words {
            assert!(cx.debug_bounds(Box::leak(format!("model-menu-level-{w}").into_boxed_str())).is_some(), "{w} in the column");
        }
        let extra = cx.debug_bounds("model-menu-level-Extra").expect("Extra").center();
        cx.simulate_click(extra, gpui::Modifiers::none());
        draw_frames(cx);
        assert!(!cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "a level closes it");
        assert_eq!(heard.borrow().last(), Some(&("Sonnet 5.5".to_string(), 3)));
    }

    /// Nov 22: another provider's model picks and closes. Contract change ("choose your
    /// agent first... you're just scrolling through so much space"; the menu had listed every provider's models at once): a
    /// press on the agent's tab lists its models in place of the current agent's, and picks nothing.
    #[gpui::test]
    fn another_providers_model_is_listed_and_a_pick_closes(cx: &mut gpui::TestAppContext) {
        let (cx, heard) = open_selector_on("Sonnet 5.5", cx);
        let cursor = cx.debug_bounds("model-menu-group-Cursor").expect("Cursor's tab").center();
        cx.simulate_click(cursor, gpui::Modifiers::none());
        draw_frames(cx);
        assert!(cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "an agent is not a choice");
        assert!(cx.debug_bounds("model-menu-row-Sonnet 5.5").is_none(), "Anthropic's models give way to Cursor's");
        let row = cx.debug_bounds("model-menu-row-Composer 2").expect("Cursor's model").center();
        cx.simulate_click(row, gpui::Modifiers::none());
        draw_frames(cx);
        assert!(!cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "a model pick closes it");
        assert_eq!(heard.borrow().last().map(|h| h.0.as_str()), Some("Composer 2"));
    }

    /// Nov 22: Down and Up move through the models, Tab steps the effort level, Enter picks with it and closes.
    /// Contract change ("I don't like the effort picker under the model, I'd like to pop it to the right."): Right opens the effort flyout on the model the
    /// keys are on and Up and Down then step its levels; Left closes it and Down moves through the models again.
    /// Contract change (Max: "narrow stuff down by provider first then you get your model"; the levels are a column):
    /// Right moves the keys into the column and Up and Down step it; Left brings them back to the models; Tab moves on
    /// to the column again and Enter picks the model at its level.
    #[gpui::test]
    fn the_keys_drive_the_rail_models_and_effort(cx: &mut gpui::TestAppContext) {
        let (cx, heard) = open_selector_on("Sonnet 5.5", cx);
        let open = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx));
        cx.simulate_keystrokes("right");
        draw_frames(cx);
        // Contract change ("choose your agent first"): the list holds the chosen agent's models only.
        assert!(cx.debug_bounds("model-menu-row-Sonnet 5.5").is_some() && open(cx), "Right keeps Claude Code's models listed");
        assert!(cx.debug_bounds("model-menu-level-High:on").is_some(), "Right takes the keys to Sonnet's levels on the kept High");
        cx.simulate_keystrokes("down");
        draw_frames(cx);
        assert!(cx.debug_bounds("model-menu-level-Extra:on").is_some(), "Down steps it to Extra in the column");
        cx.simulate_keystrokes("left");
        draw_frames(cx);
        assert!(cx.debug_bounds("model-menu-zone:list").is_some(), "Left brings the keys back to the models");
        // Down moves one on, Tab takes the keys to its levels.
        cx.simulate_keystrokes("down");
        cx.simulate_keystrokes("tab");
        cx.simulate_keystrokes("enter");
        draw_frames(cx);
        assert!(!open(cx), "Enter picks and closes");
        let (name, effort) = heard.borrow().last().cloned().expect("a pick");
        assert!(!name.is_empty());
        let levels = levels_of(&name);
        assert!(levels.is_empty() || effort < levels.len(), "a level the model offers");
    }

    /// Nov 22: Escape clears a search first, then closes the menu.
    #[gpui::test]
    fn escape_clears_the_search_then_closes(cx: &mut gpui::TestAppContext) {
        let (cx, heard) = open_selector_on("Sonnet 5.5", cx);
        cx.simulate_input("opus");
        draw_frames(cx);
        assert!(cx.debug_bounds("model-menu-group-Claude Code").is_some(), "a search groups its matches by provider");
        assert!(cx.debug_bounds("model-menu-row-Sonnet 5.5").is_none(), "control: the search hides a non-match");
        cx.simulate_keystrokes("escape");
        draw_frames(cx);
        // Contract change (the picker redo, Nov 28: the list is always grouped): a cleared search lists every model again.
        assert!(cx.debug_bounds("model-menu-row-Sonnet 5.5").is_some() && cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "the first Escape clears the search");
        cx.simulate_keystrokes("escape");
        draw_frames(cx);
        assert!(!cx.update(|_, cx| overlays::is_open(SELECTOR_ID, cx)), "the second closes the menu");
        assert!(heard.borrow().is_empty(), "with no pick");
    }

    /// B10: the menu is kit rows only: no side-line highlight, gradient or non-kit control in its source. Contract
    /// change (Max's 03 and 04, the layered picker): a narrow window's reasoning levels are the kit's stepped Slider, the
    /// access list the kit's rows, and a cut column's fade the kit's fold fade.
    #[test]
    fn the_menu_source_has_no_side_line_gradient_or_foreign_control() {
        let src = include_str!("model_menu.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        for bad in ["linear_gradient", "gradient", ".border_l", "border_l(", "Toggle", "Button::"] {
            assert!(!code.contains(bad), "the menu uses {bad}");
        }
        // Contract change (the picker redo, Nov 28): a provider's header carries its logo, so it is not the kit's bare
        // section label; the rows and the rules are the kit's (the layered picker: hairlines, not menu dividers).
        assert!(code.contains("menu_row(") && code.contains("rule_h(") && code.contains("rule_v("), "built from the kit's menu pieces");
        let planted = "x.border_l(px(2.))";
        assert!(planted.contains(".border_l"), "the scan finds a planted side line");
    }

    /// 363, contract change (review 12 §4): the box draws no model chip at any width; the model is the strip's last item.
    #[gpui::test]
    fn the_box_draws_no_model_chip_at_any_width(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        for width in [700.0, 500.0, 380.0] {
            let (_root, cx) = cx.add_window_view(|_, cx| {
                let config = nova_kit::controls::ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
                Boxed(cx.new(|cx| nova_kit::controls::Composer::new("cmp", config, cx)), width)
            });
            draw_frames(cx);
            assert!(cx.debug_bounds("cmp-send-slot").is_some(), "{width}: control: the box is drawn");
            assert!(cx.debug_bounds("cmp-model").is_none() && cx.debug_bounds("cmp-model-logo").is_none(), "{width}: no model chip");
            for i in 0..3 {
                let sel: &'static str = Box::leak(format!("cmp-model-part-{i}").into_boxed_str());
                assert!(cx.debug_bounds(sel).is_none(), "{width}: nothing prints beside the icon");
            }
        }
    }

    struct Boxed(gpui::Entity<nova_kit::controls::Composer>, f32);

    impl gpui::Render for Boxed {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            use gpui::{ParentElement, Styled};
            gpui::div().w(nova_kit::u(self.1)).child(self.0.clone())
        }
    }

    /// 363, contract change (review 12 §4): the box shows no chip, and a pick still moves the model and its icon (the
    /// strip reads them).
    #[gpui::test]
    fn a_pick_moves_the_model_while_the_box_shows_none(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let (comp, cx) = cx.add_window_view(|_, cx| {
            let config = nova_kit::controls::ComposerConfig { placeholder: "Message".into(), model_icon: "", model: "Sonnet 5.5".into(), mentions: Default::default(), commands: Default::default() };
            nova_kit::controls::Composer::new("cmp", config, cx)
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("cmp-model").is_none(), "no chip in the box");
        comp.update(cx, |c, cx| c.set_model("GPT-6.1 Sol".into(), "logo-openai", 0, cx));
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert_eq!(comp.read_with(cx, |c, _| (c.config.model.to_string(), c.config.model_icon)), ("GPT-6.1 Sol".to_string(), "logo-openai"), "the icon follows the pick's provider");
        assert!(cx.debug_bounds("cmp-model-part-0").is_none(), "still nothing printed");
    }

    #[test]
    fn starts_on_sonnet_high_under_anthropic() {
        let p = Picker::new(true);
        let ps = providers();
        assert_eq!(p.model_name(&ps), "Sonnet 5.5");
        assert_eq!(EFFORTS[p.choice.effort], "High");
        let names: Vec<_> = p.listed(&ps).iter().map(|&(a, b)| ps[a].models[b].0.to_string()).collect();
        assert_eq!(names, ["Opus 5.5", "Sonnet 5.5", "Haiku 5.5"]);
    }

    /// Walk r6, minimal text (owner, Nov 29: "People aren't stupid. They can interpret things... minimal friction for
    /// their interfaces"): an empty Favourites group draws nothing, no "No favorites" line. Control: a search that
    /// matches nothing still says "No models".
    #[gpui::test]
    fn an_empty_favourites_group_draws_nothing(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let (picker, cx) = cx.add_window_view(|_, _| Picker::new(true));
        picker.update(cx, |p, _| p.showing = 0);
        draw_frames(cx);
        assert!(picker.read_with(cx, |p, _| p.choice.favourites.is_empty()), "control: nothing is starred");
        assert!(cx.debug_bounds("model-selector").is_some(), "control: the selector is drawn on Favourites");
        assert!(cx.debug_bounds("model-empty").is_none(), "an empty Favourites draws no words");
        picker.update(cx, |p, _| p.query = Query::new("zzzz"));
        draw_frames(cx);
        assert!(cx.debug_bounds("model-empty").is_some(), "control: a search with no match says No models");
    }

    /// Max writes British (DECISIONS, Nov 29 21:25: "make favourites, we can pick favourites"): the starred group is
    /// Favourites, as the model menu's rail already names it.
    #[test]
    fn the_starred_group_is_favourites() {
        let ps = providers();
        assert_eq!(ps[0].name.as_ref(), "Favourites");
        let mut p = Picker::new(true);
        p.connected = Some(BTreeSet::new());
        assert!(!p.is_off(&ps[0]), "the starred group is offered with nothing connected");
        assert!(p.is_off(&ps[1]), "control: a provider with nothing connected is not");
    }

    #[test]
    fn favourites_and_search() {
        let mut p = Picker::new(true);
        let ps = providers();
        // Walk 1739 K10: nothing is starred by default, so the test stars its own model.
        p.toggle_favourite(&"Sonnet 5.5".into());
        p.showing = 0;
        assert_eq!(p.listed(&ps).len(), 1, "Favourites lists the starred model");
        p.toggle_favourite(&"Grok 4".into());
        assert_eq!(p.listed(&ps).len(), 2);
        p.toggle_favourite(&"Grok 4".into());
        assert_eq!(p.listed(&ps).len(), 1, "a second click unstars");
        p.query = Query::new("gem");
        let names: Vec<_> = p.listed(&ps).iter().map(|&(a, b)| ps[a].models[b].0.to_string()).collect();
        assert_eq!(names, ["Gemini 2.5 Pro", "Gemini 2.5 Flash"], "search spans every provider");
        p.pick(4, 1);
        assert_eq!(p.model_name(&ps), "Gemini 2.5 Flash");
    }

    /// 1034: the picker reads Settings' stars and hides by model id: a starred row lists first, a hidden one is not
    /// offered (Settings still lists it).
    #[test]
    fn settings_stars_list_first_and_hidden_models_are_not_offered() {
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
        let mut p = Picker::new(false);
        p.showing = 1;
        p.starred = ["claude-haiku-5-5".to_string()].into();
        p.hidden = ["claude-sonnet-5-5".to_string()].into();
        assert_eq!(p.listed(&ps), [(1, 2), (1, 0)], "Haiku (starred) first, Sonnet (hidden) gone");
        p.query = Query::new("5.5");
        assert_eq!(p.listed(&ps), [(1, 2), (1, 0)], "search obeys the same stars and hides");
        p.query = Query::default();
        p.showing = 0;
        p.choice.favourites.clear();
        assert_eq!(p.listed(&ps), [(1, 2)], "Favourites lists a model starred in Settings");
    }

    /// R10n: a provider turned off in Settings > Providers is not offered: none of its models list, by browsing,
    /// search or a star.
    #[test]
    fn a_provider_turned_off_in_settings_is_not_offered() {
        let m = |n: &str| (SharedString::from(n.to_string()), SharedString::default());
        let prov = |name: &str, agent: &str, ms: &[&str]| ModelProvider { name: name.to_string().into(), lead: Lead::None, models: ms.iter().map(|n| m(n)).collect(), agent: agent.to_string().into(), ids: ms.iter().map(|n| SharedString::from(n.to_lowercase())).collect() };
        let ps = vec![prov("Favourites", "", &[]), prov("Anthropic", "claude", &["Opus 5.5"]), prov("OpenAI", "codex", &["GPT 5.5"])];
        let mut p = Picker::new(false);
        p.starred = ["gpt 5.5".to_string()].into();
        p.query = Query::new("5.5");
        assert_eq!(p.listed(&ps), [(2, 0), (1, 0)], "control: both match while on, the starred GPT first");
        p.off = ["codex".to_string()].into();
        assert_eq!(p.listed(&ps), [(1, 0)], "search leaves the off provider out");
        p.query = Query::default();
        p.showing = 0;
        assert!(p.listed(&ps).is_empty(), "its starred model leaves Favourites");
        p.showing = 2;
        assert!(p.listed(&ps).is_empty(), "browsing it lists nothing");
        assert!(!p.is_off(&ps[0]) && p.is_off(&ps[2]));
    }

    /// Walk 1739 K10: "we're favoriting Claude a lot, as soon as we launch... which should not be the case." Nothing
    /// is starred until the person stars it.
    #[test]
    fn nothing_is_starred_on_a_fresh_start() {
        assert!(ModelChoice::default().favourites.is_empty(), "no model starred by default");
        let ps = providers();
        let p = Picker::new(false);
        assert!(!p.listed(&ps).iter().any(|&(pi, mi)| p.choice.favourites.contains(&ps[pi].models[mi].0)), "no row wears a star");
    }

    /// Walk 1739 K4 (14): the Lead DM ran a model the menu did not list, and the menu ticked Haiku 5.5, the last pick
    /// made anywhere. A model that is not a row ticks no row.
    #[test]
    fn the_menu_ticks_no_row_for_a_model_it_does_not_list() {
        let ps = providers();
        let mut p = Picker::new(false);
        p.select_named("Haiku 5.5", &ps);
        assert!(p.ticked, "control: a listed model is ticked");
        p.select_current("gemini-4-hydrogen-low", Some(("antigravity".into(), "gemini-4-hydrogen-low".into())), &ps);
        assert!(!p.ticked, "the stale Haiku 5.5 is not ticked");
        p.select_current("", None, &ps);
        assert!(p.ticked, "an empty chip keeps the last choice (1117)");
    }

    #[test]
    fn the_selector_follows_the_chip_and_the_arrows() {
        let ps = providers();
        let mut p = Picker::new(false);
        p.select_named("Composer 2", &ps);
        assert_eq!((p.model_name(&ps).as_ref(), ps[p.showing].name.as_ref()), ("Composer 2", "Cursor"), "opens on the chip's model");
        p.select_named("Opus 5.5", &ps);
        p.step(1, &ps);
        assert_eq!(p.model_name(&ps), "Sonnet 5.5", "Down moves to the next model");
        p.step(-2, &ps);
        assert_eq!(p.model_name(&ps), "Haiku 5.5", "and wraps");
        let every: usize = ps.iter().skip(1).map(|p| p.models.len()).sum();
        assert_eq!(every, nova_kit::catalog::MODELS.len(), "one model list: the selector lists the catalogue");
    }

    /// The effort control offers the chosen model's own levels from the registry, not one fixed list; a level the next
    /// model also has is kept, and a chip's level ("Sonnet 5.5 Extra") is selected with its model.
    #[test]
    fn each_model_offers_its_own_effort_levels() {
        let names = |n: &str| levels_of(n).into_iter().map(|l| l.label.to_string()).collect::<Vec<_>>();
        assert_eq!(names("Sonnet 5.5"), ["Low", "Medium", "High", "Extra", "Max"]);
        assert_eq!(names("Opus 5.5"), ["Low", "Medium", "High", "Extra", "Max"], "the registry's Opus 5.5 has Extra");
        assert_eq!(names("Opus 4.6 1M"), ["Low", "Medium", "High", "Max"], "the registry's Opus 4.6 1M has no Extra");
        assert!(names("Haiku 4.5").is_empty(), "the registry's Haiku 4.5 takes no level: no effort control");
        let ps = providers();
        let mut p = Picker::new(false);
        p.select_named("Sonnet 5.5", &ps);
        assert_eq!(levels_of("Sonnet 5.5")[p.choice.effort].id.as_ref(), "high");
        p.select_named("Opus 5.5", &ps);
        assert_eq!(levels_of("Opus 5.5")[p.choice.effort].id.as_ref(), "high", "High is kept across models");
        p.select_named("Sonnet 5.5 Extra", &ps);
        assert_eq!((p.model_name(&ps).as_ref(), levels_of("Sonnet 5.5")[p.choice.effort].id.as_ref()), ("Sonnet 5.5", "xhigh"), "a member's chip opens on its level");
        p.select_named("Opus 5.5", &ps);
        assert!(p.choice.effort < levels_of("Opus 5.5").len(), "a level the model lacks never stays selected");
    }

    #[test]
    fn composer_sits_centred_in_the_body() {
        let r = composer_rect(1404.0, 864.0);
        // Contract change (Good Company BRAND 16): sidebar 264, reading column 680, plus 10 in.
        // Contract change (owner, Nov 20 review 6, "make the chat box a little thinner"): 44 high, it was 48; the
        // bottom edge stays where it was, so the top and the plus move down.
        // Contract change (Max, Nov 22: "the chat box looks too big"; round 2, Grok's box): 38 high, the bottom still at 842.
        // Contract change (review 12 amendment, Nov 24): 40 high with 32 buttons 4 in, the bottom still at 842.
        // Contract change (Max, Nov 25): the reading column is 720 and the box 44 high with 36 buttons 4 in, the
        // bottom still at 842.
        // Contract change (Max, Nov 25 walk, "stretch the overall workspace wider"): the reading column is 880, so the
        // box starts 80 further left, still centred in what the sidebar leaves.
        // Contract change (UX batch 3): the wider 280 sidebar moves the centred column 8 right.
        // Contract change (Max, Nov 27 walk, Reason's 32 controls): the plus is 32, 6 in from the box's ends.
        // Contract change (owner, Nov 27 23:32, Reason's send bar): 46 high with 28 buttons 9 in, the bottom still at 842.
        // Contract change (owner's third walk, Nov 28: send "bigger if anything"): 32 buttons 7 in.
        // Contract change (walk r4 C, owner Nov 28: "the chat box is very small"): 52 high with 36 buttons 8 in, the
        // bottom still at 842.
        // Contract change (walk r5, owner Nov 29: "the Reason Machines kind of double-layered thicker chat box ...
        // universal"): the two-layer box, 93 with one line, the plus 8 in from its left and its foot, the bottom still
        // at 842.
        // Contract change (owner, Nov 29 12:50: "it's still too thick... Reason Machines and Grokbot were much thinner"): a conversation's box rests as Reason's one row, 46
        // with the plus 9 in, the bottom still at 842.
        assert_eq!((r.x, r.y, r.w, r.h), (402.0, 796.0, 880.0, 46.0));
        let p = plus_rect(1404.0, 864.0);
        // Contract change (on the Pilot box: "the circle should get bigger"): 32 buttons 7 in.
        // Contract change (walk r6, owner: "the real + is 5 px lower. Restore the 5.5 px gap"): the + the real
        // channel box draws, right of the 281 sidebar this window has and 16 over the floor.
        assert_eq!((p.x, p.y), (410.0, 809.0));
    }
}
