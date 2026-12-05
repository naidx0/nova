//! Home (1048: one job, the start page): the header view switch (Home / Docs / Usage, and Memory, a page of its own);
//! Home is the centred composer
//! with suggestions (`start`). Needs you is Mission Control's (`needs`); the old Overview and Control, which repeated
//! it, are gone. The page's state is an app global, so it survives navigation and Mission Control reads it.

pub mod backend;
pub(crate) mod chart;
pub use chart::freeze_rise;
mod control;
pub mod data;
pub(crate) mod docs;
pub mod platform;
pub mod real;
mod start;
pub mod limits;
pub(crate) mod ui;
pub(crate) mod usage;
pub(crate) mod waiting;

#[cfg(test)]
mod rev1184_tests;
#[cfg(test)]
mod tests_real;

use std::cell::Cell;

use gpui::{div, App, Global, InteractiveElement, IntoElement, ParentElement, Styled, Window};
use nova_kit::controls::Segmented;
use nova_kit::u;
use nova_shell::{HeaderTitle, Route};

use super::Page;
use data::{sample, Asked, PilotStatus, DocRow, ModelUsage, Overview, Range, Sandbox, Series, WaitItem};

/// Content column (401: x 414-1294, centred in the body) and its top (22 below the header).
pub const COLUMN: f32 = 880.0;
pub const TOP: f32 = 22.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    /// The start view: the composer and suggestions.
    #[default]
    Overview,
    Docs,
    Usage,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Overview, Tab::Docs, Tab::Usage];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

/// 405 "Spend limit", per month: Off / $500 a month / Custom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Cap {
    #[default]
    Off,
    Preset,
    Custom,
}

/// The preset monthly limit and the custom slider's range, in dollars.
pub const CAP_PRESET: f32 = 500.0;
pub const CAP_MIN: f32 = 50.0;
pub const CAP_MAX: f32 = 1000.0;

/// The guardrails 405 shows as chips (GAPS `guardrails_get/set`).
/// The few actions a Pilot that is not on Full access asks before once the person turns them on (B15); all off by
/// default. Full access never asks, and they are not shown while Pilots decide.
pub const GUARDRAILS: [(&str, &str); 5] = [
    ("Ask before sending messages", "mail"),
    ("Ask before spending money", "card"),
    ("Ask before deleting remote data", "alert-triangle"),
    ("Ask before publishing", "arrow-up-right"),
    ("Ask before installing", "download"),
];

/// The selects of 405/406 and their options (GAPS `runtime_settings_get/set`, permissions).
pub const SELECTS: [(&str, &[&str]); 7] = [
    ("permissions", &crate::pages::settings::data::PILOT_PERMISSION_NAMES),
    ("parallel", &["1", "2", "3", "4", "6", "8"]),
    ("mode", &["Auto", "Fast", "Careful"]),
    ("timeout", &["15 min", "30 min", "45 min", "1 hour", "2 hours"]),
    ("internet", &["Approved sites only", "Open", "Off"]),
    ("retry", &["Never", "Once", "Twice"]),
    ("docs-chat", &["All chats", "#site-launch", "#launch-film", "#release-notes", "#factory-rules", "Direct"]),
];
/// The extra docs sort select (403 "Recent").
pub const SORTS: [&str; 3] = ["Recent", "Name", "Chat"];

/// Usage's views: Tokens and Limits. No Cost view (cost is not relevant to the
/// person; was T3 Code's Cost | Tokens | Limits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageView {
    Tokens,
    Limits,
}

impl UsageView {
    pub const ALL: [UsageView; 2] = [UsageView::Tokens, UsageView::Limits];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|v| *v == self).unwrap_or(0)
    }
}

/// Everything the Home page remembers.
#[derive(Clone, Debug, PartialEq)]
pub struct HomeState {
    pub tab: Tab,
    pub range: Range,
    /// Read from the person's store (else the sample or nothing).
    pub real: bool,
    pub overview: Overview,
    pub waiting: Vec<WaitItem>,
    pub asked: Vec<Asked>,
    pub pilots: Vec<PilotStatus>,
    pub sandboxes: Vec<Sandbox>,
    pub docs: Vec<DocRow>,
    /// Spend per range, in `Range::ALL` order.
    pub series: Vec<Series>,
    pub by_model: Vec<ModelUsage>,
    /// 777: each attached account's plan window, read when the Usage view opens (in the background), never as it draws.
    pub plans: Vec<crate::pages::foundations::usage_corner::Entry>,
    /// The usage store was read (the Usage view reads it on first open).
    pub usage_loaded: bool,
    /// Every enabled account's limit windows (`Api::account_limits`), read with the plans when Usage opens.
    pub limits: Vec<limits::AccountLimits>,
    /// Usage's view: Cost, Tokens or Limits (usage-truth slice 9, T3 Code's three).
    pub usage_view: UsageView,
    /// Overview lists at most this many waiting items (401 shows 2).
    pub overview_waiting: usize,
    pub cap: Cap,
    /// The custom monthly limit in dollars (slider, `CAP_MIN` to `CAP_MAX`).
    pub custom_cap: f32,
    /// The stored limit is per day (set outside this page); it reads "a day".
    pub cap_day: bool,
    pub guardrails: [bool; 5],
    pub editing_guardrails: bool,
    pub advanced: bool,
    pub paused: bool,
    /// Selected option per entry of `SELECTS`, and the docs sort.
    pub picks: [usize; 7],
    pub sort: usize,
    /// The select menu that is open, by id.
    pub open_menu: Option<&'static str>,
    /// Shots: a docs row drawn hovered (403 draws the first row hovered).
    pub pinned_hover: Option<usize>,
}

impl Global for HomeState {}

impl Default for HomeState {
    fn default() -> Self {
        Self::from(sample())
    }
}

impl HomeState {
    /// Everything a source has, with the page's starting choices.
    pub fn from(src: &dyn data::HomeSource) -> Self {
        Self {
            tab: Tab::Overview,
            range: Range::Month,
            real: false,
            overview: src.overview(),
            waiting: src.waiting(),
            asked: src.asked(),
            pilots: src.pilots(),
            sandboxes: src.sandboxes(),
            docs: src.docs(),
            series: Range::ALL.iter().map(|r| src.series(*r)).collect(),
            by_model: src.by_model(),
            plans: src.plans(),
            usage_loaded: true,
            usage_view: UsageView::Tokens,
            limits: Vec::new(),
            overview_waiting: 2,
            cap: Cap::Off,
            custom_cap: 300.0,
            cap_day: false,
            guardrails: [false; 5],
            editing_guardrails: false,
            advanced: false,
            paused: false,
            picks: [0, 2, 0, 2, 0, 1, 0],
            sort: 0,
            open_menu: None,
            pinned_hover: None,
        }
    }

    /// Nothing connected: every list empty.
    pub fn empty() -> Self {
        Self::from(&data::Empty)
    }

    /// The spend for the range on screen.
    pub fn spend(&self) -> &Series {
        &self.series[self.range.index().min(self.series.len().saturating_sub(1))]
    }

    pub fn select(&mut self, tab: Tab) {
        self.tab = tab;
        self.open_menu = None;
    }

    /// Acts on a waiting item: it leaves the list and joins "Asked earlier" with the answer.
    /// Returns where the action leads when it opens something instead (Review, Open).
    pub fn act(&mut self, item: &str, action: &str) -> Option<Route> {
        let i = self.waiting.iter().position(|w| w.id == item)?;
        let answer = match action {
            "approve" => "Approved",
            "decline" => "Declined",
            "join" => "Joined",
            "merge" => "Merged",
            "send" => "Sent",
            "review" => return Some(Route::Factory),
            "open" => return Some(Route::Dm(self.waiting[i].pilot.name())),
            _ => return None,
        };
        let w = self.waiting.remove(i);
        self.asked.insert(0, Asked { pilot: w.pilot, title: w.title.to_string(), answer: answer.to_string(), body: w.body.map(|b| b.to_string()) });
        None
    }

    pub fn set_cap(&mut self, cap: Cap) {
        self.cap = cap;
    }

    /// The spend limit as the Overview stat's sub line says it.
    pub fn cap_text(&self) -> String {
        let per = if self.cap_day { "a day" } else { "a month" };
        match self.cap {
            Cap::Off => "No spend limit".into(),
            Cap::Preset => format!("Limit ${CAP_PRESET:.0} a month"),
            Cap::Custom => format!("Limit ${:.0} {per}", self.custom_cap),
        }
    }

    /// Home's Autonomy switch: on only while every Pilot's default is Full access.
    pub fn autonomy(&self) -> bool {
        self.value("permissions") == crate::pages::settings::data::FULL_ACCESS_WORD
    }

    /// Sets the switch on the one store it reads (`pilot_defaults.permission`): on is Full access, off is Ask
    /// first, never Read only. The guardrails are the person's own list and stay as they set them.
    pub fn set_autonomy(&mut self, on: bool) {
        if let Some(k) = SELECTS.iter().position(|(id, _)| *id == "permissions") {
            self.picks[k] = if on { 0 } else { crate::pages::settings::data::PILOT_PERMISSION_NAMES.iter().position(|n| *n == crate::pages::settings::data::ASK_FIRST_WORD).unwrap() };
        }
    }

    pub fn toggle_guardrail(&mut self, i: usize, on: bool) {
        if let Some(g) = self.guardrails.get_mut(i) {
            *g = on;
        }
    }

    pub fn pick(&mut self, menu: &str, i: usize) {
        if menu == "docs-sort" {
            self.sort = i.min(SORTS.len() - 1);
        } else if menu == "docs-chat" {
            // The person's chats are as many as their docs name; the page keeps the pick within them.
            self.picks[6] = i;
        } else if let Some(k) = SELECTS.iter().position(|(id, _)| *id == menu) {
            self.picks[k] = i.min(SELECTS[k].1.len() - 1);
        }
        self.open_menu = None;
    }

    pub fn value(&self, menu: &str) -> &'static str {
        if menu == "docs-sort" {
            return SORTS[self.sort];
        }
        SELECTS.iter().position(|(id, _)| *id == menu).map(|k| SELECTS[k].1.get(self.picks[k]).copied().unwrap_or(SELECTS[k].1[0])).unwrap_or("")
    }

    /// The scene a reference PNG shows.
    pub fn preset(p: Preset) -> Self {
        let mut s = Self::default();
        // Every Home PNG badges "Needs you 2" and 401 lists two; only 404 lists three.
        if p != Preset::Waiting {
            s.waiting.truncate(2);
        }
        match p {
            Preset::Overview => {}
            Preset::Usage => s.tab = Tab::Usage,
            Preset::UsageStress => {
                s.range = Range::Month;
                let (series, models) = data::stress_month();
                s.series[Range::Month.index()] = series;
                s.by_model = models;
            }
            Preset::UsageWeek | Preset::UsageQuarter => {
                s.tab = Tab::Usage;
                s.range = if p == Preset::UsageWeek { Range::Week } else { Range::Quarter };
            }
            Preset::UsageFree => {
                // W5: the person's data, a free plan, nothing spent yet: the chart at zero and the free note.
                s.tab = Tab::Usage;
                s.range = Range::Week;
                s.real = true;
                s.plans = Vec::new();
                s.by_model = Vec::new();
                s.series = (0..3).map(|_| Series { total_usd: 0.0, points: (0..7).map(|i| (gpui::SharedString::from(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][i]), 0.0)).collect(), highlight: Some(6), parts: Vec::new(), models: Vec::new() }).collect();
            }
            Preset::UsageLimits => {
                s.tab = Tab::Usage;
                s.usage_view = UsageView::Limits;
            }
            Preset::UsageKeychain => {
                // Antigravity signed in only in the keychain, which Nova reads after the person's press.
                s.tab = Tab::Usage;
                s.usage_view = UsageView::Limits;
                s.plans.push(crate::pages::foundations::usage_corner::Entry {
                    id: "default-antigravity".into(),
                    logo: "antigravity".into(),
                    provider: "Antigravity".into(),
                    name: "Antigravity".into(),
                    plan: "Google AI Pro".into(),
                    limit: None,
                    why: Some(nova_data::seq_usage::ProbeReason::NeedsKeychain),
                    ..Default::default()
                });
            }
            Preset::Docs => {
                s.tab = Tab::Docs;
                s.pinned_hover = Some(0);
            }
            Preset::DeviceQuestion => s.waiting.insert(0, device_question_row()),
            Preset::WorkspaceInvite => s.waiting.insert(0, workspace_invite_row()),
            // The person's store with nothing waiting and nothing running.
            Preset::Empty => {
                s = Self::empty();
                s.real = true;
            }
            Preset::Waiting | Preset::Control | Preset::ControlAdvanced => {}
        }
        s
    }
}

/// The reference scenes (401-406). Since 1048 Waiting, Control and the device question are Mission Control's Needs you.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Overview,
    Usage,
    /// 402w and 402q: Usage over 7 and 90 days (the 90-day chart shows up).
    UsageWeek,
    UsageQuarter,
    /// 621s: Settings > Usage at its largest numbers (however big the numbers get).
    UsageStress,
    UsageFree,
    /// 402l: Usage's Limits view, a card per window.
    UsageLimits,
    /// 402k: an Antigravity row whose sign-in is in the keychain, with the one button that reads it.
    UsageKeychain,
    Docs,
    Waiting,
    Control,
    ControlAdvanced,
    /// 636: a linked computer's question first in Needs you, above the sample's two rows.
    DeviceQuestion,
    /// A friend's workspace invite first on Home's Needs you, with Decline and Join.
    WorkspaceInvite,
    /// 401e: nothing waiting and nothing running, on the person's data (Mission Control's Needs you, empty).
    Empty,
}

/// Ana Ruiz's invite to her workspace Studio, as a member, waiting for this person's answer.
pub fn workspace_invite_row() -> WaitItem {
    let ask = crate::pages::settings::people::WsAsk { id: "w1".into(), from: "ana".into(), friend: "Ana Ruiz".into(), workspace: "Studio".into(), role: "member".into(), state: "pending".into() };
    real::ws_waits(&[ask]).remove(0)
}

/// The question a linked computer's run raises (seq-shell's `devices.rs` test), as the asker's row draws it, asked a
/// minute ago in the sample's chat by the sample's Pilot.
pub fn device_question_row() -> WaitItem {
    let q = nova_data::seq_shell::peers::devices::DeviceQuestion {
        chat_id: "dev-c2".into(),
        run: "r1".into(),
        id: "ap1".into(),
        label: "Use notepad.exe on Home PC?".into(),
        key: String::new(),
        name: "Home PC".into(),
        thread_id: None,
        since: 0,
    };
    let mut w = real::device_wait(&q, Some(data::MAIN_CHANNEL.into()), &[], 60_000);
    w.pilot = ui::Who::Pilot(nova_kit::icons::Mark::Scout);
    w
}

thread_local! {
    static PENDING: Cell<Option<Preset>> = const { Cell::new(None) };
}

/// A registry route: Home, with `p` applied the next time the page draws; Needs you and the old Control lead to
/// Mission Control's Needs you (1048).
pub fn scene(p: Preset) -> Route {
    let route = match p {
        Preset::UsageStress => Route::SettingsPage("usage".into()),
        // 401e: nothing waits, so the quiet page is Home itself, never a Needs you page with no Needs you on it.
        Preset::Overview | Preset::Empty | Preset::WorkspaceInvite | Preset::Usage | Preset::UsageWeek | Preset::UsageQuarter | Preset::UsageFree | Preset::UsageLimits | Preset::UsageKeychain | Preset::Docs => Route::Home,
        _ => crate::pages::factory::scene(crate::pages::factory::Preset::Needs),
    };
    // 636: the sidebar's count is the page's own Needs you list's, as in the running app (`real::waiting_count`).
    crate::fixtures::stage_home_count(HomeState::preset(p).waiting.len());
    PENDING.with(|c| c.set(Some(p)));
    route
}

/// Mission Control's Needs you (1048: the old Control, which "should just have the needs you in there"): what waits
/// on the person, what they answered, the running work and the controls.
pub fn needs(window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    let s = state(cx);
    waiting::body(&s, window, cx)
}

/// The state, created on first use: a pending scene preset, the person's store in the running app (kept live by
/// its events), else the sample.
pub fn state(cx: &mut App) -> HomeState {
    if let Some(p) = PENDING.with(|c| c.take()) {
        cx.set_global(HomeState::preset(p));
    }
    if !cx.has_global::<HomeState>() {
        let s = match backend::back(cx) {
            Some(b) => real::start(&b, cx),
            None => HomeState::default(),
        };
        cx.set_global(s);
    } else {
        backend::flush_if_dirty(backend::Area::Home, cx);
    }
    cx.global::<HomeState>().clone()
}

/// Changes the state and redraws.
pub fn update(window: &mut Window, cx: &mut App, f: impl FnOnce(&mut HomeState)) {
    f(cx.default_global::<HomeState>());
    window.refresh();
}

/// Changes a control setting: on the person's store it is written there and Home reads it back; the sample keeps it
/// in the page.
pub fn change(what: real::Setting, window: &mut Window, cx: &mut App, f: impl FnOnce(&mut HomeState)) {
    update(window, cx, f);
    let Some(b) = backend::back(cx) else { return };
    if !cx.global::<HomeState>().real {
        return;
    }
    let s = cx.global::<HomeState>().clone();
    if let Err(e) = real::save(&b, &s, what) {
        backend::fail(e, cx);
    }
    real::reload(cx);
    window.refresh();
}

/// Home's Autonomy switch turned `on`: it saves the default mode only.
pub fn set_autonomy(on: bool, window: &mut Window, cx: &mut App) {
    change(real::Setting::Pick("permissions"), window, cx, |s| s.set_autonomy(on));
}

/// Opens a view; the Usage view reads the usage store each time it opens.
pub fn open_tab(tab: Tab, window: &mut Window, cx: &mut App) {
    update(window, cx, |s| s.select(tab));
    if tab == Tab::Usage {
        chart::reopen(cx);
    }
    if tab == Tab::Usage && cx.global::<HomeState>().real {
        real::reload_usage(cx);
        window.refresh();
    }
}

/// The header switch's views: Home's three, then Memory (beside Home, Docs and Usage, one view is
/// Memory), which is a page of its own ([`nova_shell::sidebar::memory`]) that draws the same switch.
pub const VIEWS: [&str; 4] = ["Home", "Docs", "Usage", "Memory"];
/// Memory's place in [`VIEWS`].
pub const MEMORY_VIEW: usize = 3;

/// The header's view switch with view `selected` lit: Home, Docs and Usage open on Home, Memory opens its page. It
/// stands whole in the bar, clear of the window's controls: where the bar is too narrow for it (a small window, a wide
/// sidebar, Large text) its words sit closer, and where they still would not fit it is a menu naming the open view.
pub fn view_switch(selected: usize, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    fn pick(i: usize, window: &mut Window, cx: &mut App) {
        if i == MEMORY_VIEW {
            return ui::go(nova_shell::sidebar::memory(), window, cx);
        }
        open_tab(Tab::ALL[i], window, cx);
        ui::go(Route::Home, window, cx);
    }
    let w = match nova_kit::overlays::root_size().0 {
        w if w > 0. => w,
        _ => f32::from(window.viewport_size().width),
    };
    let room = nova_shell::header::custom_title_room(w, nova_shell::chrome::active(cx));
    // Its own padding, centred on the bar; else its words closer and the centring gap given up.
    let fit = [(nova_kit::controls::segmented::PICK_PAD, BAR_GAP), (TIGHT_PAD, 0.)].into_iter().find(|&(p, gap)| nova_kit::controls::segmented::view_width(&VIEWS, p, window) <= room - gap);
    let lead = fit.map_or(BAR_GAP, |(_, gap)| gap);
    let switch = match fit {
        Some((p, _)) => Segmented::view("home-view", VIEWS, selected).padding(p).on_change(pick).into_any_element(),
        None => {
            let menu = crate::pages::settings::ui::choice_of("home-view", VIEWS[selected], VIEWS.iter().map(|&v| v.into()).collect()).on_pick(|v, window, cx| {
                if let Some(i) = VIEWS.iter().position(|&x| *x == *v) {
                    pick(i, window, cx);
                }
            });
            div().debug_selector(|| "home-view-menu".into()).child(menu).into_any_element()
        }
    };
    // The switch says which view is open, so it stands in the bar's centre, where a page's name stands, and the bar
    // draws no name beside it (401 said "Home" twice). A page's own title takes the bar's left column, which ends one
    // gap short of the bar's right end: as far in on its left keeps the switch on the bar's centre.
    let switch = div().debug_selector(|| "home-view".into()).occlude().child(switch);
    div().w_full().pl(u(lead)).flex().justify_center().child(switch).into_any_element()
}

/// The padding either side of a view's word when the bar is too narrow for the switch's own.
const TIGHT_PAD: f32 = 8.;

pub fn page(window: &mut Window, cx: &mut App) -> Page {
    let s = state(cx);
    let body = match s.tab {
        Tab::Overview => start::body(window, cx),
        Tab::Docs => docs::body(&s, window, cx),
        Tab::Usage => usage::body(&s, window, cx),
    };
    Page { title: HeaderTitle::Custom(view_switch(s.tab.index(), window, cx)), right: None, body }
}

/// The gap between the top bar's columns (nova_shell::header).
const BAR_GAP: f32 = 12.;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acting_on_a_waiting_item_moves_it_to_asked_earlier() {
        let mut s = HomeState::default();
        assert_eq!(s.waiting.len(), 3);
        assert_eq!(s.act("post", "approve"), None);
        assert_eq!(s.waiting.len(), 2);
        assert_eq!(s.asked[0].title, "Publish the launch blog post");
        assert_eq!(s.asked[0].answer, "Approved");
        assert_eq!(s.act("ticket:105", "review"), Some(Route::Factory), "Review opens the ticket, the item stays");
        assert_eq!(s.waiting.len(), 2);
        assert_eq!(s.act("press", "open"), Some(Route::Dm("Scout".into())));
        assert_eq!(s.act("nope", "approve"), None);
    }

    #[test]
    fn picks_are_clamped_and_close_the_menu() {
        let mut s = HomeState::default();
        assert_eq!(s.value("permissions"), crate::pages::settings::data::FULL_ACCESS_WORD);
        assert_eq!(s.value("parallel"), "3");
        assert_eq!(s.value("timeout"), "45 min");
        assert_eq!(s.value("retry"), "Once");
        s.open_menu = Some("timeout");
        s.pick("timeout", 99);
        assert_eq!(s.value("timeout"), "2 hours");
        assert_eq!(s.open_menu, None);
        s.pick("docs-sort", 1);
        assert_eq!(s.value("docs-sort"), "Name");
    }

    #[test]
    fn the_spend_limit_reads_back_in_the_overview_stat_per_month() {
        let mut s = HomeState::default();
        assert_eq!(s.cap_text(), "No spend limit");
        s.set_cap(Cap::Preset);
        assert_eq!(s.cap_text(), "Limit $500 a month");
        s.set_cap(Cap::Custom);
        s.custom_cap = 750.0;
        assert_eq!(s.cap_text(), "Limit $750 a month");
    }

    #[test]
    fn permission_words_are_the_shared_three() {
        assert_eq!(SELECTS[0].1, crate::pages::settings::data::PILOT_PERMISSION_NAMES.as_slice());
    }

    #[test]
    fn presets_match_the_reference_scenes() {
        assert_eq!(HomeState::preset(Preset::Overview).waiting.len(), 2, "401 lists two");
        assert_eq!(HomeState::preset(Preset::Waiting).waiting.len(), 3, "404 lists three");
        assert_eq!(HomeState::preset(Preset::Docs).pinned_hover, Some(0));
    }

    /// Mission Control's Needs you with nothing waiting and nothing running keeps the populated page's column and top
    /// (404): the same 880 wide column at the same x, the first card `TOP` under the header. Contract change (minimal
    /// friction; was: Needs you and Running each kept a card with one "Nothing
    /// ..." line): an empty section is not drawn, so the Controls are the column's first card.
    #[gpui::test]
    fn the_empty_home_has_the_populated_homes_column_and_top(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let measure = |p: Preset, cx: &mut gpui::TestAppContext| {
            let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(needs_page(p), nova_shell::Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
            vcx.run_until_parked();
            let col = vcx.debug_bounds("home-page-column").expect("the column");
            let controls = vcx.debug_bounds("control-controls").expect("the controls");
            let sections = (vcx.debug_bounds("card-head-icon-Needs you").is_some(), vcx.debug_bounds("control-running").is_some());
            (col, controls, sections)
        };
        let (full, _, shown) = measure(Preset::Waiting, cx);
        assert_eq!(shown, (true, true), "control: the populated page draws Needs you and Running");
        let (col, controls, shown) = measure(Preset::Empty, cx);
        assert_eq!(shown, (false, false), "an empty Needs you or Running is not drawn");
        assert_eq!((col.left(), col.right()), (full.left(), full.right()), "the populated column's x and width");
        assert_eq!(col.top(), full.top(), "the same top");
        assert!((f32::from(col.right() - col.left()) - COLUMN).abs() <= 0.5, "{col:?}");
        let header = nova_kit::units::HEADER_H + 1.0;
        let first_gap = f32::from(col.top()) - header;
        assert!((0.0..=TOP + 0.5).contains(&first_gap), "the empty block starts {first_gap} under the header, within {TOP}");
        assert_eq!(controls.top(), col.top(), "the Controls are the first card");
    }

    /// ui-r4 #16: an empty Needs you or Running has no "0" count; a full one keeps its count. Contract change (minimal
    /// friction; was: the empty sections kept their heads over a "Nothing ..."
    /// line): an empty section has no head, no count and no line.
    #[gpui::test]
    fn an_empty_section_has_no_zero_count(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        for (p, shown) in [(Preset::Waiting, true), (Preset::Empty, false)] {
            let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(needs_page(p), nova_shell::Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
            vcx.run_until_parked();
            assert_eq!(vcx.debug_bounds("home-waiting-count").is_some(), shown, "{p:?}: Needs you's count");
            assert_eq!(vcx.debug_bounds("home-running-count").is_some(), shown, "{p:?}: Running's count");
            assert_eq!(vcx.debug_bounds("control-running").is_some(), shown, "{p:?}: Running's card");
        }
    }

    /// Mission Control's Needs you on preset `p`'s Home state (a preset that is Home's own still stages its lists).
    fn needs_page(p: Preset) -> Route {
        let route = crate::pages::factory::scene(crate::pages::factory::Preset::Needs);
        let _ = scene(p);
        route
    }

    /// WCAG contrast of `fg` on `bg` (both opaque).
    fn contrast(fg: gpui::Hsla, bg: gpui::Hsla) -> f32 {
        let lum = |c: gpui::Hsla| {
            let r = c.to_rgb();
            let ch = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * ch(r.r) + 0.7152 * ch(r.g) + 0.0722 * ch(r.b)
        };
        let (a, b) = (lum(fg), lum(bg));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Council (Nov 6, colour 6.8 on light Home): "light gray metadata, status labels and borders often lack visual
    /// strength". Home's meaningful metadata is one grey step up (text-2), at least 3:1 on the page in both themes,
    /// and no Home file draws a META label in text-3 any more.
    #[test]
    fn home_metadata_reads_at_three_to_one_in_both_themes() {
        // The instrument: the old light text-3 (#9a9aa0, the council's complaint; 1030 raised text-3 to AA) is under
        // 3:1, text-1 far over.
        let light = nova_kit::Theme::light();
        let old_text3: gpui::Hsla = gpui::rgb(0x9a9aa0).into();
        assert!(contrast(old_text3, light.bg) < 3.0 && contrast(light.text1, light.bg) > 10.0);
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            let r = contrast(ui::meta_ink(&t), t.bg);
            assert!(r >= 3.0, "{:?}: metadata at {r:.2}:1", t.mode);
            assert!(contrast(t.hairline.opacity(1.0), t.bg) > 1.0, "the hairline is drawn");
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/pages/home");
        for f in ["waiting.rs", "control.rs"] {
            let s = std::fs::read_to_string(dir.join(f)).unwrap();
            assert!(!s.contains("Role::META, t.text3"), "{f}: a META label in text-3");
        }
        // Usage keeps its column heads quiet; its counts and period read in text-2.
        let usage = std::fs::read_to_string(dir.join("usage.rs")).unwrap();
        assert!(!usage.contains("12., t.text3)") && !usage.contains("label(period, Role::META, t.text3)"), "usage.rs: counts in text-3");
    }

    /// A text system that keeps every line the window lays out, measured by the one it wraps: the test's no-op one where
    /// only the words matter, the Mac's with the app's own face where widths do.
    struct Lines(std::sync::Arc<dyn gpui::PlatformTextSystem>, std::sync::Mutex<Vec<String>>);

    impl Lines {
        fn over(inner: std::sync::Arc<dyn gpui::PlatformTextSystem>) -> std::sync::Arc<Self> {
            std::sync::Arc::new(Self(inner, Default::default()))
        }
        fn clear(&self) {
            self.1.lock().unwrap().clear();
        }
        fn all(&self) -> std::collections::BTreeSet<String> {
            self.1.lock().unwrap().iter().cloned().collect()
        }
    }

    impl gpui::PlatformTextSystem for Lines {
        fn add_fonts(&self, fonts: Vec<std::borrow::Cow<'static, [u8]>>) -> gpui::Result<()> {
            self.0.add_fonts(fonts)
        }
        fn all_font_names(&self) -> Vec<String> {
            self.0.all_font_names()
        }
        fn font_id(&self, descriptor: &gpui::Font) -> gpui::Result<gpui::FontId> {
            self.0.font_id(descriptor)
        }
        fn prewarm_fonts(&self, font_ids: &[gpui::FontId]) {
            self.0.prewarm_fonts(font_ids)
        }
        fn font_metrics(&self, font_id: gpui::FontId) -> gpui::FontMetrics {
            self.0.font_metrics(font_id)
        }
        fn typographic_bounds(&self, font_id: gpui::FontId, glyph_id: gpui::GlyphId) -> gpui::Result<gpui::Bounds<f32>> {
            self.0.typographic_bounds(font_id, glyph_id)
        }
        fn advance(&self, font_id: gpui::FontId, glyph_id: gpui::GlyphId) -> gpui::Result<gpui::Size<f32>> {
            self.0.advance(font_id, glyph_id)
        }
        fn glyph_for_char(&self, font_id: gpui::FontId, ch: char) -> Option<gpui::GlyphId> {
            self.0.glyph_for_char(font_id, ch)
        }
        fn glyph_raster_bounds(&self, params: &gpui::RenderGlyphParams) -> gpui::Result<gpui::Bounds<gpui::DevicePixels>> {
            self.0.glyph_raster_bounds(params)
        }
        fn rasterize_glyph(&self, params: &gpui::RenderGlyphParams, raster_bounds: gpui::Bounds<gpui::DevicePixels>) -> gpui::Result<(gpui::Size<gpui::DevicePixels>, Vec<u8>)> {
            self.0.rasterize_glyph(params, raster_bounds)
        }
        fn layout_line(&self, text: &str, font_size: gpui::Pixels, runs: &[gpui::FontRun]) -> gpui::LineLayout {
            self.1.lock().unwrap().push(text.to_string());
            self.0.layout_line(text, font_size, runs)
        }
        fn recommended_rendering_mode(&self, font_id: gpui::FontId, font_size: gpui::Pixels) -> gpui::TextRenderingMode {
            self.0.recommended_rendering_mode(font_id, font_size)
        }
        fn glyph_dilation_for_color(&self, color: gpui::Hsla) -> u8 {
            self.0.glyph_dilation_for_color(color)
        }
    }

    /// Home's own source with its test modules cut (a test file of its own is left out): what the page builds.
    fn home_source() -> Vec<(String, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/pages/home");
        let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), p))
            .filter(|(name, _)| name.ends_with(".rs") && !name.contains("tests"))
            .map(|(name, p)| {
                let src = std::fs::read_to_string(&p).unwrap();
                let lines: Vec<&str> = src.lines().collect();
                let end = lines.windows(2).position(|w| w[0].trim() == "#[cfg(test)]" && w[1].trim_start().starts_with("mod ") && w[1].trim_end().ends_with('{')).unwrap_or(lines.len());
                (name, lines[..end].join("\n"))
            })
            .collect();
        out.sort();
        out
    }

    /// Every card head `src` builds (`home_head(title, glyph, ..)`, its definition skipped): the title and the glyph
    /// argument as written.
    fn heads(src: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(i) = src[at..].find("home_head(") {
            let start = at + i;
            at = start + "home_head(".len();
            if src[..start].ends_with("fn ") {
                continue;
            }
            let (mut depth, mut args, mut cur) = (0, Vec::new(), String::new());
            for c in src[at..].chars() {
                match c {
                    '(' => depth += 1,
                    ')' if depth == 0 => break,
                    ')' => depth -= 1,
                    ',' if depth == 0 => {
                        args.push(std::mem::take(&mut cur).trim().to_string());
                        continue;
                    }
                    _ => {}
                }
                cur.push(c);
            }
            args.push(cur.trim().to_string());
            out.push((args[0].trim_matches('"').to_string(), args.get(1).cloned().unwrap_or_default()));
        }
        out
    }

    /// The heads that break BRAND 14: an icon on a head other than Needs you, or Needs you without its glyph.
    fn iconed(heads: &[(String, String)]) -> Vec<String> {
        let ok = |title: &str, glyph: &str| if title == "Needs you" { glyph == "Some(NEEDS_GLYPH)" } else { glyph == "None" };
        heads.iter().filter(|(t, g)| !ok(t, g)).map(|(t, g)| format!("{t}: {g}")).collect()
    }

    /// BRAND 14: "NEVER put an icon on any other mark, a heading, or a button whose word is clear", and `alert-circle`
    /// is the mark that waits for a person. Every card head Home builds is plain text but Needs you's, which wears it
    /// (the approval card's own glyph). The heads are read from Home's source, never listed here; a planted head with a
    /// play icon is caught; the drawn pages show the glyph on Needs you and no icon on any other head.
    #[gpui::test]
    fn no_home_head_draws_an_icon_but_needs_you(cx: &mut gpui::TestAppContext) {
        let planted = heads("let c = card(cx).child(home_head(\"Running\", Some(\"play\"), count, cx));\npub fn home_head(title: T, glyph: G) {}\nlet n = super::ui::home_head(\"Needs you\", Some(NEEDS_GLYPH), Some(right), cx);");
        assert_eq!(planted.len(), 2, "control: two calls read, the definition skipped: {planted:?}");
        assert_eq!(iconed(&planted), ["Running: Some(\"play\")"], "control: the planted play icon is caught");
        assert_eq!(super::ui::NEEDS_GLYPH, crate::chat::items::APPROVAL_GLYPH, "Needs you wears the approval card's glyph");
        let all: Vec<(String, String)> = home_source().iter().flat_map(|(_, s)| heads(s)).collect();
        assert!(all.iter().filter(|h| h.0 == "Needs you").count() >= 2 && all.len() >= 6, "the scan finds Home's heads: {all:?}");
        assert!(iconed(&all).is_empty(), "a Home head with an icon: {:?}", iconed(&all));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        for p in [Preset::Overview, Preset::Waiting] {
            let _ = scene(p);
            let route = if p == Preset::Overview { Route::Home } else { scene(p) };
            let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(2000.)));
            vcx.run_until_parked();
            vcx.update(|w, cx| update(w, cx, |s| s.advanced = true));
            vcx.run_until_parked();
            assert!(vcx.debug_bounds("card-head-icon-Needs you").is_some(), "{p:?}: the hand on Needs you");
            for (title, _) in all.iter().filter(|h| h.0 != "Needs you") {
                let sel: &'static str = Box::leak(format!("card-head-icon-{title}").into_boxed_str());
                assert!(vcx.debug_bounds(sel).is_none(), "{p:?}: {title}'s head draws an icon");
            }
            vcx.update(|w, _| w.remove_window());
        }
    }

    /// Approvals read Approve, then Decline (DECISIONS, Approvals: "`Approve`, `Always allow`, `Decline` in that
    /// order"; the transcript's approval card): every decision row Home draws for a waiting ask puts its main action
    /// first and Later last, though the store hands the no first (core's Deny then Allow, the sample's Decline then
    /// Approve). The asks are the presets' own; the rows are the deck, the card a decision swipes off, and the detail
    /// sheet.
    #[gpui::test]
    fn every_decision_row_on_home_puts_the_main_action_first(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let mut asks: Vec<WaitItem> = Vec::new();
        for p in [Preset::Waiting, Preset::DeviceQuestion] {
            for w in HomeState::preset(p).waiting {
                if w.actions.len() >= 2 && !asks.iter().any(|a| a.id == w.id) {
                    asks.push(w);
                }
            }
        }
        assert!(asks.iter().filter(|w| !w.actions[0].primary).count() >= 2, "control: the store hands the no first: {asks:?}");
        let left = |vcx: &mut gpui::VisualTestContext, sel: String| vcx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn")).left();
        let frame = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        };
        let t0 = std::time::Instant::now();
        for w in &asks {
            nova_kit::motion::set_virtual_now(Some(t0));
            let _ = scene(Preset::Waiting);
            let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Home, nova_shell::Chrome::Mac));
            vcx.update(|_, cx| cx.set_reduce_motion(false));
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1100.)));
            let ask = w.clone();
            vcx.update(|win, cx| update(win, cx, |s| {
                s.waiting.retain(|x| x.id != ask.id);
                s.waiting.insert(0, ask.clone());
            }));
            frame(vcx);
            let main = w.actions.iter().find(|a| a.primary).expect("a main action");
            let rest: Vec<&data::WaitAction> = w.actions.iter().filter(|a| !a.primary).collect();
            let row = |vcx: &mut gpui::VisualTestContext, name: &dyn Fn(&str) -> String, last: Option<String>| {
                let first = left(vcx, name(&main.id));
                let mut prev = first;
                for a in &rest {
                    let x = left(vcx, name(&a.id));
                    assert!(x > prev, "{}: {} first, then {} ({})", w.id, main.label, a.label, name(&a.id));
                    prev = x;
                }
                if let Some(l) = last {
                    assert!(left(vcx, l.clone()) > prev, "{}: {l} last", w.id);
                }
            };
            row(vcx, &|id| format!("deck-{id}"), Some("home-deck-later".into()));
            if !w.id.starts_with("device:") {
                // The decided card swipes off whole, its row as it stood.
                let main_sel: &'static str = Box::leak(format!("deck-{}", main.id).into_boxed_str());
                let at = vcx.debug_bounds(main_sel).expect("the main action").center();
                vcx.simulate_click(at, gpui::Modifiers::none());
                frame(vcx);
                row(vcx, &|id| format!("home-deck-gone-0-{id}"), Some("home-deck-gone-0-later".into()));
            }
            let sheet = w.clone();
            vcx.update(|win, cx| super::waiting::detail(sheet.clone(), win, cx));
            frame(vcx);
            row(vcx, &|id| format!("wait-detail-{id}"), Some("wait-detail-close".into()));
            // The sheet is the app's overlay layer's: shut it, or it stays over the next window's page.
            vcx.update(|w, cx| {
                nova_kit::overlays::close_all(w, cx);
                w.remove_window();
            });
        }
        nova_kit::motion::set_virtual_now(None);
    }

    /// Empty-state filler: a line that only says a list is empty ("No docs yet", "Nothing running").
    fn filler(line: &str) -> bool {
        let s = line.trim();
        (s.starts_with("No ") && s.ends_with(" yet")) || s.starts_with("Nothing ")
    }

    /// The string literals of `src`, its comments skipped.
    fn literals(src: &str) -> Vec<String> {
        let mut out = Vec::new();
        for line in src.lines() {
            let (mut inside, mut esc, mut cur, mut prev) = (false, false, String::new(), ' ');
            let chars: Vec<char> = line.chars().collect();
            for (i, &c) in chars.iter().enumerate() {
                if inside {
                    match c {
                        _ if esc => {
                            esc = false;
                            cur.push(c);
                        }
                        '\\' => esc = true,
                        '"' => {
                            inside = false;
                            out.push(std::mem::take(&mut cur));
                        }
                        _ => cur.push(c),
                    }
                } else if c == '/' && prev == '/' {
                    break;
                } else if c == '"' && !(prev == '\'' && chars.get(i + 1) == Some(&'\'')) {
                    inside = true;
                }
                prev = c;
            }
        }
        out
    }

    /// The empty-states sheet (005) draws Home's empty Docs and Needs you as Home does: nothing there, no line saying
    /// the list is empty (the filler check's planted control is in the test below).
    #[test]
    fn the_empty_states_sheet_draws_homes_empty_lists_as_home_does() {
        let spec = include_str!("../foundations/spec.rs");
        assert!(spec.contains("\"empty/docs\"") && spec.contains("\"empty/waiting\""), "control: the sheet has Home's two tiles");
        let found: Vec<String> = literals(spec).into_iter().filter(|l| filler(l)).collect();
        assert!(found.is_empty(), "filler on the empty-states sheet: {found:?}");
    }

    /// Minimal text, minimal friction: Home never names an empty list. An empty section is not drawn; an empty
    /// page draws what it can
    /// still do and nothing else. Home's source holds no filler line (read from it, a planted one caught, search's
    /// "No docs match" and Pilots decide's line kept), and no Home view drawn on nothing lays one out.
    #[test]
    fn no_home_section_draws_an_empty_state_line() {
        let planted = literals("let a = label(\"Nothing running\", ROW, t.text3); // \"No docs yet\" in a comment\nlet b = if q { \"No docs match\" } else { x.contains('\"') };");
        assert_eq!(planted.iter().filter(|l| filler(l)).collect::<Vec<_>>(), ["Nothing running"], "control: {planted:?}");
        assert!(!filler(super::docs::NO_MATCH) && !filler(super::waiting::PILOTS_DECIDE_EMPTY), "search feedback and Pilots decide's line are not filler");
        let source = home_source();
        assert!(source.iter().any(|(_, s)| s.contains("fn waiting_card")), "control: the scan reads waiting.rs");
        let found: Vec<String> = source.iter().flat_map(|(f, s)| literals(s).into_iter().filter(|l| filler(l)).map(move |l| format!("{f}: {l}"))).collect();
        assert!(found.is_empty(), "filler in Home's source: {found:?}");

        let rec = Lines::over(std::sync::Arc::new(gpui::NoopTextSystem));
        let mut app = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, rec.clone());
        app.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let draw = |route: Route, tweak: &dyn Fn(&mut HomeState), app: &mut gpui::TestAppContext| {
            rec.clear();
            let (_nova, vcx) = app.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
            vcx.run_until_parked();
            vcx.update(|w, cx| update(w, cx, tweak));
            vcx.run_until_parked();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            let mut shown = |s: &str| vcx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).is_some();
            let sections = (shown("card-head-icon-Needs you"), shown("control-running"), shown("control-controls"));
            let lines = rec.all();
            vcx.update(|w, _| w.remove_window());
            (lines, sections)
        };
        let (shell, _) = draw(Route::NewThread, &|_| {}, &mut app);
        // Mission Control's Needs you on the person's empty store: no Needs you, no Running, the controls stay.
        let (lines, (needs, running, controls)) = draw(needs_page(Preset::Empty), &|_| {}, &mut app);
        assert!(!needs && !running && controls, "nothing waits or runs: only the controls (needs {needs}, running {running}, controls {controls})");
        let mut drawn: Vec<String> = lines.difference(&shell).cloned().collect();
        // Home's every view on nothing, on the sample and on the person's store.
        for tab in Tab::ALL {
            for real in [false, true] {
                let _ = scene(Preset::Empty);
                let (lines, _) = draw(Route::Home, &move |s| {
                    s.tab = tab;
                    s.real = real;
                }, &mut app);
                drawn.extend(lines.difference(&shell).cloned());
            }
        }
        assert!(drawn.iter().any(|l| l == "Controls"), "control: the recorder reads Home's lines: {drawn:?}");
        let said: Vec<&String> = drawn.iter().filter(|l| filler(l)).collect();
        assert!(said.is_empty(), "Home names an empty list: {said:?}");
    }

    /// No truncated labels ("Never truncate a label with '...'", DECISIONS, Copy). In the 720 window no Home scene
    /// cuts a line of its own: every scene the registries name home-*, drawn at 720, lays out no line with an ellipsis
    /// that the shell around it (the sidebar, drawn on a page that is not Home's) does not also lay out. Controls: the
    /// shell's own cut lines are seen, and a Pilot's long step in Running is caught.
    #[cfg(target_os = "macos")]
    #[test]
    fn no_home_label_is_cut_at_720() {
        // The Mac's text system and the app's own face, so the words measure as they draw (the test text system gives
        // every letter the same width, a fifth wider than Inter's).
        let rec = Lines::over(std::sync::Arc::new(gpui_apple::AppleTextSystem::new()));
        let mut app = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, rec.clone());
        app.update(|cx| {
            nova_kit::typeface::register(cx);
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let w = nova_kit::units::WINDOW_MIN_W;
        let cut = |route: Route, h: f32, tweak: &dyn Fn(&mut HomeState), app: &mut gpui::TestAppContext| {
            rec.clear();
            let (_nova, vcx) = app.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
            vcx.run_until_parked();
            vcx.update(|w, cx| update(w, cx, tweak));
            for _ in 0..2 {
                vcx.run_until_parked();
                vcx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                });
            }
            let lines: std::collections::BTreeSet<String> = rec.all().into_iter().filter(|l| l.contains('\u{2026}')).collect();
            vcx.update(|w, _| w.remove_window());
            lines
        };
        let shell = cut(Route::NewThread, 864., &|_| {}, &mut app);
        assert!(!shell.is_empty(), "control: the recorder sees the shell's cut lines");
        let scenes: Vec<&crate::registry::Scene> = crate::registry::SCENES.iter().chain(crate::pages::foundations::stages::STAGES).filter(|s| s.name.starts_with("home-")).collect();
        assert!(scenes.len() >= 10 && scenes.iter().any(|s| s.id == "i-home-needs-720"), "the Home scenes: {}", scenes.len());
        let mut found = Vec::new();
        for s in &scenes {
            let own: Vec<String> = cut((s.route)(), s.height, &|_| {}, &mut app).difference(&shell).cloned().collect();
            if !own.is_empty() {
                found.push(format!("{}: {own:?}", s.id));
            }
        }
        assert!(found.is_empty(), "Home lines cut at {w}: {found:#?}");
        let long = "Building the signup form, the pricing page and the launch notes";
        let own: Vec<String> = cut(scene(Preset::Waiting), 864., &|s| s.pilots[0].task = Some(long.into()), &mut app).difference(&shell).cloned().collect();
        assert!(own.iter().any(|l| long.starts_with(l.trim_end_matches('\u{2026}'))), "control: a step too long for its row is caught: {own:?}");
    }

    /// 401: the bar said "Home" twice, a centred name pill and the switch with Home
    /// chosen. The switch says where you are, so it stands in the bar's centre, where a page's name stands, and no Home
    /// view draws a name too. The views are `Tab::ALL`; where a name stands is read off a page that keeps its pill.
    #[gpui::test]
    fn no_home_view_draws_its_name_twice_in_the_bar(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        fn open(route: Route, cx: &mut gpui::TestAppContext) -> &mut gpui::VisualTestContext {
            let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
            vcx.run_until_parked();
            vcx
        }
        let vcx = open(Route::Tokens, cx);
        let named = vcx.debug_bounds("header-name-pill").expect("control: a page with a name draws its pill");
        vcx.update(|w, _| w.remove_window());
        let vcx = open(Route::Home, cx);
        for tab in Tab::ALL {
            vcx.update(|w, cx| update(w, cx, |s| s.select(tab)));
            vcx.run_until_parked();
            let seg: &'static str = Box::leak(format!("home-view-seg{}", tab.index()).into_boxed_str());
            assert!(vcx.debug_bounds(seg).is_some(), "{tab:?}: control, the switch draws its view");
            assert!(vcx.debug_bounds("header-name-pill").is_none(), "{tab:?}: the bar names the view twice, a name pill and the switch");
            let switch = vcx.debug_bounds("home-view").expect("the switch");
            assert!(f32::from(switch.bottom()) <= nova_kit::units::HEADER_H + 1., "{tab:?}: the switch is in the bar: {switch:?}");
            let off = f32::from(switch.center().x - named.center().x).abs();
            assert!(off <= 4., "{tab:?}: the switch stands where a name stands, {off} off: {switch:?} vs {named:?}");
        }
        vcx.update(|w, _| w.remove_window());
    }

    /// The name a page's top bar draws, if it draws one (a name pill or a room's name).
    fn bar_name(title: &HeaderTitle) -> Option<String> {
        match title {
            HeaderTitle::Plain(s) => Some(s.to_string()),
            HeaderTitle::Room { name, .. } => Some(name.to_string()),
            _ => None,
        }
    }

    /// Reads the name `route`'s page puts in the top bar, as Nova builds the page when it draws.
    struct BarName(Route, std::rc::Rc<std::cell::RefCell<Option<Option<String>>>>);

    impl gpui::Render for BarName {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let page = crate::pages::page(&self.0, crate::SceneFlags { link_card: false }, window, cx);
            *self.1.borrow_mut() = Some(bar_name(&page.title));
            div()
        }
    }

    /// 401e: with its empty sections hidden, the quiet page still said "Needs you" in its
    /// top bar over Controls alone. No Home view's bar names a Home section the page does not draw. The views are
    /// every scene the registries name home-* (405e is Mission Control's Needs you with nothing waiting); the sections
    /// are the card heads Home's source builds. Controls: the reads see Mission Control's Needs you with rows by its
    /// bar's name and its head, and a bar naming a head the page leaves out is caught.
    #[gpui::test]
    fn no_home_view_names_a_section_it_hides_in_the_bar(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let sections: std::collections::BTreeSet<String> = home_source().iter().flat_map(|(_, s)| heads(s)).map(|h| h.0).collect();
        assert!(sections.contains("Needs you") && sections.contains("Controls"), "the scan finds Home's sections: {sections:?}");
        // What the bar names and the section heads the page draws, for `route` staged by `stage`.
        let read = |route: Route, stage: &dyn Fn() -> Route, cx: &mut gpui::TestAppContext| -> (Option<String>, Vec<String>) {
            let _ = stage();
            let nova_route = route.clone();
            let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(nova_route, nova_shell::Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
            vcx.run_until_parked();
            let drawn: Vec<String> = vcx.debug_selectors().into_iter().filter_map(|(n, _)| n.strip_prefix("home-head-").map(str::to_string)).collect();
            vcx.update(|w, _| w.remove_window());
            let out = std::rc::Rc::new(std::cell::RefCell::new(None));
            let read = out.clone();
            let (_v, bar) = cx.add_window_view(move |_, _| BarName(route, read));
            bar.run_until_parked();
            bar.update(|w, _| w.remove_window());
            let name = out.borrow().clone().expect("the page was built");
            (name, drawn)
        };
        let hidden = |name: Option<String>, drawn: &[String]| name.filter(|n| sections.contains(n) && !drawn.contains(n));
        let (name, drawn) = read(Route::Factory, &|| needs_page(Preset::Waiting), cx);
        assert_eq!(name.as_deref(), Some("Needs you"), "control: the bar's name is read");
        assert!(drawn.iter().any(|h| h == "Needs you"), "control: the page's heads are read: {drawn:?}");
        assert_eq!(hidden(name.clone(), &drawn), None, "control: a section the page draws passes");
        let left_out: Vec<String> = drawn.into_iter().filter(|h| h != "Needs you").collect();
        assert_eq!(hidden(name, &left_out), Some("Needs you".to_string()), "control: a bar naming a section the page leaves out is caught");
        let hides = |route: Route, stage: &dyn Fn() -> Route, cx: &mut gpui::TestAppContext| {
            let (name, drawn) = read(route, stage, cx);
            hidden(name, &drawn)
        };
        let scenes: Vec<&crate::registry::Scene> = crate::registry::SCENES.iter().chain(crate::pages::foundations::stages::STAGES).filter(|s| s.name.starts_with("home-")).collect();
        assert!(scenes.len() >= 10 && ["401e", "405e"].iter().all(|id| scenes.iter().any(|s| s.id == *id)), "the home scenes: {}", scenes.len());
        let mut found = Vec::new();
        for s in scenes {
            let route = (s.route)();
            if let Some(n) = hides(route, &s.route, cx) {
                found.push(format!("{} ({}): the bar says {n:?}", s.id, s.name));
            }
        }
        assert!(found.is_empty(), "a Home view's bar names a section it hides: {found:?}");
    }
}
