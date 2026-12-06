//! A coding thread's run card: a floating control plane for coding thread runs, observability first, with its servers
//! run natively instead of by clicking, kept simple and easy to put away. Where the run is (the computer, its scripts),
//! what it ships (pull requests, the repository on its branch with its commits, other repositories), what it started
//! (servers, the threads under it) and what it has left (context, and the plan's windows on pace bars). After T3 Code's
//! thread details card (MIT, T3 Tools Inc.: ThreadDetailsPanel.tsx, threadDetailsPanelStyles.ts, ThreadDetailsUsage.tsx):
//! rows 32 high, sections apart by air with no rules. Little friction, easy on the eyes, never too much at once: the
//! page's ground with a hairline and no shadow (a large shadow read heavy), regular weight, one size for rows, 14 glyphs, and by default only the computer, the scripts on
//! one line, the repository on its branch, the open pull requests, the servers, the threads running and the usage; the
//! commits, the other repositories and the finished threads wait behind a press.
//! - Floating card, the default: the thread's side panel floats at its right, one plain row per item of the card
//!   ([`super::side_list`]), and its Context row opens the card over the chat; its minimise puts it back. The header's
//!   panel toggle minimises the panel to a column of icons, remembered.
//! - Under the chat box (Settings, Appearance): one line under the box; a press opens the card over it.
//!
//! Only a coding thread draws either: a Pilot chat and a channel stay as they are.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Div, Entity, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::composer::{context_tone, ContextUse};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix, turn_mix};
use nova_kit::icons::Mark;
use nova_kit::overlays::Tooltip;
use nova_kit::typeface::{figures, text_width, SEP};
use nova_kit::units::{hair, sp_1, sp_2, sp_3, sp_4, sp_5, sp_6, sp_8, sp_12, sp_14};
use nova_kit::{icon, label, u, ActiveTheme, Role, Theme};
use nova_shell::{Route, SessionStatus};

use crate::pages::foundations::settings;
use crate::pages::home::limits::LimitWindow;

use super::view::ThreadView;

/// The card's width (it read a little wide): 240, a long title ending
/// in an ellipsis inside it.
pub const CARD_W: f32 = 240.;
/// The card's distance from the top bar, the window's right edge and its floor.
pub const CARD_INSET: f32 = sp_6;
/// The least air between the chat's column and the card: its inset from the window's edge, so a 1200 window keeps
/// the 880 coding column beside it.
pub const CARD_GAP: f32 = CARD_INSET;
/// The card's corners: Details' groups'.
const CARD_R: f32 = super::details::GROUP_RADIUS;
/// The card's inner inset (T3's `px-1`, tighter), a step more over and under to use the
/// vertical length a bit more.
const CARD_PAD: f32 = sp_2;
const CARD_PAD_Y: f32 = sp_4;
/// The air between the parts of the block on top (the computer, its scripts, the repository), and the clear air above
/// Servers, Lineage and Usage, where T3 drew a rule (space, not a rule, sets those sections
/// and the block on top apart).
const SECTION_GAP: f32 = sp_4;
const BLOCK_GAP: f32 = sp_8;
/// The soft fade where the card's list is cut.
const FADE_H: f32 = sp_8;
/// A row: shadcn's small menu button (`h-7`), a step under T3 Code's `h-8` (r6: tighter).
pub const ROW_H: f32 = sp_14;
/// A row's inset and the room between its glyph, words and figures (T3's `px-1.5 gap-1.5`).
const ROW_X: f32 = sp_3;
const ROW_GAP: f32 = sp_3;
/// A row's hover wash rounds like T3's `rounded-lg`.
const ROW_R: f32 = sp_4;
/// Every lead glyph, small, and the small marks at a row's end.
const ICON: f32 = 14.;
const SMALL: f32 = 12.;
/// A section's folding label.
const HEAD_H: f32 = sp_14;
/// A commit under the branch, on shadcn's sub list rule.
const SUB_H: f32 = sp_14;
const SUB_INSET: f32 = sp_8;
/// A meter: its row, the figure's column, and the pace tick standing a step over and under the bar.
const METER_H: f32 = sp_14;
pub(super) const METER_VALUE_W: f32 = 36.;
const TICK_W: f32 = sp_1;
const TICK_H: f32 = sp_5;
/// How many commits and running threads show before "Show N more" (T3 Code's three).
pub const SHOWN: usize = 3;
/// How many pull requests show, the open ones first.
pub const PRS_SHOWN: usize = 2;
/// A script's run button, on one line under the head.
const CHIP_H: f32 = sp_12;
/// The strip at the edge where the side panel's rows have no room: shadcn's icon sidebar (`SIDEBAR_WIDTH_ICON`, 3rem).
pub const RAIL_W: f32 = 48.;
/// The line under the box: its height, its distance under the box and over the floor, and its items' gaps.
pub const LINE_H: f32 = sp_14;
const LINE_GAP: f32 = sp_1;
const LINE_FOOT: f32 = sp_3;
const LINE_INSET: f32 = sp_8;
const LINE_ITEM_GAP: f32 = sp_8;
const LINE_ICON_GAP: f32 = sp_3;
/// The branch never gives way past this, on the line and beside a long name on the card; its whole name is its tooltip.
pub const BRANCH_MIN: f32 = 72.;
pub(super) const MINI_BAR_W: f32 = sp_14;
/// The card over the line: its most height, scrolling past it.
const POP_MAX_H: f32 = 440.;
/// The line's card, a popover over the page.
const POP: &str = "obs-pop";
/// Ahead of pace past the Usage page's band (`limits::pace`'s five points).
const PACE_BAND: f64 = 5.0;

/// Settings, Appearance: where a coding thread's run details stand (ui-settings.json; native/README.md).
pub const PLACEMENT_KEY: &str = "settings.run_details";
/// The side panel hidden by the header's toggle, for every coding thread, until the person shows it again.
pub const MINIMIZED_KEY: &str = "run_card.minimized";
/// The same for every Pilot's chat.
pub const PILOT_HIDDEN_KEY: &str = "side_panel.pilot.hidden";

/// The folds a section's label opens and shuts (every one open at first), the folds shut until pressed, and the lists
/// shown whole.
const COMMITS: &str = "commits";
const OTHERS: &str = "others";
const PREVIOUS: &str = "previous";
const LINEAGE: &str = "lineage";
const SERVERS: &str = "servers";
const USAGE: &str = "usage";
const CONTEXT: &str = "context";
const PRS: &str = "prs";
const CHILDREN: &str = "children";

/// Where the run details stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Side,
    Under,
}

impl Placement {
    pub const ALL: [Placement; 2] = [Placement::Side, Placement::Under];
    pub const WORDS: [&'static str; 2] = ["Floating card", "Under the chat box"];
    pub fn parse(s: Option<&str>) -> Self {
        match s {
            Some("under") => Placement::Under,
            _ => Placement::Side,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Placement::Side => "side",
            Placement::Under => "under",
        }
    }
}

/// A scene's sample run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sample {
    #[default]
    Plain,
    /// Every name long: rows wrap or end in an ellipsis, never past the card.
    Long,
    /// Forty pull requests and five repositories.
    Many,
    /// Nothing running: no server, no thread under it.
    Idle,
    /// Every name long, every plan window used up and the context at its compaction point.
    Full,
}

/// What a scene stages: the sample, where the details stand, the side panel minimised, the card open (over the chat, or
/// over the line under the box), a tooltip held.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stage {
    pub sample: Sample,
    pub placement: Placement,
    pub minimized: bool,
    pub open: bool,
    pub tip: Option<&'static str>,
    /// Every pull request shown, the card scrolled to its end.
    pub scrolled: bool,
}

/// A stored thread's plan windows and servers as last read.
type Live = (Vec<LimitWindow>, Vec<Server>);

/// Where a stored thread's CLI compacts as last read: its agent, the window and the point.
type Compacts = (String, u64, Option<u64>);

/// How full a thread's context is, against the room it has before its CLI compacts by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fill {
    pub used: u64,
    pub window: u64,
    /// The tokens the CLI compacts at by itself; `None` for a CLI that does not.
    pub compact_at: Option<u64>,
}

impl Fill {
    /// The share of the room used: of the compaction point where there is one, else of the whole window.
    pub fn share(self) -> f32 {
        (self.used as f32 / self.compact_at.unwrap_or(self.window).max(1) as f32).clamp(0., 1.)
    }

    /// The main figure: "78%".
    pub fn figure(self) -> String {
        format!("{}%", (self.share() * 100.).round() as u32)
    }

    /// The totals under it: "124k of 200k".
    pub fn totals(self) -> String {
        format!("{} of {}", nova_kit::controls::composer::tokens(self.used), nova_kit::controls::composer::tokens(self.window))
    }

    /// The bar covers the whole window: how much of it is filled; none of it with no window to measure.
    pub fn bar(self) -> f32 {
        if self.window == 0 {
            return 0.;
        }
        ContextUse { used: self.used, window: self.window }.share()
    }

    /// Where on the bar the CLI compacts.
    pub fn tick(self) -> Option<f32> {
        self.compact_at.map(|at| (at as f32 / self.window.max(1) as f32).clamp(0., 1.))
    }

    /// The bar's ink: neutral, warming only near the compaction point (the window's end for a CLI that never compacts).
    pub fn ink(self, t: &Theme) -> Hsla {
        context_tone(self.share(), t)
    }

    /// The hover: the whole counts, and where it compacts.
    pub fn words(self) -> String {
        use nova_kit::controls::composer::grouped;
        let counts = format!("{} of {} tokens", grouped(self.used as usize), grouped(self.window as usize));
        match self.compact_at {
            Some(at) => format!("{counts}. Compacts by itself at {}.", grouped(at as usize)),
            None => counts,
        }
    }
}

/// A thread's place as every surface reads it: the device's icon, then the name of the folder it works in (the
/// computer's name while it has no folder), the full path on hover.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// The device's own icon ([`crate::computers`]), the one the header wears.
    pub icon: &'static str,
    pub computer: SharedString,
    /// The folder's own name ("Agent Work"), and its whole path.
    pub folder: Option<(SharedString, SharedString)>,
}

impl Place {
    pub fn new(icon: &'static str, computer: SharedString, folder: Option<&str>) -> Self {
        let folder = folder.filter(|f| !f.is_empty()).map(|f| (folder_name(f).into(), f.to_string().into()));
        Self { icon, computer, folder }
    }

    /// The row's words: the folder's own name (a cut path read "...\Documents\Agent Work"); a name too long for the
    /// row is left to its own ellipsis.
    pub fn words(&self) -> SharedString {
        match &self.folder {
            Some((name, _)) => name.clone(),
            None => self.computer.clone(),
        }
    }

    /// The hover: the whole path and the computer it is on.
    pub fn tip(&self) -> SharedString {
        match &self.folder {
            Some((_, whole)) => format!("{whole} on {}", self.computer).into(),
            None => self.computer.clone(),
        }
    }
}

/// The last folder of `path` in either system's spelling, a trailing separator aside; the path itself when it has none.
pub fn folder_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or(path)
}

/// The place of the thread `v` shows. A stored thread's computer is read when it first draws, then at most once a
/// minute, after a computer, its icon or a Pilot moved ([`moved`]) or the thread moved ([`forget`]), never per frame.
pub fn place_of(v: &ThreadView, cx: &App) -> Place {
    let computer: SharedString = v.place_name(cx).unwrap_or_else(|| super::run_on::here().into());
    let icon = match (nova_data::api(cx), v.model.real.as_ref().and_then(|r| r.thread_id)) {
        (Some(api), Some(id)) => {
            let now = nova_data::now_ms();
            match PLACES.with(|p| p.borrow().get(&id).filter(|(at, _)| now - at < 60_000).map(|(_, icon)| *icon)) {
                Some(icon) => icon,
                None => {
                    read();
                    let icon = crate::computers::of_thread(&api, id);
                    PLACES.with(|p| keep(&mut p.borrow_mut(), id, now, icon));
                    icon
                }
            }
        }
        _ => super::strip::COMPUTER_ICON,
    };
    Place::new(icon, computer, v.strip_folder(cx).map(|(_, path)| path.to_string()).as_deref())
}

/// Where stored thread `id`'s CLI compacts by itself in a `window` it reported: its own settings, read at most once a
/// minute (files, not per frame). No run engine: the CLI's default.
pub fn compact_at(id: i64, agent: &str, window: u64, cx: &App) -> Option<u64> {
    let now = nova_data::now_ms();
    if let Some(at) = COMPACTS.with(|c| c.borrow().get(&id).filter(|(read, (a, w, _))| a == agent && *w == window && now - read < 60_000).map(|(_, c)| c.2)) {
        return at;
    }
    read();
    let at = match nova_data::api(cx).and_then(|api| api.live.get().cloned()) {
        Some(live) => live.compact_at(id, agent, window),
        None => seq_providers::compact_at(agent, window, &|_| None),
    };
    COMPACTS.with(|c| keep(&mut c.borrow_mut(), id, now, (agent.to_string(), window, at)));
    at
}

thread_local! {
    static STAGED: Cell<Option<Stage>> = const { Cell::new(None) };
    static PLACEMENT: Cell<Option<Placement>> = const { Cell::new(None) };
    static MINIMIZED: Cell<Option<bool>> = const { Cell::new(None) };
    static PILOT_HIDDEN: Cell<Option<bool>> = const { Cell::new(None) };
    /// The thread whose run card stands over its chat, opened from its side panel's Context row until put away.
    static PEEK: RefCell<Option<SharedString>> = const { RefCell::new(None) };
    /// A scene asks the line's card open: it opens once the line has been drawn.
    static OPEN: Cell<bool> = const { Cell::new(false) };
    /// The wait for the line's first layout before its card opens: a few frames, not forever.
    static LINE_WAIT: nova_kit::motion::LayoutWait = const { nova_kit::motion::LayoutWait::new() };
    /// Where the line was drawn, for its card to hang from.
    static LINE_SLOT: nova_kit::overlays::AnchorSlot = nova_kit::overlays::AnchorSlot::new();
    static FOLDED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static OPENED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static WHOLE: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    /// Each stored thread's plan windows and server, read at most once a minute (`usage.db` and the store, not per
    /// frame), kept by thread so two threads drawn side by side never take turns over one.
    static LIVE: RefCell<HashMap<i64, (i64, Live)>> = RefCell::default();
    /// Where each stored thread's CLI compacts, read at most once a minute.
    static COMPACTS: RefCell<HashMap<i64, (i64, Compacts)>> = RefCell::default();
    /// Each stored thread's computer icon and when it was read ([`place_of`]).
    static PLACES: RefCell<HashMap<i64, (i64, &'static str)>> = RefCell::default();
    /// Where the card is scrolled: one card shows at a time.
    static SCROLL: gpui::ScrollHandle = gpui::ScrollHandle::new();
    /// The thread or channel the window's page shows, set as it draws.
    static PAGE: RefCell<Option<SharedString>> = const { RefCell::new(None) };
    /// A Settings scene's stage: read by Appearance alone, so it never reaches a thread drawn after it.
    static SETTINGS_STAGED: Cell<Option<Stage>> = const { Cell::new(None) };
}

#[cfg(test)]
thread_local! {
    static READS: Cell<usize> = const { Cell::new(0) };
}

/// How often a thread's place, plan windows, server or compaction point were read from the store and its files, or the
/// panel's placement and minimised choices from the settings file. Counted in the tests alone.
#[cfg(test)]
pub fn reads() -> usize {
    READS.with(Cell::get)
}

fn read() {
    #[cfg(test)]
    READS.with(|r| r.set(r.get() + 1));
}

/// How many threads' records [`place_of`], the plan windows and [`compact_at`] keep, at most: a few more than are ever
/// drawn at once.
pub const KEPT: usize = 16;

/// Keeps `v` as thread `id`'s record, read at `now`. Once [`KEPT`] threads are kept, the record read longest ago goes,
/// so the records stay few however many threads the person opens.
fn keep<T>(records: &mut HashMap<i64, (i64, T)>, id: i64, now: i64, v: T) {
    if records.len() >= KEPT && !records.contains_key(&id) {
        if let Some(oldest) = records.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| *k) {
            records.remove(&oldest);
        }
    }
    records.insert(id, (now, v));
}

/// How many threads' places, plan windows and compaction points are kept.
#[cfg(test)]
pub fn kept() -> [usize; 3] {
    [PLACES.with(|p| p.borrow().len()), LIVE.with(|l| l.borrow().len()), COMPACTS.with(|c| c.borrow().len())]
}

/// A computer, its icon or a Pilot moved (`devices://changed`, `teammates://changed`, a computer's icon picked in
/// Settings): every thread's computer is read again when it next draws.
pub fn moved() {
    PLACES.with(|p| p.borrow_mut().clear());
}

/// Thread `id` moved to another computer: its computer is read again when it next draws.
pub fn forget(id: i64) {
    PLACES.with(|p| p.borrow_mut().remove(&id));
}

/// A scene's stage; `None` puts every choice back on the person's saved settings.
pub fn stage(s: Option<Stage>) {
    STAGED.with(|c| c.set(s));
    SETTINGS_STAGED.with(|c| c.set(None));
    PLACEMENT.with(|c| c.set(s.map(|s| s.placement)));
    MINIMIZED.with(|c| c.set(s.map(|s| s.minimized)));
    PILOT_HIDDEN.with(|c| c.set(s.map(|_| false)));
    let peek = s.filter(|s| s.open && s.placement == Placement::Side).map(|_| crate::pages::surfaces::SAMPLE_THREAD.into());
    PEEK.with(|c| *c.borrow_mut() = peek);
    super::side_list::hold(None);
    OPEN.with(|c| c.set(s.is_some_and(|s| s.open)));
    FOLDED.with(|f| f.borrow_mut().clear());
    OPENED.with(|f| f.borrow_mut().clear());
    WHOLE.with(|f| {
        let mut f = f.borrow_mut();
        f.clear();
        if s.is_some_and(|s| s.scrolled) {
            f.push(PRS);
        }
    });
}

pub fn staged() -> Option<Stage> {
    STAGED.with(Cell::get)
}

/// A Settings scene's stage: the Run details row scrolled into view, the placement it shows chosen.
pub fn stage_settings(s: Stage) {
    stage(None);
    SETTINGS_STAGED.with(|c| c.set(Some(s)));
}

pub fn settings_staged() -> Option<Stage> {
    SETTINGS_STAGED.with(Cell::get)
}

/// Where the person keeps the run details.
pub fn placement() -> Placement {
    PLACEMENT.with(|c| {
        c.get().unwrap_or_else(|| {
            read();
            let p = Placement::parse(settings::get(PLACEMENT_KEY).as_deref());
            c.set(Some(p));
            p
        })
    })
}

/// Settings' choice: drawn at once, saved for the next launch.
pub fn set_placement(p: Placement) {
    SETTINGS_STAGED.with(|c| c.set(None));
    PLACEMENT.with(|c| c.set(Some(p)));
    settings::set(PLACEMENT_KEY, p.key());
}

/// Whether the person minimised a coding thread's side panel to its column.
pub fn minimized() -> bool {
    MINIMIZED.with(|c| {
        c.get().unwrap_or_else(|| {
            read();
            let on = settings::flag(MINIMIZED_KEY, false);
            c.set(Some(on));
            on
        })
    })
}

pub fn set_minimized(on: bool) {
    MINIMIZED.with(|c| c.set(Some(on)));
    settings::set(MINIMIZED_KEY, if on { "true" } else { "false" });
}

/// Whether the side panel of thread `v` is minimised to its column: the person's choice for its kind (a coding thread,
/// a Pilot's chat).
pub fn collapsed(v: &ThreadView) -> bool {
    if coding(v) {
        minimized()
    } else {
        PILOT_HIDDEN.with(|c| {
            c.get().unwrap_or_else(|| {
                read();
                let on = settings::flag(PILOT_HIDDEN_KEY, false);
                c.set(Some(on));
                on
            })
        })
    }
}

/// The header's panel toggle: minimises the side panel of every thread of `v`'s kind to its column, or expands it
/// again, kept.
pub fn toggle_collapsed(v: &ThreadView) {
    let on = !collapsed(v);
    PEEK.with(|p| *p.borrow_mut() = None);
    if coding(v) {
        set_minimized(on);
    } else {
        PILOT_HIDDEN.with(|c| c.set(Some(on)));
        settings::set(PILOT_HIDDEN_KEY, if on { "true" } else { "false" });
    }
}

/// The run card of thread `key` over its chat (its Context row's press), or put away (`None`).
pub fn peek(key: Option<SharedString>) {
    PEEK.with(|p| *p.borrow_mut() = key);
}

pub(super) fn peeking(v: &ThreadView) -> bool {
    PEEK.with(|p| p.borrow().as_ref() == Some(&v.model.key))
}

fn folded(key: &str) -> bool {
    FOLDED.with(|f| f.borrow().contains(&key))
}

/// A fold shut until pressed: the commits under the branch, the other repositories, the finished threads.
fn opened(key: &str) -> bool {
    OPENED.with(|f| f.borrow().contains(&key))
}

fn whole(key: &str) -> bool {
    WHOLE.with(|f| f.borrow().contains(&key))
}

fn flip(list: &'static std::thread::LocalKey<RefCell<Vec<&'static str>>>, key: &'static str) {
    list.with(|f| {
        let mut f = f.borrow_mut();
        match f.iter().position(|k| *k == key) {
            Some(i) => {
                f.remove(i);
            }
            None => f.push(key),
        }
    });
}

/// Where a pull request stands, and its glyph and ink (T3 Code's `pullRequestIcons.tsx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrState {
    Open,
    Draft,
    Merged,
    Closed,
}

impl PrState {
    pub fn glyph(self) -> &'static str {
        match self {
            PrState::Open => "git-pull-request",
            PrState::Draft => "pr-draft",
            PrState::Merged => "git-merge",
            PrState::Closed => "pr-closed",
        }
    }
    pub fn ink(self, t: &Theme) -> Hsla {
        match self {
            PrState::Open => t.ok,
            PrState::Draft => t.text3,
            PrState::Merged => t.merged,
            PrState::Closed => t.bad,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            PrState::Open => "Open",
            PrState::Draft => "Draft",
            PrState::Merged => "Merged",
            PrState::Closed => "Closed",
        }
    }
    /// The code pane's status words (`pr::head`) as a state.
    fn of_words(s: &str) -> Self {
        let s = s.to_ascii_lowercase();
        if s.contains("merged") {
            PrState::Merged
        } else if s.contains("closed") {
            PrState::Closed
        } else if s.contains("draft") {
            PrState::Draft
        } else {
            PrState::Open
        }
    }
}

/// A pull request's checks, as `gh` reads them (`thread_pr_status`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checks {
    Passing,
    Running,
    Failing,
}

impl Checks {
    fn glyph(self) -> &'static str {
        match self {
            Checks::Passing => "check",
            Checks::Running => "circle-dot",
            Checks::Failing => "x-circle",
        }
    }
    fn ink(self, t: &Theme) -> Hsla {
        match self {
            Checks::Passing => t.ok,
            Checks::Running => t.warn,
            Checks::Failing => t.bad,
        }
    }
    fn word(self) -> &'static str {
        match self {
            Checks::Passing => "Checks passed",
            Checks::Running => "Checks running",
            Checks::Failing => "Checks failed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pr {
    pub number: Option<u32>,
    pub title: SharedString,
    pub state: PrState,
    pub checks: Option<Checks>,
}

#[derive(Clone, Debug)]
pub struct Commit {
    pub sha: SharedString,
    pub subject: SharedString,
    pub age: SharedString,
}

/// A repository: its name and folder, its branch with the lines it changed, its latest commits.
#[derive(Clone, Debug)]
pub struct Repo {
    pub name: SharedString,
    pub path: SharedString,
    pub branch: Option<SharedString>,
    pub diff: Option<(usize, usize)>,
    pub commits: Vec<Commit>,
}

/// A project script (T3 Code's `ProjectScriptsControl`): its name and what it runs.
#[derive(Clone, Debug)]
pub struct Script {
    pub name: SharedString,
    pub command: SharedString,
}

/// A server the run started: where it listens and what it is (T3 Code's `DiscoveredLocalServer`).
#[derive(Clone, Debug)]
pub struct Server {
    pub at: SharedString,
    pub what: SharedString,
}

/// Whose face a thread under this one wears: an agent's logo, or a Pilot's mark.
#[derive(Clone, Copy, Debug)]
pub enum Face {
    Logo(&'static str),
    Mark(Mark),
}

/// A thread spawned under this one (`sessions::Row`): its title, its face, its state, how long ago it started, and
/// its line in the thread (to open it).
#[derive(Clone, Debug)]
pub struct Child {
    pub title: SharedString,
    pub face: Face,
    pub status: Option<SessionStatus>,
    pub secs: Option<u64>,
    pub ix: Option<usize>,
}

/// One coding run as the card reads it. Every list may be empty: its section is not drawn, never a "None".
#[derive(Clone, Debug)]
pub struct Run {
    pub computer: SharedString,
    /// The device's own icon ([`Place::icon`]).
    pub machine: &'static str,
    pub scripts: Vec<Script>,
    pub prs: Vec<Pr>,
    /// The repository the thread works in.
    pub repo: Option<Repo>,
    pub others: Vec<Repo>,
    pub servers: Vec<Server>,
    pub children: Vec<Child>,
    pub context: Option<Fill>,
    /// The thread's CLI compacts its own session: Context offers Compact context.
    pub compacts: bool,
    /// The windows of the plan the thread runs on that count its model.
    pub windows: Vec<LimitWindow>,
}

impl Run {
    /// The run's place, as its head and its rail read it.
    fn place(&self) -> Place {
        let folder: Option<&str> = self.repo.as_ref().map(|p| p.path.as_ref());
        Place::new(self.machine, self.computer.clone(), folder)
    }
}

fn commit(sha: &str, subject: &str, age: &str) -> Commit {
    Commit { sha: sha.to_string().into(), subject: subject.to_string().into(), age: age.to_string().into() }
}

fn child(title: &str, agent: &'static str, status: Option<SessionStatus>, secs: u64) -> Child {
    Child { title: title.to_string().into(), face: Face::Logo(agent), status, secs: Some(secs), ix: None }
}

/// The sample run on the sample coding thread (# site-launch > Signup form): two scripts, the pull request it opened,
/// one repository on a feature branch with three commits, one server, three threads under it of which two run.
pub fn sample() -> Run {
    Run {
        computer: "Jordan's MacBook Pro".into(),
        machine: "laptop",
        scripts: vec![Script { name: "dev".into(), command: "npm run dev".into() }, Script { name: "test".into(), command: "npm test".into() }],
        prs: vec![
            Pr { number: Some(42), title: "Signup form with the consent line".into(), state: PrState::Open, checks: Some(Checks::Running) },
        ],
        repo: Some(Repo {
            name: "site".into(),
            path: "~/code/site".into(),
            branch: Some("feat/signup-form".into()),
            diff: Some((30, 5)),
            commits: vec![
                commit("a41c9e2", "Keep the email on a failed sign-in", "12m"),
                commit("7be03d1", "Show the error under the field", "40m"),
                commit("e0f2c55", "Add the signup form", "2h"),
            ],
        }),
        others: Vec::new(),
        servers: vec![Server { at: "localhost:5173".into(), what: "vite".into() }],
        children: vec![
            child("Write the form's tests", "codex", Some(SessionStatus::Working), 252),
            child("Check the error copy", "claude", Some(SessionStatus::Working), 75),
            child("Map the form's fields", "claude", None, 1080),
        ],
        context: Some(Fill { used: 122_000, window: 200_000, compact_at: Some(167_000) }),
        compacts: true,
        windows: Vec::new(),
    }
}

/// The sample with every name long.
pub fn sample_long() -> Run {
    let mut r = sample();
    r.computer = "Jordan's MacBook Pro on the studio desk upstairs".into();
    if let Some(repo) = r.repo.as_mut() {
        repo.name = "signup-and-onboarding-experiments".into();
        repo.path = "~/code/clients/harbor/signup-and-onboarding-experiments".into();
        repo.branch = Some("feat/signup-form-keeps-the-email-when-the-password-is-wrong".into());
    }
    r.prs[0].title = "Keep the email when the password is wrong, and show the error under the field without clearing it".into();
    r.servers[0] = Server { at: "localhost:51730".into(), what: "vite --host 0.0.0.0 --port 51730 --strictPort".into() };
    r.children[0].title = "Write the form's tests for every error state, the consent line and the newsletter box".into();
    r.children[1].title = "Check the error copy against the brand voice and shorten anything over one line".into();
    r.children[2].title = "Map the form's fields to the signup API and list what the back end refuses".into();
    r
}

/// Forty pull requests and five other repositories: the card shows two open ones and "Show N more", and one row for
/// the other repositories.
pub fn sample_many() -> Run {
    let mut r = sample();
    let words = ["Signup form", "Error copy", "Consent line", "Thank-you page", "Launch banner", "Footer links", "Hero image", "Plan picker"];
    r.prs = (0..40u32)
        .map(|i| {
            let state = match i % 5 {
                0 | 1 => PrState::Open,
                2 => PrState::Merged,
                3 => PrState::Draft,
                _ => PrState::Closed,
            };
            let checks = (state == PrState::Open).then_some(if i % 3 == 0 { Checks::Passing } else { Checks::Running });
            Pr { number: Some(80 - i), title: format!("{} round {}", words[i as usize % words.len()], i / 8 + 1).into(), state, checks }
        })
        .collect();
    r.others = [("api", "main"), ("design-tokens", "feat/signup-tokens"), ("emails", "main"), ("docs", "fix/signup-guide"), ("analytics", "main")]
        .into_iter()
        .map(|(n, b)| Repo { name: n.into(), path: format!("~/code/{n}").into(), branch: Some(b.into()), diff: None, commits: Vec::new() })
        .collect();
    r
}

/// Nothing running: the run made no server and has nothing under it.
pub fn sample_idle() -> Run {
    let mut r = sample();
    r.servers.clear();
    r.children.clear();
    r
}

/// The thread's own run: where it runs, its folder and branch, its pull request, the threads under it, its context and
/// its plan's windows, as the code pane and the store read them. What nothing reads yet (scripts, commits, other
/// repositories, more than one pull request) stays empty, and its section is not drawn.
pub fn real(v: &ThreadView, cx: &App) -> Run {
    let computer: SharedString = v.place_name(cx).unwrap_or_else(|| super::run_on::here().into());
    let repo = v.strip_folder(cx).map(|(name, path)| Repo { name, path, branch: v.origin.as_ref().and_then(|o| o.branch.clone()), diff: v.workspace.diff.filter(|d| *d != (0, 0)), commits: Vec::new() });
    let prs = v
        .workspace
        .pr
        .iter()
        .map(|(tab, state)| {
            let digits: String = tab.chars().filter(char::is_ascii_digit).collect();
            Pr { number: digits.parse().ok(), title: tab.clone(), state: PrState::of_words(state), checks: None }
        })
        .collect();
    let now = nova_data::now_ms();
    let children = v
        .session_rows()
        .into_iter()
        .map(|r| Child { title: r.title.clone(), face: Face::Mark(r.who), status: r.status, secs: r.since.map(|s| ((now - s).max(0) / 1000) as u64), ix: Some(r.ix) })
        .collect();
    let (windows, servers) = live(v, cx);
    Run { computer, machine: place_of(v, cx).icon, scripts: Vec::new(), prs, repo, others: Vec::new(), servers, children, context: v.fill(cx), compacts: v.offers_compact(), windows }
}

/// A stored thread's plan windows (the account and model it runs on, `ThreadView::plan_windows`) and the app it
/// announced (`thread_app_url`), read once a minute; a scene's thread: the sample plan's windows that count its model.
fn live(v: &ThreadView, cx: &App) -> (Vec<LimitWindow>, Vec<Server>) {
    let now = nova_data::now_ms();
    let Some(id) = v.model.real.as_ref().and_then(|r| r.thread_id) else {
        let model = v.composer.read(cx).config.model.to_string();
        let windows = super::details::plan_windows(&crate::pages::home::limits::sample(now), "acc_claude_work", Some(&model));
        return (windows, Vec::new());
    };
    if let Some(kept) = LIVE.with(|l| l.borrow().get(&id).filter(|(at, _)| now - at < 60_000).map(|(_, kept)| kept.clone())) {
        return kept;
    }
    read();
    let windows = v.plan_windows(cx);
    let servers = nova_data::api(cx)
        .and_then(|api| api.thread_app_url(id))
        .map(|url| {
            let at = url.trim_start_matches("http://").trim_start_matches("https://").trim_end_matches('/').to_string();
            vec![Server { at: at.into(), what: "App".into() }]
        })
        .unwrap_or_default();
    LIVE.with(|l| keep(&mut l.borrow_mut(), id, now, (windows.clone(), servers.clone())));
    (windows, servers)
}

/// The run this thread shows: a scene's staged sample (with the thread's own context and windows), else its own.
pub fn run(v: &ThreadView, cx: &App) -> Run {
    let Some(s) = staged() else { return real(v, cx) };
    let mut r = match s.sample {
        Sample::Plain => sample(),
        Sample::Long => sample_long(),
        Sample::Many => sample_many(),
        Sample::Idle => sample_idle(),
        Sample::Full => sample_long(),
    };
    if v.context.is_some() {
        r.context = v.fill(cx);
    }
    r.compacts = v.offers_compact();
    r.windows = live(v, cx).0;
    if s.sample == Sample::Full {
        r.windows.iter_mut().for_each(|w| w.used_pct = 100.);
        r.context = r.context.map(|f| Fill { used: f.compact_at.unwrap_or(f.window), ..f });
    }
    r
}

/// A coding thread, past the first run: the only rooms the run details belong to.
fn coding(v: &ThreadView) -> bool {
    v.coding && v.model.kind != super::data::Kind::NewThread
}

/// A coding thread's side panel lists Context, Changes and Outputs, and its Context opens the run card.
pub fn coding_room(v: &ThreadView) -> bool {
    coding(v)
}

/// The thread has a side panel at its right, shown or hidden: a coding thread's (Side) or a Pilot's chat's.
pub fn has_side(v: &ThreadView) -> bool {
    (coding(v) && placement() == Placement::Side) || pilot_chat(v)
}

/// A Pilot's own chat: its side panel lists its context and the files its runs made, and Context opens Details.
fn pilot_chat(v: &ThreadView) -> bool {
    !v.coding && v.model.kind == super::data::Kind::Dm && v.model.pilot.is_some()
}

/// This thread is the window's page, not a sub-thread opened in a panel beside another chat.
fn on_page(v: &ThreadView) -> bool {
    PAGE.with(|p| p.borrow().as_ref().is_none_or(|k| *k == v.model.key))
}

/// The window's page as it starts to draw (the root's route).
pub fn set_page(route: &Route) {
    fn key(r: &Route) -> Option<SharedString> {
        match r {
            Route::Thread(_, t) => Some(t.clone()),
            Route::Channel(c) => Some(c.clone()),
            Route::Dm(name) => Some(format!("dm:{name}").into()),
            Route::Surface(host, _) => key(host),
            _ => None,
        }
    }
    PAGE.with(|p| *p.borrow_mut() = key(route));
}

/// The side panel stands at this thread's right: a coding thread's (Side) and a Pilot's chat's. Open Details takes its
/// place, and a work panel open beside it takes it away completely. In a panel beside another chat it is its column of
/// icons ([`wrap`]).
pub fn card_on(v: &ThreadView) -> bool {
    has_side(v) && !v.details_open && !v.beside
}

/// The line under this coding thread's box (Under the chat box), on its own page.
pub fn line_on(v: &ThreadView) -> bool {
    coding(v) && on_page(v) && placement() == Placement::Under
}

/// The box's inset over the floor with the line under it.
pub fn foot(v: &ThreadView) -> Option<f32> {
    line_on(v).then_some(LINE_FOOT + LINE_H + LINE_GAP)
}

/// The room the card takes at the chat's right: its width, its inset from the edge and its gap from the column.
const CARD_ROOM: f32 = CARD_W + CARD_INSET + CARD_GAP;

/// Whether a chat `area` wide holds the side panel's rows beside a chat at least `CHAT_MIN` wide.
pub fn fits(area: f32) -> bool {
    area - CARD_ROOM >= super::side::CHAT_MIN
}

/// The chat's inset from its right while the side panel's rows stand: none while the column (a coding thread's, else
/// a chat's), centred on the whole area, clears them; then as much as keeps it clear, the column moving left as the
/// window narrows; at most the rows' room, the column centred on what is left.
pub fn card_pad(area: f32, coding: bool) -> f32 {
    (nova_kit::units::chat_column(coding) + 2. * CARD_ROOM - area).clamp(0., CARD_ROOM)
}

/// Where a window's clock stands, as a bar of what is used draws it: the share of the window gone (the pace tick), and
/// whether what is used runs ahead of it (the fill turns to the warning ink). `None` without a reset or a length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub elapsed: f32,
    pub ahead: bool,
}

pub fn pace(w: &LimitWindow, now_ms: i64) -> Option<Pace> {
    let (resets, len) = (w.resets_at?, f64::from(w.window_mins?) * 60_000.0);
    if len <= 0.0 {
        return None;
    }
    let elapsed = ((len - (resets - now_ms) as f64) / len).clamp(0.0, 1.0);
    Some(Pace { elapsed: elapsed as f32, ahead: w.used_pct - elapsed * 100.0 > PACE_BAND })
}

/// A window's fill: the warning ink ahead of pace (or with little left, as the Usage page's), else the quiet ink.
pub fn bar_ink(w: &LimitWindow, now_ms: i64, t: &Theme) -> Hsla {
    if pace(w, now_ms).is_some_and(|p| p.ahead) {
        return t.warn;
    }
    crate::pages::foundations::usage_corner::quiet_ink(crate::pages::home::limits::left(w) as f32 / 100., t)
}

/// What a thread under this one says of its state at its row's end, in words (BRAND 2: no status dot on a mark; the
/// one that waits for the person carries the needs-you glyph): nothing while it works or once done, its age says enough.
fn child_state(s: Option<SessionStatus>, t: &Theme) -> Option<AnyElement> {
    match s {
        Some(SessionStatus::NeedsYou) => Some(icon(nova_kit::icons::NEEDS_YOU, ICON, t.text2).into_any_element()),
        Some(SessionStatus::Failed) => Some(label("Failed", Role::SECONDARY, t.text3).into_any_element()),
        Some(SessionStatus::Stopped) => Some(label("Stopped", Role::SECONDARY, t.text3).into_any_element()),
        Some(SessionStatus::Off) => Some(label("Off", Role::SECONDARY, t.text3).into_any_element()),
        _ => None,
    }
}

pub(super) fn running(r: &Run) -> usize {
    r.children.iter().filter(|c| c.status == Some(SessionStatus::Working)).count()
}

/// A row's lead glyph in its box.
fn glyph_box(lead: impl IntoElement) -> Div {
    div().flex_none().size(u(ICON)).flex().items_center().justify_center().child(lead)
}

/// A row's words: the room left, a clean ellipsis at its end.
fn words(text: impl Into<SharedString>, role: Role, ink: Hsla) -> Div {
    label(text, role, ink).flex_1().min_w_0().whitespace_nowrap().text_ellipsis().overflow_hidden()
}

/// A row's words with their own selector, so a test can see where they end.
fn named(sel: String, text: impl Into<SharedString>, role: Role, ink: Hsla) -> Div {
    words(text, role, ink).debug_selector(move || sel)
}

/// A row's figures at its end: their own width, never under the words, with their own selector.
fn end(sel: String, d: Div) -> Div {
    d.flex_none().whitespace_nowrap().debug_selector(move || sel)
}

/// One row: 28 high, its wash fading in on hover. `sel` is its selector and the key of its hover.
fn row(sel: String, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let hs = hover_state(gpui::ElementId::Name(format!("obs-hover-{sel}").into()), window, cx);
    let h = hover_mix(&hs, window, cx);
    let id = sel.clone();
    div()
        .id(gpui::ElementId::Name(sel.into()))
        .debug_selector(move || id)
        .flex_none()
        .h(u(ROW_H))
        .px(u(ROW_X))
        .flex()
        .items_center()
        .gap(u(ROW_GAP))
        .rounded(u(ROW_R))
        .bg(mix(gpui::transparent_black(), t.hover, h))
        .on_hover(fade_listener(hs))
}

/// A section's label that folds it (shadcn's collapsible group label): its words, what it holds, the turning chevron.
fn head(key: &'static str, title: &'static str, count: Option<AnyElement>, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let open = !folded(key);
    let k = turn_mix(gpui::ElementId::Name(format!("obs-turn-{key}").into()), open, window, cx);
    let host = view.clone();
    row(format!("obs-head-{key}"), window, cx)
        .h(u(HEAD_H))
        .gap(u(sp_3))
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            flip(&FOLDED, key);
            host.update(cx, |_, cx| cx.notify());
        })
        .child(label(title, Role::CAPTION, t.text3).flex_none())
        .children(count)
        .child(div().flex_1())
        .child(nova_kit::icons::turned(icon("chevron-right", SMALL, t.text3), 90. * k))
}

/// "Show N more" under a list cut short, "Show less" once it is whole.
fn more_row(key: &'static str, hidden: usize, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let open = whole(key);
    let host = view.clone();
    row(format!("obs-more-{key}"), window, cx)
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            flip(&WHOLE, key);
            host.update(cx, |_, cx| cx.notify());
        })
        .child(icon(if open { "chevron-up" } else { "chevron-down" }, ICON, t.text3))
        .child(words(if open { "Show less".to_string() } else { format!("Show {hidden} more") }, Role::SECONDARY, t.text2))
        .into_any_element()
}

/// How many of `n` rows show: all once opened whole, or when only one more would hide; else `cut`.
pub fn shown(key: &str, n: usize, cut: usize) -> usize {
    if whole(key) || n <= cut + 1 {
        n
    } else {
        cut
    }
}

/// How many pull requests show before "Show N more", the open ones first: the open ones up to [`PRS_SHOWN`]; a
/// merged or closed one waits (coordinator's r4 review), and with none open the latest stands alone.
pub fn first_prs(prs: &[Pr]) -> usize {
    match prs.iter().filter(|p| p.state == PrState::Open).count() {
        0 => prs.len().min(1),
        open => open.min(PRS_SHOWN),
    }
}

/// Opens the Changes pane beside this coding thread: the pane the window draws, else the thread's own route on its
/// changes.
pub fn open_changes(view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) {
    if crate::pages::surfaces::frame::show_changes(window, cx) {
        return;
    }
    use crate::pages::surfaces::{real_route, thread_route, Open};
    let route = match view.read(cx).real_thread() {
        Some(id) => real_route(id, &Open::Changes),
        None => thread_route(&Open::Changes),
    };
    crate::pages::surfaces::go(route, window, cx);
}

/// A row that opens and shuts the fold `key`, shut at first.
fn folding(sel: String, key: &'static str, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let host = view.clone();
    row(sel, window, cx).cursor_pointer().on_click(move |_, _, cx| {
        flip(&OPENED, key);
        host.update(cx, |_, cx| cx.notify());
    })
}

/// A fold's chevron, turned down while it is open.
fn chevron(key: &'static str, open: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let k = turn_mix(gpui::ElementId::Name(format!("obs-turn-{key}").into()), open, window, cx);
    div().flex_none().child(nova_kit::icons::turned(icon("chevron-right", SMALL, t.text3), 90. * k)).into_any_element()
}

/// Words that give way to an ellipsis but never grow: a name before other words on its row.
fn clipped(d: Div) -> Div {
    d.flex_shrink(1.).min_w_0().whitespace_nowrap().text_ellipsis().overflow_hidden()
}

fn section(sel: &'static str, rows: Vec<AnyElement>) -> Div {
    div().debug_selector(move || sel.into()).flex().flex_col().children(rows)
}

/// The project's scripts as compact run buttons on one line: the play glyph and the name, what it
/// runs on hover.
fn scripts(r: &Run, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let t = cx.theme().clone();
    if r.scripts.is_empty() {
        return Vec::new();
    }
    let chips: Vec<AnyElement> = r
        .scripts
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let sel = format!("obs-script-{i}");
            let hs = hover_state(gpui::ElementId::Name(format!("obs-hover-{sel}").into()), window, cx);
            let h = hover_mix(&hs, window, cx);
            let id = sel.clone();
            div()
                .id(gpui::ElementId::Name(sel.into()))
                .debug_selector(move || id)
                .flex_shrink(1.)
                .min_w_0()
                .h(u(CHIP_H))
                .px(u(sp_3))
                .flex()
                .items_center()
                .gap(u(sp_3))
                .rounded(u(ROW_R))
                .bg(mix(gpui::transparent_black(), t.hover, h))
                .on_hover(fade_listener(hs))
                .tooltip(Tooltip::text(format!("Run {}", s.command)))
                .child(icon("play", ICON, mix(t.text3, t.text1, h)))
                .child(clipped(label(s.name.clone(), Role::SECONDARY, t.text2)))
                .into_any_element()
        })
        .collect();
    vec![div().debug_selector(|| "obs-scripts".into()).flex_none().h(u(ROW_H)).px(u(sp_2)).flex().items_center().gap(u(sp_1)).children(chips).into_any_element()]
}

/// The repository on its branch with what it changed, on one line, its commits folded under the chevron; the pull
/// requests, the open ones first, two and "Show N more"; the other repositories folded into one row.
fn version_control(r: &Run, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let t = cx.theme().clone();
    let s = crate::pages::surfaces::tokens(cx);
    let mut out: Vec<AnyElement> = Vec::new();
    // A folder with no branch, no change and no commit is the head's own row ([`Place`]): it is not named twice.
    if let Some(repo) = r.repo.as_ref().filter(|p| p.branch.is_some() || p.diff.is_some() || !p.commits.is_empty()) {
        let has = !repo.commits.is_empty();
        let open = has && opened(COMMITS);
        let tip = format!("{}{}{SEP}{}", repo.name, repo.branch.as_ref().map(|b| format!(" on {b}")).unwrap_or_default(), repo.path);
        let lead = match (has, repo.diff.is_some()) {
            (true, _) => folding("obs-repo".into(), COMMITS, view, window, cx),
            // The panel shows the plus and minus of the changes: a row with no commits to fold opens them.
            (false, true) => {
                let host = view.clone();
                row("obs-repo".into(), window, cx).cursor_pointer().on_click(move |_, w, cx| open_changes(&host, w, cx))
            }
            (false, false) => row("obs-repo".into(), window, cx),
        };
        out.push(
            lead.tooltip(Tooltip::text(tip))
                .child(icon(if repo.branch.is_some() { "git-branch" } else { "folder" }, ICON, t.text3))
                .child(clipped(label(repo.name.clone(), Role::SECONDARY, t.text1)).max_w(gpui::relative(0.5)).debug_selector(|| "obs-repo-name".into()))
                .child(match repo.branch.clone() {
                    Some(b) => named("obs-branch-words".into(), b, Role::SECONDARY, t.text3).min_w(u(BRANCH_MIN)),
                    None => div().flex_1(),
                })
                .children(repo.diff.map(|(plus, minus)| {
                    // The +/- opens the thread's Changes pane in one press, whatever the row folds.
                    let host = view.clone();
                    end("obs-branch-end".into(), div().flex().gap(u(sp_3)).child(figures(format!("+{plus}"), Role::SECONDARY, s.ok_diff)).child(figures(format!("\u{2212}{minus}"), Role::SECONDARY, s.bad_diff)))
                        .id("obs-branch-end")
                        .cursor_pointer()
                        .on_click(move |_, w, cx| {
                            cx.stop_propagation();
                            open_changes(&host, w, cx);
                        })
                }))
                .when(has, |d| d.child(chevron(COMMITS, open, window, cx)))
                .into_any_element(),
        );
        if open {
            out.push(
                div()
                    .debug_selector(|| "obs-commits".into())
                    .ml(u(SUB_INSET))
                    .pl(u(sp_3))
                    .border_l(hair(0.5))
                    .border_color(t.hairline)
                    .flex()
                    .flex_col()
                    .children(repo.commits.iter().take(SHOWN).enumerate().map(|(i, c)| {
                        row(format!("obs-commit-{i}"), window, cx)
                            .h(u(SUB_H))
                            .gap(u(sp_4))
                            .tooltip(Tooltip::text(format!("{}{SEP}{}", c.sha, c.subject)))
                            .child(icon("git-commit", SMALL, t.text3))
                            .child(named(format!("obs-commit-{i}-words"), c.subject.clone(), Role::SECONDARY, t.text2))
                            .child(end(format!("obs-commit-{i}-end"), figures(c.age.clone(), Role::SECONDARY, t.text3)))
                    }))
                    .into_any_element(),
            );
        }
    }
    let mut prs: Vec<&Pr> = r.prs.iter().collect();
    nova_data::sequence_core::sort::by_key(&mut prs, |p| p.state != PrState::Open);
    let first = first_prs(&r.prs);
    let n = if whole(PRS) { prs.len() } else { first };
    for (i, p) in prs.iter().take(n).enumerate() {
        let number = p.number.map(|n| format!("#{n}"));
        let tip = format!("{}{}{SEP}{}{}", number.clone().map(|n| format!("{n} ")).unwrap_or_default(), p.title, p.state.word(), p.checks.map_or(String::new(), |c| format!("{SEP}{}", c.word())));
        out.push(
            row(format!("obs-pr-{i}"), window, cx)
                .tooltip(Tooltip::text(tip))
                .child(icon(p.state.glyph(), ICON, p.state.ink(&t)))
                .child(named(format!("obs-pr-{i}-words"), p.title.clone(), Role::SECONDARY, t.text1))
                .children(number.filter(|n| *n != p.title.as_ref()).map(|n| end(format!("obs-pr-{i}-end"), figures(n, Role::SECONDARY, t.text3))))
                .children(p.checks.filter(|_| p.state == PrState::Open).map(|c| div().flex_none().child(icon(c.glyph(), SMALL, c.ink(&t)))))
                .into_any_element(),
        );
    }
    if prs.len() > first {
        out.push(more_row(PRS, prs.len() - n, view, window, cx));
    }
    if !r.others.is_empty() {
        let open = opened(OTHERS);
        let k = r.others.len();
        out.push(
            folding("obs-others".into(), OTHERS, view, window, cx)
                .child(icon("folder", ICON, t.text3))
                .child(words(if k == 1 { "1 other repo".to_string() } else { format!("{k} other repos") }, Role::SECONDARY, t.text2))
                .child(chevron(OTHERS, open, window, cx))
                .into_any_element(),
        );
        if open {
            for (i, o) in r.others.iter().enumerate() {
                out.push(
                    row(format!("obs-other-{i}"), window, cx)
                        .tooltip(Tooltip::text(format!("{}{SEP}{}", o.path, o.branch.clone().unwrap_or_default())))
                        .child(icon("folder", ICON, t.text3))
                        .child(clipped(label(o.name.clone(), Role::SECONDARY, t.text1)).max_w(gpui::relative(0.6)))
                        .child(words(o.branch.clone().unwrap_or_default(), Role::SECONDARY, t.text3))
                        .into_any_element(),
                );
            }
        }
    }
    out
}

/// Servers: where each listens and what it is.
fn servers(r: &Run, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let t = cx.theme().clone();
    let count = (r.servers.len() > 1).then(|| figures(r.servers.len().to_string(), Role::CAPTION, t.text3).flex_none().into_any_element());
    let mut out = vec![head(SERVERS, "Servers", count, view, window, cx).into_any_element()];
    if folded(SERVERS) {
        return out;
    }
    for (i, s) in r.servers.iter().enumerate() {
        let url = format!("http://{}", s.at);
        out.push(
            row(format!("obs-server-{i}"), window, cx)
                .cursor_pointer()
                .tooltip(Tooltip::text(format!("{}{SEP}{}", s.at, s.what)))
                .on_click(move |_, _, cx| cx.open_url(&url))
                .child(glyph_box(icon("globe", ICON, t.text3)))
                .child(clipped(label(s.at.clone(), Role::SECONDARY, t.text1)).max_w(gpui::relative(0.6)))
                .child(named(format!("obs-server-{i}-words"), s.what.clone(), Role::SECONDARY, t.text3))
                .into_any_element(),
        );
    }
    out
}

/// A thread at work or waiting on the person: Lineage shows these; the rest wait behind "Previous".
pub(super) fn current(c: &Child) -> bool {
    matches!(c.status, Some(SessionStatus::Working | SessionStatus::NeedsYou))
}

/// One thread under this one: its face, its title, its state in words and its age; a press opens it.
fn child_row(sel: String, c: &Child, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let face = match c.face {
        Face::Logo(k) => nova_kit::logos::logo(k, ICON, &t).map(|l| l.into_any_element()).unwrap_or_else(|| icon("agent", ICON, t.text3).into_any_element()),
        Face::Mark(m) => nova_kit::icons::mark(m, ICON, &t).into_any_element(),
    };
    let ink = if current(c) { t.text1 } else { t.text2 };
    let host = view.clone();
    let ix = c.ix;
    let (words_sel, end_sel) = (format!("{sel}-words"), format!("{sel}-end"));
    let state = child_state(c.status, &t);
    row(sel, window, cx)
        .tooltip(Tooltip::text(c.title.clone()))
        .when_some(ix, |d, ix| d.cursor_pointer().on_click(move |_, w, cx| host.update(cx, |v, cx| v.open_session_panel(ix, w, cx))))
        .child(glyph_box(face))
        .child(named(words_sel, c.title.clone(), Role::SECONDARY, ink))
        .children((state.is_some() || c.secs.is_some()).then(|| {
            end(end_sel, div().flex().items_center().gap(u(sp_3)).children(state).children(c.secs.map(|s| figures(super::details::elapsed_words(s), Role::SECONDARY, t.text3))))
        }))
        .into_any_element()
}

/// Lineage: the threads under this one at work, three and "Show N more"; the finished ones behind "Previous".
fn lineage(r: &Run, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let t = cx.theme().clone();
    let n = running(r);
    let count = (n > 0).then(|| div().flex_none().flex().items_center().gap(u(sp_2)).child(figures(format!("{n} running"), Role::CAPTION, t.text2)).debug_selector(|| "obs-lineage-count".into()).into_any_element());
    // The block is "Sub-threads", DECISIONS' name for it (it was "Lineage").
    let mut out = vec![head(LINEAGE, "Sub-threads", count, view, window, cx).into_any_element()];
    if folded(LINEAGE) {
        return out;
    }
    let live: Vec<&Child> = r.children.iter().filter(|c| current(c)).collect();
    let done: Vec<&Child> = r.children.iter().filter(|c| !current(c)).collect();
    let k = shown(CHILDREN, live.len(), SHOWN);
    for (i, c) in live.iter().take(k).enumerate() {
        out.push(child_row(format!("obs-child-{i}"), c, view, window, cx));
    }
    if live.len() > SHOWN + 1 {
        out.push(more_row(CHILDREN, live.len() - k, view, window, cx));
    }
    if !done.is_empty() {
        let open = opened(PREVIOUS);
        out.push(
            folding("obs-previous".into(), PREVIOUS, view, window, cx)
                .child(icon("clock", ICON, t.text3))
                .child(words("Previous", Role::SECONDARY, t.text2))
                .child(end("obs-previous-end".into(), figures(done.len().to_string(), Role::SECONDARY, t.text3)))
                .child(chevron(PREVIOUS, open, window, cx))
                .into_any_element(),
        );
        if open {
            for (i, c) in done.iter().enumerate() {
                out.push(child_row(format!("obs-done-{i}"), c, view, window, cx));
            }
        }
    }
    out
}

/// One meter: its whole words in a column as wide as the longest, the bar with its pace tick, the figure.
#[allow(clippy::too_many_arguments)]
fn meter(sel: String, words_: SharedString, label_w: f32, used: f32, ink: Hsla, tick: Option<f32>, tip: String, cx: &App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let id = sel.clone();
    let (words_sel, tick_sel, value_sel) = (format!("{sel}-words"), format!("{sel}-tick"), format!("{sel}-end"));
    let bar = div().relative().flex_1().min_w_0().h_full().flex().items_center().child(crate::pages::foundations::usage_corner::quiet_bar(used, ink, cx)).when_some(tick, |d, at| {
        let mark = t.text1;
        d.child(
            div().debug_selector(move || tick_sel).absolute().top_0().left_0().size_full().child(
                gpui::canvas(
                    |_, _, _| (),
                    move |b, _, window, _| {
                        let Some(x) = crate::pages::home::limits::tick_x(f32::from(b.size.width), at * 100.) else { return };
                        let y = f32::from(b.top()) + (f32::from(b.size.height) - TICK_H) / 2.;
                        let quad = gpui::Bounds::new(gpui::point(gpui::px(f32::from(b.left()) + x - TICK_W / 2.), gpui::px(y)), gpui::size(gpui::px(TICK_W), gpui::px(TICK_H)));
                        window.paint_quad(gpui::fill(quad, mark).corner_radii(gpui::px(TICK_W / 2.)));
                    },
                )
                .size_full(),
            ),
        )
    });
    div()
        .id(gpui::ElementId::Name(sel.into()))
        .debug_selector(move || id)
        .flex_none()
        .h(u(METER_H))
        .px(u(ROW_X))
        .flex()
        .items_center()
        .gap(u(ROW_GAP))
        .tooltip(Tooltip::text(tip))
        .child(div().flex_none().w(u(label_w)).debug_selector(move || words_sel).child(nova_kit::typeface::parted(words_, Role::SECONDARY, t.text2).whitespace_nowrap()))
        .child(bar)
        .child(end(value_sel, figures(format!("{}%", (used * 100.).round()), Role::SECONDARY, t.text2).min_w(u(METER_VALUE_W)).flex().justify_end()))
}

/// A window's words and hover: "Weekly | Opus", then what is used and when it resets.
pub(super) fn window_tip(w: &LimitWindow, now: i64) -> String {
    let words = super::details::window_words(&w.label).replace(SEP, " ");
    let used = w.used_pct.round();
    match w.resets_at.filter(|r| *r > now) {
        Some(r) => format!("{words}: {used}% used, resets in {}", crate::pages::home::limits::span((r - now) / 60_000)),
        None => format!("{words}: {used}% used"),
    }
}

/// Usage: the windows of the plan and model the thread runs on, each a bar of what is used with its pace tick. Every
/// label whole: the words' column is as wide as the longest.
fn usage(r: &Run, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let t = cx.theme().clone();
    if r.windows.is_empty() {
        return Vec::new();
    }
    let mut out = vec![head(USAGE, "Usage", None, view, window, cx).into_any_element()];
    if folded(USAGE) {
        return out;
    }
    let labels: Vec<String> = r.windows.iter().map(|w| super::details::window_words(&w.label)).collect();
    let label_w = labels.iter().map(|l| text_width(&l.replace(SEP, "  "), Role::SECONDARY, window)).fold(0., f32::max).ceil() + sp_1;
    let now = nova_data::now_ms();
    for w in &r.windows {
        let p = pace(w, now);
        out.push(meter(format!("obs-window-{}", w.id), super::details::window_words(&w.label).into(), label_w, (w.used_pct / 100.) as f32, bar_ink(w, now, &t), p.map(|p| p.elapsed), window_tip(w, now), cx).into_any_element());
    }
    out
}

/// The usage meter's thin quiet bar ([`crate::pages::foundations::usage_corner::quiet_bar`]), `share` full in `ink`,
/// marked at `tick` (where a window's clock stands, or where the CLI compacts), `tip` on its hover alone (none while
/// the meter cannot say): the bar of the card's and Details' Context and of the side panel's meters. Named `{sel}-bar`, its mark `{sel}-tick`.
pub(super) fn bar_line(sel: &str, share: f32, ink: Hsla, tick: Option<f32>, tip: Option<SharedString>, cx: &App) -> Stateful<Div> {
    use nova_kit::overlays::KitTooltip;
    let mark = cx.theme().text1;
    let (bar_sel, tick_sel) = (format!("{sel}-bar"), format!("{sel}-tick"));
    let tick = tick.map(|at| {
        let spot = div().flex_none().ml(u(-TICK_W / 2.)).w(u(TICK_W)).h(u(TICK_H)).rounded_full().bg(mark).debug_selector(move || tick_sel);
        div().absolute().top_0().left_0().size_full().flex().items_center().child(div().flex_none().w(gpui::relative(at))).child(spot)
    });
    div()
        .id(gpui::ElementId::Name(bar_sel.clone().into()))
        .debug_selector(move || bar_sel)
        .relative()
        .h(u(TICK_H))
        .flex()
        .items_center()
        .when_some(tip, |d, tip| d.kit_tooltip(tip))
        .child(crate::pages::foundations::usage_corner::quiet_bar(share, ink, cx))
        .children(tick)
}

/// The Context section's lines, for the card and Details alike, read as a plan window's meter: one bar over the whole
/// window with a tick where the CLI compacts, the share of the room used before then at its end, the counts on the
/// bar's hover alone; and `compact` (Compact context) on its own line. `sel` leads every selector; `x` is the block's
/// side inset.
pub(super) fn context_lines(sel: &'static str, f: Fill, x: f32, compact: Option<AnyElement>, cx: &App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let figure = format!("{sel}-figure");
    let line = div()
        .flex_none()
        .h(u(METER_H))
        .flex()
        .items_center()
        .gap(u(ROW_GAP))
        .child(bar_line(sel, f.bar(), f.ink(&t), f.tick(), Some(f.words().into()), cx).flex_1().min_w_0())
        .child(figures(f.figure(), Role::SECONDARY, t.text2).min_w(u(METER_VALUE_W)).flex().justify_end().debug_selector(move || figure));
    div().id(sel).debug_selector(move || sel.into()).flex_none().px(u(x)).flex().flex_col().child(line).children(compact.map(|c| div().flex().child(c)))
}

/// Context, its own section after Usage: its head says the word, then [`context_lines`]. Before a run said how full it
/// is, the model's window with nothing used; Compact context only where the thread's CLI compacts its own session and
/// something is there to compact.
fn context(r: &Run, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let t = cx.theme().clone();
    let Some(f) = r.context else { return Vec::new() };
    let count = folded(CONTEXT).then(|| figures(f.figure(), Role::CAPTION, t.text3).flex_none().into_any_element());
    let mut out = vec![head(CONTEXT, "Context", count, view, window, cx).into_any_element()];
    if folded(CONTEXT) {
        return out;
    }
    let host = view.clone();
    let compact = (r.compacts && f.used > 0).then(|| {
        let word = nova_kit::controls::Button::quiet_text("obs-compact-button", super::strip::COMPACT).on_click(move |_, _, cx| host.update(cx, |v, cx| v.compact(cx)));
        div().id("obs-compact").flex_none().debug_selector(|| "obs-compact".into()).child(word).into_any_element()
    });
    out.push(context_lines("obs-context", f, ROW_X, compact, cx).into_any_element());
    out
}

/// Every section in order, apart by air.
fn sections(r: &Run, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let parts: Vec<(&'static str, Vec<AnyElement>)> = vec![
        ("obs-workspace", scripts(r, window, cx)),
        ("obs-version-control", version_control(r, view, window, cx)),
        ("obs-servers", if r.servers.is_empty() { Vec::new() } else { servers(r, view, window, cx) }),
        ("obs-lineage", if r.children.is_empty() { Vec::new() } else { lineage(r, view, window, cx) }),
        ("obs-usage", usage(r, view, window, cx)),
        ("obs-context-section", context(r, view, window, cx)),
    ];
    // The labelled sections stand apart from the block on top and from each other.
    let labelled = |sel: &str| matches!(sel, "obs-servers" | "obs-lineage" | "obs-usage" | "obs-context-section");
    parts
        .into_iter()
        .filter(|(_, rows)| !rows.is_empty())
        .map(|(sel, rows)| section(sel, rows).when(labelled(sel), |d| d.mt(u(BLOCK_GAP - SECTION_GAP))).into_any_element())
        .collect()
}

/// The card's head: the thread's place ([`Place`]: the device's icon, then its folder's path, the whole path on
/// hover), Open in, and `end` (put away, or nothing).
fn card_head(r: &Run, end: Option<AnyElement>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let path = r.repo.as_ref().map(|p| p.path.to_string());
    let place = r.place();
    let open_in = super::side::head_button(
        "obs-open-in",
        "folder-open",
        "Open in Finder",
        move |_, cx| {
            if let Some(p) = path.as_deref() {
                cx.reveal_path(std::path::Path::new(p));
            }
        },
        window,
        cx,
    );
    let glyph = format!("obs-place-icon-{}", place.icon);
    div()
        .id("obs-computer")
        .debug_selector(|| "obs-head".into())
        .flex_none()
        .h(u(ROW_H))
        .pl(u(ROW_X))
        .flex()
        .items_center()
        .gap(u(ROW_GAP))
        .tooltip(Tooltip::text(place.tip()))
        .child(div().flex_none().debug_selector(move || glyph).child(icon(place.icon, ICON, t.text3)))
        .child(named("obs-place-words".into(), place.words(), Role::SECONDARY, t.text1))
        .child(div().flex_none().flex().items_center().gap(u(sp_1)).child(open_in).children(end))
}

/// Where the card's list is cut, as it stands after the last layout: above its first row, below its last.
pub fn cut() -> (bool, bool) {
    SCROLL.with(|s| {
        let (at, max) = (-f32::from(s.offset().y), f32::from(s.max_offset().y));
        (at > 1., at < max - 1.)
    })
}

/// The card's surface (a lighter grey and a shadow backdrop both read
/// wrong): the page's own ground and the chat box's hairline, no shadow.
fn surface(d: Div, t: &Theme) -> Div {
    d.rounded(u(CARD_R)).border(hair(1.)).border_color(t.border_composer).bg(t.bg)
}

/// The card: its head, then every section, scrolling under the head when taller than its room.
fn card_body(r: &Run, sel: &'static str, end: Option<AnyElement>, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let t = cx.theme().clone();
    let scroll = SCROLL.with(|s| s.clone());
    if staged().is_some_and(|s| s.scrolled) {
        scroll.scroll_to_bottom();
    }
    // Coordinator's r3 review: a card taller than its room scrolls under its head, a soft fade where it is cut. The
    // fades paint after the list's layout, so they stand right on the first frame and at every scroll.
    let ground = t.bg;
    let fades = gpui::canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (above, below) = cut();
            let h = gpui::px(FADE_H);
            let (clear, solid) = (gpui::linear_color_stop(ground.opacity(0.), 0.), gpui::linear_color_stop(ground, 1.));
            if above {
                let top = gpui::Bounds::new(b.origin, gpui::size(b.size.width, h));
                window.paint_quad(gpui::fill(top, gpui::linear_gradient(0., clear, solid)));
            }
            if below {
                let foot = gpui::Bounds::new(gpui::point(b.origin.x, b.bottom() - h), gpui::size(b.size.width, h));
                window.paint_quad(gpui::fill(foot, gpui::linear_gradient(180., clear, solid)));
            }
        },
    )
    .absolute()
    .size_full();
    let id: SharedString = format!("{sel}-scroll").into();
    let list = div()
        .id(gpui::ElementId::Name(id.clone()))
        .debug_selector(move || id.to_string())
        .flex_shrink(1.)
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .child(div().flex().flex_col().gap(u(SECTION_GAP)).children(sections(r, view, window, cx)));
    let card = div().w(u(CARD_W)).flex_shrink(1.).min_h_0().max_h_full().flex().flex_col().overflow_hidden().px(u(CARD_PAD)).py(u(CARD_PAD_Y));
    surface(card, &t)
        .id(sel)
        .debug_selector(move || sel.into())
        .occlude()
        .child(card_head(r, end, window, cx))
        .child(div().relative().mt(u(SECTION_GAP)).flex_shrink(1.).min_h_0().flex().flex_col().child(list).child(fades))
}

/// Side: the chat in `root`, `area` wide, with its side panel at its right: the rows where there is room beside the
/// chat, else their glyph at the edge; nothing while the person hid it. Its Context row's run card stands over the chat
/// until put away.
pub fn wrap(v: &ThreadView, view: &Entity<ThreadView>, root: AnyElement, area: f32, panes: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    // A sub-thread opened in a panel beside another chat has the panel's width, not the page's: rows there would leave
    // its words a sliver, so it shows the column of icons.
    // A Pilot's chat never gives the rows their room: they stand only where the column's gutter holds them, else the
    // column over the gutter; with no gutter for even the column, the column takes its strip (over the chat it covered
    // the chat's words), unless panes stand beside the chat (`panes`): they take the panel's place, as Details does,
    // and the chat keeps the room its box has beside them.
    let coding = coding(v);
    let gutter = (area - nova_kit::units::chat_column(false)) / 2.;
    let room = on_page(v) && if coding { fits(area) } else { gutter >= CARD_ROOM };
    let full = room && !collapsed(v);
    let chat = div().flex_1().min_w_0().h_full().child(root);
    let out = div().relative().flex().flex_1().min_w_0().size_full().child(chat);
    let strip = gutter < RAIL_W;
    if !coding && strip && panes {
        return out.into_any_element();
    }
    let Some(list) = super::side_list::list(v, view, full, coding || strip, window, cx) else {
        return out.into_any_element();
    };
    let out = if full && coding { out.child(div().flex_none().w(u(card_pad(area, true))).h_full()).child(list) } else { out.child(list) };
    let card = (coding && peeking(v)).then(|| {
        let r = run(v, cx);
        floating(card_body(&r, "obs-card", Some(away_button(view, window, cx)), view, window, cx).into_any_element(), if full { 0. } else { RAIL_W })
    });
    out.children(card).into_any_element()
}

/// The card standing at the right (`right` more from the edge), just under the top bar, as tall as it is and never
/// past the floor's inset.
fn floating(card: AnyElement, right: f32) -> Div {
    // It paints over the chat: a layer of its own for the text-size sweep, as a popover's.
    let layer = div().absolute().top_0().left_0().size_full().debug_selector(|| "overlay-layer".into());
    div().absolute().top(u(CARD_INSET)).bottom(u(CARD_INSET)).right(u(right + CARD_INSET)).w(u(CARD_W)).flex().flex_col().child(layer).child(card)
}

/// The card's put away at its top right (easy to put away to its icon): the panel glyph in the secondary ink, plain to
/// find; the side panel's rows stand again.
fn away_button(view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let hs = hover_state(gpui::ElementId::Name("obs-hover-minimize".into()), window, cx);
    let h = hover_mix(&hs, window, cx);
    let host = view.clone();
    div()
        .id("obs-minimize")
        .debug_selector(|| "obs-minimize".into())
        .flex_none()
        .size(u(sp_14))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(ROW_R))
        .bg(mix(gpui::transparent_black(), t.hover, h))
        .cursor_pointer()
        .occlude()
        .on_hover(fade_listener(hs))
        .tooltip(Tooltip::text("Minimise"))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            peek(None);
            host.update(cx, |_, cx| cx.notify());
        })
        .child(icon("panel-right", ICON, mix(t.text2, t.text1, h)))
        .into_any_element()
}

/// One item on the line: its glyph, its word while there is room, its whole words on hover.
struct Item {
    sel: &'static str,
    lead: AnyElement,
    word: SharedString,
    tip: SharedString,
    /// Lower gives its word up first.
    give: u8,
    /// Its word may end in an ellipsis (the branch, the last to give way).
    shrinks: bool,
}

/// Under the chat box: the run's line. Short of room the words go in order (the computer, the server, the pull
/// request), leaving their glyphs; the branch shrinks last, to an ellipsis. Everything in the secondary ink.
pub fn line(v: &ThreadView, view: &Entity<ThreadView>, gutter: f32, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if !line_on(v) {
        return None;
    }
    let r = run(v, cx);
    let t = cx.theme().clone();
    let ink = t.text2;
    let open = nova_kit::overlays::is_open(POP, cx);
    let slot = LINE_SLOT.with(Clone::clone);
    if OPEN.with(Cell::get) && !open {
        match slot.rect(cx) {
            Some(anchor) => {
                OPEN.with(|o| o.set(false));
                LINE_WAIT.with(|w| w.reset());
                let (host, at) = (view.clone(), slot.clone());
                window.defer(cx, move |w, cx| open_pop(&host, anchor, at, w, cx));
            }
            // A line never laid out (hidden, 0 high) gives up its card after a few frames.
            None => {
                if !LINE_WAIT.with(|w| w.retry(window)) {
                    OPEN.with(|o| o.set(false));
                    LINE_WAIT.with(|w| w.reset());
                }
            }
        }
    }
    let n = running(&r);
    let mut items = vec![Item { sel: "obs-line-computer", lead: icon(r.machine, ICON, ink).into_any_element(), word: r.computer.clone(), tip: r.computer.clone(), give: 0, shrinks: false }];
    if let Some(repo) = r.repo.as_ref() {
        let branch = repo.branch.clone().unwrap_or_else(|| repo.name.clone());
        let diff = repo.diff.map(|(p, m)| format!("{SEP}+{p} \u{2212}{m}")).unwrap_or_default();
        items.push(Item { sel: "obs-line-branch", lead: icon("git-branch", ICON, ink).into_any_element(), word: branch.clone(), tip: format!("{}{SEP}{branch}{diff}", repo.name).into(), give: 9, shrinks: true });
    }
    if let Some(p) = r.prs.iter().find(|p| p.state == PrState::Open).or(r.prs.first()) {
        let word: SharedString = p.number.map(|n| format!("#{n}")).unwrap_or_else(|| p.title.to_string()).into();
        items.push(Item { sel: "obs-line-pr", lead: icon(p.state.glyph(), ICON, p.state.ink(&t)).into_any_element(), word, tip: format!("{}{SEP}{}", p.title, p.state.word()).into(), give: 2, shrinks: false });
    }
    if let Some(s) = r.servers.first() {
        let port: SharedString = s.at.rsplit(':').next().map(|p| format!(":{p}")).unwrap_or_else(|| s.at.to_string()).into();
        items.push(Item { sel: "obs-line-server", lead: glyph_box(icon("globe", ICON, ink)).into_any_element(), word: port, tip: format!("{}{SEP}{}", s.at, s.what).into(), give: 1, shrinks: false });
    }
    if n > 0 {
        items.push(Item { sel: "obs-line-lineage", lead: glyph_box(icon("agent", ICON, ink)).into_any_element(), word: n.to_string().into(), tip: format!("{n} sub-threads running").into(), give: 9, shrinks: false });
    }
    let column = nova_kit::units::chat_column(true).min(super::side::page_w(window) - 2. * gutter);
    let tail = MINI_BAR_W + sp_3 + text_width("100%", Role::META, window) + LINE_ITEM_GAP + SMALL;
    let avail = column - 2. * LINE_INSET - tail - LINE_ITEM_GAP;
    let width = |it: &Item, word: bool| ICON + if word { LINE_ICON_GAP + text_width(&it.word, Role::SECONDARY, window) } else { 0. };
    let mut keep: Vec<bool> = vec![true; items.len()];
    let need = |keep: &[bool]| items.iter().zip(keep).map(|(it, k)| if it.shrinks && *k { ICON + LINE_ICON_GAP + BRANCH_MIN } else { width(it, *k) }).sum::<f32>() + LINE_ITEM_GAP * (items.len() as f32 - 1.);
    let mut order: Vec<usize> = (0..items.len()).filter(|i| !items[*i].shrinks && items[*i].give < 9).collect();
    nova_data::sequence_core::sort::by_key(&mut order, |i| items[*i].give);
    for i in order {
        if need(&keep) <= avail {
            break;
        }
        keep[i] = false;
    }
    let held = staged().and_then(|s| s.tip);
    let host = view.clone();
    let k = turn_mix(gpui::ElementId::Name("obs-line-turn".into()), open, window, cx);
    let hs = hover_state(gpui::ElementId::Name("obs-line-hover".into()), window, cx);
    let h = hover_mix(&hs, window, cx);
    let last = items.len().saturating_sub(1);
    let left = div().flex_1().min_w_0().flex().items_center().gap(u(LINE_ITEM_GAP)).children(items.into_iter().zip(keep).enumerate().map(|(i, (it, word))| {
        let sel = it.sel;
        let (shrinks, w) = (it.shrinks, it.word.clone());
        let tip_words = it.tip.clone();
        div()
            .id(sel)
            .debug_selector(move || sel.into())
            .relative()
            .when(shrinks, |d| d.flex_shrink(1.).min_w(u(ICON + LINE_ICON_GAP + BRANCH_MIN)))
            .when(!shrinks, |d| d.flex_none())
            .flex()
            .items_center()
            .gap(u(LINE_ICON_GAP))
            .tooltip(Tooltip::text(it.tip))
            .child(it.lead)
            .when(word, |d| d.child(if shrinks { words(w, Role::SECONDARY, ink) } else { label(w, Role::SECONDARY, ink).flex_none().whitespace_nowrap() }))
            // A scene's held tooltip: the kit's, over the item, where the pointer's would sit; the right half's hang
            // from the item's right end, so a long one stays over the line.
            .when(held == Some(sel), |d| {
                let tip = div().absolute().bottom_full().mb(u(sp_2)).debug_selector(move || format!("{sel}-tip"));
                let tip = if 2 * i >= last { tip.right_0() } else { tip.left_0() };
                d.child(tip.child(gpui::deferred(nova_kit::controls::tooltip(tip_words, cx)).with_priority(nova_kit::units::layer::TIP)))
            })
    }));
    let c = r.context;
    let right = c.map(|c| {
        div()
            .id("obs-line-context")
            .debug_selector(|| "obs-line-context".into())
            .flex_none()
            .flex()
            .items_center()
            .gap(u(sp_3))
            .tooltip(Tooltip::text(c.words()))
            .child(div().w(u(MINI_BAR_W)).child(crate::pages::foundations::usage_corner::quiet_bar(c.bar(), c.ink(&t), cx)))
            .child(figures(c.figure(), Role::META, ink))
    });
    Some(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(u(LINE_FOOT))
            .flex()
            .justify_center()
            .px(u(gutter))
            .child(
                div()
                    .id("obs-line")
                    .debug_selector(|| "obs-line".into())
                    .relative()
                    .w_full()
                    .max_w(u(nova_kit::units::chat_column(true)))
                    .h(u(LINE_H))
                    .px(u(LINE_INSET))
                    .flex()
                    .items_center()
                    .gap(u(LINE_ITEM_GAP))
                    .rounded_full()
                    .bg(mix(gpui::transparent_black(), t.hover, h))
                    .cursor_pointer()
                    .on_hover(fade_listener(hs))
                    .on_click(move |_, w, cx| {
                        let Some(anchor) = slot.rect(cx) else { return };
                        open_pop(&host, anchor, slot.clone(), w, cx);
                    })
                    .child(LINE_SLOT.with(|s| s.probe()))
                    .child(left)
                    .children(right)
                    .child(nova_kit::icons::turned(icon("chevron-up", SMALL, ink), 180. * k)),
            )
            .into_any_element(),
    )
}

/// The line's card: a popover over the page (the kit's, so a press away or Escape puts it away), hung from the line's
/// right end, as wide as the card, scrolling past its most height or the room over the line.
fn open_pop(view: &Entity<ThreadView>, anchor: nova_kit::overlays::Rect, slot: nova_kit::overlays::AnchorSlot, window: &mut Window, cx: &mut App) {
    use nova_kit::overlays::{Align, Overlay, Placement as At, Side};
    let host = view.clone();
    let pop = Overlay::popover(POP, anchor, At::new(Side::Top, Align::End).gap(sp_2), move |w, cx| {
        let r = run(host.read(cx), cx);
        div().max_h(u(POP_MAX_H)).flex().flex_col().child(card_body(&r, POP, None, &host, w, cx)).into_any_element()
    })
    .follow(slot);
    nova_kit::overlays::open(pop, window, cx);
}
