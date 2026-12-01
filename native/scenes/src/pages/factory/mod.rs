//! Factory (501-507): the board (five columns) with Later as a collapsed strip under it (owner, Nov 5),
//! and the ticket view a card opens (spec, done-when checks, run trace, check output, approval,
//! conversation). The state is an app global so Home can open a ticket too.

pub mod ask;
pub mod board;
pub mod data;
mod later;
pub mod new_ticket;
pub mod real;
pub mod split;
mod ticket;

#[cfg(test)]
mod tests_interaction;
#[cfg(test)]
mod tests_real;

use std::cell::Cell;

use gpui::{div, App, Global, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::u;
use nova_shell::{HeaderTitle, Route};

use super::home::ui::{go, Who};
use nova_kit::icons::Mark;
use nova_kit::units::{sp_5};
use super::Page;
use data::{lint_output, sample, signup_conversation, CheckState, Status, Ticket, SIGNUP_FORM};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Board,
    Later,
    Ticket(i64),
    /// Needs you (1048): what the Pilots wait on, beside the board.
    Needs,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FactoryState {
    pub view: View,
    /// The list a ticket was opened from (the breadcrumb goes back to it).
    pub list: View,
    pub tickets: Vec<Ticket>,
    /// The Run card is shown (505).
    pub run_open: bool,
    /// Read from the person's factory store: moves go through it.
    pub real: bool,
    /// The Later strip under the board is open.
    pub later_open: bool,
    /// The Pilots and whether each is working now (the overview's team).
    pub pilots: Vec<(Who, bool)>,
    /// What waits on the person (Home's waiting list); `None` counts the board's Needs you column.
    pub waiting: Option<usize>,
    /// Columns opened past their first cards ("N more").
    pub expanded: Vec<data::Column>,
    /// The answer card above the prompt box.
    pub ask: Option<ask::AskCard>,
    /// The project whose board this is (1049), `None` for the whole board; the workspace's projects as (id, name).
    pub project: Option<String>,
    pub projects: Vec<(String, String)>,
    /// How the board draws (1049), kept per project: columns or one row per ticket, and tighter cards.
    pub layout: Layout,
    pub compact: bool,
}

/// The board's view option (1049): today's columns, the default, or a list grouped by status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Layout {
    #[default]
    Board,
    List,
}

impl Global for FactoryState {}

impl Default for FactoryState {
    fn default() -> Self {
        let pilots = if crate::pages::home::platform::empty_workspace() { Vec::new() } else { [Mark::Lead, Mark::Scout, Mark::Shipper].map(|m| (Who::Pilot(m), false)).to_vec() };
        Self { view: View::Board, list: View::Board, tickets: sample().tickets(), run_open: false, real: false, later_open: false, pilots, waiting: None, expanded: Vec::new(), ask: None, project: None, projects: sample_projects(), layout: Layout::Board, compact: false }
    }
}

/// The sample workspace's projects (owner, Nov 17 walk: each project is its own board, picked from a pill in the header).
/// A sample ticket belongs to the first project when its id is odd, else the second.
pub fn sample_projects() -> Vec<(String, String)> {
    vec![("web".into(), "Website launch".into()), ("app".into(), "Mobile app".into())]
}

/// Which sample project a sample ticket sits in.
pub fn sample_project_of(ticket_id: i64) -> &'static str {
    if ticket_id % 2 == 1 { "web" } else { "app" }
}

/// Picks a sample project (`None`: every project): the board shows that project's tickets only.
pub fn pick_sample_project(id: Option<&str>, cx: &mut App) {
    let s = cx.global_mut::<FactoryState>();
    s.project = id.map(str::to_string);
    s.tickets = sample().tickets().into_iter().filter(|t| id.is_none_or(|p| sample_project_of(t.id) == p)).collect();
    bump(cx);
    cx.refresh_windows();
}

/// How many times the board was read again: a board beside a chat reads its own rows again when this moves.
#[derive(Default)]
struct Epoch(u64);
impl Global for Epoch {}

pub fn epoch(cx: &App) -> u64 {
    cx.try_global::<Epoch>().map_or(0, |e| e.0)
}

pub(crate) fn bump(cx: &mut App) {
    cx.default_global::<Epoch>().0 += 1;
}

/// Project `project`'s tickets (`None`: every project's), whatever board Mission Control has picked: the person's store
/// on their data, else the sample (as the board holds it, moves included, when the board shows that project).
pub fn tickets_in(project: Option<&str>, cx: &mut App) -> Vec<Ticket> {
    let s = state(cx);
    match crate::pages::home::backend::back(cx).filter(|_| s.real) {
        Some(b) => real::tickets_in(&b, project),
        None => {
            let held = match (s.project.as_deref(), project) {
                (None, _) => true,
                (Some(a), Some(p)) => a == p,
                (Some(_), None) => false,
            };
            let from = if held { s.tickets } else { sample().tickets() };
            from.into_iter().filter(|t| project.is_none_or(|p| sample_project_of(t.id) == p)).collect()
        }
    }
}

impl FactoryState {
    /// No tickets.
    pub fn empty() -> Self {
        Self { tickets: Vec::new(), pilots: Vec::new(), ..Self::default() }
    }

    pub fn ticket(&self, id: i64) -> Option<&Ticket> {
        self.tickets.iter().find(|t| t.id == id)
    }

    fn ticket_mut(&mut self, id: i64) -> Option<&mut Ticket> {
        self.tickets.iter_mut().find(|t| t.id == id)
    }

    pub fn show(&mut self, v: View) {
        if let View::Ticket(id) = v {
            return self.open(id);
        }
        self.view = v;
        self.list = v;
        // Later is the strip under the board, opened.
        self.later_open |= v == View::Later;
    }

    pub fn open(&mut self, id: i64) {
        if self.ticket(id).is_some() {
            if !matches!(self.view, View::Ticket(_)) {
                self.list = self.view;
            }
            self.view = View::Ticket(id);
            self.run_open = false;
        }
    }

    pub fn back(&mut self) {
        self.view = self.list;
    }

    /// 502 "Start": a Later ticket joins the queue.
    pub fn start(&mut self, id: i64) {
        if let Some(t) = self.ticket_mut(id).filter(|t| t.status == Status::Later) {
            t.status = Status::Queued;
        }
    }

    /// Plan section 13, M4: the tickets `ids` take this order among themselves, each in the place one of them held, so
    /// the column they share reads in that order and every other ticket stays where it was.
    pub fn order(&mut self, ids: &[i64]) {
        let slots: Vec<usize> = self.tickets.iter().enumerate().filter(|(_, t)| ids.contains(&t.id)).map(|(i, _)| i).collect();
        let picked: Vec<Ticket> = ids.iter().filter_map(|id| self.tickets.iter().find(|t| t.id == *id).cloned()).collect();
        if picked.len() == slots.len() {
            for (slot, t) in slots.into_iter().zip(picked) {
                self.tickets[slot] = t;
            }
        }
    }

    /// A queued card dragged onto Later parks there.
    pub fn park(&mut self, id: i64) {
        if let Some(t) = self.ticket_mut(id).filter(|t| t.status == Status::Queued) {
            t.status = Status::Later;
        }
    }

    /// 506 "Fix it": the failed checks run again and the pilot goes back to building.
    pub fn fix(&mut self, id: i64) {
        if let Some(t) = self.ticket_mut(id) {
            let mut any = false;
            for c in t.checks.iter_mut().filter(|c| c.state == CheckState::Failed) {
                c.state = CheckState::Running;
                any = true;
            }
            if any {
                t.output = None;
                t.status = Status::Building;
            }
        }
    }

    /// 507 "Merge": a ticket that needs the person and passed every check is done.
    pub fn merge(&mut self, id: i64) {
        if let Some(t) = self.ticket_mut(id) {
            if t.status == Status::NeedsPerson && t.checks.iter().all(|c| c.state == CheckState::Passed) {
                t.status = Status::Done;
            }
        }
    }

    /// The reference scene `p`.
    pub fn preset(p: Preset) -> Self {
        let mut s = Self::default();
        match p {
            Preset::Board => {}
            Preset::List => s.layout = Layout::List,
            Preset::Compact => s.compact = true,
            Preset::Ask => {
                s.ask = Some(ask::AskCard {
                    question: "What is blocked right now?".into(),
                    answer: Some(Ok("Two tickets need you:\n\n- **Signup form** failed its lint check\n- **Footer links** needs a merge\n\nNothing else is stuck; Ada is building the rest.".into())),
                })
            }
            Preset::Later => s.show(View::Later),
            Preset::Needs => s.show(View::Needs),
            _ => s.open(SIGNUP_FORM),
        }
        let Some(pe) = s.ticket_mut(SIGNUP_FORM) else { return s };
        match p {
            Preset::Followup => pe.conversation = signup_conversation(),
            Preset::ChecksFailing => {
                pe.status = Status::Checking;
                pe.checks[1].state = CheckState::Failed;
                pe.output = Some(lint_output());
            }
            Preset::Approval => {
                pe.status = Status::NeedsPerson;
                for c in pe.checks.iter_mut() {
                    c.state = CheckState::Passed;
                }
                for st in pe.run.iter_mut().flat_map(|r| r.steps.iter_mut()) {
                    st.done = true;
                }
            }
            _ => {}
        }
        if p == Preset::RunTrace {
            s.run_open = true;
        }
        s
    }
}

/// The reference scenes (501-507).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Board,
    /// The board's view options (1049).
    List,
    Compact,
    Ask,
    Later,
    Ticket,
    Followup,
    RunTrace,
    ChecksFailing,
    Approval,
    /// 1048: the Needs you tab (Home's old Needs you and Control scenes lead here).
    Needs,
}

thread_local! {
    static PENDING: Cell<Option<Preset>> = const { Cell::new(None) };
}

/// A registry route: Factory, with `p` applied the next time the page draws.
pub fn scene(p: Preset) -> Route {
    // 636 contract: the sidebar's count is the Needs you list's — the sample's full list here, one the home preset's
    // when `home::scene` routes a preset through (it stages its own count last and wins).
    crate::fixtures::stage_home_count(crate::pages::home::HomeState::default().waiting.len());
    PENDING.with(|c| c.set(Some(p)));
    Route::Factory
}

/// The state, created on first use: a pending scene preset, the person's factory store in the running app (kept
/// live by `factory://changed`), else the sample.
pub fn state(cx: &mut App) -> FactoryState {
    if let Some(p) = PENDING.with(|c| c.take()) {
        cx.set_global(FactoryState::preset(p));
    }
    if !cx.has_global::<FactoryState>() {
        let s = match crate::pages::home::backend::back(cx) {
            Some(b) => real::start(&b, cx),
            None => FactoryState::default(),
        };
        cx.set_global(s);
    } else {
        crate::pages::home::backend::flush_if_dirty(crate::pages::home::backend::Area::Factory, cx);
    }
    cx.global::<FactoryState>().clone()
}

/// A move the person asked for: through the store on the person's board, else on the sample.
pub fn act(id: i64, what: &'static str, window: &mut Window, cx: &mut App) {
    if cx.global::<FactoryState>().real {
        return real::act_and_reload(id, what, window, cx);
    }
    update(window, cx, |s| match what {
        "start" => s.start(id),
        "park" => s.park(id),
        "send_back" => s.fix(id),
        _ => s.merge(id),
    });
}

/// Plan section 13, M4 (owner, Nov 20 2026: "everything in general should also be draggable, moveable"): card
/// `dragged` dropped on card `onto` in its own column takes `onto`'s place, after it when it came from above and before it
/// when from below. On the person's board the order is kept in their store, so a reload shows it.
pub fn reorder(dragged: i64, onto: i64, window: &mut Window, cx: &mut App) {
    let Some(s) = cx.try_global::<FactoryState>() else { return };
    let col = s.ticket(onto).and_then(|t| t.column());
    if dragged == onto || col.is_none() || s.ticket(dragged).and_then(|t| t.column()) != col {
        return;
    }
    let mut ids: Vec<i64> = data::columns(&s.tickets).into_iter().find(|(c, _)| Some(*c) == col).map(|(_, v)| v.iter().map(|t| t.id).collect()).unwrap_or_default();
    let (Some(from), Some(to)) = (ids.iter().position(|i| *i == dragged), ids.iter().position(|i| *i == onto)) else { return };
    ids.remove(from);
    ids.insert(to, dragged);
    if s.real {
        return real::order_and_reload(ids, window, cx);
    }
    update(window, cx, |s| s.order(&ids));
}

/// A ticket dropped on the board (`onto_later` false) or on the Later strip: a Later ticket starts, a queued one parks;
/// a ticket already on the line stays, with one plain line saying why.
pub fn dropped(id: i64, onto_later: bool, window: &mut Window, cx: &mut App) {
    let Some(status) = cx.try_global::<FactoryState>().and_then(|s| s.ticket(id)).map(|t| t.status) else { return };
    match (onto_later, status) {
        (false, Status::Later) => act(id, "start", window, cx),
        (true, Status::Queued) => act(id, "park", window, cx),
        (true, Status::Later) | (false, _) => {}
        (true, _) => crate::pages::home::backend::fail("Only a queued ticket moves to Later.", cx),
    }
}

/// The board's view option (1049): kept per project in the store on the person's board, else on the sample only.
pub fn set_view(layout: Layout, compact: bool, cx: &mut App) {
    if cx.global::<FactoryState>().real {
        real::set_view(layout, compact, cx);
        return cx.refresh_windows();
    }
    let s = cx.global_mut::<FactoryState>();
    (s.layout, s.compact) = (layout, compact);
    cx.refresh_windows();
}

pub fn update(window: &mut Window, cx: &mut App, f: impl FnOnce(&mut FactoryState)) {
    f(cx.default_global::<FactoryState>());
    bump(cx);
    window.refresh();
}

/// Review 8 (Nov 20 2026, "starting things should be easy from Mission Control: one plus starts a group chat, a Pilot
/// or a channel of people"): the plus before the tabs, and its menu's rows (id, glyph, words).
pub const START: [(&str, &str, &str); 3] = [("group", "users", "Group chat"), ("pilot", "spark", "Pilot"), ("channel", "hashtag", "Channel")];

/// What the plus's tip says.
pub const START_TIP: &str = "Start a group chat, a Pilot or a channel";

fn start_plus() -> gpui::AnyElement {
    let slot = nova_kit::overlays::AnchorSlot::new();
    let at = slot.clone();
    div()
        .id("mc-new-tip")
        .debug_selector(|| "mc-new".into())
        .relative()
        // R10k (review 10: "what does that plus do"): the tip says what it starts.
        .tooltip(nova_kit::overlays::Tooltip::text(START_TIP))
        .child(slot.probe())
        .child(nova_kit::controls::Button::icon_only("mc-new", "plus").on_click(move |_, window, cx| {
            let Some(anchor) = at.rect(cx) else { return };
            use nova_kit::overlays::{Lead, MenuEntry, MenuItem, Placement};
            let entries = START.iter().map(|&(id, glyph, words)| MenuEntry::Item(MenuItem::new(id, Lead::Icon(glyph), words).on_select(move |w, cx| start(id, w, cx)))).collect();
            nova_kit::overlays::open_menu("mc-new-menu", anchor, Placement::MENU, 200., entries, None, None, window, cx);
        }))
        .into_any_element()
}

/// What a row of the plus starts: a Pilot is hired on its own page; a group chat and a channel open New on that kind
/// (as the sidebar's pluses do).
pub fn start(what: &str, window: &mut Window, cx: &mut App) {
    match what {
        "pilot" => nova_shell::navigate(Route::SettingsPage("pilots/new".into()), window, cx),
        kind => {
            cx.set_global(nova_shell::sidebar::NewWant(Some(if kind == "channel" { "channel" } else { "group" })));
            nova_shell::navigate(Route::NewThread, window, cx)
        }
    }
}

/// Opens Needs you in full (Home's card shows five; docs/sidebar-clean-plan.md slice 4): what waits, what was asked
/// earlier, the running work and the controls.
pub fn open_needs(window: &mut Window, cx: &mut App) {
    update(window, cx, |s| s.show(View::Needs));
    go(Route::Factory, window, cx)
}

/// BRAND 10, 11 and 16: the board's name with its own icon, in the pill at the centre of the top bar.
fn mc_title() -> HeaderTitle {
    HeaderTitle::Room { icon: "mission-control", name: "Mission Control".into(), sub: None, within: None, tile: None }
}

/// Opens ticket `id` from anywhere (Home's Review, a card).
pub fn open(id: i64, window: &mut Window, cx: &mut App) {
    let real = state(cx).real;
    match crate::pages::home::backend::back(cx).filter(|_| real) {
        Some(b) => real::open(&b, id, cx),
        None => cx.global_mut::<FactoryState>().open(id),
    }
    go(Route::Factory, window, cx);
}

pub fn page(window: &mut Window, cx: &mut App) -> Page {
    let s = state(cx);
    match s.view {
        View::Ticket(id) if s.ticket(id).is_some() => ticket::page(&s, id, window, cx),
        // docs/sidebar-clean-plan.md slice 4: no tabs. Needs you is its own page (Home's card opens it); Routines lives
        // in Settings.
        View::Needs => {
            let body = crate::pages::home::needs(window, cx);
            // With nothing waiting the page draws no Needs you section, so the bar names none (minimal text: no
            // empty-state filler); what is left (Asked earlier, Running, Controls) heads itself.
            let waits = cx.try_global::<crate::pages::home::HomeState>().is_some_and(|s| !s.waiting.is_empty());
            let title = if waits { HeaderTitle::Plain("Needs you".into()) } else { HeaderTitle::Custom(div().into_any_element()) };
            Page { title, right: None, body }
        }
        _ => {
            let body = board::body(&s, window, cx);
            Page { title: mc_title(), right: Some(div().flex().items_center().gap(u(sp_5)).child(start_plus()).into_any_element()), body }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use data::{columns, Column};

    #[test]
    fn opening_a_ticket_and_going_back_returns_to_its_list() {
        let mut s = FactoryState::default();
        s.show(View::Later);
        s.open(SIGNUP_FORM);
        assert_eq!(s.view, View::Ticket(SIGNUP_FORM));
        s.run_open = true;
        s.open(105);
        assert!(!s.run_open, "a new ticket opens with its run folded");
        s.back();
        assert_eq!(s.view, View::Later);
        s.open(9999);
        assert_eq!(s.view, View::Later, "an unknown id opens nothing");
    }

    #[test]
    fn start_fix_and_merge_move_tickets_between_columns() {
        let mut s = FactoryState::default();
        let col = |s: &FactoryState, id: i64| s.ticket(id).unwrap().column();
        s.start(108);
        assert_eq!(col(&s, 108), Some(Column::Queued));
        assert_eq!(columns(&s.tickets)[0].1.len(), 2, "the queue has two now");
        s.start(SIGNUP_FORM);
        assert_eq!(col(&s, SIGNUP_FORM), Some(Column::Running), "only Later tickets start");
        s.fix(104);
        let t = s.ticket(104).unwrap();
        assert_eq!(t.column(), Some(Column::Running));
        assert!(t.output.is_none() && t.checks[1].state == CheckState::Running);
        s.merge(105);
        assert_eq!(col(&s, 105), Some(Column::Done));
        s.merge(SIGNUP_FORM);
        assert_eq!(col(&s, SIGNUP_FORM), Some(Column::Running), "a running ticket does not merge");
    }

    /// Every card draws one worker (owner, Nov 5): the sample has Pilots and plain models, never both on one ticket.
    #[gpui::test]
    fn every_card_draws_one_worker(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = scene(Preset::Board);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let s = cx.update(|_, cx| state(cx));
        let words: Vec<String> = s.tickets.iter().filter(|t| t.column().is_some()).map(|t| t.worker.words()).collect();
        assert!(words.iter().any(|w| w.starts_with("Pilot ")) && words.iter().any(|w| w.starts_with("Model ")), "{words:?}");
        for t in s.tickets.iter().filter(|t| t.column().is_some()) {
            assert!(cx.debug_bounds(Box::leak(format!("ticket-worker-{}", t.id).into_boxed_str())).is_some(), "card {} draws its worker", t.id);
            match &t.worker {
                data::Worker::Pilot(_) => assert_eq!(t.worker.model(), None, "a Pilot's ticket shows no model"),
                data::Worker::Model(m) => assert_eq!(t.worker.model().as_ref(), Some(m)),
            }
        }
    }

    fn drag(cx: &mut gpui::VisualTestContext, from: &'static str, to: &'static str) {
        use gpui::{point, px, Modifiers, MouseButton};
        cx.run_until_parked();
        let a = cx.debug_bounds(from).unwrap_or_else(|| panic!("{from} is drawn")).center();
        let b = cx.debug_bounds(to).unwrap_or_else(|| panic!("{to} is drawn")).center();
        cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(a + point(px(12.), px(12.)), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    /// Later sits under the board as a collapsed strip (owner, Nov 5), not a tab: a click opens it, a queued card dragged
    /// onto it parks, a Later row dragged onto the board starts, and a running card stays on the line.
    #[gpui::test]
    fn later_is_a_strip_under_the_board_and_tickets_drag_between_them(cx: &mut gpui::TestAppContext) {
        use gpui::Modifiers;
        cx.update(nova_kit::theme::init);
        let route = scene(Preset::Board);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("factory-view").is_none(), "no Board and Later switch");
        let strip = cx.debug_bounds("factory-later-strip").expect("the strip is drawn under the board");
        let lanes = cx.debug_bounds("factory-lanes").unwrap();
        assert!(strip.top() >= lanes.bottom(), "under the columns");
        assert!(cx.debug_bounds("later-row-108").is_none(), "collapsed at first");
        cx.simulate_click(strip.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("later-row-108").is_some(), "a click opens it");
        let status = |cx: &mut gpui::VisualTestContext, id: i64| cx.update(|_, cx| state(cx).ticket(id).unwrap().status);
        drag(cx, "later-row-108", "factory-lanes");
        assert_eq!(status(cx, 108), Status::Queued, "dropped on the board, it starts");
        drag(cx, "ticket-card-101", "factory-later");
        assert_eq!(status(cx, 101), Status::Later, "a queued card dropped on Later parks");
        drag(cx, "ticket-card-102", "factory-later");
        assert_eq!(status(cx, 102), Status::Building, "a running card stays on the line");
    }

    /// The ticket is a conversation you talk in (owner, Nov 5): its thread and composer on the left, Merge, its changes and
    /// checks beside it, and no Open thread that sends the person away.
    #[gpui::test]
    fn a_ticket_is_its_conversation_beside_its_changes_and_checks(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = scene(Preset::Approval);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("ticket-open-thread").is_none(), "no Open thread");
        let talk = cx.debug_bounds("ticket-talk").expect("the talk");
        let side = cx.debug_bounds("ticket-side").expect("beside it");
        assert!(side.left() >= talk.right() - gpui::px(1.), "the side is to the right of the talk");
        for part in ["ticket-action", "ticket-changes", "ticket-checks"] {
            let b = cx.debug_bounds(part).unwrap_or_else(|| panic!("{part} is drawn"));
            assert!(b.left() >= side.left() && b.right() <= side.right() + gpui::px(1.), "{part} sits beside the talk");
        }
        let merge = cx.debug_bounds("ticket-merge").expect("Merge in the same view");
        cx.simulate_click(merge.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| state(cx).ticket(SIGNUP_FORM).unwrap().status), Status::Done, "Merge works here");
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), Route::Factory, "and the person stays in Mission Control");
    }

    /// Contract change (docs/sidebar-clean-plan.md slice 4, owner Nov 20 2026: "the automations are important ...
    /// settings can view that"): Mission Control has no tabs, and the board's header holds only its plus. The Routines
    /// page has no sidebar row: Settings, Routines opens it.
    #[gpui::test]
    fn routines_open_in_settings_and_the_board_has_no_tabs(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = scene(Preset::Board);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("factory-board").is_some(), "control: the board");
        assert!(cx.debug_bounds("factory-tabs").is_none(), "no tabs");
        assert!(cx.debug_bounds("mc-new").is_some(), "the plus stays");
        assert!(nova.read_with(cx, |n, _| n.model.nav.iter().all(|x| x.route != Route::Automations)), "no Routines row");
        // The Routines page is reached from Settings, Routines: its button opens the page, which keeps its own New.
        cx.update(|w, cx| nova_shell::navigate(Route::SettingsPage("routines".into()), w, cx));
        cx.run_until_parked();
        let open = cx.debug_bounds("routines-open").expect("Manage routines in Settings, Routines");
        cx.simulate_click(open.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), Route::Automations, "the button opens the Routines page, not Settings again");
        assert!(cx.debug_bounds("auto-new").is_some(), "the page with its own New");
        assert!(cx.debug_bounds("factory-tabs").is_none(), "no tabs over it");
    }

    /// BRAND 10 and 16 (contract change, Nov 19: FB3 kept New ticket and the pills beside a title at the top left): the
    /// name is the centre pill, the tabs keep the right, and what the board makes and filters is a row over the board.
    #[gpui::test]
    fn the_name_is_the_centre_pill_and_the_boards_tools_sit_over_the_board(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = scene(Preset::Board);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        // Contract change (slice 4): the tabs are gone; the plus keeps the right.
        let plus = cx.debug_bounds("mc-new").expect("the plus on the right");
        let pill = cx.debug_bounds("header-name-pill").expect("the name in its pill");
        assert!(pill.right() < plus.left(), "the pill is clear of the plus: {pill:?} vs {plus:?}");
        let board = cx.debug_bounds("factory-board").expect("the board");
        assert!(f32::from(pill.center().x - board.center().x).abs() < 2., "the name is centred over the page: {pill:?} vs {board:?}");
        for s in ["factory-new", "factory-view-pill"] {
            let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
            assert!(b.top() >= pill.bottom() && b.bottom() <= board.top(), "{s} sits in the row between the top bar and the board: {b:?}");
        }
    }

    /// Owner (Nov 17 walk, "where do you select the project?"): every project is its own board, picked from a pill that
    /// always shows in the header ("All projects" until one is picked); picking one shows only its tickets.
    #[gpui::test]
    fn the_project_pill_picks_one_boards_tickets(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = scene(Preset::Board);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("factory-project-pill").is_some(), "the project pill is drawn");
        let all = cx.update(|_, cx| cx.global::<FactoryState>().tickets.len());
        assert!(all > 3, "the whole board has tickets: {all}");
        cx.update(|_, cx| pick_sample_project(Some("web"), cx));
        cx.run_until_parked();
        let (web, ids) = cx.update(|_, cx| {
            let s = cx.global::<FactoryState>();
            (s.tickets.len(), s.tickets.iter().map(|t| sample_project_of(t.id)).collect::<Vec<_>>())
        });
        assert!(web > 0 && web < all, "one project's tickets: {web} of {all}");
        assert!(ids.iter().all(|p| *p == "web"), "only that project's tickets: {ids:?}");
        cx.update(|_, cx| pick_sample_project(None, cx));
        assert_eq!(cx.update(|_, cx| cx.global::<FactoryState>().tickets.len()), all, "All projects restores the board");
    }

    /// Audit r3 (BRAND 16, one quiet style): the project pill is the View pill's kit shape, not a hand-built box of its
    /// own (it was 28 high with corners 8 beside a 32 high full pill).
    #[gpui::test]
    fn the_project_pill_and_the_view_pill_are_one_shape(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = scene(Preset::Board);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let project = cx.debug_bounds("factory-project-pill").expect("the project pill");
        let view = cx.debug_bounds("factory-view-pill").expect("the View pill");
        assert_eq!(project.size.height, view.size.height, "one height: {project:?} vs {view:?}");
        assert_eq!(project.center().y, view.center().y, "one line: {project:?} vs {view:?}");
    }

    /// The board's header shows the team at a glance (owner, Nov 5): who works and who is idle, the tickets by column, and
    /// what waits on the person, whose click opens the ticket that needs them.
    #[gpui::test]
    fn the_board_opens_on_the_team_at_a_glance(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = scene(Preset::Board);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let o = cx.debug_bounds("factory-overview").expect("the overview");
        assert!(o.bottom() <= cx.debug_bounds("factory-lanes").unwrap().top(), "above the columns");
        assert!(cx.debug_bounds("crew-3").is_some() && cx.debug_bounds("crew-4").is_none(), "three Pilots and Sonnet on the line");
        let w = cx.debug_bounds("factory-waiting").expect("what waits on the person");
        cx.simulate_click(w.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| state(cx).view), View::Ticket(105), "it opens the ticket that needs them");
    }

    /// "<title> needs you" is an alert card (owner, 19:57Z: "1 waits on you" was not urgent enough as a pill): the
    /// waiting ticket's title and one action, Review, which opens it.
    #[gpui::test]
    fn what_waits_on_the_person_is_an_alert_card_with_one_action(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(scene(Preset::Board), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let card = cx.debug_bounds("factory-waiting").expect("the alert card");
        let title = cx.debug_bounds("factory-waiting-title-105").expect("the waiting ticket's title on the card");
        let open = cx.debug_bounds("factory-waiting-open").expect("its one action");
        assert!(card.contains(&title.center()) && card.contains(&open.center()), "both on the card");
        assert!(card.size.height >= gpui::px(32.), "a card, not a pill: {card:?}");
        cx.simulate_click(open.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| state(cx).view), View::Ticket(105), "Review opens the ticket");
    }

    /// A failed check rests as a calm ring and its word; its X shows only while its row is hovered (owner, 19:57Z).
    #[gpui::test]
    fn a_failed_checks_x_shows_only_on_hover(cx: &mut gpui::TestAppContext) {
        use gpui::Modifiers;
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(scene(Preset::ChecksFailing), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| state(cx).ticket(SIGNUP_FORM).unwrap().checks[1].state), CheckState::Failed, "Lint clean failed");
        assert!(cx.debug_bounds("check-row-1").is_some(), "the failed row");
        assert!(cx.debug_bounds("check-x-1").is_none(), "no X at rest");
        let row = cx.debug_bounds("check-row-1").unwrap();
        cx.simulate_mouse_move(row.center(), None, Modifiers::none());
        cx.run_until_parked();
        let x = cx.debug_bounds("check-x-1").expect("the hover reveals the X");
        assert!(x.left() > row.center().x && x.right() <= row.right(), "beside the row, at its end: {x:?} in {row:?}");
        assert!(cx.debug_bounds("check-x-0").is_none(), "a passed check has no X");
    }

    #[test]
    fn presets_draw_the_reference_states() {
        let fail = FactoryState::preset(Preset::ChecksFailing);
        let pe = fail.ticket(SIGNUP_FORM).unwrap();
        assert_eq!(pe.status_word(), "Checks failed");
        assert!(pe.output.is_some());
        let ok = FactoryState::preset(Preset::Approval);
        assert_eq!(ok.ticket(SIGNUP_FORM).unwrap().status_word(), "Needs you");
        assert!(FactoryState::preset(Preset::RunTrace).run_open);
        assert_eq!(FactoryState::preset(Preset::Followup).ticket(SIGNUP_FORM).unwrap().conversation.len(), 2);
        assert_eq!(FactoryState::preset(Preset::Later).view, View::Later);
        assert_eq!(FactoryState::preset(Preset::Board).view, View::Board);
    }

    /// Owner, 00:54Z: "Factory cards in Running show no shimmer yet (they must, like chat)". Only work in progress
    /// shimmers, and the board draws it on a Running card.
    #[gpui::test]
    fn running_cards_shimmer_like_the_chats_working_lines(cx: &mut gpui::TestAppContext) {
        use data::Line;
        for l in [Line::Waiting, Line::Later, Line::Checks { passed: 1, total: 3 }, Line::ChecksFailed, Line::ApproveMerge, Line::Failed, Line::Merged, Line::NeedsYou] {
            assert!(!board::shimmers(l), "{l:?} rests");
        }
        assert!(board::shimmers(Line::Running));
        cx.update(nova_kit::theme::init);
        let route = scene(Preset::Board);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert!(Column::ALL.contains(&Column::Running));
        assert!(cx.debug_bounds("ticket-shimmer").is_some(), "a Running card's status line shimmers");
    }
}
