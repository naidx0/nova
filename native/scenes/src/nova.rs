//! The root view: the frame (sidebar, header, page) and the navigation between pages.

use std::cell::Cell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{div, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, MouseButton, NavigationDirection, ParentElement, Pixels, Point, Render, Size, Styled, Window};
use nova_kit::icons::{self, Mark};
use nova_kit::motion::{self, ease, Transition};
use nova_kit::typeface::{ui_features, UI};
use nova_kit::{ActiveTheme, Mode, Theme};
use nova_shell::{frame_main, header, main_column, sidebar, Chrome, Route, SidebarEvents, SidebarModel};

use crate::fixtures;
use crate::pages;
use crate::pages::foundations::{self, onboarding::Flow};

/// How far right of its place (CSS px) a deeper level's view starts (spec 4.7: 24 px in from the
/// right; the way back starts the same distance left).
const NAV_SLIDE: f32 = 24.0;

/// The levels a move deeper crosses (spec 4.7): a channel's thread and a Settings sub-page sit one
/// level below their page; a surface keeps its host page's level (its pane slides on its own edge).
fn depth(route: &Route) -> u8 {
    match route {
        Route::Thread(..) | Route::SettingsPage(_) => 1,
        Route::Surface(host, _) => depth(host),
        _ => 0,
    }
}

/// Some(+1) when `to` is a level deeper than `from`, Some(-1) when it is a level back up, else
/// None — a sideways move keeps the `PAGE` rise.
fn deeper_move(from: &Route, to: &Route) -> Option<f32> {
    match depth(to).cmp(&depth(from)) {
        std::cmp::Ordering::Greater => Some(1.0),
        std::cmp::Ordering::Less => Some(-1.0),
        std::cmp::Ordering::Equal => None,
    }
}

/// A page's entrance after a route change (Settings FPS, Nov 24): the page is drawn at rest and a veil of the window's
/// ground over it fades away, the same pixels as the page's own fade over that ground. The veil is a loop on the
/// column's stage, so its frames redraw the veil alone and the page is built once, not on every frame of the fade.
pub(crate) fn veil(tr: Transition) -> gpui::Div {
    motion::stand_in(div().absolute().top_0().left_0().size_full().debug_selector(|| "page-veil".into()), move |size, window, cx| {
        let fill = div().bg(cx.theme().bg.opacity(1.0 - tr.tick(window, cx)));
        match size {
            Some(s) => fill.w(s.width).h(s.height),
            None => fill.size_full(),
        }
        .into_any_element()
    })
}

/// How many routes the history keeps (#1234): the oldest falls off past it.
pub const HISTORY_CAP: usize = 50;

/// Where the person has been (#1234): every route drawn, oldest first, and the one shown. A move from the middle drops
/// what was ahead of it, as a browser does.
#[derive(Default)]
pub(crate) struct History {
    list: Vec<Route>,
    at: usize,
    /// The shown entry was reached by a step: if it opens as another route (`chat::canonical`, a Settings page), that
    /// route replaces it rather than being pushed after it (a push would leave Back looping on the rewritten entry).
    stepped: bool,
    /// Monotonic counter bumped on every mutation so `Nova::render` caches back/forward liveness.
    gen: u64,
}

impl History {
    /// The route drawn now: kept unless it is the one already shown (a step back or forward lands on its own entry).
    fn visit(&mut self, r: &Route) {
        let stepped = std::mem::take(&mut self.stepped);
        if self.list.get(self.at) == Some(r) {
            return;
        }
        self.gen = self.gen.wrapping_add(1);
        if stepped && self.at < self.list.len() {
            self.list[self.at] = r.clone();
            self.dedupe();
            return;
        }
        self.list.truncate(self.at + 1);
        self.list.push(r.clone());
        if self.list.len() > HISTORY_CAP {
            self.list.remove(0);
        }
        self.at = self.list.len() - 1;
    }

    /// The route `by` entries back (negative) or forward, now shown, counting only the entries `live` keeps (a thread
    /// deleted or archived since is stepped over); `None` past either end, and nothing moves.
    fn step(&mut self, by: isize, live: impl Fn(&Route) -> bool) -> Option<Route> {
        let (dir, mut left, mut i) = (by.signum(), by.unsigned_abs(), self.at);
        while left > 0 {
            i = i.checked_add_signed(dir).filter(|i| *i < self.list.len())?;
            if live(&self.list[i]) {
                left -= 1;
            }
        }
        (i != self.at).then(|| {
            self.at = i;
            self.stepped = true;
            self.gen = self.gen.wrapping_add(1);
            self.list[i].clone()
        })
    }

    /// Drops every entry for `r` (a thread just deleted or archived), so the chevrons dim when only it was that way.
    pub(crate) fn forget(&mut self, r: &Route) {
        if self.list.is_empty() {
            return;
        }
        self.gen = self.gen.wrapping_add(1);
        let shown = self.list.get(self.at).cloned();
        // The shown entry going too counts as one before it: the history then stands on the entry before it.
        let before = self.list[..=self.at.min(self.list.len().saturating_sub(1))].iter().filter(|x| *x == r).count();
        self.list.retain(|x| x != r);
        self.at = self.at.saturating_sub(before).min(self.list.len().saturating_sub(1));
        if shown.as_ref() == Some(r) {
            self.stepped = false;
        }
        self.dedupe();
    }

    /// Two neighbouring entries for the same route are one stop: the later goes, keeping the shown one where it is.
    fn dedupe(&mut self) {
        let mut i = 1;
        while i < self.list.len() {
            if self.list[i] == self.list[i - 1] {
                self.list.remove(i);
                if self.at >= i {
                    self.at -= 1;
                }
            } else {
                i += 1;
            }
        }
    }

    /// Whether a step back, and a step forward, lands somewhere: an entry `live` keeps lies that way (an archived
    /// thread is kept for Undo but stepped over, so it alone leaves the chevron dim).
    pub(crate) fn can(&self, live: impl Fn(&Route) -> bool) -> (bool, bool) {
        let at = self.at.min(self.list.len());
        (self.list[..at].iter().any(&live), self.list.iter().skip(at + 1).any(&live))
    }
}

/// Scene-only state the reference shows frozen (a hover card open, a slider mid-drag).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneFlags {
    /// 102: the link card popover over the messages (hover on the doc chip).
    pub link_card: bool,
}

pub struct Nova {
    pub route: Route,
    /// The route moved by Alt+Up or Alt+Down through the sidebar: the keyboard stays with the walk, not the chat box.
    keyed: bool,
    pub chrome: Chrome,
    pub collapsed: Vec<bool>,
    pub flags: SceneFlags,
    /// BRAND 18: Settings is one sheet over the screen it was opened from. Set by the app and the scene renderer, a
    /// settings route this view starts on (a restored route, a deep link, a scene) opens that sheet over Home instead
    /// of drawing the page by itself. Off, the page draws alone, which is how the page tests hold its layout.
    pub settings_sheet: bool,
    pub(crate) model: SidebarModel,
    /// The onboarding flow while it runs (first launch, the palette, scenes 010 to 012).
    pub onboarding: Option<Entity<Flow>>,
    /// The foundations scene whose overlay was opened (`Route::Foundation`).
    staged: Option<&'static str>,
    /// The route drawn last frame: leaving it closes the open popover or sheet (toasts stay).
    drawn: Option<Route>,
    /// The route drawn before that one: returning to it is a move back.
    before: Option<Route>,
    /// +1 for a move forward (or deeper), -1 for a move back: which way the entrance slides.
    page_dir: f32,
    /// A move to a deeper level slides the new view in sideways (spec 4.7); other changes rise.
    page_slide: bool,
    /// #1036: a move between two Settings pages beside the rail: only the content pane fades and rises, the rail stays.
    page_pane: bool,
    /// Overlays opened up to the last frame (one opened after the route changed stays open).
    seen_opens: u64,
    /// The root's focus, so app-wide keys arrive when nothing else has focus.
    pub(crate) focus: Option<FocusHandle>,
    /// Offscreen shots: where the canvas sits in the window and how big it is (zoomed pixels).
    pub offset: Point<Pixels>,
    pub canvas: Option<Size<Pixels>>,
    /// The sidebar follows the store (real data): read once, then again on the events that move it.
    data: Option<Option<gpui::Subscription>>,
    /// The content area's entrance after a route change or the end of onboarding: it fades and rises into place.
    page_in: Option<Transition>,
    was_onboarding: bool,
    /// The sidebar's selection gliding from the row it left to the new one (the sidebar draws no selection meanwhile).
    glide: Option<(Row, Row, Transition)>,
    /// The page column (header and body) as a view of its own, reused as drawn on frames only another part asked for.
    main: Option<Entity<Main>>,
    /// Nova was notified since the page column last drew: it draws again (whatever changed, the page may show it).
    page_stale: bool,
    /// The column was notified with Nova, before the frame: it is dirty and draws again through its cache.
    page_told: bool,
    stale_sub: Option<gpui::Subscription>,
    /// The route last checked for what it opens as now (`chat::canonical`); `None` checks again.
    checked: Option<Route>,
    /// Back and forward (#1234).
    pub(crate) history: History,
    /// The trackpad swipe and the held mouse button (W8b).
    swipe: Rc<Swipe>,
    /// Coalesces bursts of sidebar-relevant bus events into one deferred rebuild per tick.
    sidebar_dirty: bool,
    /// Bumped on every sidebar rebuild so cached back/forward liveness invalidates on archive/spawn events.
    pub(crate) sidebar_rev: u64,
    /// Cached `(history.gen, sidebar_rev, (can_back, can_forward))` so `render()` does not lock `api.store` every frame.
    history_can_cache: Option<(u64, u64, (bool, bool))>,
    /// Observes window activation so returning to Nova restores keyboard focus to the active chat composer.
    active_sub: Option<gpui::Subscription>,
    /// True while a bare full-window flow (onboarding, bare page) covers the shell instead of a chat surface.
    bare_open: bool,
    /// The thread from another of the person's computers open here, watched live while it stays open: the watch ends
    /// when the route leaves it or the window closes (`real::hold_remote`).
    remote: Option<(i64, nova_data::seq_shell::peers::env::ThreadWatch)>,
}

/// How far (px) a two-finger swipe must travel sideways before it steps the history.
const SWIPE_STEP: f32 = 80.0;

/// A horizontal two-finger swipe on a trackpad (W8b): once the sideways travel passes [`SWIPE_STEP`] and clearly outweighs
/// the vertical, it asks for one step back (fingers moving right) or forward, then waits for the gesture to end. A held
/// mouse button (a selection being dragged) holds it off.
#[derive(Default)]
struct Swipe {
    dx: Cell<f32>,
    dy: Cell<f32>,
    done: Cell<bool>,
    held: Cell<bool>,
}

impl Swipe {
    /// One scroll step of `(dx, dy)` px in `phase`; `Some(-1)` goes back, `Some(1)` forward.
    fn feed(&self, dx: f32, dy: f32, phase: gpui::TouchPhase) -> Option<isize> {
        use gpui::TouchPhase::*;
        if matches!(phase, Started | Ended | Cancelled) {
            self.dx.set(0.); self.dy.set(0.); self.done.set(false);
            if phase != Started {
                return None;
            }
        }
        if self.held.get() || self.done.get() {
            return None;
        }
        self.dx.set(self.dx.get() + dx);
        self.dy.set(self.dy.get() + dy);
        let (x, y) = (self.dx.get(), self.dy.get());
        if x.abs() >= SWIPE_STEP && x.abs() > 2.0 * y.abs() {
            self.done.set(true);
            return Some(if x > 0.0 { -1 } else { 1 });
        }
        None
    }
}

thread_local! {
    static PAGE_RENDERS: Cell<usize> = const { Cell::new(0) };
    static CAME_FROM: std::cell::RefCell<Option<Route>> = const { std::cell::RefCell::new(None) };
}

/// Scenes (#1234's shot): the next root's history starts on `r`, before its own route, so its Back chevron is live.
pub(crate) fn stage_came_from(r: Route) {
    CAME_FROM.with(|c| *c.borrow_mut() = Some(r));
}

/// How many times the page column (header and body) has been built so far on this thread (tests count them).
pub fn page_renders() -> usize {
    PAGE_RENDERS.with(Cell::get)
}

/// The page column: the route's page under its header. A cached view, so a frame that only the overlay layer (a
/// popover's fade, a menu's hover), a toast or the sidebar's loops asked for reuses the page as drawn instead of
/// building it again: opening a dropdown draws the layer, not the whole window (T6). It draws again when Nova is
/// notified, when the route, the flags or the chrome change, while the page fades in, when an entity it read
/// notifies, and on GPUI's refreshes. The loops that redraw on their own (a working thread's) are not inside it: the
/// page hands their stages over and Nova draws them above the column, so a loop frame never draws the page (a view
/// re-rendered inside a cached view re-renders every cached view it holds).
pub struct Main {
    route: Route,
    flags: SceneFlags,
    chrome: Chrome,
    page_in: Option<Transition>,
    page_dir: f32,
    /// Sideways (deeper nav) instead of the vertical rise.
    page_slide: bool,
    /// Only the Settings content pane enters (#1036): the column draws the page at rest and the pane takes the fade.
    page_pane: bool,
    /// The column's own loops.
    stage: motion::Stage,
    /// Every live stage of the column's last render (its own first), drawn by Nova above it.
    stages: motion::Stages,
}

impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        PAGE_RENDERS.with(|c| c.set(c.get() + 1));
        // The column's own loops (the header's spinner, a page's shimmer) go to its stage, the loop views in it (a
        // working thread's) hand theirs over: Nova draws them all above the column.
        self.stage.clear();
        let stage = self.stage.live();
        let (route, flags, chrome) = (self.route.clone(), self.flags, self.chrome);
        let entering = self.page_in.filter(Transition::active);
        let pane = entering.filter(|_| self.page_pane);
        // A fade (not the deeper slide) is the veil over the body, staged with the page's own loops.
        let fade = entering.filter(|_| !self.page_pane && !self.page_slide);
        let (head, page, veiled, mut stages) = stage.scope("main", || {
            let (page, stages) = pages::settings::with_pane_in(pane, || pages::live_page(&route, flags, window, cx));
            // While an agent drives this computer, any page's top bar carries the take-over.
            let right = crate::takeover::beside(page.right, window, cx);
            (header(page.title, right, chrome, window, cx), page.body, fade.map(veil), stages)
        });
        stages.insert(0, stage);
        self.stages.set(stages);
        let body = match (entering.filter(|_| !self.page_pane && self.page_slide), veiled) {
            // A deeper move slides the new view in from the side (built each frame: it moves).
            (Some(tr), _) => {
                let p = tr.tick(window, cx);
                let x = tr.offset(NAV_SLIDE * self.page_dir, cx);
                div().size_full().relative().left(nova_kit::u(x)).opacity(p).child(page).into_any_element()
            }
            (None, Some(veil)) => div().size_full().relative().child(page).child(veil).into_any_element(),
            (None, None) => page,
        };
        main_column(head, body)
    }
}

/// A sidebar row's box in the sidebar (CSS px), and whether it is a Direct row (its own fill).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    dm: bool,
}

/// The row the sidebar selects for `route`, on the shell's layout (`nova_shell::sidebar`: nav rows from the platform
/// helper's `nav_y`, then each group on the shell's one rule, `GROUP_GAP` and `LABEL_TO_ROW`); `None` where no row is
/// selected (Settings, Search). A coding thread's row is a row of Threads like any other (BRAND 10), two lines tall.
fn selected_row(model: &SidebarModel, route: &Route, collapsed: &[bool], unfolded: &std::collections::HashSet<gpui::SharedString>) -> Option<Row> {
    let route = route.host();
    use nova_shell::sidebar::{row_w, ROW_H, ROW_X};
    let pitch = ROW_H;
    // The shell's one group rule: label centre GROUP_GAP + 10 under the block above, rows LABEL_TO_ROW under its box.
    let (gap, under) = (nova_shell::sidebar::GROUP_GAP + 10.0, 10.0 + nova_shell::sidebar::LABEL_TO_ROW);
    let row = |y: f32, h: f32| Some(Row { x: ROW_X, y, w: row_w(), h, dm: false });
    // The switcher's row is the same height on both chromes (kit platform helper).
    let nav_y = nova_kit::platform::title_row_on(nova_kit::platform::is_mac()).nav_y;
    for (i, n) in model.nav.iter().enumerate() {
        // Search opens a palette over the page: it never lights its row.
        let on = (*route == n.route && !matches!(n.route, Route::Search(_)))
            || (n.route == Route::Home && nova_shell::sidebar::under_home(route));
        if on {
            return row(nav_y + pitch * i as f32, pitch);
        }
    }
    let mut bottom = nav_y + pitch * model.nav.len() as f32;
    // The Pilots block under the nav: the bots, two lines each unless "Bigger Pilot rows" is off.
    let pilot = |d: &&nova_shell::Dm| d.is_pilot() && !model.is_pinned(&Route::Dm(d.key.clone()));
    if model.direct.iter().any(|d| pilot(&d)) {
        let mut y = bottom + gap + under;
        let shut = nova_shell::sidebar::folded(collapsed, nova_shell::sidebar::pilots_fold(model));
        for d in model.direct.iter().filter(pilot).filter(|_| !shut) {
            let h = nova_shell::sidebar::bot_h(d, model.small_pilots);
            if *route == Route::Dm(d.key.clone()) {
                return Some(Row { x: ROW_X, y, w: row_w(), h, dm: true });
            }
            y += h;
        }
        bottom = y;
    }
    // The Pinned block, then the sections and Direct in the person's order; a pinned row is drawn only in the block.
    let pinned = model.pinned_rows();
    if !pinned.is_empty() {
        let mut y = bottom + gap + under;
        for (r, p) in &pinned {
            if route == r {
                return Some(Row { x: ROW_X, y, w: row_w(), h: pitch, dm: matches!(p, nova_shell::PinnedRow::Dm(_)) });
            }
            y += pitch;
        }
        bottom = y;
    }
    for block in model.blocks() {
        // A block with nothing to list draws no head (the shell's rule).
        if !model.shows(block) {
            continue;
        }
        match block {
            None => {
                let mut y = bottom + gap + under;
                let shut = nova_shell::sidebar::folded(collapsed, nova_shell::sidebar::people_fold(model));
                for d in &model.direct {
                    let r = Route::Dm(d.key.clone());
                    if shut || model.is_pinned(&r) || d.is_pilot() {
                        continue;
                    }
                    // A person's or group's row is two lines, as a Pilot's.
                    let h = nova_shell::sidebar::bot_h(d, model.small_pilots);
                    if *route == r {
                        return Some(Row { x: ROW_X, y, w: row_w(), h, dm: true });
                    }
                    y += h;
                }
                bottom = y;
            }
            Some(si) => {
                let mut y = bottom + gap + under;
                if !collapsed.get(si).copied().unwrap_or(false) {
                    let (shown, fold) = nova_shell::sidebar::shown_channels(model, si, route, unfolded.contains(&model.sections[si].title));
                    let lit = model.lit(route);
                    for ch in shown {
                        let h = model.row_h(ch, pitch);
                        if lit.as_ref() == Some(&ch.key) {
                            return row(y, h);
                        }
                        y += h;
                    }
                    if fold.is_some() {
                        y += pitch;
                    }
                }
                bottom = y;
            }
        }
    }
    None
}

/// The selection gliding from row `a` to row `b`. With motion blur on it is drawn as the camera would see it over the
/// shutter: the fill's coverage along its sweep (`blur::sweep`), so a long jump streaks and lands sharp.
/// It is one highlight in the rows' own shape (`ROW_RADIUS`) that morphs from the row it leaves into the row it hits
/// (`motion::morph`: the old size held, then resolved as it lands).
fn glide_fill(a: Row, b: Row, tr: Transition, window: &mut Window, cx: &gpui::App) -> gpui::Div {
    let t = cx.theme();
    let fill = see_through(if b.dm { t.selected_dm } else { t.selected }, t.sidebar);
    nova_kit::motion::morph::fill(row_shape(a), row_shape(b), tr, fill, window, cx).debug_selector(|| "sb-glide".into())
}

/// The travelling highlight `fill`, laid out on the sidebar's unscrolled rows, placed where the rows are drawn: moved by
/// their scroll and cut to the band the scroller shows, so it never rides over the pinned head or the footer.
fn glide_on_rows(fill: gpui::Div, rows: Option<nova_shell::sidebar::RowsView>) -> gpui::AnyElement {
    let Some(v) = rows else { return fill.into_any_element() };
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(nova_kit::u(v.top))
        .bottom(nova_kit::u(v.bottom))
        .overflow_hidden()
        .child(div().absolute().left_0().size_full().top(nova_kit::u(-v.top - v.scrolled)).child(fill))
        .into_any_element()
}

/// The highlight over row `r`: its fill's own shape, a two-line row's in from its pitch as the row draws it.
fn row_shape(r: Row) -> nova_kit::motion::morph::Shape {
    let y = if r.h >= nova_shell::sidebar::row::h() { nova_shell::sidebar::row::FILL_Y } else { 0.0 };
    nova_kit::motion::morph::Shape::new(r.x, r.y + y, r.w, r.h - 2.0 * y, nova_shell::sidebar::ROW_RADIUS)
}

/// The glide's highlight `p` of the way from row `a` to row `b`.
#[cfg(test)]
fn glide_shape(a: Row, b: Row, p: f32) -> nova_kit::motion::morph::Shape {
    nova_kit::motion::morph::at(row_shape(a), row_shape(b), p)
}

/// The see-through black or white that turns `under` into `over` where it is drawn (the glide passes over the rows'
/// text, so it cannot be the opaque selection fill).
pub(crate) fn see_through(over: gpui::Hsla, under: gpui::Hsla) -> gpui::Hsla {
    if over.l <= under.l {
        gpui::hsla(0., 0., 0., 1.0 - over.l / under.l.max(1e-3))
    } else {
        gpui::hsla(0., 0., 1., (over.l - under.l) / (1.0 - under.l).max(1e-3))
    }
}

/// Which sidebar sections are folded, by title, as the person left them ("sidebar.collapsed.<title>").
/// The thread or Pilot on screen is being read, so its row shows no unread dot. A thread the store
/// still counts unread is marked seen (only then, so the `thread://unread` echo of that write rebuilds once and stops).
pub fn quiet_open(model: &mut SidebarModel, route: &Route, api: Option<&nova_data::Api>) {
    match route {
        Route::Channel(k) => {
            let mut had = false;
            for c in model.sections.iter_mut().flat_map(|s| s.channels.iter_mut()).filter(|c| c.key == *k) {
                had |= c.unread.take().is_some();
            }
            if let (true, Some(api), Some(id)) = (had, api, crate::real::thread_id(k)) {
                let _ = api.thread_mark_seen(id, None);
            }
        }
        Route::Dm(k) => {
            for d in model.direct.iter_mut().filter(|d| d.key == *k) {
                d.unread = None;
            }
        }
        _ => {}
    }
}

/// Every fold the person keeps, each section's and the Pilots and People heads' (`sidebar::fold_keys`), as saved.
pub fn folds(model: &SidebarModel) -> Vec<bool> {
    nova_shell::sidebar::fold_keys(model).iter().map(|k| foundations::settings::flag(k, false)).collect()
}

impl Nova {
    pub fn new(route: Route, chrome: Chrome) -> Self {
        // Shortcut labels follow the platform the chrome draws (Ctrl+N on Windows, the glyphs on macOS).
        nova_kit::keys::set_mac(chrome == Chrome::Mac);
        nova_shell::on_profile(crate::pages::foundations::usage_corner::open);
        nova_shell::on_avatar(crate::pages::foundations::picture_corner::open);
        nova_shell::on_computer(crate::computers::edit_thread_computer);
        nova_shell::sidebar::on_add_friend(crate::pages::settings::people::add_friend);
        nova_shell::sidebar::on_answer(crate::pages::settings::people::answer_request);
        crate::people::load_profile();
        let model = fixtures::sidebar();
        let collapsed = vec![false; nova_shell::sidebar::fold_keys(&model).len()];
        // The person's sidebar order is laid over the model when the first frame reads the data source.
        Self {
            route,
            chrome,
            collapsed,
            flags: SceneFlags::default(),
            settings_sheet: false,
            model,
            onboarding: None,
            staged: None,
            drawn: None,
            before: None,
            page_dir: 1.0,
            page_slide: false,
            page_pane: false,
            seen_opens: 0,
            focus: None,
            keyed: false,
            offset: Point::default(),
            canvas: None,
            data: None,
            page_in: None,
            was_onboarding: false,
            glide: None,
            main: None,
            page_stale: true,
            page_told: false,
            stale_sub: None,
            checked: None,
            history: History { list: CAME_FROM.with(|c| c.borrow_mut().take()).into_iter().collect(), ..History::default() },
            swipe: Rc::default(),
            sidebar_dirty: false,
            sidebar_rev: 0,
            history_can_cache: None,
            active_sub: None,
            bare_open: false,
            remote: None,
        }
    }

    /// How many threads from another computer this window watches live now (0 or 1).
    pub fn watching_remote(&self) -> usize {
        self.remote.iter().count()
    }

    /// The sidebar's rows top to bottom, as it draws them now (#1240).
    pub fn row_order(&self, cx: &gpui::App) -> Vec<Route> {
        self.rows(cx).into_iter().map(|(r, _)| r).collect()
    }

    fn rows(&self, cx: &gpui::App) -> Vec<(Route, bool)> {
        let unfolded = cx.try_global::<nova_shell::sidebar::Unfolded>().map(|u| u.0.clone()).unwrap_or_default();
        nova_shell::sidebar::row_order(&self.model, &self.route, &self.collapsed, &unfolded)
    }

    /// A scene's focus mode, staged for `route`: the root opens it on its first frame only when it shows that route, so
    /// a test that walks every scene's route without drawing it leaves the sidebar as it was.
    pub fn stage_focus(route: Route) {
        STAGED_FOCUS.with(|s| *s.borrow_mut() = Some(route));
    }

    /// The footer pill on these providers (a shot's one, two or four).
    pub fn set_footer_usage(&mut self, usage: Vec<nova_shell::UsageMark>) {
        self.model.usage = usage;
    }

    /// Focus mode (Reason's): with the sidebar open, closes it and the shown thread's Details panel;
    /// with it closed, opens it again. The thread, its top bar and the chat box stay.
    pub fn toggle_focus(&mut self, cx: &mut Context<Self>) {
        if nova_kit::units::sidebar_shut() {
            nova_kit::units::set_sidebar_shut(false);
        } else {
            nova_kit::units::set_sidebar_shut(true);
            if let Some(key) = shown_thread(&self.route, cx) {
                let view = crate::chat::thread(&key, cx);
                view.update(cx, |v, cx| {
                    if v.details_open {
                        v.toggle_details(cx);
                    }
                });
            }
        }
        cx.notify();
    }

    /// Opens the sidebar row `by` rows below (positive) or above the open one, or the next unread row that way
    /// (`unread`); from a page with no row (Settings) nothing moves, nor past either end.
    pub fn step_row(&mut self, by: isize, unread: bool, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let host = self.route.host().clone();
        let Some(at) = rows.iter().position(|(r, _)| *r == host).map(|i| i as isize) else { return };
        let mut i = at + by;
        while (0..rows.len() as isize).contains(&i) {
            let (r, u) = &rows[i as usize];
            if !unread || *u {
                self.route = r.clone();
                self.keyed = true;
                cx.notify();
                return;
            }
            i += by;
        }
    }

    /// Goes `by` routes back (negative) or forward through the history; past either end nothing moves.
    pub fn step_history(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(r) = self.history.step(by, |r| crate::chat::route_alive(r, cx)) {
            self.route = r;
            cx.notify();
        }
    }

    /// Every in-app "open this route" goes through here (the sidebar's nav, `Act::Go`, `surfaces::go`,
    /// `settings::navigate`): A9 — a page living in Customize opens its sheet and a `Route::Settings*`
    /// opens the Settings sheet; the route stays. Anything else moves the route. A `Route::Page` or
    /// `Route::Settings*` set directly (a deep link, a scene) still draws that page standalone.
    pub fn go_to(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        let route = route.moved().unwrap_or(route);
        if pages::customize::open_for(&route, window, cx) {
            return;
        }
        if pages::settings::open_for(&route, &self.route, window, cx) {
            return;
        }
        // Memory left Settings: reached from inside the Settings sheet (a Pilot's Memory row), the sheet closes over it.
        if route == nova_shell::sidebar::memory() && pages::settings::sheet_shown(cx) {
            nova_kit::overlays::close(window, cx);
        }
        // A Pilot's DM going back to its own page lifts its panes into the bar again, whatever its code pane left
        // behind. Set here, never while drawing: the DM's view is drawn by both layouts.
        if let Route::Dm(d) = &route {
            if crate::chat::has_thread(&format!("dm:{d}"), cx) {
                crate::chat::thread(&format!("dm:{d}"), cx).update(cx, |v, cx| {
                    if v.beside {
                        v.beside = false;
                        cx.notify();
                    }
                });
            }
        }
        if route == self.route {
            // The open thread's own row, pressed again (Pointcast 08: the app reopens on it, box focused): the press
            // gave the row the keyboard and the route stays, so nothing else hands it back to the box.
            if let Some(key) = shown_thread(&route, cx).filter(|_| nova_kit::overlays::open_id(cx).is_none()) {
                crate::chat::thread(&key, cx).update(cx, |v, cx| {
                    v.focus_again();
                    cx.notify();
                });
            }
        }
        self.route = route;
        cx.notify();
    }
}

/// The key of the thread view a route shows, when that view is already loaded (a peer chat or a friend's row is not one).
fn shown_thread(route: &Route, cx: &mut gpui::App) -> Option<String> {
    let key = match route {
        Route::NewThread => "new".to_string(),
        // A thread beside its open pane (typing there must reach its composer).
        Route::Surface(inner, _) => return shown_thread(inner, cx),
        Route::Thread(_, t) => t.to_string(),
        Route::Dm(d) if crate::real::person_of(d).is_none() => format!("dm:{d}"),
        Route::Channel(c) if crate::chat::peer::chat_of(c).is_none() => match crate::chat::pilot_dm(c, cx) {
            Some(mate) => format!("dm:{mate}"),
            None => c.to_string(),
        },
        _ => return None,
    };
    crate::chat::has_thread(&key, cx).then_some(key)
}

/// Closes the newest pane beside the thread `route` shows (a Page, Details, a reply thread); `false` when none is open,
/// or its search or an edit is (Escape is theirs).
fn close_newest_pane(route: &Route, cx: &mut gpui::App) -> bool {
    let Some(key) = shown_thread(route, cx) else { return false };
    crate::chat::thread(&key, cx).update(cx, |v, cx| !v.search_open && v.editing.is_none() && v.close_newest_side(cx))
}

/// The active chat composer for `route`, respecting an open sub-thread panel when it already holds focus and
/// declining when search, message editing, or a read-only imported thread is active.
fn active_composer(route: &Route, window: &Window, cx: &mut gpui::App) -> Option<gpui::Entity<nova_kit::controls::Composer>> {
    let key = shown_thread(route, cx)?;
    let view = crate::chat::thread(&key, cx);
    let r = view.read(cx);
    if let Some(panel) = &r.reply_panel {
        let sub_comp = panel.view.read(cx).composer.clone();
        if window.focused(cx).as_ref() == Some(&sub_comp.read(cx).text_focus(cx)) {
            return Some(sub_comp);
        }
    }
    if r.search_open || r.editing.is_some() || r.model.real.as_ref().is_some_and(|r| r.imported) {
        return None;
    }
    Some(r.composer.clone())
}

/// A route as `nav.last_route` stores it, for the routes worth reopening.
pub fn encode_route(r: &Route) -> Option<String> {
    Some(match r {
        Route::NewThread => "new".into(),
        Route::Home => "home".into(),
        Route::Activity => "activity".into(),
        Route::Automations => "automations".into(),
        Route::Factory => "factory".into(),
        // A settings page reopens as Settings, on the page used last.
        Route::Settings => "settings".into(),
        // A page that left Settings reopens as that page.
        Route::SettingsPage(slug) => match Route::SettingsPage(slug.clone()).moved() {
            Some(Route::Page(p)) => format!("page:{p}"),
            _ => "settings".into(),
        },
        Route::Page(p) => format!("page:{p}"),
        Route::Channel(c) => format!("channel:{c}"),
        Route::Dm(d) => format!("dm:{d}"),
        Route::Thread(c, t) => format!("thread:{c}/{t}"),
        _ => return None,
    })
}

pub fn decode_route(s: &str) -> Option<Route> {
    let (kind, rest) = s.split_once(':').unwrap_or((s, ""));
    Some(match (kind, rest) {
        ("new", _) => Route::NewThread,
        ("home", _) => Route::Home,
        ("activity", _) => Route::Activity,
        ("automations", _) => Route::Automations,
        ("factory", _) => Route::Factory,
        // A script's `open settings:tools` (a saved route never names a Settings page).
        ("settings", p) if !p.is_empty() => Route::SettingsPage(p.to_string().into()),
        ("settings", _) => Route::Settings,
        ("page", p) if nova_shell::sidebar::is_page(p) => Route::Page(p.to_string().into()),
        ("page", nova_shell::sidebar::MEMORY) => nova_shell::sidebar::memory(),
        ("channel", c) if !c.is_empty() => Route::Channel(c.to_string().into()),
        ("dm", d) if !d.is_empty() => Route::Dm(d.to_string().into()),
        ("thread", ct) => {
            let (c, t) = ct.split_once('/')?;
            Route::Thread(c.to_string().into(), t.to_string().into())
        }
        _ => return None,
    })
}

/// On from the moment a launch picks a saved route until that route has drawn its first frame ([`launch_drawn`]).
const RESTORING: &str = "nav.restoring";

/// Where the app opens: the last route when "Restore last thread" is on (the default), else New thread. Call it once
/// per launch: a saved route is marked until it has drawn, and a mark the last launch left behind means that route
/// never drew (it hung or the app died), so this launch opens New thread and forgets it (else every later
/// launch ran with no window).
pub fn launch_route() -> Route {
    use crate::pages::foundations::settings::{flag, get, set};
    if !flag("settings.restore_last", true) {
        return Route::NewThread;
    }
    if flag(RESTORING, false) {
        set("nav.last_route", "new");
        set(RESTORING, "false");
        return Route::NewThread;
    }
    let route = get("nav.last_route").and_then(|s| decode_route(&s)).unwrap_or(Route::NewThread);
    if route != Route::NewThread {
        set(RESTORING, "true");
    }
    route
}

/// The launch's route drew its first frame.
pub fn launch_drawn() {
    if launch_restoring() {
        crate::pages::foundations::settings::set(RESTORING, "false");
    }
}

/// This launch is reopening a saved route whose first frame is still to come.
pub fn launch_restoring() -> bool {
    crate::pages::foundations::settings::flag(RESTORING, false)
}

/// Runs `stuck` (on a thread of its own) when `drawn` is still off after `wait`: the first frame never came.
pub fn launch_watch(drawn: std::sync::Arc<std::sync::atomic::AtomicBool>, wait: std::time::Duration, stuck: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        if !drawn.load(std::sync::atomic::Ordering::SeqCst) {
            stuck();
        }
    });
}

/// The saved theme (`settings.theme`: Light, Dark or System) and text size (`settings.text_size`,
/// applied as the kit zoom), for the window's first frame.
pub fn launch_appearance(system: Mode) -> Mode {
    use crate::pages::foundations::settings::get;
    // Text size scales the UI type only (kit typeface scale, through the theme), never the layout.
    let size = get("settings.text_size").and_then(|s| nova_kit::typeface::TextSize::parse(&s)).unwrap_or_default();
    nova_kit::typeface::set_launch_text_size(size);
    crate::pages::settings::code_font::apply_saved();
    // The name the person gave themselves bottom-left, kept in the app's settings.
    if let Some(name) = get("me.name") {
        nova_kit::platform::set_me(Some(&name));
    }
    nova_shell::on_rename(|name| crate::pages::foundations::settings::set("me.name", name));
    match get("settings.theme").as_deref() {
        Some("Light") => Mode::Light,
        Some("Dark") => Mode::Dark,
        _ => system,
    }
}

fn parse_hex(s: &str) -> Option<gpui::Hsla> {
    let h = s.trim().strip_prefix('#')?;
    (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(|v| gpui::rgb(v).into())
}

/// Local UI settings the shell and kit follow every frame (keys in native/README.md): "Bigger Pilot rows" (stored
/// as `compact_sidebar`), pilot marks in the sidebar, the accent, and saved pilot looks.
fn follow_settings(model: &mut SidebarModel, cx: &mut gpui::App) {
    use crate::pages::foundations::settings::{flag, get};
    model.small_pilots = flag("settings.compact_sidebar", false) || crate::fixtures::compact_staged();
    model.show_marks = flag("settings.show_marks", true);
    // A rename (Settings' Profile or the foot itself) shows in the foot at once, not after a restart.
    let me = nova_kit::platform::me();
    if model.user.1.as_ref() != me.name {
        (model.user.0, model.user.1) = (me.initials.into(), me.name.into());
    }
    model.rows_per_section = crate::fixtures::rows_staged().unwrap_or_else(crate::pages::settings::rows_per_section);
    // Settings, Appearance: two-line coding threads, where a run's steps start open, and motion. Motion Off holds
    // the Pilots still as well; System follows the OS (scenes keep their own frozen clock).
    use crate::pages::settings::appearance;
    nova_shell::sidebar::set_two_line_threads(appearance::two_line_saved());
    appearance::set_steps(appearance::steps_saved());
    let still = appearance::motion_saved() == appearance::Motion::Off;
    nova_kit::marks::set_pilot_motion(flag("settings.pilot_motion", true) && !still, cx);
    let ink_signal = get("settings.accent").is_some_and(|h| h.trim().eq_ignore_ascii_case("#141414"));
    if let Some(c) = get("settings.accent").and_then(|h| parse_hex(&h)).map(|c| if ink_signal { cx.theme().text1 } else { c }) {
        // The person's signal (BRAND 2): the one colour that says "it needs you", read by every component.
        if cx.theme().signal != c {
            cx.global_mut::<Theme>().signal = c;
        }
    }
    let open = cx.try_global::<crate::pages::settings::state::Ui>();
    for m in [Mark::Lead, Mark::Scout, Mark::Shipper, Mark::Reviewer] {
        let Some(id) = m.preset_id() else { continue };
        let stored = get(&format!("marks.{id}"));
        // A saved mark is read (and its body put on) only when the stored string changed, not every frame.
        let saved = LOADED.with(|l| {
            let mut l = l.borrow_mut();
            match l.get(id) {
                Some((s, spec)) if *s == stored => *spec,
                _ => {
                    let spec = stored.as_deref().and_then(nova_kit::marks::body::load);
                    l.insert(id, (stored, spec));
                    spec
                }
            }
        });
        // The window's Settings, once open, hold the mark the person (or a stage) set: the sidebar draws that one.
        let shown = open.and_then(|u| u.marks.iter().find(|(s, _)| s.as_ref() == id).map(|(_, m)| *m)).or(saved);
        icons::set_custom(m, shown);
    }
}

thread_local! {
    /// The stored pilot marks [`follow_settings`] last read, and what each read to.
    #[allow(clippy::type_complexity)] // one-off cache table, an alias would not be reused
    static LOADED: std::cell::RefCell<std::collections::HashMap<&'static str, (Option<String>, Option<nova_kit::marks::MarkSpec>)>> = Default::default();
}

impl Nova {
    /// Back/forward availability cached across frames until history mutates or the sidebar reloads.
    fn history_can(&mut self, cx: &gpui::App) -> (bool, bool) {
        let key = (self.history.gen, self.sidebar_rev);
        if let Some((g, r, can)) = self.history_can_cache {
            if (g, r) == key {
                return can;
            }
        }
        let can = self.history.can(|r| crate::chat::route_alive(r, cx));
        self.history_can_cache = Some((key.0, key.1, can));
        can
    }

    /// A digest of everything the sidebar shows: the sidebar is drawn again only when it changes (or on a
    /// GPUI refresh, resize or a notify inside it), so a loop frame reuses it as drawn. A new sidebar input
    /// belongs here.
    fn sidebar_key(&self, history_can: (bool, bool), cx: &gpui::App) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let m = &self.model;
        (&m.workspace, &m.user, m.small_pilots, m.show_marks).hash(&mut h);
        format!("{:?}", m.logo).hash(&mut h);
        for n in &m.nav {
            (n.icon, &n.label, &n.meta, &n.route).hash(&mut h);
        }
        for s in &m.sections {
            s.title.hash(&mut h);
            for c in &s.channels {
                (&c.key, &c.name, c.live, c.unread, c.needs, c.failed, c.draft, c.kind, &c.project, &c.line, &c.from, c.icon).hash(&mut h);
                // A mention's pill and a muted row's quiet ink are drawn too: clearing one redraws the row (its dot).
                (c.mentions, c.muted).hash(&mut h);
            }
        }
        for d in &m.direct {
            (&d.key, &d.name, &d.status, d.working, d.live, d.unread, d.presence).hash(&mut h);
            match &d.who {
                nova_shell::DmWho::Pilot(mark) => format!("{mark:?}{:?}", icons::custom(*mark)).hash(&mut h),
                nova_shell::DmWho::Person { initials, fill } => (initials, fill).hash(&mut h),
                nova_shell::DmWho::Group(faces) => faces.len().hash(&mut h),
            }
        }
        m.recent.hash(&mut h);
        // The footer pill: a new reading redraws its rings.
        for u in &m.usage {
            (&u.logo, &u.name, u.used.map(f32::to_bits)).hash(&mut h);
        }
        (&m.pinned, m.direct_at).hash(&mut h);
        (self.sidebar_route(), self.fill_lifted(), &self.collapsed, self.chrome, history_can).hash(&mut h);
        if let Some(u) = cx.try_global::<nova_shell::sidebar::Unfolded>() {
            let mut open: Vec<&gpui::SharedString> = u.0.iter().collect();
            open.sort();
            open.hash(&mut h);
        }
        // A sidebar drag in flight draws the drop lines.
        format!("{:?}", nova_shell::dragging(cx)).hash(&mut h);
        if let Route::Thread(_, t) = &self.route {
            nova_shell::noted_title(t, cx).hash(&mut h);
        }
        let p = cx.theme().primary;
        (cx.theme().mode, [p.h, p.s, p.l, p.a].map(f32::to_bits), nova_kit::zoom().to_bits()).hash(&mut h);
        // The page's size: the list ends at its foot (a shot's canvas is taller than its window).
        let (pw, ph) = nova_kit::overlays::root_size();
        (pw.to_bits(), ph.to_bits()).hash(&mut h);
        // The Threads head's archive box shows while its popover is open, and a row is lit while its own menu shows.
        nova_kit::overlays::shows(nova_shell::sidebar::SETTLED_MENU, cx).hash(&mut h);
        nova_shell::sidebar::menu_row(cx).hash(&mut h);
        h.finish()
    }

    /// The route the sidebar selects: the new one from the first frame (input stays instant, only the highlight
    /// moves). A foundations overlay lights the row of the page drawn under it (an overlay over #site-launch lights
    /// #site-launch, as 102 does).
    fn sidebar_route(&self) -> std::borrow::Cow<'_, Route> {
        match &self.route {
            Route::Foundation(id) => foundations::backdrop(id).map_or(std::borrow::Cow::Borrowed(&self.route), std::borrow::Cow::Owned),
            r => std::borrow::Cow::Borrowed(r),
        }
    }

    /// Whether the selection's highlight is travelling, so the selected row draws no fill of its own.
    fn fill_lifted(&self) -> bool {
        self.glide.is_some_and(|g| g.2.active())
    }

    /// `thread://open` (a Pilot's `artifact {open: true}`): the person looking at that thread's page moves to its pane,
    /// on the surface the event names, so the page the Pilot made is on screen without a click. A person on another page
    /// is not moved, and a pane already open reads the event itself (`surfaces::real::heard`).
    fn open_pane(&mut self, payload: &nova_data::serde_json::Value, cx: &mut Context<Self>) {
        let (Some(id), Some(open)) = (
            payload["thread_id"].as_i64(),
            payload["surface"].as_str().and_then(pages::surfaces::Open::parse),
        ) else {
            return;
        };
        let Some(api) = nova_data::api(cx) else { return };
        let here = crate::real::route_of(&api, id) == self.route
            || matches!(&self.route, Route::Thread(_, t) if crate::real::thread_id(t) == Some(id));
        if !here {
            return;
        }
        // A Pilot's DM and a channel are conversations, never a code view: the page opens beside them, the room kept
        // (a Pilot's DM never becomes a page view). A coding thread (one with a folder)
        // opens it in its own Preview.
        let conversation = match &self.route {
            Route::Dm(d) => Some(format!("dm:{d}")),
            Route::Channel(c) => {
                let folder = api.store.lock().ok().and_then(|s| s.thread(id).ok().flatten()).and_then(|t| t.project).filter(|p| !p.is_empty());
                folder.is_none().then(|| crate::chat::pilot_dm(c, cx).map_or_else(|| c.to_string(), |m| format!("dm:{m}")))
            }
            _ => None,
        };
        if let (Some(k), Some(key)) = (conversation, payload["key"].as_str()) {
            let view = crate::chat::thread(&k, cx);
            if crate::chat::page_panel::open(&view, &format!("artifact/{key}"), cx) {
                return;
            }
        }
        self.route = pages::surfaces::real_route(id, &open);
        cx.notify();
    }

    /// Real data: the sidebar reads the store and subscribes to the bus; `SEQUENCE_EMPTY`: nothing connected.
    fn follow_data(&mut self, cx: &mut Context<Self>) -> Option<gpui::Subscription> {
        let sub = match nova_data::source(cx) {
            nova_data::Source::Sample => {
                foundations::sidebar_menu::apply(&mut self.model, cx);
                foundations::sidebar_menu::fold_staged(&self.model, &mut self.collapsed);
                None
            }
            nova_data::Source::Empty => {
                self.model.sections.clear();
                self.model.direct.clear();
                for n in self.model.nav.iter_mut().filter(|n| !matches!(n.route, Route::NewThread | Route::Search(_))) {
                    n.meta = None;
                }
                None
            }
            nova_data::Source::Real(api) => {
                self.model = crate::real::sidebar(&api);
                pages::settings::people::publish_requests(cx);
                quiet_open(&mut self.model, &self.route, Some(&*api));
                foundations::sidebar_menu::apply(&mut self.model, cx);
                self.collapsed = folds(&self.model);
                let bus = nova_data::bus(cx)?;
                pages::settings::tell_joined(cx);
                pages::settings::tell_account_start(cx);
                pages::settings::state::note_sidebar_follower(cx);
                Some(cx.subscribe(&bus, |this: &mut Nova, _, ev: &nova_data::AppEvent, cx| {
                    if ev.topic == "thread://open" {
                        this.open_pane(&ev.payload, cx);
                    }
                    // The footer pill says what Usage says: a limits probe or a turn's own reading that lands is read
                    // again, behind, through the same kept read; before, the pill kept its first read until the sidebar
                    // was rebuilt for something else.
                    if matches!(ev.topic.as_str(), "usage://limits" | "usage://ingested") {
                        if let Some(api) = nova_data::api(cx) {
                            let read = cx.background_executor().spawn(async move { foundations::usage_corner::marks_of(&api) });
                            cx.spawn(async move |this, cx| {
                                let usage = read.await;
                                this.update(cx, |this, cx| {
                                    if this.model.usage != usage {
                                        this.model.usage = usage;
                                        cx.notify();
                                    }
                                })
                                .ok();
                            })
                            .detach();
                        }
                    }
                    if ev.topic == "thread://draft" {
                        if let (Some(route), Some(draft)) = (ev.payload["route"].as_str(), ev.payload["draft"].as_bool()) {
                            let mut changed = false;
                            for s in &mut this.model.sections {
                                for c in &mut s.channels {
                                    if c.key.as_ref() == route && c.draft != draft {
                                        c.draft = draft;
                                        changed = true;
                                    }
                                }
                            }
                            if changed {
                                cx.notify();
                            }
                            return;
                        }
                    }
                    if ev.topic == "devices://changed" {
                        pages::settings::tell_joined(cx);
                    }
                    if ev.topic == "devices://account_start" {
                        pages::settings::tell_account_start(cx);
                    }
                    if crate::real::moves_pilots(&ev.topic) {
                        pages::chat::pilots_moved(cx);
                        this.checked = None;
                        cx.notify();
                    }
                    if ev.topic == "settings://changed" && ev.payload["key"] == "computer_icon" {
                        crate::chat::obs::moved();
                    }
                    if ev.topic == "settings://changed" && pages::settings::state::take_local_sidebar_echo(cx) {
                        return;
                    }
                    if crate::real::moves_sidebar_on(&ev.topic, &ev.payload)
                        && !this.sidebar_dirty {
                            this.sidebar_dirty = true;
                            let weak = cx.entity().downgrade();
                            cx.defer(move |cx| {
                                weak.update(cx, |this, cx| {
                                    this.sidebar_dirty = false;
                                    if let Some(api) = nova_data::api(cx) {
                                        this.model = crate::real::sidebar(&api);
                                        pages::settings::people::publish_requests(cx);
                                        quiet_open(&mut this.model, &this.route, Some(&*api));
                                        // The thread open may have become a copy (the device sync), or the channel
                                        // started after it opened.
                                        this.remote = crate::real::hold_remote(&api, &this.route, this.remote.take());
                                        foundations::sidebar_menu::apply(&mut this.model, cx);
                                        this.collapsed = folds(&this.model);
                                        this.sidebar_rev = this.sidebar_rev.wrapping_add(1);
                                        cx.notify();
                                    }
                                })
                                .ok();
                            });
                        }
                }))
            }
        };
        self.collapsed.resize(nova_shell::sidebar::fold_keys(&self.model).len(), false);
        sub
    }
}

thread_local! {
    static STAGED_FOCUS: std::cell::RefCell<Option<Route>> = const { std::cell::RefCell::new(None) };
}

impl Render for Nova {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(r) = STAGED_FOCUS.with(|s| s.borrow_mut().take()) {
            if r == self.route {
                nova_kit::units::set_sidebar_shut(true);
            }
        }
        crate::takeover::claim(&self.route, window, cx);
        crate::seen::looked(window, cx);
        // The profile popover's numbers are read once at launch, so its first opening shows them at once.
        foundations::usage_corner::warm_once(cx);
        crate::chat::obs::set_page(&self.route);
        let this = cx.entity();
        let me = this.downgrade();
        let back = this.downgrade();
        let nav = this.clone();
        let actions = foundations::actions(this.downgrade(), self.chrome);
        let size = self.canvas.unwrap_or_else(|| window.viewport_size());
        // On Workspaces: the route's page, or the Settings sheet's (the gear opens the sheet and leaves the route).
        let on_ws = matches!(pages::settings::shown_page(&self.route, cx).as_ref().unwrap_or(&self.route), Route::SettingsPage(s) if s.starts_with("workspaces"))
            || pages::settings::sheet::shown(cx).is_some_and(|s| s.starts_with("workspaces"));
        pages::settings::workspaces::leave_unless(on_ws, cx);
        // On Settings > Pilots itself (the route's page or the sheet's): a refused team file's sentence stays only there.
        let on_pilots = matches!(pages::settings::shown_page(&self.route, cx).as_ref().unwrap_or(&self.route), Route::SettingsPage(s) if s.as_ref() == "pilots")
            || pages::settings::sheet::shown(cx).is_some_and(|s| s.as_ref() == "pilots");
        pages::settings::team_file::leave_unless(on_pilots, cx);
        nova_kit::overlays::set_layer_size(f32::from(size.width) / nova_kit::zoom(), f32::from(size.height) / nova_kit::zoom());
        // Settings beside its nav is a page, named by the route (#613); the move is still judged by where it was asked
        // to go (the gear is a lateral move, not one level deeper).
        // A route by an old key opens as what it is now (862): a Pilot's DM thread key is the DM (its Direct row
        // selected), a gone Pilot's DM is its thread. Once per route, and again when the Pilots change.
        // A page that left Settings (People, Team, Skills) opens as its own page, by whichever path asked for it, and
        // Settings, Memory opens Memory, a view of Home.
        if let Some(r) = self.route.moved() {
            self.route = r;
        }
        if self.settings_sheet && matches!(self.route, Route::Settings | Route::SettingsPage(_)) {
            let asked = std::mem::replace(&mut self.route, Route::Home);
            window.defer(cx, move |w, cx| {
                pages::settings::open_for(&asked, &Route::Home, w, cx);
            });
        }
        if self.checked.as_ref() != Some(&self.route) {
            if let Some(r) = crate::chat::canonical(&self.route, cx) {
                self.route = r;
            }
            self.checked = Some(self.route.clone());
        }
        let asked = self.route.clone();
        if let Some(page) = pages::settings::shown_page(&self.route, cx) {
            self.route = page;
        }
        // A popover belongs to the page it was opened on: a route change closes it and every layer under it (a select
        // over a modal card), whoever changed the route (sidebar, palette, a link, a toast's action).
        if self.drawn.as_ref() != Some(&self.route) {
            let mut stepped = false;
            if self.drawn.is_some() {
                // Release decoded off-screen images and flush evicted GPU atlas entries on route change.
                crate::chat::shots::release_images(window);
                crate::chat::bot_cards::release_images(window);
                crate::pages::surfaces::files::release_images(window);
                crate::pages::surfaces::model::release_images(window);
                crate::pages::surfaces::browser_tabs::flush_evicted(window);
                if nova_kit::overlays::open_serial(cx) <= self.seen_opens {
                    nova_kit::overlays::close_all(window, cx);
                }
                // An error belongs to the flow that raised it: leaving the page clears it.
                nova_kit::overlays::clear_toasts(&[nova_kit::overlays::ToastKind::Error, nova_kit::overlays::ToastKind::Warn], cx);
                // Saved once this frame is through: a route that hangs its own first frame is never the one reopened.
                if let Some(s) = encode_route(&self.route) {
                    cx.defer(move |_| crate::pages::foundations::settings::set("nav.last_route", &s));
                }
                // Spec 4.7: a move deeper (a channel into its thread, Settings into a sub-page)
                // slides the new view in sideways over `step` 260; every other change keeps the
                // 160 ms fade and rise (a move back settles it down from above).
                // #1036: between two Settings pages beside the rail only the pane enters (the rise below), so the
                // rail stays still; entering Settings from elsewhere notes where its close returns to.
                let from_settings = self.drawn.as_ref().is_some_and(pages::settings::is_settings);
                self.page_pane = from_settings && pages::settings::is_settings(&self.route) && pages::settings::rail_shows();
                if let Some(from) = self.drawn.as_ref().filter(|_| !from_settings) {
                    pages::settings::note_entry(from, &self.route, cx);
                }
                self.page_slide = self
                    .drawn
                    .as_ref()
                    .filter(|_| !self.page_pane)
                    .and_then(|from| deeper_move(from, &asked))
                    .map(|dir| {
                        self.page_dir = dir;
                    })
                    .is_some();
                if !self.page_slide {
                    self.page_dir = if self.before.as_ref() == Some(&self.route) { -1.0 } else { 1.0 };
                }
                self.page_in = Some(Transition::start(if self.page_slide { ease::DEEPER } else { ease::PAGE }));
                self.before = self.drawn.clone();
                // The sidebar's name for a thread being opened, so its header reads right while it loads.
                let named = match &self.route {
                    Route::Channel(k) => self.model.sections.iter().flat_map(|s| &s.channels).find(|c| c.key == *k).map(|c| (k.to_string(), c.name.clone())),
                    Route::Dm(k) => self.model.direct.iter().find(|d| d.key == *k).map(|d| (format!("dm:{k}"), d.name.clone())),
                    _ => None,
                };
                if let Some((key, name)) = named.filter(|(k, _)| nova_shell::noted_title(k, cx).is_none()) {
                    nova_shell::note_title(&key, name, cx);
                }
                let unfolded = cx.try_global::<nova_shell::sidebar::Unfolded>().map(|u| u.0.clone()).unwrap_or_default();
                let from = self.drawn.as_ref().and_then(|r| selected_row(&self.model, r, &self.collapsed, &unfolded));
                let to = selected_row(&self.model, &self.route, &self.collapsed, &unfolded);
                self.glide = match (from, to) {
                    // The glide is movement: under reduced motion the row is simply selected.
                    (Some(a), Some(b)) if a != b && !cx.reduce_motion() => Some((a, b, Transition::start(ease::SELECT))),
                    _ => None,
                };
                // Focus left on the page that went away (a composer, a field) would leave the app
                // deaf to its shortcuts: the new page starts from the root (a page that wants its
                // field focused takes it while it draws).
                if nova_kit::overlays::open_id(cx).is_none() {
                    let root = self.focus.get_or_insert_with(|| cx.focus_handle()).clone();
                    window.focus(&root, cx);
                }
                // A thread page drawn next takes the keyboard in its chat box (T3 Code's focus on thread open), unless
                // the person is walking the sidebar with Alt+Up/Down: the next step must reach the sidebar, not the box.
                stepped = std::mem::take(&mut self.keyed);
                pages::chat::route_changed(stepped);
            }
            // The OS's reduce-motion setting, read as the app opens and on each route change (scenes keep theirs).
            if !motion::resting() {
                cx.set_reduce_motion(crate::pages::settings::appearance::motion_saved().reduced(motion::os_reduce_motion()));
            }
            // The New thread's import row reads the disk as a page opens, not on every frame (770).
            crate::chat::page_opened(cx);
            self.history.visit(&self.route);
            // Walking the rows with Alt+Up/Down is not opening a place: Recent keeps its order under the walk, or the
            // row just left would move up and the next step would land on it again.
            if !stepped {
                crate::real::note_opened(&mut self.model, &self.route);
            }
            let api = nova_data::api(cx);
            quiet_open(&mut self.model, &self.route, api.as_deref());
            self.remote = api.as_deref().and_then(|a| crate::real::hold_remote(a, &self.route, self.remote.take()));
            // A selection belongs to the page it was made on.
            nova_kit::selectable::clear(cx);
            self.drawn = Some(self.route.clone());
        }
        self.seen_opens = nova_kit::overlays::opens();
        if self.data.is_none() {
            self.data = Some(self.follow_data(cx));
        }
        follow_settings(&mut self.model, cx);
        foundations::settings::watch_appearance(window, cx);
        if let nova_shell::Route::Foundation(id) = self.route {
            if self.staged != Some(id) {
                self.staged = Some(id);
                self.onboarding = foundations::stage(id, &actions, self.canvas, window, cx);
            }
        }
        let (ws, search, chrome) = (this.downgrade(), this.downgrade(), self.chrome);
        let (menu_of, drop_on) = (this.downgrade(), this.downgrade());
        let (settle_of, settled_of) = (this.downgrade(), this.downgrade());
        let history_can = self.history_can(cx);
        let (can_back, can_forward) = history_can;
        let step = |act: foundations::data::Act| -> nova_shell::sidebar::HistoryStep {
            let run = actions.run.clone();
            Rc::new(move |w, cx| run(act.clone(), w, cx))
        };
        let events = SidebarEvents {
            navigate: Rc::new(move |r, w, cx| {
                nav.update(cx, |v, cx| v.go_to(r, w, cx));
            }),
            toggle_section: Rc::new(move |i, _, cx| {
                this.update(cx, |v, cx| {
                    if let Some(c) = v.collapsed.get_mut(i) {
                        *c = !*c;
                        if let Some(key) = nova_shell::sidebar::fold_keys(&v.model).get(i) {
                            foundations::settings::set(key, if *c { "true" } else { "false" });
                        }
                    }
                    cx.notify();
                })
            }),
            open_workspace: Rc::new(move |w, cx| foundations::open_switcher(ws.clone(), chrome, w, cx)),
            open_search: Rc::new(move |w, cx| foundations::open_search(search.clone(), chrome, w, cx)),
            context: Rc::new(move |target, at, w, cx| foundations::sidebar_menu::open(menu_of.clone(), target, at, w, cx)),
            dropped: Rc::new(move |what, onto, w, cx| foundations::sidebar_menu::dropped(drop_on.clone(), what, onto, w, cx)),
            settle: Rc::new(move |key, w, cx| foundations::sidebar_menu::settle_row(settle_of.clone(), key, w, cx)),
            open_settled: Rc::new(move |at, w, cx| foundations::sidebar_menu::open_settled(settled_of.clone(), at, w, cx)),
            back: can_back.then(|| step(foundations::data::Act::Back)),
            forward: can_forward.then(|| step(foundations::data::Act::Forward)),
        };
        // The thread menu's Turn into tickets row runs the Factory's proposal (chat::more asks for it).
        if !cx.has_global::<crate::chat::more::Tickets>() {
            cx.set_global(crate::chat::more::Tickets(Rc::new(pages::factory::split::start)));
        }
        // The person's sidebar width (W8): loaded once, and saved when a drag ends. Scenes and shots keep the default.
        if self.canvas.is_none() && !cx.has_global::<nova_shell::SidebarWidthSaver>() {
            if let Some(w) = pages::foundations::settings::get("settings.sidebar_w").and_then(|v| v.parse::<f32>().ok()) {
                nova_kit::units::set_sidebar_w(w);
            }
            cx.set_global(nova_shell::SidebarWidthSaver(Rc::new(|w| pages::foundations::settings::set("settings.sidebar_w", &w.to_string()))));
        }
        if !cx.has_global::<nova_shell::Navigator>() {
            cx.set_global(nova_shell::Navigator(Rc::new(|r, window, cx| {
                if let Some(Some(root)) = window.root::<Nova>() {
                    root.update(cx, |v, cx| {
                        v.route = r;
                        cx.notify();
                    })
                }
            })));
        }
        if self.stale_sub.is_none() {
            // Nova's notify is passed on to the column before the frame is drawn, so the column draws again on its
            // cached path and keeps its cache (`page_told`).
            self.stale_sub = Some(cx.observe_self(|this, cx| {
                this.page_stale = true;
                if let Some(main) = this.main.clone() {
                    this.page_told = true;
                    main.update(cx, |_, cx| cx.notify());
                }
            }));
        }
        if self.active_sub.is_none() {
            // Returning to Nova (alt-tab / click back) restores keyboard focus to the open chat surface's composer.
            self.active_sub = Some(cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active()
                    || this.bare_open
                    || this.onboarding.is_some()
                    || nova_kit::overlays::open_id(cx).is_some()
                {
                    return;
                }
                if let Some(comp) = active_composer(&this.route, window, cx) {
                    let f = comp.read(cx).text_focus(cx);
                    window.focus(&f, cx);
                    comp.update(cx, |_, cx| cx.notify());
                }
            }));
        }
        cx.set_global(nova_shell::History { back: events.back.clone(), forward: events.forward.clone() });
        // The sidebar is a still part: its live marks draw on its stage, so their frames leave it as drawn.
        let make = || -> nova_kit::motion::Build {
            Rc::new(move |window, cx| match me.upgrade() {
                Some(n) => n.update(cx, |n, cx| {
                    nova_shell::sidebar::set_fill_lifted(n.fill_lifted());
                    let built = sidebar(&n.model, &n.sidebar_route(), &n.collapsed, n.chrome, &events, window, cx);
                    nova_shell::sidebar::set_fill_lifted(false);
                    built
                }),
                None => div(),
            })
        };
        // Reduced motion turned on mid-glide: the selection is simply where it lands (spec 6).
        if cx.reduce_motion() {
            self.glide = None;
        }
        let (side, stage) = nova_kit::motion::still("sidebar", self.sidebar_key(history_can, cx), make, window, cx);
        let glide = self.glide.filter(|g| g.2.active()).map(|(a, b, tr)| glide_on_rows(glide_fill(a, b, tr, window, cx), nova_shell::sidebar::rows_view()));
        let side = div().size_full().child(side).child(stage.layer()).children(glide);
        if std::mem::replace(&mut self.was_onboarding, self.onboarding.is_some()) && self.onboarding.is_none() {
            // The sky plates are onboarding's alone: let them go with it (Speed lane audit, 6 to 14 MB).
            foundations::onboarding::preview::free(window);
            self.page_in = Some(Transition::start(ease::PAGE));
            self.page_pane = false;
        }
        let bare = self.onboarding.clone().map(|f| f.into_any_element()).or_else(|| foundations::bare(&self.route, Some(f32::from(size.width) / nova_kit::zoom()), window, cx));
        self.bare_open = bare.is_some();
        let bare_open = self.bare_open;
        let app = match bare {
            Some(content) => foundations::bare_frame(content, self.chrome, window, cx),
            None => {
                let page_in = self.page_in.filter(Transition::active);
                let (route, flags, chrome, page_dir, page_slide, page_pane) = (self.route.clone(), self.flags, self.chrome, self.page_dir, self.page_slide, self.page_pane);
                let main = self.main.get_or_insert_with(|| {
                    cx.new(|_| Main { route: route.clone(), flags, chrome, page_in, page_dir, page_slide, page_pane, stage: Default::default(), stages: Default::default() })
                }).clone();
                // A notify reaches a view only on the next frame: a page with news draws uncached this frame instead.
                let moved = main.update(cx, |m, _| {
                    // A fade draws the page once as it starts (its veil redraws on its own); a slide moves the page.
                    let slide = page_slide && !page_pane && (page_in.is_some() || m.page_in.is_some());
                    let moved = m.route != route || m.flags != flags || m.chrome != chrome || (page_in.is_some() && m.page_in.is_none()) || slide;
                    (m.route, m.flags, m.chrome, m.page_in, m.page_dir, m.page_slide, m.page_pane) = (route, flags, chrome, page_in, page_dir, page_slide, page_pane);
                    moved
                });
                // Uncached costs the column its cache: GPUI drops a cached view's state on a frame that does not use
                // it, and the next frame builds the page a second time. So a notify the column was told of before the
                // frame draws through the cache. A move (route, flags, a fade) stays uncached: the column then
                // renders before the sidebar, which reads what the page notes as it draws (a side thread's title).
                let told = std::mem::replace(&mut self.page_told, false);
                let fresh = moved || (std::mem::replace(&mut self.page_stale, false) && !told);
                let stages = main.read(cx).stages.clone();
                let main = if fresh { main.into_any_element() } else { main.cached(div().size_full().style().clone()).into_any_element() };
                // The page's live stages, after the column: drawn on every frame, from the column's last render.
                frame_main(side, div().size_full().relative().child(main).child(stages.layer()), window, cx)
            }
        };
        // The overlay layer sits over the page, inside the canvas so scenes and tiles move it too.
        // The text selection's highlight and quote button over the page, under the menus and toasts.
        // Named so a test can tell what paints over the page from the page itself (text_size_safe).
        let layers = div().absolute().left_0().top_0().size_full().debug_selector(|| "overlay-layer".into());
        let app = div().size_full().relative().child(app).child(layers.child(nova_kit::selectable::layer(cx)).child(nova_kit::overlays::layer(cx)));
        let keys = actions.clone();
        let (nav_back, nav_fwd, nav_swipe, swipe, held, released) =
            (actions.clone(), actions.clone(), actions.clone(), self.swipe.clone(), self.swipe.clone(), self.swipe.clone());
        let shown = self.route.clone();
        let focus = self.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        // After the page column has drawn (a view of its own, built after this render): a page that takes the keyboard
        // while nothing else has it (the mark editor's Escape) gets it first.
        if window.focused(cx).is_none() {
            let root = focus.clone();
            window.defer(cx, move |window, cx| {
                if window.focused(cx).is_none() {
                    window.focus(&root, cx);
                }
            });
        }
        let t = cx.theme();
        let root = div()
            .id("nova")
            .size_full()
            .relative()
            .overflow_hidden()
            .font_family(UI)
            .font_features(ui_features())
            .text_color(t.text1)
            .when(!nova_kit::platform::vibrancy(), |d| d.bg(t.bg))
            .track_focus(&focus)
            // The mouse's side buttons are Back and Forward, as the sidebar's chevrons and Cmd+[ and Cmd+] are (W8b).
            .on_mouse_up(MouseButton::Navigate(NavigationDirection::Back), move |_, window, cx| (nav_back.run)(foundations::data::Act::Back, window, cx))
            .on_mouse_up(MouseButton::Navigate(NavigationDirection::Forward), move |_, window, cx| (nav_fwd.run)(foundations::data::Act::Forward, window, cx))
            .on_mouse_up(MouseButton::Left, {
                let route = shown.clone();
                let root_focus = focus.clone();
                move |_, window, cx| {
                    if bare_open
                        || nova_kit::overlays::open_id(cx).is_some()
                        || nova_kit::selectable::dragging(cx)
                        || nova_kit::selectable::selected_text(cx).is_some()
                    {
                        return;
                    }
                    let held = window.focused(cx);
                    if held.is_none() || held.as_ref() == Some(&root_focus) {
                        if let Some(comp) = active_composer(&route, window, cx) {
                            let f = comp.read(cx).text_focus(cx);
                            window.focus(&f, cx);
                            comp.update(cx, |_, cx| cx.notify());
                        }
                    }
                }
            })
            .capture_any_mouse_down(move |ev, _, _| {
                if ev.button == MouseButton::Left {
                    held.held.set(true)
                }
            })
            .capture_any_mouse_up(move |ev, _, _| {
                if ev.button == MouseButton::Left {
                    released.held.set(false)
                }
            })
            // A clear two-finger sideways swipe steps the history once per gesture; a region that scrolls sideways has
            // taken the event before it gets here.
            .on_scroll(move |ev, window, cx| {
                let gpui::ScrollDelta::Pixels(d) = ev.delta else { return };
                if ev.modifiers.modified() {
                    return;
                }
                if let Some(by) = swipe.feed(f32::from(d.x), f32::from(d.y), ev.touch_phase) {
                    (nav_swipe.run)(if by < 0 { foundations::data::Act::Back } else { foundations::data::Act::Forward }, window, cx);
                }
            })
            // App-wide shortcuts in the capture phase, so a focused page control cannot swallow them.
            .capture_key_down(move |ev, window, cx| {
                if foundations::global_key(ev, &keys, window, cx) {
                    cx.stop_propagation();
                }
            })
            .on_key_down({
                let key_root = focus.clone();
                move |ev, window, cx| {
                if nova_kit::controls::focus::tab_keys(ev, window, cx) {
                    cx.stop_propagation();
                } else if pages::settings::back_key(&shown, ev, cx) && back.upgrade().is_some_and(|n| n.read(cx).route == shown) {
                    // After the page's own keys (a field's Cancel, the recorder): only a key nothing used goes back.
                    pages::settings::navigate(Route::Settings, window, cx);
                    cx.stop_propagation();
                } else if pages::settings::close_key(&shown, ev, cx) && back.upgrade().is_some_and(|n| n.read(cx).route == shown) {
                    // #1036: Escape anywhere else in Settings closes it, as its X does.
                    pages::settings::close(window, cx);
                    cx.stop_propagation();
                } else if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() && !bare_open && nova_kit::overlays::open_id(cx).is_none() && (close_newest_pane(&shown, cx) || pages::surfaces::close_shown(window, cx)) {
                    // An Escape that reached here was used by nothing (no field, menu or sheet).
                    cx.stop_propagation();
                } else if !bare_open
                    && nova_kit::overlays::open_id(cx).is_none()
                    && (!window.has_focused_text_input() || window.focused(cx).as_ref() == Some(&key_root))
                    && !ev.keystroke.modifiers.control
                    && !ev.keystroke.modifiers.platform
                    && !ev.keystroke.modifiers.alt
                    && !ev.keystroke.modifiers.function
                {
                    // Typing anywhere on a chat surface where no text input has focus (a clicked button, a hidden
                    // pane) lands straight in its composer.
                    let ch = ev.keystroke.key_char.as_deref().or_else(|| (ev.keystroke.key.len() == 1).then_some(ev.keystroke.key.as_str()));
                    if let Some(ch) = ch.filter(|s| !s.is_empty() && !s.chars().all(char::is_control)) {
                        if let Some(comp) = active_composer(&shown, window, cx) {
                            let (f, area) = {
                                let c = comp.read(cx);
                                (c.text_focus(cx), c.area.clone())
                            };
                            window.focus(&f, cx);
                            area.update(cx, |a, cx| a.insert(ch, cx));
                            comp.update(cx, |_, cx| cx.notify());
                            cx.stop_propagation();
                        }
                    }
                }
                }
            });
        let root = match self.canvas {
            Some(size) => root.child(
                div().absolute().left(self.offset.x).top(self.offset.y).w(size.width).h(size.height).child(app),
            ),
            None => root.child(app),
        };
        // Last, so a surface with its own wheel glide (the chat list) catches its notches first (T7).
        root.child(nova_kit::scroll::wheel(window, cx))
    }
}

#[cfg(test)]
mod tests {
    /// A walk script opens a Settings page by its slug (`open settings:tools`); bare `settings` stays Settings.
    #[test]
    fn a_settings_route_names_its_page() {
        assert_eq!(super::decode_route("settings:tools"), Some(Route::SettingsPage("tools".into())));
        assert_eq!(super::decode_route("settings"), Some(Route::Settings));
    }

    use super::*;
    use gpui::{TestAppContext, VisualTestContext};
    use std::time::{Duration, Instant};

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn press(cx: &mut VisualTestContext, sel: &'static str) {
        let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        // A pane slides and a dialog fades: wait out the motion the click started.
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
    }

    /// The open thread shows no unread dot, the store counts it read, a rebuild keeps it quiet, and a
    /// thread that is not open keeps its count.
    #[test]
    fn the_open_thread_shows_no_unread_and_others_keep_theirs() {
        let api = nova_data::testing::boot_temp("quiet-open").api;
        let a = api.create_thread("Open one".into(), "codex".into(), None, None, None).unwrap();
        let b = api.create_thread("Other one".into(), "codex".into(), None, None, None).unwrap();
        for id in [a, b] {
            api.store.lock().unwrap().add_message(id, "agent", "text", r#"{"type":"text","delta":"Done."}"#).unwrap();
        }
        let unread = |m: &SidebarModel, id: i64| {
            m.sections.iter().flat_map(|s| &s.channels).find(|c| c.key.as_ref() == crate::real::thread_key(id)).expect("listed").unread
        };
        let route = Route::Channel(crate::real::thread_key(a).into());
        let mut m = crate::real::sidebar(&api);
        assert_eq!((unread(&m, a), unread(&m, b)), (Some(1), Some(1)), "both replies start unread");
        quiet_open(&mut m, &route, Some(&*api));
        assert_eq!((unread(&m, a), unread(&m, b)), (None, Some(1)), "only the open thread is quiet");
        let mut again = crate::real::sidebar(&api);
        assert_eq!(unread(&again, a), None, "the store counts the open thread read");
        api.store.lock().unwrap().add_message(a, "agent", "text", r#"{"type":"text","delta":"More."}"#).unwrap();
        again = crate::real::sidebar(&api);
        quiet_open(&mut again, &route, Some(&*api));
        assert_eq!((unread(&again, a), unread(&again, b)), (None, Some(1)), "a reply landing while it is open stays quiet");
    }

    /// "Show me where and open it": a Pilot's `artifact {open: true}` (`thread://open`) opened nothing
    /// unless the pane was already on screen. A person on another page stays where they are.
    ///
    /// Contract change (DECISIONS "Pages side by side"): this test expected a project-less
    /// thread (shown as a channel) to move to a coding layout's Preview. A channel is a conversation: its page opens
    /// beside it, the channel kept, as in a Pilot DM. Only a coding thread (one with a folder) moves to its Preview.
    #[gpui::test]
    fn a_pilots_open_page_opens_beside_a_channel_and_in_a_coding_threads_preview(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("open-pane");
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let thread = api.create_thread("Tree".into(), "codex".into(), None, None, None).unwrap();
        let other = api.create_thread("Other".into(), "codex".into(), None, None, None).unwrap();
        let html = "<h1>Tree</h1>";
        api.store.lock().unwrap().add_artifact(thread, "tree", "Tree", "", "html", "html", html).unwrap();
        let here = crate::real::route_of(&api, thread);
        let (nova, cx) = cx.add_window_view({
            let here = here.clone();
            move |_, _| Nova::new(here, Chrome::Mac)
        });
        cx.run_until_parked();
        let open = |id: i64| api.events.emit("thread://open", nova_data::serde_json::json!({ "thread_id": id, "surface": "preview", "key": "tree", "version": 1 }));
        open(other);
        cx.run_until_parked();
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), here, "another thread's page is left alone");
        open(thread);
        cx.run_until_parked();
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), here, "the channel stays: no coding layout");
        let key = crate::real::thread_key(thread);
        let p = cx.update(|_, cx| crate::chat::thread(&key, cx).read(cx).page_panel.clone()).expect("the page opens beside the channel");
        assert_eq!(p.key, "tree");
        // A coding thread (it has a folder) opens its page in its own Preview.
        let dir = std::env::temp_dir().join(format!("open-pane-code-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let code = api.create_thread("Code".into(), "codex".into(), None, None, None).unwrap();
        api.store.lock().unwrap().set_thread_project(code, Some(&dir.to_string_lossy())).unwrap();
        api.store.lock().unwrap().add_artifact(code, "tree", "Tree", "", "html", "html", html).unwrap();
        let there = crate::real::route_of(&api, code);
        nova.update(cx, |n, cx| {
            n.route = there.clone();
            cx.notify();
        });
        cx.run_until_parked();
        open(code);
        cx.run_until_parked();
        assert_eq!(
            nova.read_with(cx, |n, _| n.route.clone()),
            pages::surfaces::real_route(code, &pages::surfaces::Open::parse("preview").unwrap()),
            "a coding thread's pane opens on its Preview"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A thread another of the person's computers runs streams here only while a window shows it: the window holds one
    /// watch on the channel while the thread is open, none on another page or on a thread of this computer's own, and
    /// none once the window closes.
    #[gpui::test]
    fn a_window_watches_a_thread_from_another_computer_only_while_it_is_open(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let net = nova_data::seq_shell::peers::net::MemNetwork::new();
        let booted = nova_data::testing::boot_temp_with("remote-hold", nova_data::testing::mem_peers(&net, Default::default(), Default::default()));
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        cx.update(|cx| nova_data::accept_peers(cx)).expect("the node starts");
        let env = nova_data::peers::env(&api).expect("the channel to the person's other computers runs");
        // The studio's thread, copied here by the device sync, and one of this computer's own.
        let dir = nova_data::testing::TestDir::new("remote-hold-studio");
        let studio = nova_data::sequence_core::store::Store::open(dir.path().join("studio.db")).unwrap();
        let theirs = studio.create_thread("Fix the form", "claude", None).unwrap();
        studio.add_message(theirs, "user", "text", "fix the form").unwrap();
        let uid = studio.sync_uid("thread", &theirs.to_string()).unwrap();
        let ops = studio.mem_ops_since(&studio.mem_device().unwrap(), 0).unwrap();
        api.store.lock().unwrap().mem_apply(&ops).unwrap();
        let copy = api.store.lock().unwrap().thread_with_uid(&uid).unwrap().expect("the copy is here");
        let own = api.create_thread("Mine".into(), "codex".into(), None, None, None).unwrap();
        let route = |id: i64| Route::Channel(crate::real::thread_key(id).into());

        let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route(copy), Chrome::Mac));
        let go = |to: Route, vcx: &mut VisualTestContext| {
            nova.update(vcx, |n, cx| {
                n.route = to;
                cx.notify();
            });
            vcx.run_until_parked();
            frame(vcx);
        };
        vcx.run_until_parked();
        frame(vcx);
        let held = |vcx: &mut VisualTestContext| (env.watching(), nova.read_with(vcx, |n, _| n.watching_remote()));
        assert_eq!(held(vcx), (1, 1), "the studio's thread is open: one watch");
        go(Route::Home, vcx);
        assert_eq!(held(vcx), (0, 0), "another page: the watch ends");
        go(route(copy), vcx);
        assert_eq!(held(vcx), (1, 1), "open again: watched again");
        // A pane beside it (a coding thread's Files) and the thread opened under another keep showing it: one watch.
        go(Route::Surface(Box::new(route(copy)), "files".into()), vcx);
        assert_eq!(held(vcx), (1, 1), "a pane open beside the thread");
        go(Route::Thread(crate::real::thread_key(own).into(), crate::real::thread_key(copy).into()), vcx);
        assert_eq!(held(vcx), (1, 1), "the thread opened under another");
        go(route(own), vcx);
        assert_eq!(held(vcx), (0, 0), "a thread this computer runs is not watched");
        go(route(copy), vcx);
        assert_eq!(held(vcx), (1, 1));
        // In the app the window is the root's only owner: the test lets go of its own handle too.
        drop(nova);
        vcx.update(|window, _| window.remove_window());
        vcx.run_until_parked();
        assert_eq!(env.watching(), 0, "the window closed: no watch is left");
        api.live.get().unwrap().peers.get().unwrap().shutdown();
    }

    /// 06: the Pilot whose DM is open shows no unread dot either.
    #[test]
    fn the_open_pilot_dm_shows_no_unread() {
        let api = nova_data::testing::boot_temp("quiet-open-dm").api;
        let draft = nova_data::sequence_core::teammates::Draft { name: "Ada".into(), agent: "claude".into(), ..Default::default() };
        let mate = api.teammate_save(draft, None, None).unwrap();
        let id = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("the DM thread");
        api.store.lock().unwrap().add_message(id, "agent", "text", "Found three flaky tests.").unwrap();
        let mut m = crate::real::sidebar(&api);
        let unread = |m: &SidebarModel| m.direct.iter().find(|d| d.key.as_ref() == mate.id).expect("the Pilot's row").unread;
        assert_eq!(unread(&m), Some(1), "the reply starts unread");
        quiet_open(&mut m, &Route::Dm(mate.id.clone().into()), Some(&*api));
        assert_eq!(unread(&m), None, "the open DM is quiet");
    }

    /// BRAND 10: one sidebar button. It is at the top of the sidebar; pressed, the sidebar goes and the same button
    /// is in the top bar, never in both places; pressed again, the sidebar is back.
    #[gpui::test]
    fn the_one_sidebar_button_closes_the_sidebar_and_moves_to_the_top_bar(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        // A page with a name in the top bar (Home's bar holds its view switch instead).
        let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Tokens, Chrome::Mac));
        cx.run_until_parked();
        nova_kit::motion::run_out();
        cx.update(|w, cx| { w.simulate_next_frame(cx); });
        cx.run_until_parked();
        let head = cx.debug_bounds("sb-head").expect("the sidebar");
        let open = cx.debug_bounds("sb-toggle").expect("its button");
        assert!(open.right() <= head.right() && open.bottom() <= head.bottom(), "the button is in the sidebar's head: {open:?}");
        press(cx, "sb-toggle");
        assert!(cx.debug_bounds("sb-head").is_none(), "the sidebar is closed");
        let shut = cx.debug_bounds("sb-toggle").expect("the button moved to the top bar");
        assert!(f32::from(shut.left()) >= 84., "clear of the Mac's window buttons: {shut:?}");
        let pill = cx.debug_bounds("header-name-pill").expect("the room's name");
        assert!(shut.right() < pill.left(), "left of the name");
        press(cx, "sb-toggle");
        assert!(cx.debug_bounds("sb-head").is_some(), "and the sidebar is back");
        nova_kit::units::set_sidebar_shut(false);
    }

    /// Reason's focus mode (demo.reasonmachines.com): one key closes the sidebar and the
    /// Details panel, leaving the thread, its top bar and the chat box; the same key brings the sidebar back.
    #[gpui::test]
    fn focus_mode_closes_the_sidebar_and_details_and_comes_back(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        nova_kit::units::set_sidebar_shut(false);
        let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Dm("Lead".into()), Chrome::Mac));
        cx.run_until_parked();
        let view = cx.update(|_, cx| crate::chat::thread("dm:Lead", cx));
        cx.update(|_, cx| view.update(cx, |v, cx| if !v.details_open { v.toggle_details(cx) }));
        cx.run_until_parked();
        assert!(cx.debug_bounds("sb-head").is_some(), "control: the sidebar is open");
        cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-." } else { "ctrl-." });
        cx.run_until_parked();
        frame(cx);
        assert!(nova_kit::units::sidebar_shut(), "focus mode closes the sidebar");
        assert!(!view.read_with(cx, |v, _| v.details_open), "and the Details panel");
        cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-." } else { "ctrl-." });
        cx.run_until_parked();
        frame(cx);
        assert!(!nova_kit::units::sidebar_shut(), "the key again brings the sidebar back");
        nova_kit::units::set_sidebar_shut(false);
    }

    /// Merge of lane M2: focus mode and the one sidebar button (or Cmd+B) share the sidebar's state, so after focus mode
    /// shuts it the button and Cmd+B open it, and focus mode's key after the button shuts it again: never out of step.
    #[gpui::test]
    fn focus_mode_and_the_sidebar_toggle_stay_in_step(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        nova_kit::units::set_sidebar_shut(false);
        let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Dm("Lead".into()), Chrome::Mac));
        cx.run_until_parked();
        let key = |k: &str| if cfg!(target_os = "macos") { format!("cmd-{k}") } else { format!("ctrl-{k}") };
        cx.simulate_keystrokes(&key("."));
        cx.run_until_parked();
        frame(cx);
        assert!(nova_kit::units::sidebar_shut(), "focus mode shut it");
        let button = cx.debug_bounds("sb-toggle").expect("the one sidebar button, shut too");
        cx.simulate_click(button.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        frame(cx);
        assert!(!nova_kit::units::sidebar_shut(), "the button opens what focus mode shut");
        assert_eq!(cx.debug_bounds("sb-toggle").map(|b| b.origin), Some(button.origin), "the button stays in its one place");
        cx.simulate_keystrokes(&key("."));
        cx.run_until_parked();
        frame(cx);
        assert!(nova_kit::units::sidebar_shut(), "focus mode shuts it again");
        cx.simulate_keystrokes(&key("b"));
        cx.run_until_parked();
        frame(cx);
        assert!(!nova_kit::units::sidebar_shut(), "Cmd+B opens it");
        nova_kit::units::set_sidebar_shut(false);
    }

    /// Reason's focus mode keeps Back and Forward beside the sidebar button in the top bar; ours went
    /// with the sidebar. Closed, the top bar holds the button, then Back and Forward, and Back goes back.
    #[gpui::test]
    fn a_closed_sidebar_keeps_back_and_forward_in_the_top_bar(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        nova_kit::units::set_sidebar_shut(false);
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
        cx.run_until_parked();
        nova.update(cx, |v, cx| {
            v.route = Route::Dm("Lead".into());
            cx.notify();
        });
        cx.run_until_parked();
        frame(cx);
        assert!(cx.debug_bounds("header-back").is_none(), "control: open, the sidebar holds them");
        press(cx, "sb-toggle");
        frame(cx);
        let toggle = cx.debug_bounds("sb-toggle").expect("the button in the top bar");
        let back = cx.debug_bounds("header-back").expect("Back in the top bar");
        let fwd = cx.debug_bounds("header-forward").expect("Forward in the top bar");
        assert!(toggle.right() <= back.left() && back.right() <= fwd.left(), "button, Back, Forward: {toggle:?} {back:?} {fwd:?}");
        nova_kit::units::set_sidebar_shut(false);
    }

    /// The top pill's name keeps the tails of its letters (the g must render whole): the
    /// name is cut sideways only, by a clip that reaches the ink's overhang above and below the line. The label
    /// clipped its own 17 px line box before, which took the tail off every g, p and y.
    #[gpui::test]
    fn the_top_pill_cuts_its_name_sideways_only(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        // A page with a name in the top bar (Home's bar holds its view switch instead).
        let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Tokens, Chrome::Mac));
        cx.run_until_parked();
        let pill = cx.debug_bounds("header-name-pill").expect("the room's name");
        let clip = cx.debug_bounds("header-name-clip").expect("the name's clip");
        let line = f32::from(clip.size.height) - 2. * nova_kit::typeface::INK_OVERHANG;
        assert!(line >= nova_shell::header::TITLE.size, "the clip is the line and the overhang both ways: {clip:?}");
        assert!(clip.top() >= pill.top() && clip.bottom() <= pill.bottom(), "and it stays inside the pill: {clip:?} in {pill:?}");
    }

    /// Plan section 14 (Nov 20): a coding thread's pill wears its project's tile where the laptop stood, the same tile
    /// its sidebar row wears (the sample's Signup form works in the website folder: WE).
    ///
    /// Contract change (P4): the sample's tiles come from its folders as Settings lists them, so WL became WE.
    #[gpui::test]
    fn a_coding_threads_pill_wears_its_projects_tile(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = crate::pages::surfaces::scene_route("file/docs/launch-plan.md");
        let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
        cx.run_until_parked();
        // Contract change (as Reason): a coding session's title is its mark and plain words on the bar's
        // left, no pill; the mark is Reason's 16 place glyph (was the pill's 20).
        let pill = cx.debug_bounds("header-session-title").expect("the room's name");
        let tile = cx.debug_bounds("header-tile").expect("the project's tile in the title");
        assert!(tile.left() >= pill.left() && tile.right() <= pill.right(), "inside the title: {tile:?} in {pill:?}");
        assert_eq!(f32::from(tile.size.width), nova_shell::header::SESSION_GLYPH, "the glyph's size");
        let row = crate::fixtures::sample_tile("signup-form").expect("the row's tile");
        assert_eq!(row.letters.as_ref(), "WE", "the row and the pill share one tile");
        assert!(crate::fixtures::sample_tile("launch-email").is_none(), "a chat has none");
    }

    /// Escape left the Preview open. Only the chat box closed a pane on Escape, and a page chip
    /// opened by keyboard keeps the keyboard on the chip. Escape that nothing else used closes the newest pane beside
    /// the shown thread, wherever the keyboard is; an open menu or sheet still gets its Escape first.
    #[gpui::test]
    fn escape_nothing_else_used_closes_the_newest_pane(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
        cx.run_until_parked();
        nova.update_in(cx, |n, window, cx| n.go_to(Route::Channel("site-launch".into()), window, cx));
        cx.run_until_parked();
        frame(cx);
        let open_page = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| crate::chat::thread("site-launch", cx).update(cx, |v, cx| v.open_page_panel(crate::chat::page_panel::sample(), cx)));
            cx.run_until_parked();
            frame(cx);
        };
        let page_open = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::chat::thread("site-launch", cx).read(cx).sides().contains(&crate::chat::side::Side::Page));
        open_page(cx);
        assert!(page_open(cx), "the Page is open beside the thread");
        // The keyboard is off the chat box, as after a chip opened by keyboard.
        let root = nova.read_with(cx, |n, _| n.focus.clone()).expect("the app root");
        cx.update(|window, cx| window.focus(&root, cx));
        frame(cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!page_open(cx), "Escape closes it");
        // Control: an open sheet takes its own Escape, and the pane stays for the next one.
        open_page(cx);
        cx.update(|window, cx| crate::pages::settings::open_for(&Route::Settings, &Route::Channel("site-launch".into()), window, cx));
        cx.run_until_parked();
        frame(cx);
        assert!(cx.update(|_, cx| nova_kit::overlays::open_id(cx).is_some()), "Settings is open");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        frame(cx);
        assert!(cx.update(|_, cx| nova_kit::overlays::open_id(cx).is_none()), "the first Escape closes Settings");
        assert!(page_open(cx), "and leaves the Page");
        cx.update(|window, cx| window.focus(&root, cx));
        frame(cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!page_open(cx), "the next one closes the Page");
    }

    /// The same Escape shuts the work pane (Changes, Files, Preview) beside a thread, as its close button does: on a
    /// stored thread the page chip opened its Preview there, and Escape left it open.
    #[gpui::test]
    fn escape_nothing_else_used_shuts_the_work_pane(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let route = crate::pages::surfaces::scene_route("changes");
        let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
        cx.run_until_parked();
        frame(cx);
        assert!(cx.debug_bounds("pane-close").is_some(), "the pane is open");
        let root = nova.read_with(cx, |n, _| n.focus.clone()).expect("the app root");
        cx.update(|window, cx| window.focus(&root, cx));
        frame(cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        frame(cx);
        assert!(cx.debug_bounds("pane-close").is_none(), "Escape shut it");
        assert!(cx.debug_bounds("pane-closed-chat").is_some() || cx.debug_bounds("composer-column").is_some(), "the thread stays");
    }

    /// T3 Code's focus on thread open: a thread just opened takes the keyboard in its chat box, so typing goes in; it
    /// does so once per opening (a later move of focus is left alone), and again on coming back to it.
    #[gpui::test]
    fn opening_a_thread_puts_the_keyboard_in_its_chat_box(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
        cx.run_until_parked();
        let open = |cx: &mut VisualTestContext, route: Route| {
            nova.update_in(cx, |n, window, cx| n.go_to(route, window, cx));
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        };
        let in_box = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                let c = crate::chat::thread("site-launch", cx).read(cx).composer.clone();
                let f = c.read(cx).text_focus(cx);
                f.is_focused(window)
            })
        };
        open(cx, Route::Channel("site-launch".into()));
        assert!(in_box(cx), "the opened thread's chat box has the keyboard");
        cx.simulate_input("hi");
        let typed = cx.update(|_, cx| {
            let c = crate::chat::thread("site-launch", cx).read(cx).composer.clone();
            c.read(cx).text(cx)
        });
        assert_eq!(typed, "hi", "typing goes straight in");
        // Focus moved away by the person stays away while the thread is open.
        let root = nova.read_with(cx, |n, _| n.focus.clone()).expect("the app root");
        cx.update(|window, cx| window.focus(&root, cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(!in_box(cx), "once per opening: a later move of focus is kept");
        open(cx, Route::Home);
        open(cx, Route::Channel("site-launch".into()));
        assert!(in_box(cx), "coming back takes it again");
    }

    /// BRAND 10: the plus on Channels opens New on a channel, the plus on Threads on a coding thread.
    #[gpui::test]
    fn a_sections_plus_opens_new_on_its_kind(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
        cx.run_until_parked();
        // Contract change (a pop-up is cleaner than a channel name row): the plus on Channels opens New with the
        // channel's name dialog over it.
        press(cx, "sb-threads-add");
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), Route::NewThread, "the threads plus opens New");
        assert_eq!(cx.update(|_, cx| crate::chat::thread("new", cx).read(cx).new_kind), crate::chat::add::NewKind::Code, "on a coding thread");
        press(cx, "sb-channels-add");
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), Route::NewThread, "the channels plus opens New");
        assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some("new-channel"), "with the name dialog");
    }

    fn launch_folder(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nova-launch-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("SEQUENCE_DATA", &dir);
        crate::pages::foundations::settings::enable_for_this_test();
        dir
    }

    /// A saved route that hung its first frame left every later launch with no window. A launch
    /// marks the route it reopens until that route has drawn; the next launch reads a mark left behind as "this route
    /// never drew" and opens New thread instead, once, and forgets the route.
    #[test]
    fn a_saved_route_that_never_drew_is_not_reopened() {
        use crate::pages::foundations::settings::{get, get_in, set};
        let dir = launch_folder("mark");
        set("nav.last_route", "channel:general");
        assert_eq!(launch_route(), Route::Channel("general".into()));
        assert!(launch_restoring(), "the launch is on its way to a saved route");
        launch_drawn();
        assert!(!launch_restoring(), "it drew");
        assert_eq!(launch_route(), Route::Channel("general".into()), "control: a route that drew is reopened");
        launch_drawn();
        set("nav.last_route", "dm:nova");
        assert_eq!(launch_route(), Route::Dm("nova".into()));
        assert_eq!(get_in(&dir, "nav.restoring").as_deref(), Some("true"), "the mark is on disk before the route draws");
        // No `launch_drawn`: that launch hung or died drawing its route.
        assert_eq!(launch_route(), Route::NewThread, "the next launch does not walk into it again");
        assert!(!launch_restoring(), "New thread is not a saved route to wait for");
        assert_eq!(get("nav.last_route").as_deref(), Some("new"), "the route is forgotten");
        assert_eq!(launch_route(), Route::NewThread, "and stays forgotten");
        crate::pages::foundations::settings::isolate();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The launch's watch: it calls for help only when the first frame has not come in time.
    #[test]
    fn the_launch_watch_fires_only_when_the_first_frame_never_comes() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{mpsc, Arc};
        let (tx, rx) = mpsc::channel::<&str>();
        let never = Arc::new(AtomicBool::new(false));
        let t = tx.clone();
        launch_watch(never, Duration::from_millis(50), move || t.send("stuck").unwrap());
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok("stuck"), "no first frame: the watch fires");
        let drew = Arc::new(AtomicBool::new(false));
        launch_watch(drew.clone(), Duration::from_millis(300), move || tx.send("stuck").unwrap());
        drew.store(true, Ordering::SeqCst);
        assert!(rx.recv_timeout(Duration::from_millis(900)).is_err(), "control: a launch that drew is left alone");
    }

    /// A route is saved for the next launch once its frame has drawn, never before: a route that hangs its own first
    /// frame is not the one the next launch reopens.
    #[gpui::test]
    fn a_route_is_saved_once_it_has_drawn(cx: &mut TestAppContext) {
        use crate::pages::foundations::settings::get;
        let dir = launch_folder("drawn");
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
        cx.run_until_parked();
        frame(cx);
        cx.update(|window, cx| {
            nova.update(cx, |n, cx| {
                n.route = Route::Automations;
                cx.notify();
            });
            let drawn = window.draw(cx);
            assert_ne!(get("nav.last_route").as_deref(), Some("automations"), "not while its frame is still drawing");
            drawn.clear(cx);
        });
        cx.run_until_parked();
        assert_eq!(get("nav.last_route").as_deref(), Some("automations"), "saved once the frame is through");
        crate::pages::foundations::settings::isolate();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// BRAND 18: Settings is one sheet over the screen it was opened from. The app starts every window with
    /// `settings_sheet` on, so a settings route it starts on (a restored route, a deep link) lands on Home with the
    /// sheet open on that page, never on the page by itself.
    #[gpui::test]
    fn a_settings_route_the_app_starts_on_opens_the_sheet_over_home(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let (nova, cx) = cx.add_window_view(|_, _| {
            let mut v = Nova::new(Route::SettingsPage("devices".into()), Chrome::Mac);
            v.settings_sheet = true;
            v
        });
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), Route::Home, "the screen underneath is Home");
        assert!(cx.debug_bounds("settings-sheet").is_some(), "the sheet is open");
        assert!(cx.debug_bounds("dev-0-sb-0").is_some(), "on the page that was asked for");
    }

    /// BRAND 10: the kinds come from one New menu. The sidebar's New row opens it and goes nowhere by itself; a kind
    /// picked there opens New on that kind.
    #[gpui::test]
    fn the_new_row_opens_one_menu_of_kinds(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
        cx.run_until_parked();
        press(cx, "nav-slot-0");
        assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx).map(|s| s.to_string())).as_deref(), Some("sb-new-menu"));
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), Route::Home, "the row only opens the menu");
        for _ in 0..2 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        // Contract change (new-thread plan slice 4): New is Thread or Channel, like T3 Code's New. A
        // chat and a coding thread are one thing (a thread); Pilots are hired, messaged and grouped from the plus on Pilots.
        for s in ["sb-new-menu-new-thread", "sb-new-menu-new-channel"] {
            assert!(cx.debug_bounds(s).is_some(), "{s} is offered");
        }
        for s in ["sb-new-menu-new-chat", "sb-new-menu-new-group", "sb-new-menu-new-code", "sb-new-menu-new-pilot"] {
            assert!(cx.debug_bounds(s).is_none(), "{s} is not a kind of its own");
        }
        press(cx, "sb-new-menu-new-channel");
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), Route::NewThread);
        // As a_sections_plus_opens_new_on_its_kind: a channel's name is asked in its dialog.
        assert_eq!(cx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some("new-channel"));
    }

    /// A route change fades the content area in over 160 ms (the app's first frame does not), then it rests. The fade is
    /// the veil over the page, so the page is built as the move starts and not again on the fade's frames (Settings FPS,
    /// Nov 24: it was built on every one).
    #[gpui::test]
    fn a_route_change_fades_the_page_in_then_rests(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let t0 = Instant::now();
        motion::set_virtual_now(Some(t0));
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Automations, Chrome::Mac));
        frame(cx);
        assert!(cx.update(|_, cx| nova.read(cx).page_in.is_none()), "opening the app draws its page at rest");
        cx.update(|_, cx| {
            nova.update(cx, |v, cx| {
                v.route = Route::Factory;
                cx.notify();
            })
        });
        let built = page_renders();
        frame(cx);
        let tr = cx.update(|_, cx| nova.read(cx).page_in).expect("a route change starts the fade");
        assert!(!cx.update(|_, cx| nova.read(cx).page_slide), "a sideways move fades, it does not slide");
        let body = cx.debug_bounds("page-veil").expect("the veil is over the page as it starts");
        for ms in (16..=176).step_by(16) {
            motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
            if ms == 80 {
                let p = tr.progress();
                assert!(p > 0.5 && p < 1.0 && tr.active(), "{p}");
                assert_eq!(cx.debug_bounds("page-veil"), Some(body), "mid fade the veil still covers the page, which stays in place");
            }
            cx.run_until_parked();
            frame(cx);
        }
        assert!(!tr.active(), "at rest after 160 ms");
        let builds = page_renders() - built;
        assert!(builds <= 2, "the fade's frames redraw the veil, not the page: {builds} builds over 11 frames");
        motion::set_virtual_now(None);
    }

    /// Spec 4.7: a move deeper (a channel into its thread, Settings into a sub-page) slides the
    /// new view in from the right 24 px over the `step` 260; the way back slides it in from the
    /// left. A lateral route change keeps the 160 ms rise, and reduced motion keeps only the fade.
    #[gpui::test]
    fn a_move_deeper_slides_in_from_the_right_and_back_slides_from_the_left(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let t0 = Instant::now();
        motion::set_virtual_now(Some(t0));
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Channel("site-launch".into()), Chrome::Mac));
        frame(cx);
        cx.update(|_, cx| {
            nova.update(cx, |v, cx| {
                v.route = Route::Thread("site-launch".into(), "signup-form".into());
                cx.notify();
            })
        });
        frame(cx);
        let tr = cx.update(|_, cx| nova.read(cx).page_in).expect("a deeper move starts a transition");
        assert!(cx.update(|_, cx| nova.read(cx).page_slide));
        assert_eq!(cx.update(|_, cx| nova.read(cx).page_dir), 1.0);
        motion::set_virtual_now(Some(t0 + Duration::from_millis(130)));
        let x = cx.update(|_, cx| tr.offset(NAV_SLIDE, cx));
        assert!(x > 0.0 && x < NAV_SLIDE, "mid slide the page sits between its right start and its place: {x}");
        motion::set_virtual_now(Some(t0 + Duration::from_millis(170)));
        assert!(tr.active(), "the slide runs past the 160 ms a route change takes");
        motion::set_virtual_now(Some(t0 + Duration::from_millis(270)));
        assert!(!tr.active(), "and rests after the step 260");
        // Back to the channel slides the channel in from the left.
        motion::set_virtual_now(Some(t0 + Duration::from_millis(400)));
        cx.update(|_, cx| {
            nova.update(cx, |v, cx| {
                v.route = Route::Channel("site-launch".into());
                cx.notify();
            })
        });
        frame(cx);
        let back = cx.update(|_, cx| nova.read(cx).page_in).expect("the way back runs the slide too");
        assert!(cx.update(|_, cx| nova.read(cx).page_slide));
        assert_eq!(cx.update(|_, cx| nova.read(cx).page_dir), -1.0);
        motion::set_virtual_now(Some(t0 + Duration::from_millis(400) + Duration::from_millis(130)));
        let x = -cx.update(|_, cx| back.offset(NAV_SLIDE, cx));
        assert!(x < 0.0 && x > -NAV_SLIDE, "the way back starts the page left of its place: {x}");
        assert_eq!(cx.update(|_, cx| { cx.set_reduce_motion(true); back.offset(NAV_SLIDE, cx) }), 0.0, "reduced motion: the fade without the slide");
        motion::set_virtual_now(None);
    }

    /// #1036: moving between two Settings pages beside the rail fades in only the content pane (its veil covers the
    /// pane, not the rail); both stay where they rest, and the page is built at the start of the move and once more
    /// where the rail's selection lands, not on every frame (Settings FPS, Nov 24).
    #[gpui::test]
    fn a_settings_to_settings_move_animates_the_pane_and_not_the_rail(cx: &mut TestAppContext) {
        use gpui::AppContext as _;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let t0 = Instant::now();
        motion::set_virtual_now(Some(t0));
        let size = gpui::size(gpui::px(1404.0), gpui::px(864.0));
        let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))), ..Default::default() };
        let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| Nova::new(Route::SettingsPage("account".into()), Chrome::Mac))).unwrap());
        let nova = window.root(cx).unwrap();
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        frame(cx);
        let tops = |cx: &mut VisualTestContext| (cx.debug_bounds("settings-nav").expect("the rail").top(), cx.debug_bounds("settings-scroll").expect("the pane").top());
        let (rail0, pane0) = tops(cx);
        cx.update(|_, cx| {
            nova.update(cx, |v, cx| {
                v.route = Route::SettingsPage("privacy".into());
                cx.notify();
            })
        });
        let built = page_renders();
        frame(cx);
        let tr = cx.update(|_, cx| nova.read(cx).page_in).expect("the move starts the pane's entrance");
        assert!(!cx.update(|_, cx| nova.read(cx).page_slide), "a settings-to-settings move fades, it does not slide");
        motion::set_virtual_now(Some(t0 + Duration::from_millis(20)));
        assert!(tr.active());
        cx.run_until_parked();
        frame(cx);
        assert_eq!(tops(cx), (rail0, pane0), "the rail and the pane stay in place mid move");
        let (veil, pane, rail) = (cx.debug_bounds("page-veil").expect("the pane's veil"), cx.debug_bounds("settings-scroll").unwrap(), cx.debug_bounds("settings-nav").unwrap());
        assert_eq!((veil.left(), veil.right(), veil.top()), (pane.left(), pane.right(), pane.top()), "the veil covers the pane");
        assert!(veil.left() >= rail.right(), "and not the rail");
        for ms in (36..=260).step_by(16) {
            motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
            cx.run_until_parked();
            frame(cx);
        }
        assert_eq!(tops(cx), (rail0, pane0), "both at rest after the move");
        let builds = page_renders() - built;
        assert!(builds <= 3, "the veil's and the selection's frames leave the page as built: {builds} builds");
        motion::set_virtual_now(None);
    }

    /// #1036: Settings' X (the header's close, 601m) and Escape return to the page Settings was opened
    /// from, however many settings pages were visited in between.
    #[gpui::test]
    fn the_settings_close_and_escape_return_to_the_page_before(cx: &mut TestAppContext) {
        use gpui::AppContext as _;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let size = gpui::size(gpui::px(1404.0), gpui::px(864.0));
        let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))), ..Default::default() };
        let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| Nova::new(Route::Factory, Chrome::Mac))).unwrap());
        let nova = window.root(cx).unwrap();
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        let go = |cx: &mut VisualTestContext, to: Route| {
            cx.update(|_, cx| {
                nova.update(cx, |v, cx| {
                    v.route = to;
                    cx.notify();
                })
            });
            cx.run_until_parked();
        };
        go(cx, Route::SettingsPage("account".into()));
        go(cx, Route::SettingsPage("privacy".into()));
        let x = cx.debug_bounds("settings-close").expect("the X in the header");
        cx.simulate_click(x.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::Factory, "the X returns to where Settings opened from");
        go(cx, Route::Home);
        go(cx, Route::Settings);
        go(cx, Route::SettingsPage("general".into()));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::Home, "Escape does the same");
    }

    /// Forward moves rise into place; returning to the page just left slides down into place.
    #[gpui::test]
    fn going_back_slides_the_page_down_where_forward_rises(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        // Routines now opens as Settings (slice 4): Home is the page left and returned to.
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
        frame(cx);
        for (to, want) in [(Route::Factory, 1.0), (Route::Home, -1.0), (Route::NewThread, 1.0)] {
            cx.update(|_, cx| {
                nova.update(cx, |v, cx| {
                    v.route = to.clone();
                    cx.notify();
                })
            });
            frame(cx);
            assert_eq!(cx.update(|_, cx| nova.read(cx).page_dir), want, "{to:?}");
        }
    }

    /// The glide runs between the rows the shell draws: each nav and channel row's label sits in the middle of the
    /// box `selected_row` gives for its route.
    #[gpui::test]
    fn the_selection_glides_between_the_rows_the_sidebar_draws(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
        frame(cx);
        let rows: Vec<(String, Route, Option<Row>)> = cx.update(|_, cx| {
            let n = nova.read(cx);
            let (m, collapsed) = (&n.model, &n.collapsed);
            let mut routes: Vec<(String, Route)> = m.nav.iter().enumerate().map(|(i, x)| (format!("nav-{i}-label"), x.route.clone())).collect();
            routes.extend(m.sections.iter().flat_map(|s| &s.channels).map(|c| (format!("ch-{}-label", c.key), c.route())));
            routes.push(("settings".into(), Route::Settings));
            routes.into_iter().map(|(sel, r)| (sel, r.clone(), selected_row(m, &r, collapsed, &Default::default()))).collect()
        });
        assert!(rows.len() > 6, "nav rows and channels: {}", rows.len());
        // Contract change (docs/sidebar-clean-plan.md slice 3): no Routines or Mission Control row, so neither lights one.
        cx.update(|_, cx| {
            let n = nova.read(cx);
            assert!(n.model.nav.iter().all(|x| !matches!(x.route, Route::Automations | Route::Factory | Route::Activity)), "the nav is New and Home");
            for r in [Route::Factory, Route::Automation("detail/x".into())] {
                assert!(selected_row(&n.model, &r, &n.collapsed, &Default::default()).is_none(), "{r:?} lights no row");
            }
        });
        for (selector, route, row) in rows {
            // Search is a row under New: Search opens a palette, so it lights no row either.
            if route == Route::Settings || matches!(route, Route::Search(_)) {
                assert!(row.is_none(), "{route:?} selects no row");
                continue;
            }
            let row = row.unwrap_or_else(|| panic!("{route:?} has a row"));
            let label = cx.debug_bounds(Box::leak(selector.clone().into_boxed_str())).unwrap_or_else(|| panic!("{selector} drawn"));
            let mid = f32::from(label.center().y);
            if row.h == nova_shell::sidebar::TWO_LINE_H {
                // A coding thread's title is the first of two lines: inside its row, above its middle.
                assert!(mid > row.y && mid < row.y + row.h / 2.0, "{selector}: title middle {mid}, row {row:?}");
                continue;
            }
            assert!((mid - (row.y + row.h / 2.0)).abs() <= 1.0, "{selector}: label middle {mid}, row {row:?}");
        }
        // A route change starts the glide. Contract change (the morph): the new row is selected on
        // the first frame (its ink, its weight); only its fill is lifted off while the one highlight travels to it.
        let t0 = Instant::now();
        motion::set_virtual_now(Some(t0));
        cx.update(|_, cx| {
            nova.update(cx, |v, cx| {
                v.route = Route::NewThread;
                cx.notify();
            })
        });
        frame(cx);
        cx.update(|_, cx| {
            let n = nova.read(cx);
            let (a, b, _) = n.glide.expect("Home to New glides up to the New row");
            assert!(a.y > b.y, "up the nav rows");
            assert_eq!(*n.sidebar_route(), Route::NewThread, "the new row is live on the first frame");
            assert!(n.fill_lifted(), "while the highlight travels, the row draws no fill of its own");
            // The highlight is the rows' own shape: it leaves Home's and lands on New's, radius and all.
            let (from, to) = (glide_shape(a, b, 0.0), glide_shape(a, b, 1.0));
            assert_eq!((from.y, from.h, from.r), (a.y, a.h, nova_shell::sidebar::ROW_RADIUS), "it starts as the row it leaves");
            assert_eq!((to.y, to.h, to.r), (b.y, b.h, nova_shell::sidebar::ROW_RADIUS), "it lands as the row it hits");
        });
        motion::set_virtual_now(Some(t0 + Duration::from_millis(190)));
        assert_eq!(cx.update(|_, cx| nova.read(cx).sidebar_route().into_owned()), Route::NewThread, "landed, the sidebar selects the row");
        assert!(!cx.update(|_, cx| nova.read(cx).fill_lifted()), "landed, the row's own fill is back");
        motion::set_virtual_now(None);
    }

    /// The selection's highlight rode the sidebar's unscrolled layout: with the rows scrolled, it glided from where the
    /// row it left would stand unscrolled, a scroll's height away from the row as drawn. It starts on the row as the
    /// sidebar draws it, scrolled; the control is that the rows did scroll.
    #[gpui::test]
    fn the_glide_starts_on_the_row_as_drawn_when_the_sidebar_is_scrolled(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(420.)));
        frame(cx);
        let chans: Vec<(String, Route)> = cx.update(|_, cx| nova.read(cx).model.sections.iter().flat_map(|s| &s.channels).map(|c| (format!("ch-{}-label", c.key), c.route())).collect());
        assert!(chans.len() >= 2, "two channels to glide between: {}", chans.len());
        let ((from_sel, from), (_, to)) = (chans[chans.len() - 2].clone(), chans[chans.len() - 1].clone());
        let go = |r: Route, cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                nova.update(cx, |v, cx| {
                    v.route = r;
                    cx.notify();
                })
            });
            frame(cx);
        };
        go(from, cx);
        motion::run_out();
        frame(cx);
        let from_sel: &'static str = Box::leak(from_sel.into_boxed_str());
        let before = cx.debug_bounds(from_sel).expect("the row it leaves is drawn");
        let list = cx.debug_bounds("sidebar-scroll").expect("the sidebar's rows");
        cx.simulate_event(gpui::ScrollEvent { position: list.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-80.))), ..Default::default() });
        frame(cx);
        frame(cx);
        let drawn = cx.debug_bounds(from_sel).expect("the row it leaves is still drawn");
        let scrolled = f32::from(before.center().y - drawn.center().y);
        assert!(scrolled > 20.0, "control: the rows scrolled up: {scrolled}");
        let t0 = Instant::now();
        motion::set_virtual_now(Some(t0));
        go(to, cx);
        assert!(cx.update(|_, cx| nova.read(cx).glide.is_some()), "control: the route change glides");
        let glide = cx.debug_bounds("sb-glide").expect("the highlight travels");
        let mid = drawn.center().y;
        assert!(glide.top() <= mid && glide.bottom() >= mid, "it starts on the row as drawn: {glide:?} over {drawn:?}, scrolled {scrolled}");
        motion::set_virtual_now(None);
    }

    /// One of Home, Docs and Usage holds memory: Memory is a view of Home's switch, not a
    /// row of its own: the sidebar has no Memory row, and on Memory Home's row is the one lit.
    #[gpui::test]
    fn memory_lights_homes_row_and_has_none_of_its_own(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(nova_shell::sidebar::memory(), Chrome::Mac));
        frame(cx);
        cx.update(|_, cx| {
            let n = nova.read(cx);
            assert!(n.model.nav.iter().all(|x| x.route != nova_shell::sidebar::memory() && x.label.as_ref() != "Memory"), "no Memory row");
            let home = selected_row(&n.model, &Route::Home, &n.collapsed, &Default::default());
            assert!(home.is_some(), "Home has a row");
            assert_eq!(selected_row(&n.model, &n.route, &n.collapsed, &Default::default()), home, "Memory lights Home's row");
        });
    }

    /// The highlight holds the same sidebar element and changes size only as it lands: from a one-line
    /// row to a two-line thread row the highlight keeps the old row's height for the first part of the move, travels on
    /// its centre, and resolves to the new height as it lands.
    #[test]
    fn the_glide_morphs_its_size_as_it_lands() {
        let r = nova_shell::sidebar::ROW_RADIUS;
        let (a, b) = (Row { x: 8., y: 100., w: 264., h: 32., dm: false }, Row { x: 8., y: 300., w: 264., h: 48., dm: false });
        let early = glide_shape(a, b, 0.25);
        assert_eq!(early.h, 32., "early in the move it is still the row it left: {early:?}");
        assert!((early.y + early.h / 2. - (116. + 0.25 * (324. - 116.))).abs() < 0.01, "its centre travels with the move: {early:?}");
        let late = glide_shape(a, b, 0.8);
        assert!(late.h > 32. && late.h < 48., "near the end it is resolving into the new row: {late:?}");
        let end = glide_shape(a, b, 1.0);
        assert_eq!((end.y, end.h, end.r), (300., 48., r), "it lands exactly on the new row");
    }

    /// A project with `n` more threads than the fixture's (sidebar tests).
    fn many_threads(nova: &gpui::Entity<Nova>, n: usize, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            nova.update(cx, |v, cx| {
                let more = (0..n).map(|i| nova_shell::Channel { key: format!("extra-{i}").into(), name: format!("extra-{i}").into(), live: false, unread: None, mentions: None, needs: false, failed: false, draft: false, ..Default::default() });
                v.model.sections[0].channels.extend(more);
                cx.notify();
            })
        });
        frame(cx);
    }

    /// The search glyph did not overlay cleanly when the sidebar scrolled, its rows passing
    /// under the glyph on no fill. The head (switcher, search) stays put on the sidebar's fill, the rows go under it, and
    /// its edge is a soft fade only once something is under it.
    #[gpui::test]
    fn the_sidebar_head_stays_on_its_fill_while_the_rows_scroll_under_it(cx: &mut TestAppContext) {
        for chrome in [Chrome::Win, Chrome::Mac] {
            cx.update(|cx| {
                nova_kit::theme::init(cx);
                nova_kit::controls::text_area::bind_keys(cx);
            });
            let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Home, chrome));
            frame(cx);
            // Opened, so the project's rows run past the window (folded, it lists six).
            cx.update(|_, cx| {
                let title = nova.read(cx).model.sections[0].title.clone();
                cx.default_global::<nova_shell::sidebar::Unfolded>().0.insert(title);
            });
            many_threads(&nova, 40, cx);
            // Contract change (Search is a nav row under New): the head's glyph is the sidebar button.
            let (ws, search) = (cx.debug_bounds("sb-workspace").unwrap(), cx.debug_bounds("sb-toggle").unwrap());
            assert!(cx.debug_bounds("sb-head-fade").is_none(), "{chrome:?}: at rest nothing is under the head, no fade");
            cx.simulate_event(gpui::ScrollEvent {
                position: gpui::point(gpui::px(120.), gpui::px(400.)),
                delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-200.))),
                modifiers: Default::default(),
                touch_phase: gpui::TouchPhase::Moved,
                source: Default::default(),
            });
            frame(cx);
            frame(cx);
            assert_eq!(cx.debug_bounds("sb-workspace").unwrap(), ws, "{chrome:?}: the switcher stays put");
            assert_eq!(cx.debug_bounds("sb-toggle").unwrap(), search, "{chrome:?}: the sidebar button stays put");
            let head = cx.debug_bounds("sb-head").expect("the head draws on the sidebar's fill");
            let want = nova_shell::sidebar::head_height(chrome == Chrome::Mac);
            assert_eq!((f32::from(head.origin.y), f32::from(head.size.height)), (0.0, want), "{chrome:?}: down to the first nav row");
            assert!(head.contains(&search.center()) && head.contains(&ws.center()), "{chrome:?}: it covers the glyph's row and the switcher's");
            let fade = cx.debug_bounds("sb-head-fade").expect("scrolled, its edge is a fade");
            assert_eq!(f32::from(fade.origin.y), want, "{chrome:?}: the fade hangs from the head's foot");
        }
    }
    /// Rows that run on under the pinned footer met it with a hard cut (a half face showed), then
    /// with a soft fade. Contract change (jitter at the bottom left: the
    /// fade let a cut row's top show through): the list ends on a whole row above the footer, with no fade,
    /// and scrolled to its end its last row is whole above the footer too.
    #[gpui::test]
    fn rows_under_the_footer_end_on_a_whole_row_until_the_list_ends(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
        frame(cx);
        cx.update(|_, cx| {
            let title = nova.read(cx).model.sections[0].title.clone();
            cx.default_global::<nova_shell::sidebar::Unfolded>().0.insert(title);
        });
        many_threads(&nova, 40, cx);
        let foot_h = nova_shell::sidebar::foot_h(cx.debug_bounds("sb-working").is_some());
        let foot_top = cx.update(|w, _| f32::from(w.viewport_size().height)) - foot_h;
        let lowest_shown = |cx: &mut VisualTestContext| {
            cx.debug_selectors_visible()
                .into_iter()
                .filter(|(n, v)| n.starts_with("sb-row-") && v.size.height > gpui::px(0.))
                .map(|(_, v)| f32::from(v.bottom()))
                .fold(0.0_f32, f32::max)
        };
        let control = cx.debug_selectors().into_iter().any(|(n, b)| n.starts_with("sb-row-") && f32::from(b.bottom()) > foot_top);
        assert!(control, "control: the rows run on under the footer");
        assert!(cx.debug_bounds("sb-foot-fade").is_none(), "no fade over the footer");
        assert!(lowest_shown(cx) <= foot_top + 0.5, "what shows of the list ends above the footer at {foot_top}");
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(gpui::px(120.), gpui::px(400.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-20000.))),
            modifiers: Default::default(),
            touch_phase: gpui::TouchPhase::Moved,
            source: Default::default(),
        });
        frame(cx);
        frame(cx);
        assert!(cx.debug_bounds("sb-foot-fade").is_none(), "scrolled to the end, no fade either");
        assert!(lowest_shown(cx) <= foot_top + 0.5, "scrolled to the end, the last row is whole above the footer");
    }
    /// The sidebar's last row ("People" and the people under it) sat under the footer's
    /// fade. Scrolled to the end, at each text size, the last row is whole above the footer and nothing fades over it.
    #[gpui::test]
    fn scrolled_to_the_end_the_last_people_row_is_whole_above_the_footer(cx: &mut TestAppContext) {
        for size in [nova_kit::typeface::TextSize::Default, nova_kit::typeface::TextSize::Large] {
            cx.update(|cx| {
                nova_kit::theme::init(cx);
                nova_kit::controls::text_area::bind_keys(cx);
            });
            let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
            cx.update(|_, cx| nova_kit::theme::set_text_size(size, cx));
            frame(cx);
            cx.update(|_, cx| {
                nova.update(cx, |v, cx| {
                    v.model.direct_at = None;
                    for i in 0..30 {
                        v.model.direct.push(nova_shell::Dm {
                            key: format!("person-{i}").into(),
                            who: nova_shell::DmWho::Person { initials: "PS".into(), fill: 0 },
                            name: format!("Person {i}").into(),
                            status: "".into(),
                            working: false,
                            live: nova_kit::MarkState::Idle,
                            unread: None,
                            presence: None,
                            latest: None,
                        });
                    }
                    cx.notify();
                })
            });
            many_threads(&nova, 20, cx);
            for _ in 0..3 {
                cx.simulate_event(gpui::ScrollEvent {
                    position: gpui::point(gpui::px(120.), gpui::px(400.)),
                    delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-20000.))),
                    modifiers: Default::default(),
                    touch_phase: gpui::TouchPhase::Moved,
                    source: Default::default(),
                });
                frame(cx);
            }
            let last = (0..200).rev().find_map(|i| cx.debug_bounds(Box::leak(format!("sb-dm-{i}").into_boxed_str()))).expect("the people rows draw");
            let foot_h = nova_shell::sidebar::foot_h(cx.debug_bounds("sb-working").is_some());
            let foot_top = cx.update(|w, _| f32::from(w.viewport_size().height)) - foot_h;
            assert!(f32::from(last.bottom()) <= foot_top, "{size:?}: the last row ends at {:?}, the footer starts at {foot_top}", last.bottom());
            if let Some(fade) = cx.debug_bounds("sb-foot-fade") {
                assert!(fade.top() >= last.bottom(), "{size:?}: the fade {fade:?} lies over the last row {last:?}");
            }
            cx.update(|_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Default, cx));
        }
    }
    /// No jitter bottom left: a People row cut by
    /// the "2 working" footer showed its top through the fade over the footer, a face's rim and the tops of its words.
    /// At the footer a row shows whole or not at all: whatever the list draws there, at each text size and wherever it
    /// is scrolled, is never cut part way by the footer, and nothing translucent lies over a row that shows.
    #[gpui::test]
    fn the_list_ends_on_a_whole_row_above_the_footer(cx: &mut TestAppContext) {
        for size in [nova_kit::typeface::TextSize::Default, nova_kit::typeface::TextSize::Large] {
            cx.update(|cx| {
                nova_kit::theme::init(cx);
                nova_kit::controls::text_area::bind_keys(cx);
            });
            let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
            cx.update(|_, cx| nova_kit::theme::set_text_size(size, cx));
            frame(cx);
            cx.update(|_, cx| {
                nova.update(cx, |v, cx| {
                    v.model.direct_at = None;
                    for i in 0..30 {
                        v.model.direct.push(nova_shell::Dm {
                            key: format!("person-{i}").into(),
                            who: nova_shell::DmWho::Person { initials: "PS".into(), fill: 0 },
                            name: format!("Person {i}").into(),
                            status: "Can you look at the launch copy?".into(),
                            working: false,
                            live: nova_kit::MarkState::Idle,
                            unread: None,
                            presence: None,
                            latest: None,
                        });
                    }
                    cx.notify();
                })
            });
            frame(cx);
            let mut cut_seen = 0;
            // At rest, then nudged down a little at a time, so the footer's top edge falls across rows at many depths.
            for step in 0..12 {
                if step > 0 {
                    cx.simulate_event(gpui::ScrollEvent {
                        position: gpui::point(gpui::px(120.), gpui::px(400.)),
                        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-13.))),
                        modifiers: Default::default(),
                        touch_phase: gpui::TouchPhase::Moved,
                        source: Default::default(),
                    });
                    frame(cx);
                }
                frame(cx);
                let foot_h = nova_shell::sidebar::foot_h(cx.debug_bounds("sb-working").is_some());
                let foot_top = cx.update(|w, _| f32::from(w.viewport_size().height)) - foot_h;
                let drawn = cx.debug_selectors();
                let visible = cx.debug_selectors_visible();
                let at = |name: &str| drawn.iter().position(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} is drawn"));
                let (a, z) = (at("sidebar-scroll"), at("sidebar-scroll-end"));
                let fade = drawn.iter().find(|(n, _)| n == "sb-foot-fade").map(|(_, b)| *b);
                for i in a + 1..z {
                    let ((name, b), (_, v)) = (&drawn[i], &visible[i]);
                    if name == "sb-end" || b.size.height <= gpui::px(2.) || f32::from(b.bottom()) <= foot_top {
                        continue;
                    }
                    cut_seen += 1;
                    let shows = v.size.height > gpui::px(0.) && v.size.width > gpui::px(0.);
                    assert!(!shows || v.size.height >= b.size.height - gpui::px(0.5), "{size:?}, step {step}: {name} shows in part over the footer at {foot_top}: {v:?} of {b:?}");
                }
                for i in a + 1..z {
                    let ((name, b), (_, v)) = (&drawn[i], &visible[i]);
                    let shows = v.size.height > gpui::px(0.) && v.size.width > gpui::px(0.);
                    if let (Some(f), true) = (fade, shows && name != "sb-end") {
                        assert!(!f.intersects(v), "{size:?}, step {step}: the footer's fade {f:?} lies over {name} ({b:?}), which shows at {v:?}");
                    }
                }
            }
            assert!(cut_seen > 0, "{size:?}: control: the list runs on past the footer, so the footer's edge falls across rows");
            cx.update(|_, cx| nova_kit::theme::set_text_size(nova_kit::typeface::TextSize::Default, cx));
        }
    }
    /// Too many open threads in a project crowd the view. Contract change (Good Company BRAND 10): past
    /// five the rest fold under "See all", which
    /// opens them (and "Show less" folds them again); the open thread always shows; the glide's rows follow the fold.
    #[gpui::test]
    fn a_project_with_many_threads_folds_the_rest_under_n_more_and_keeps_the_open_one(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
        frame(cx);
        many_threads(&nova, 6, cx);
        let drawn = |cx: &mut VisualTestContext, key: &str| cx.debug_bounds(Box::leak(format!("ch-{key}-label").into_boxed_str())).is_some();
        let shown = |cx: &mut VisualTestContext| (0..6).filter(|i| drawn(cx, &format!("extra-{i}"))).count();
        // Contract change (Nov 19): Channels is one flat list of four in the fixture, so one more makes five.
        assert_eq!(shown(cx), 1, "the fixture's four channels and one more make five");
        assert!(drawn(cx, "site-launch") && drawn(cx, "extra-0") && !drawn(cx, "extra-1") && !drawn(cx, "extra-4") && !drawn(cx, "extra-5"));
        let fold = cx.debug_bounds("sb-fold-0").expect("the fold row under the project");
        let more = cx.debug_bounds("sb-fold-0-text").expect("its label");
        assert!(fold.contains(&more.center()));
        assert_eq!(cx.update(|_, cx| nova_shell::sidebar::shown_channels(&nova.read(cx).model, 0, &Route::Home, false).1), Some(nova_shell::sidebar::Fold::More(5)));
        // The next block starts under the fold row, not under the hidden threads. Contract change (Threads above
        // People, People at the bottom): Threads follows Channels again (for a time People did).
        let next = cx.debug_bounds("section-title-1").unwrap();
        assert!(next.origin.y > fold.origin.y + fold.size.height && next.origin.y - (fold.origin.y + fold.size.height) < gpui::px(60.), "{next:?} after {fold:?}");

        // The open thread shows even when it is past the fold, and the glide lands on it.
        cx.update(|_, cx| nova.update(cx, |v, cx| { v.route = Route::Channel("extra-5".into()); cx.notify(); }));
        std::thread::sleep(std::time::Duration::from_millis(250));
        frame(cx);
        frame(cx);
        assert!(drawn(cx, "extra-5") && !drawn(cx, "extra-4"), "the open thread shows, the other stays folded");
        let label = cx.debug_bounds("ch-extra-5-label").unwrap();
        let row = cx.update(|_, cx| { let n = nova.read(cx); selected_row(&n.model, &n.route, &n.collapsed, &Default::default()) }).expect("a row");
        // Contract change: a channel is two lines, its name on the first; the glide's row
        // is the one that holds it (was: the name on the row's centre line).
        assert!(f32::from(label.top()) >= row.y && f32::from(label.bottom()) <= row.y + row.h && row.h == nova_shell::sidebar::TWO_LINE_H, "the glide's row is the drawn one: {label:?} {row:?}");

        // "N more" opens the rest; "Show less" folds them again.
        let at = cx.debug_bounds("sb-fold-0").unwrap().center();
        cx.simulate_click(at, gpui::Modifiers::none());
        frame(cx);
        assert!(drawn(cx, "extra-4") && drawn(cx, "extra-5"), "opened, every thread shows");
        assert_eq!(cx.update(|_, cx| nova_shell::sidebar::shown_channels(&nova.read(cx).model, 0, &Route::Home, true).1), Some(nova_shell::sidebar::Fold::Less));
        // Contract change (channels and threads may take a little more space): with 56
        // rows the opened list runs "Show less" under the footer of this window, so it is scrolled up into view first,
        // as a person would.
        let foot_top = cx.update(|w, _| f32::from(w.viewport_size().height)) - nova_shell::sidebar::foot_h(cx.debug_bounds("sb-working").is_some());
        let under = f32::from(cx.debug_bounds("sb-fold-0").unwrap().bottom()) - foot_top;
        assert!(under > 0.0, "control: Show less starts under the footer ({under})");
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(gpui::px(120.), gpui::px(400.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-(under + 16.)))),
            modifiers: Default::default(),
            touch_phase: gpui::TouchPhase::Moved,
            source: Default::default(),
        });
        frame(cx);
        frame(cx);
        assert!(f32::from(cx.debug_bounds("sb-fold-0").unwrap().bottom()) <= foot_top, "Show less in view above the footer");
        let at = cx.debug_bounds("sb-fold-0").unwrap().center();
        cx.simulate_click(at, gpui::Modifiers::none());
        frame(cx);
        assert!(!drawn(cx, "extra-4") && drawn(cx, "extra-5"), "folded again");
    }

    /// W8b: a sideways two-finger swipe steps the history once per gesture; a mostly vertical one, a short one and one
    /// during a held mouse button do nothing.
    #[test]
    fn a_clear_sideways_swipe_steps_once_per_gesture() {
        use gpui::TouchPhase::*;
        let s = Swipe::default();
        assert_eq!(s.feed(30., 2., Started), None);
        assert_eq!(s.feed(30., 2., Moved), None, "60 px is short of a step");
        assert_eq!(s.feed(30., 2., Moved), Some(-1), "fingers right: Back");
        assert_eq!(s.feed(60., 0., Moved), None, "once per gesture");
        assert_eq!(s.feed(0., 0., Ended), None);
        assert_eq!(s.feed(-90., 5., Started), Some(1), "fingers left: Forward, in the next gesture");
        s.feed(0., 0., Ended);
        assert_eq!(s.feed(100., 90., Started), None, "mostly diagonal: a scroll, not a swipe");
        s.feed(0., 0., Ended);
        s.held.set(true);
        assert_eq!(s.feed(200., 0., Started), None, "a selection is being dragged");
    }

    /// #1234 review: a deleted thread's entries leave the history (the shown one too, standing on the entry before),
    /// and the two neighbours it leaves for the same route become one stop.
    #[test]
    fn forget_drops_a_route_and_merges_the_neighbours_it_leaves() {
        let (a, x, b) = (Route::Home, Route::Channel("x".into()), Route::Factory);
        let mut h = History::default();
        for r in [&a, &x, &a, &b, &x] {
            h.visit(r);
        }
        h.forget(&x);
        assert_eq!((h.list.clone(), h.at), (vec![a.clone(), b.clone()], 1), "A, X, A merge to A; the shown X stands on B");
        assert_eq!(h.step(-1, |_| true), Some(a.clone()));
        assert_eq!(h.step(-1, |_| true), None, "nothing before A");
        h.forget(&a);
        h.forget(&b);
        h.forget(&b);
        assert!(h.list.is_empty());
    }

    /// #1234 review: a chevron is lit only when a step that way lands somewhere; entries that are only archived
    /// threads (kept for Undo, stepped over) leave it dim.
    #[test]
    fn chevrons_dim_when_only_dead_entries_lie_that_way() {
        let (a, x, b, y) = (Route::Home, Route::Channel("x".into()), Route::Factory, Route::Channel("y".into()));
        let mut h = History::default();
        for r in [&x, &a, &y] {
            h.visit(r);
        }
        let alive = |r: &Route| *r != x && *r != y;
        h.at = 1;
        assert_eq!(h.can(|_| true), (true, true), "everything alive: both lit");
        assert_eq!(h.can(alive), (false, false), "only archived threads either way: both dim");
        h.visit(&b);
        h.step(-1, |_| true);
        assert_eq!(h.can(alive), (false, true), "B ahead is alive");
        assert_eq!(h.step(-1, alive), None, "a dim chevron's step goes nowhere");
    }
}
