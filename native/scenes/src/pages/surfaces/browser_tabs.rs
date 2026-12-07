//! The Browser panel's tabs: a strip over the panel's toolbar, after T3 Code's right panel tabs (MIT, T3 Tools Inc.)
//! and Reason Machines' quiet rows. Each tab is a chip as wide as its words and room for its close x, up to a cap: its
//! favicon (a globe until pages send theirs) in a 16 box and its title, never cut to an ellipsis but faded where the
//! tab cuts it; the open one wears the sidebar's selected fill. The x shows on the open tab always and on another while
//! hovered: in its room beside a title that fits, and over the words' tail on a short fade on a tab narrowed past its
//! title, as Chrome's tabs do. So a tab is as wide open as at rest, and opening one moves none. A tab an agent opened
//! carries its Pilot's mark as a badge on the favicon box's corner and says who opened it on hover. The + at the
//! strip's end opens a tab. Where the tabs do not fit they narrow alike down to their least (the favicon and about
//! eight characters), then the strip scrolls under a soft edge on each cut side, the open tab kept in view, and a
//! chevron lists them all. A cut strip's tabs grow a little together so that at rest its end falls on a tab, its
//! favicon or words running on under the edge, never on the blank between two.
//!
//! The model: the panel keeps a list and the open one, and its address, back and forward act on that one. The browser
//! tools keep one page per run (seq-shell `ChromeDriver`), so a run's first page opens a tab and its later steps land in
//! it; its `close` closes it. The tabs live with the pane, as its page does: for the session, not on disk.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, linear_color_stop, linear_gradient, point, px, size, AnyElement, App, AppContext, Bounds, Div, ElementId, Entity, FocusHandle,
    Hsla, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, RenderImage, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Window,
};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix, Button, TextField};
use nova_kit::icons::{icon, mark, Mark};
use nova_kit::overlays::{KitTooltip, Rect};
use nova_kit::theme::Theme;
use nova_kit::typeface::{label, scaled};
use nova_kit::units::{sp_2, sp_3, sp_4, sp_6};
use nova_kit::{u, ActiveTheme};

use super::real::Frame;
use super::widgets::TEXT13;
use super::{tokens, update, PaneState};

/// The strip: a chip with the kit's 4 above and below it.
pub const STRIP_H: f32 = 36.0;
/// A chip, as tall as the kit's icon buttons beside it.
pub const CHIP_H: f32 = 28.0;
/// The widest a chip gets; below it a chip is as wide as its words.
pub const CHIP_MAX_W: f32 = 200.0;
/// The room a chip's words keep at the least, before the text size: eight characters of the 13 type and an ellipsis'
/// width, where the cut words fade.
const WORDS_MIN_W: f32 = 76.0;
/// A chip's corner: the sidebar row's (Reason R2).
const CHIP_R: f32 = 6.0;
/// The favicon's box, the globe in it, and the agent's mark as a badge on the box's bottom-right corner, ringed in the
/// surface under it.
const ICON: f32 = 16.0;
const GLYPH: f32 = 14.0;
const BADGE: f32 = 8.0;
const BADGE_RING: f32 = 1.5;
/// The close x: its box, its glyph and its corner.
const CLOSE_BOX: f32 = 16.0;
const CLOSE_GLYPH: f32 = 12.0;
const CLOSE_R: f32 = 4.0;
/// The short fade a tab's x stands on, over its words' tail.
const X_FADE: f32 = 12.0;
/// The room a tab keeps for its x after its words: a gap, the x and the tab's inset beside it.
const X_ROOM: f32 = sp_2 + CLOSE_BOX + sp_3;
/// The soft edge where the strip is cut.
const FADE_W: f32 = 24.0;
/// The list of every tab: as wide as its longest title between these, and the rows it shows before it scrolls.
const MENU_MIN_W: f32 = 240.0;
const MENU_MAX_W: f32 = 320.0;
const MENU_ROWS: usize = 10;
/// The list's id: its rows are `browser-tabs-list-<index>`.
pub const MENU: &str = "browser-tabs-list";

/// What a tab's page is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// A new tab from the +, waiting for an address.
    Blank,
    /// A page in the platform web view: a link a Pilot showed, or an address the person typed.
    Web,
    /// The browser's own page: an agent's steps or the live picture.
    Live,
}

#[derive(Clone)]
pub struct BrowserTab {
    pub id: u64,
    pub title: SharedString,
    pub url: SharedString,
    pub shows: Shows,
    /// The Pilot or agent that opened it; `None` for the person's own.
    pub by: Option<Mark>,
    /// The run whose page it is (`None` for the person's): that run's later steps land in it.
    pub run: Option<SharedString>,
    /// The run's last step, and the event it came with (a screenshot decoded late lands only on its own step).
    pub frame: Option<Frame>,
    pub seq: u64,
}

impl BrowserTab {
    fn new(title: impl Into<SharedString>, url: impl Into<SharedString>, shows: Shows, by: Option<Mark>) -> Self {
        Self { id: 0, title: title.into(), url: url.into(), shows, by, run: None, frame: None, seq: 0 }
    }

    /// The chip's words: the page's title, else its address without the scheme, else "New tab".
    pub fn words(&self) -> SharedString {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        match self.url.split_once("://").map_or(self.url.as_ref(), |(_, rest)| rest) {
            "" => "New tab".into(),
            rest => rest.trim_end_matches('/').to_string().into(),
        }
    }

    /// What its hover says: who opened it, for an agent's.
    pub fn tip(&self) -> SharedString {
        match self.by {
            Some(m) => format!("Opened by {}", m.name()).into(),
            None => self.words(),
        }
    }
}

/// The panel's tabs and the open one.
#[derive(Default)]
pub struct Tabs {
    pub list: Vec<BrowserTab>,
    pub active: usize,
    next: u64,
    pub scroll: ScrollHandle,
    /// The panel's keyboard: its keys work while it holds it.
    pub focus: Option<FocusHandle>,
    /// A blank tab's address field, and whether it takes the keyboard on its next draw (a new tab).
    pub field: Option<Entity<TextField>>,
    focus_field: bool,
    /// The strip as last laid out: (cut, scrolled from the start, more past the end).
    laid: Rc<Cell<(bool, bool, bool)>>,
    /// The tab to bring into view, clear of the soft edges, once the strip is laid out.
    reveal: Rc<Cell<Option<usize>>>,
    /// The strip's room as last laid out.
    room: Rc<Cell<f32>>,
}

/// A tab's least width, open or not: its favicon and about eight characters, after the text size. A shorter title keeps
/// its own width.
pub fn least_w() -> f32 {
    sp_4 + ICON + sp_3 + scaled(WORDS_MIN_W) + sp_4
}

/// Where a tab's words start, from its left edge.
const WORDS_AT: f32 = sp_4 + ICON + sp_3;

/// A tab's own width for words `words` wide: its favicon, its words and room for its x.
fn own_of(words: f32) -> f32 {
    WORDS_AT + words.ceil() + X_ROOM
}

/// A tab's least width for words `words` wide: [`least_w`], or a shorter title's own width.
fn least_of(words: f32) -> f32 {
    least_w().min(own_of(words))
}

/// How much every tab grows past its least while the strip is cut, so that at rest the strip's end falls on a tab, whose
/// favicon or words run on under the soft edge and show there are more, and never on the blank between two tabs, where
/// the edge would show nothing. `tabs` holds each tab's least width and its words' width; `room` is the strip's.
fn grow(tabs: &[(f32, f32)], room: f32) -> f32 {
    let all = tabs.iter().map(|t| t.0).sum::<f32>() + sp_2 * tabs.len().saturating_sub(1) as f32;
    if room <= 0. || all <= room + 0.5 {
        return 0.;
    }
    // The end is on a tab when its favicon shows whole before it and its words run on past it by half the edge, so they
    // are cut there rather than ending before it.
    let on_tab = |extra: f32| {
        let mut left = 0.;
        tabs.iter().any(|&(least, words)| {
            let to = left + WORDS_AT + words.min(least + extra - WORDS_AT - sp_4);
            let on = left + sp_4 + ICON <= room && room + FADE_W / 2. <= to;
            left += least + extra + sp_2;
            on
        })
    };
    (0..=2 * (CHIP_MAX_W - least_w()) as usize).map(|q| q as f32 / 2.).find(|&e| on_tab(e)).unwrap_or(0.)
}

impl Tabs {
    pub fn active(&self) -> Option<&BrowserTab> {
        self.list.get(self.active)
    }

    fn push(&mut self, mut tab: BrowserTab, open: bool) -> usize {
        tab.id = self.next;
        self.next += 1;
        self.list.push(tab);
        let ix = self.list.len() - 1;
        if open {
            self.activate(ix);
        }
        ix
    }

    /// The +: a blank tab, open, its address field ready for typing.
    pub fn add(&mut self) -> usize {
        self.focus_field = true;
        self.push(BrowserTab::new("", "", Shows::Blank, None), true)
    }

    /// Opens a page in a new tab and shows it.
    pub fn open(&mut self, title: impl Into<SharedString>, url: impl Into<SharedString>, shows: Shows, by: Option<Mark>) -> usize {
        self.push(BrowserTab::new(title, url, shows, by), true)
    }

    pub fn activate(&mut self, ix: usize) {
        if ix < self.list.len() {
            self.active = ix;
            self.reveal.set(Some(ix));
        }
    }

    /// Closes tab `ix`; when it was the open one its right neighbour opens (the left one at the end), as a browser does.
    /// Returns its screenshot, for the caller to drop from the GPU.
    pub fn close(&mut self, ix: usize) -> Option<Arc<RenderImage>> {
        if ix >= self.list.len() {
            return None;
        }
        let gone = self.list.remove(ix);
        if ix < self.active || (ix == self.active && ix == self.list.len()) {
            self.active = self.active.saturating_sub(1);
        }
        self.activate(self.active);
        gone.frame.and_then(|f| f.image)
    }

    /// Ctrl+Tab: the next tab, round to the first (back with `by` -1).
    pub fn cycle(&mut self, by: i32) {
        let n = self.list.len() as i32;
        if n > 0 {
            self.activate((self.active as i32 + by).rem_euclid(n) as usize);
        }
    }

    /// One step of an agent's browser: its run's tab follows it, a run's first page opens a tab of its own, and its
    /// `close` closes it. A new tab opens in front unless the person is on a tab of their own. Returns the screenshot it
    /// replaced, for the caller to drop from the GPU.
    pub fn step(&mut self, run: &str, by: impl FnOnce() -> Mark, frame: Frame, seq: u64) -> Option<Arc<RenderImage>> {
        let at = self.list.iter().position(|t| t.run.as_deref() == Some(run));
        if frame.action == "close" {
            return at.and_then(|ix| self.close(ix));
        }
        let ix = match at {
            Some(ix) => ix,
            None => {
                let open = self.active().is_none_or(|t| t.by.is_some());
                let mut tab = BrowserTab::new("", "", Shows::Live, Some(by()));
                tab.run = Some(run.to_string().into());
                self.push(tab, open)
            }
        };
        let tab = &mut self.list[ix];
        tab.title = frame.title.clone().into();
        tab.url = frame.url.clone().into();
        let old = tab.frame.replace(frame).and_then(|f| f.image);
        tab.seq = seq;
        replaced(old, tab.frame.as_ref().and_then(|f| f.image.as_ref()))
    }

    /// A screenshot decoded off the UI thread: it lands on its run's tab only while that tab still shows its step.
    /// Whether it landed, and the screenshot it replaced, for the caller to drop from the GPU.
    pub fn shot(&mut self, run: &str, seq: u64, image: Option<Arc<RenderImage>>) -> (bool, Option<Arc<RenderImage>>) {
        match self.list.iter_mut().find(|t| t.run.as_deref() == Some(run) && t.seq == seq).and_then(|t| t.frame.as_mut()) {
            Some(f) => {
                let old = std::mem::replace(&mut f.image, image);
                (true, replaced(old, f.image.as_ref()))
            }
            None => (false, None),
        }
    }
}

/// `old`, unless it is the picture still kept.
fn replaced(old: Option<Arc<RenderImage>>, keep: Option<&Arc<RenderImage>>) -> Option<Arc<RenderImage>> {
    old.filter(|o| keep.is_none_or(|k| !Arc::ptr_eq(k, o)))
}

impl PaneState {
    /// The pane's web page follows the open tab: a tab in the web view shows its address, any other shows none.
    pub fn tabs_moved(&mut self) {
        self.browser_url = self.browser_tabs.active().filter(|t| t.shows == Shows::Web).map(|t| t.url.clone());
    }

    /// A link to show in the panel (`Open::Web`): its tab when one has it open, else a new one.
    pub fn open_web(&mut self, url: SharedString) {
        match self.browser_tabs.list.iter().position(|t| t.shows == Shows::Web && t.url == url) {
            Some(ix) => self.browser_tabs.activate(ix),
            None => {
                self.browser_tabs.open("", url, Shows::Web, None);
            }
        }
        self.tabs_moved();
    }

    fn tabs(&mut self, f: impl FnOnce(&mut Tabs)) {
        f(&mut self.browser_tabs);
        self.tabs_moved();
    }
}

/// The person closes tab `ix`: its screenshot leaves the GPU with it.
fn close_tab(st: &Entity<PaneState>, ix: usize, window: &mut Window, cx: &mut App) {
    let mut gone = None;
    update(st, window, cx, |s| s.tabs(|t| gone = t.close(ix)));
    if let Some(old) = gone {
        cx.drop_image(old, Some(window));
    }
}

/// The address a person typed into a blank tab: the tab opens it in the web view.
fn go(st: &Entity<PaneState>, typed: &str, window: &mut Window, cx: &mut App) {
    let Some(url) = super::preview::typed_address(typed) else { return };
    update(st, window, cx, |s| {
        if let Some(t) = s.browser_tabs.list.get_mut(s.browser_tabs.active) {
            t.url = url.into();
            t.shows = Shows::Web;
        }
        s.tabs_moved();
    });
}

/// The panel's keys while it holds the keyboard: Cmd+T opens a tab, Ctrl+Tab steps to the next (Shift back). Cmd+W
/// stays the window's (the app menu's Close Window), so a tab closes from its x.
fn key(st: &Entity<PaneState>, ev: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    let (k, m) = (&ev.keystroke, &ev.keystroke.modifiers);
    if k.key == "t" && m.secondary(cx) && !m.shift && !m.alt {
        update(st, window, cx, |s| s.tabs(|t| {
            t.add();
        }));
        return true;
    }
    if k.key == "tab" && m.control && !m.platform && !m.alt {
        let by = if m.shift { -1 } else { 1 };
        update(st, window, cx, |s| s.tabs(|t| t.cycle(by)));
        hold(st, window, cx);
        return true;
    }
    false
}

/// The panel takes the keyboard: a tab's page that held it (a blank tab's field) may be gone once another tab opens.
fn hold(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) {
    if let Some(f) = st.read(cx).browser_tabs.focus.clone() {
        f.focus(window, cx);
    }
}

/// The Browser panel framed by its tabs: the strip over `body` (its toolbar and page), and the panel's keys.
pub fn framed(st: &Entity<PaneState>, body: impl IntoElement, window: &mut Window, cx: &mut App) -> AnyElement {
    let focus = st.update(cx, |s, cx| s.browser_tabs.focus.get_or_insert_with(|| cx.focus_handle()).clone());
    let (keys, f2) = (st.clone(), focus.clone());
    div()
        .id("browser-panel")
        .debug_selector(|| "browser-panel".into())
        .size_full()
        .flex()
        .flex_col()
        .track_focus(&focus)
        .capture_key_down(move |ev, window, cx| {
            if key(&keys, ev, window, cx) {
                cx.stop_propagation();
            }
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !f2.contains_focused(window, cx) {
                f2.focus(window, cx);
            }
        })
        .child(strip(st, window, cx))
        .child(div().flex_1().min_h(px(0.)).w_full().flex().flex_col().child(body))
        .into_any_element()
}

thread_local! {
    /// Where the chevron was drawn, for the list to hang from.
    static SLOT: nova_kit::overlays::AnchorSlot = nova_kit::overlays::AnchorSlot::new();
    /// A scene's tabs (how many) and whether their list opens once the chevron is drawn.
    static STAGED: RefCell<Option<(usize, bool)>> = const { RefCell::new(None) };
    static STAGED_OPEN: Cell<bool> = const { Cell::new(false) };
    /// The wait for the anchor's first layout before the staged menu opens: a few frames, not forever.
    static WAIT: nova_kit::motion::LayoutWait = const { nova_kit::motion::LayoutWait::new() };
}

/// A scene's pages: the thread's own server first, Lead's tab second.
const SAMPLE: [(&str, &str); 8] = [
    ("Join the launch", "http://localhost:5173/"),
    ("Signup form", "https://staging.example.com/signup"),
    ("Launch checklist", "https://docs.example/launch/checklist"),
    ("Roadmap", "https://site.example/roadmap"),
    ("Release notes for the November launch", "https://site.example/changelog"),
    ("API reference", "https://site.example/docs/api"),
    ("Team calendar", "https://calendar.example/week"),
    ("Design review", "https://site.example/design/review"),
];

/// A scene: the Browser panel's fake browser under `n` tabs, Lead's among them (alone, it is Lead's), and the list of
/// them open when `menu`.
pub fn stage(n: usize, menu: bool) {
    STAGED.with(|s| *s.borrow_mut() = Some((n, menu)));
}

/// A scene's route: the coding thread with its Browser panel open on the fake browser, under `n` tabs ([`stage`]).
pub fn scene(n: usize, menu: bool) -> nova_shell::Route {
    crate::chat::stage(crate::chat::Moment::Thread102);
    let r = super::scene_route("browser");
    crate::chat::obs::stage(Some(crate::chat::obs::Stage::default()));
    super::stream::stage_fake(&r);
    stage(n, menu);
    r
}

/// Every other scene: no staged tabs.
pub(super) fn unstage() {
    STAGED.with(|s| *s.borrow_mut() = None);
    STAGED_OPEN.with(|o| o.set(false));
}

/// A staged scene's pane: its tabs, the first open.
pub(super) fn take_staged(s: &mut PaneState) {
    let Some((n, menu)) = STAGED.with(|c| c.borrow_mut().take()) else { return };
    let pages: Vec<(&str, &str)> = if n == 1 { vec![SAMPLE[1]] } else { SAMPLE.into_iter().take(n).collect() };
    for (title, url) in pages {
        let lead = title == SAMPLE[1].0;
        let ix = s.browser_tabs.open(title, url, Shows::Live, lead.then_some(Mark::Lead));
        if lead {
            s.browser_tabs.list[ix].run = Some("sample-lead".into());
        }
    }
    s.browser_tabs.activate(0);
    s.tabs_moved();
    STAGED_OPEN.with(|o| o.set(menu));
}

/// A tab's favicon in its box: the globe (until pages send theirs), and for an agent's tab its Pilot's mark as a badge on
/// the box's bottom-right corner, ringed in `under` (the surface beneath). `sel` names the box (`<sel>-icon`) and the
/// badge (`<sel>-mark`).
fn favicon(tab: &BrowserTab, sel: &str, ink: Hsla, under: Hsla, t: &Theme) -> Div {
    let (icon_sel, mark_sel) = (format!("{sel}-icon"), format!("{sel}-mark"));
    div()
        .debug_selector(move || icon_sel)
        .flex_none()
        .relative()
        .size(u(ICON))
        .flex()
        .items_center()
        .justify_center()
        .child(icon("globe", GLYPH, ink))
        .when_some(tab.by, |d, m| {
            d.child(
                div()
                    .debug_selector(move || mark_sel)
                    .absolute()
                    .right_0()
                    .bottom_0()
                    .size(u(BADGE + 2. * BADGE_RING))
                    .rounded_full()
                    .bg(under)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(mark(m, BADGE, t)),
            )
        })
}

/// The list's height for `n` tabs: its rows between the menu's pads, cut at [`MENU_ROWS`].
fn menu_h(n: usize) -> f32 {
    use nova_kit::overlays::menu::{PAD, ROW_H};
    2. * PAD + n.clamp(1, MENU_ROWS) as f32 * ROW_H
}

/// The list of every tab under the chevron, as the kit's menus look and move: each tab's favicon (its agent's mark on
/// it) and title, a check on the open one and its close x on hover. A pick opens the tab and brings it into view; the
/// keys start on the open one.
fn menu(st: &Entity<PaneState>, anchor: Rect, window: &mut Window, cx: &mut App) {
    use nova_kit::overlays::menu::{PAD, TEXT, TEXT_X};
    use nova_kit::overlays::{Align, Overlay, Placement, Side};
    let (lit, widest) = {
        let tabs = &st.read(cx).browser_tabs;
        let widest = tabs.list.iter().map(|t| nova_kit::typeface::text_width(&t.words(), TEXT, window)).fold(0., f32::max);
        (Rc::new(Cell::new(Some(tabs.active))), widest)
    };
    let width = (2. * PAD + TEXT_X + widest + MENU_END).clamp(MENU_MIN_W, MENU_MAX_W);
    let (draw, keys, sized, by_key) = (st.clone(), st.clone(), st.clone(), lit.clone());
    let at = Placement::new(Side::Bottom, Align::End).gap(sp_3);
    let o = Overlay::popover(MENU, anchor, at, move |w, cx| menu_rows(&draw, &lit, width, w, cx))
        .on_key(move |ev, w, cx| menu_key(&keys, &by_key, ev, w, cx))
        .sized(move |cx| (width, menu_h(sized.read(cx).browser_tabs.list.len())))
        .follow(SLOT.with(Clone::clone));
    nova_kit::overlays::open(o, window, cx);
}

/// A list row's end past its title: the gap, the check's box, the x's and the row's inset.
const MENU_END: f32 = sp_3 + ICON + sp_2 + CLOSE_BOX + nova_kit::overlays::menu::GLYPH_X;

/// The list's keys: up and down move the highlight round the tabs, Enter opens the lit one (Escape is the layer's).
fn menu_key(st: &Entity<PaneState>, lit: &Rc<Cell<Option<usize>>>, ev: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    let n = st.read(cx).browser_tabs.list.len() as i32;
    if n == 0 {
        return false;
    }
    let by = match ev.keystroke.key.as_str() {
        "down" => 1,
        "up" => -1,
        "enter" => {
            if let Some(i) = lit.get().filter(|i| (*i as i32) < n) {
                pick(st, i, window, cx);
            }
            return true;
        }
        _ => return false,
    };
    let next = lit.get().map_or(if by > 0 { 0 } else { n - 1 }, |i| (i as i32 + by).rem_euclid(n));
    lit.set(Some(next as usize));
    window.refresh();
    true
}

/// A pick in the list: it shuts and the tab opens, brought into view.
fn pick(st: &Entity<PaneState>, i: usize, window: &mut Window, cx: &mut App) {
    nova_kit::overlays::close(window, cx);
    update(st, window, cx, |s| s.tabs(|t| t.activate(i)));
    hold(st, window, cx);
}

/// The list's rows (the layer draws its surface).
fn menu_rows(st: &Entity<PaneState>, lit: &Rc<Cell<Option<usize>>>, width: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    use nova_kit::overlays::menu::{hover_fill, row_mix, GLYPH_X, PAD, ROW_H, TEXT, TEXT_X};
    let t = cx.theme().clone();
    let (list, active) = {
        let tabs = &st.read(cx).browser_tabs;
        (tabs.list.clone(), tabs.active)
    };
    let clear = gpui::transparent_black();
    let rows: Vec<AnyElement> = list
        .iter()
        .enumerate()
        .map(|(i, tab)| {
            let key = format!("{MENU}-{}", tab.id);
            let id = ElementId::Name(key.clone().into());
            let k = row_mix(ElementId::Name(format!("{key}-lit").into()), lit.get() == Some(i), window, cx);
            let hs = hover_state(ElementId::Name(format!("{key}-hover").into()), window, cx);
            let h = hover_mix(&hs, window, cx);
            let fill = mix(clear, hover_fill(&t), k);
            let shown = hs.read(cx).target() > 0.5 || h > 0.001;
            let sel = format!("{MENU}-{i}");
            let close = {
                let st = st.clone();
                let cid = ElementId::Name(format!("{key}-close").into());
                let ch = hover_state(cid.clone(), window, cx);
                let c = hover_mix(&ch, window, cx);
                let sel = format!("{sel}-close");
                div().flex_none().size(u(CLOSE_BOX)).when(shown, |d| {
                    d.child(
                        div()
                            .id(cid)
                            .debug_selector(move || sel)
                            .size_full()
                            .rounded(u(CLOSE_R))
                            .bg(mix(clear, t.selected, c))
                            .opacity(h)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_hover(fade_listener(ch))
                            .child(icon("x", CLOSE_GLYPH, t.text2))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_, w, cx| {
                                cx.stop_propagation();
                                close_tab(&st, i, w, cx);
                                if st.read(cx).browser_tabs.list.is_empty() {
                                    nova_kit::overlays::close(w, cx);
                                }
                            }),
                    )
                })
            };
            let (words_sel, end_sel) = (format!("{sel}-words"), format!("{sel}-end"));
            let check = {
                let sel = format!("{sel}-check");
                div().flex_none().size(u(ICON)).flex().items_center().justify_center().when(i == active, |d| d.debug_selector(move || sel).child(icon("check", GLYPH, t.text2)))
            };
            let (over, picked) = (lit.clone(), st.clone());
            let fade = fade_listener(hs);
            div()
                .id(id)
                .debug_selector(move || sel)
                .flex_none()
                .relative()
                .h(u(ROW_H))
                .rounded(u(nova_kit::controls::menu::ROW_RADIUS))
                .bg(fill)
                .cursor_pointer()
                .on_hover(move |on, w, cx| {
                    fade(on, w, cx);
                    if *on && nova_kit::overlays::placed(cx).is_some() {
                        over.set(Some(i));
                        w.refresh();
                    }
                })
                .on_click(move |_, w, cx| pick(&picked, i, w, cx))
                .child(div().absolute().left(u(GLYPH_X)).top_0().h_full().flex().items_center().child(favicon(tab, &format!("{MENU}-{i}"), t.text2, mix(t.raised, fill, 1.), &t)))
                .child(
                    div()
                        .absolute()
                        .left(u(TEXT_X))
                        .right(u(MENU_END))
                        .top_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .child(label(tab.words(), TEXT, t.text1).truncate().flex_1().min_w_0().debug_selector(move || words_sel)),
                )
                .child(
                    div()
                        .debug_selector(move || end_sel)
                        .absolute()
                        .right(u(GLYPH_X))
                        .top_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .gap(u(sp_2))
                        .child(check)
                        .child(close),
                )
                .into_any_element()
        })
        .collect();
    div()
        .id("browser-tabs-list-rows")
        .debug_selector(|| "browser-tabs-list-rows".into())
        .w(u(width))
        .max_h(u(menu_h(MENU_ROWS)))
        .overflow_y_scroll()
        .p(u(PAD))
        .flex()
        .flex_col()
        .children(rows)
        .into_any_element()
}

/// The strip: the chips in a row that scrolls once they are at their least, the + after them, and the chevron while
/// they are cut.
fn strip(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> Div {
    let s = tokens(cx);
    let (list, active, scroll, laid, reveal, room) = {
        let tabs = &st.read(cx).browser_tabs;
        (tabs.list.clone(), tabs.active, tabs.scroll.clone(), tabs.laid.clone(), tabs.reveal.clone(), tabs.room.clone())
    };
    let (cut, from_start, more) = laid.get();
    let fit: Vec<(f32, f32)> = list
        .iter()
        .map(|tab| {
            let words = nova_kit::typeface::text_width(&tab.words(), TEXT13, window);
            (least_of(words), words)
        })
        .collect();
    let extra = grow(&fit, room.get());
    // Whether the tabs all get their own widths (the row is then just as wide), so each title that fits shows whole.
    let own: Vec<f32> = fit.iter().map(|&(_, words)| own_of(words)).collect();
    let all = own.iter().map(|w| w.min(CHIP_MAX_W)).sum::<f32>() + sp_2 * own.len().saturating_sub(1) as f32;
    let roomy = all <= room.get() + 0.5;
    let chips: Vec<AnyElement> = list
        .iter()
        .enumerate()
        .map(|(i, tab)| {
            let least = fit[i].0 + extra;
            let whole = (roomy && own[i] <= CHIP_MAX_W) || least >= own[i] - 0.5;
            chip(st, i, tab, i == active, (own[i], least, fit[i].1), whole, window, cx)
        })
        .collect();
    // After the row lays out: its room is kept (the tabs grow to it), the tab to show is brought clear of the soft edges
    // once the room holds, and whether the row is cut and where it stands is kept; the strip draws again on any change.
    let (seen, handle) = (laid.clone(), scroll.clone());
    let probe = canvas(
        move |_, window, _| {
            let (max, at) = (handle.max_offset().x, handle.offset().x);
            let mut to = at;
            let width = f32::from(handle.bounds().size.width);
            let held = (room.get() - width).abs() < 0.25;
            if !held {
                room.set(width);
                window.refresh();
            }
            if let Some(b) = reveal.get().filter(|_| held).and_then(|ix| handle.bounds_for_item(ix)) {
                reveal.set(None);
                let (view, edge) = (handle.bounds(), u(FADE_W));
                if b.left() + at < view.left() + edge {
                    to = view.left() + edge - b.left();
                } else if b.right() + at > view.right() - edge {
                    to = view.right() - edge - b.right();
                }
                to = to.min(px(0.)).max(-max);
                if to != at {
                    handle.set_offset(point(to, handle.offset().y));
                    window.refresh();
                }
            }
            let now = (max > px(0.5), to < px(-0.5), to + max > px(0.5));
            if seen.get() != now {
                seen.set(now);
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full();
    let edge = |left: bool| {
        let (from, to) = if left { (s.pane, s.pane.opacity(0.)) } else { (s.pane.opacity(0.), s.pane) };
        let sel = if left { "browser-tabs-fade-start" } else { "browser-tabs-fade-end" };
        div()
            .debug_selector(move || sel.into())
            .absolute()
            .top_0()
            .bottom_0()
            .w(u(FADE_W))
            .when(left, |d| d.left_0())
            .when(!left, |d| d.right_0())
            .bg(linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
    };
    let row = div()
        .id("browser-tabs-row")
        .debug_selector(|| "browser-tabs-row".into())
        .track_scroll(&scroll)
        .overflow_x_scroll()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .gap(u(sp_2))
        .children(chips);
    let area = div()
        .relative()
        .min_w_0()
        .flex_shrink(1.)
        .h_full()
        .flex()
        .child(row)
        .child(probe)
        .when(from_start, |d| d.child(edge(true)))
        .when(more, |d| d.child(edge(false)));
    let add = {
        let st = st.clone();
        div().id("browser-tabs-new-tip").flex_none().debug_selector(|| "browser-tabs-new".into()).kit_tooltip("New tab").child(
            Button::icon_only("browser-tabs-new", "plus").icon_size(GLYPH).on_click(move |_, w, cx| update(&st, w, cx, |s| s.tabs(|t| {
                t.add();
            }))),
        )
    };
    let slot = SLOT.with(Clone::clone);
    if cut && STAGED_OPEN.with(Cell::get) && !nova_kit::overlays::is_open(MENU, cx) {
        match slot.rect(cx) {
            Some(anchor) => {
                STAGED_OPEN.with(|o| o.set(false));
                WAIT.with(|w| w.reset());
                let st = st.clone();
                window.defer(cx, move |w, cx| menu(&st, anchor, w, cx));
            }
            // An anchor never laid out (hidden, 0 high) gives up the staged menu after a few frames.
            None => {
                if !WAIT.with(|w| w.retry(window)) {
                    STAGED_OPEN.with(|o| o.set(false));
                    WAIT.with(|w| w.reset());
                }
            }
        }
    }
    let more_button = cut.then(|| {
        let (st, at) = (st.clone(), slot.clone());
        div().id("browser-tabs-more-tip").flex_none().relative().debug_selector(|| "browser-tabs-more".into()).kit_tooltip("All tabs").child(slot.probe()).child(
            Button::icon_only("browser-tabs-more", "chevron-down").icon_size(GLYPH).on_click(move |_, w, cx| {
                if let Some(anchor) = at.rect(cx) {
                    menu(&st, anchor, w, cx);
                }
            }),
        )
    });
    div()
        .debug_selector(|| "browser-tabs".into())
        .flex_none()
        .w_full()
        .h(u(STRIP_H))
        .bg(s.pane)
        .flex()
        .items_center()
        .gap(u(sp_2))
        .pl(u(sp_6))
        .pr(u(sp_4))
        .child(area)
        .child(add)
        .children(more_button)
}

/// One tab, `own` wide (its words and its x's room, see [`own_of`]) up to [`CHIP_MAX_W`] and never under `least` (see
/// [`least_of`] and [`grow`]): its favicon (the agent's mark on its corner) and its words over the whole chip, `need`
/// wide, faded where the chip cuts them. Its close x shows on the open tab always and on another while hovered, so the chip's width never depends
/// on either: in its room when the tab is `whole` (as wide as its own width), else over the words' tail on a short fade.
/// A press opens it.
#[allow(clippy::too_many_arguments)]
fn chip(
    st: &Entity<PaneState>,
    i: usize,
    tab: &BrowserTab,
    active: bool,
    (own, least, need): (f32, f32, f32),
    whole: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let id = ElementId::Name(format!("browser-tab-{}", tab.id).into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let clear = gpui::transparent_black();
    let fill = if active { t.selected } else { mix(clear, t.hover, h) };
    let under = mix(s.pane, fill, 1.);
    let ink = if active { t.text1 } else { mix(t.text2, t.text1, h) };
    let glyph = if active { t.text2 } else { t.text3 };
    let favicon = favicon(tab, &format!("browser-tab-{i}"), glyph, under, &t);
    let x = {
        let st = st.clone();
        let cid = ElementId::Name(format!("browser-tab-{}-close", tab.id).into());
        let ch = hover_state(cid.clone(), window, cx);
        let k = hover_mix(&ch, window, cx);
        let sel = format!("browser-tab-{i}-close");
        // Over the open tab's selected fill the x's hover lightens; over a hovered tab's wash it deepens.
        let lit = if active { t.hover_raised } else { t.selected };
        div()
            .id(cid)
            .debug_selector(move || sel)
            .flex_none()
            .size(u(CLOSE_BOX))
            .rounded(u(CLOSE_R))
            .bg(mix(clear, lit, k))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_hover(fade_listener(ch))
            .child(icon("x", CLOSE_GLYPH, t.text2))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                close_tab(&st, i, w, cx);
                hold(&st, w, cx);
            })
    };
    let shown = active || hs.read(cx).target() > 0.5 || h > 0.001;
    let (sel, words, title) = (format!("browser-tab-{i}"), format!("browser-tab-{i}-words"), format!("browser-tab-{i}-title"));
    let open = st.clone();
    div()
        .id(id)
        .debug_selector(move || sel)
        .relative()
        .flex_shrink(1.)
        .w(u(own))
        .max_w(u(CHIP_MAX_W))
        .min_w(u(least))
        .h(u(CHIP_H))
        .rounded(u(CHIP_R))
        .bg(fill)
        .flex()
        .items_center()
        .pl(u(sp_4))
        .pr(u(sp_4))
        .cursor_pointer()
        .kit_tooltip(tab.tip())
        .on_hover(fade_listener(hs))
        .on_click(move |_, w, cx| {
            update(&open, w, cx, |s| s.tabs(|t| t.activate(i)));
            hold(&open, w, cx);
        })
        .when(active, |d| d.child(div().debug_selector(|| "browser-tab-selected".into()).absolute().top_0().left_0().size_full()))
        .child(favicon)
        .child(
            // The title whole, clipped where its box ends (the box takes the chip's height so descenders draw whole), and
            // where it runs past the box its end fades into the tab: no ellipsis, as Chrome's tabs do.
            div()
                .debug_selector(move || words)
                .relative()
                .flex_grow(1.)
                .flex_shrink(1.)
                .min_w_0()
                .ml(u(sp_3))
                .h_full()
                .flex()
                .items_center()
                .overflow_hidden()
                .child(label(tab.words(), TEXT13, ink).debug_selector(move || title))
                .child(
                    canvas(
                        |_, _, _| {},
                        move |b, _, window, _| {
                            if b.size.width < u(need) - px(0.5) {
                                let w = u(X_FADE).min(b.size.width);
                                let tail = Bounds::new(point(b.right() - w, b.top()), size(w, b.size.height));
                                window.paint_quad(gpui::fill(tail, linear_gradient(90., linear_color_stop(under.opacity(0.), 0.), linear_color_stop(under, 1.))));
                            }
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                ),
        )
        .when(shown, |d| {
            // Beside a whole title the x stands in its room with no fade; over a cut one, on the short fade.
            let span = if whole { CLOSE_BOX + sp_3 } else { X_FADE + CLOSE_BOX + sp_3 };
            let veil = format!("browser-tab-{i}-veil");
            d.child(
                div()
                    .debug_selector(move || veil)
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(u(span))
                    .rounded_tr(u(CHIP_R))
                    .rounded_br(u(CHIP_R))
                    .when(!whole, |d| d.bg(linear_gradient(90., linear_color_stop(under.opacity(0.), 0.), linear_color_stop(under, X_FADE / span))))
                    .opacity(if active { 1. } else { h })
                    .flex()
                    .items_center()
                    .justify_end()
                    .pr(u(sp_3))
                    .child(x),
            )
        })
        .into_any_element()
}

/// A blank tab: the address field, ready for typing, over an empty page.
pub fn blank(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let field = match st.read(cx).browser_tabs.field.clone() {
        Some(f) => f,
        None => {
            let f = cx.new(|cx| TextField::new("Enter address", nova_kit::typeface::Role::BODY, cx));
            let on = st.clone();
            f.update(cx, |f, _| f.on_submit(move |text, w, cx| go(&on, text, w, cx)));
            st.update(cx, |s, _| s.browser_tabs.field = Some(f.clone()));
            f
        }
    };
    if st.update(cx, |s, _| std::mem::take(&mut s.browser_tabs.focus_field)) {
        let handle = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.defer(cx, move |w, cx| handle.focus(w, cx));
    }
    let bar = div()
        .flex_none()
        .w_full()
        .h(u(super::remote::BROWSER_BAR_H))
        .bg(s.pane)
        .border_b(u(1.))
        .border_color(t.hairline)
        .flex()
        .items_center()
        .pl(u(sp_6))
        .pr(u(sp_6))
        .child(
            div()
                .debug_selector(|| "browser-blank-url".into())
                .flex_1()
                .min_w_0()
                .h(u(super::remote::URL_FIELD_H))
                .rounded(u(nova_kit::units::radius::INPUT))
                .border(u(0.5))
                .border_color(t.border_input)
                .bg(t.input_bg)
                .flex()
                .items_center()
                .gap(u(sp_4))
                .pl(u(sp_6))
                .pr(u(sp_6))
                .cursor_text()
                .child(icon("globe", 12., t.text2))
                .child(div().flex_1().min_w_0().child(field)),
        );
    framed(st, div().size_full().flex().flex_col().child(bar).child(div().flex_1().min_h(px(0.)).bg(s.well)), window, cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(url: &str, action: &str) -> Frame {
        Frame { url: url.into(), title: String::new(), action: action.into(), image: None }
    }

    fn tabs(n: usize) -> Tabs {
        let mut t = Tabs::default();
        for i in 0..n {
            t.open(format!("Page {i}"), format!("https://example.com/{i}"), Shows::Live, None);
        }
        t
    }

    #[test]
    fn the_plus_makes_a_blank_tab_and_opens_it() {
        let mut t = tabs(2);
        t.activate(0);
        let ix = t.add();
        assert_eq!((t.list.len(), t.active, ix), (3, 2, 2), "the new tab is last and open");
        assert_eq!(t.list[2].shows, Shows::Blank);
        assert_eq!(t.list[2].words(), "New tab");
        assert!(t.focus_field, "its address field takes the keyboard");
    }

    #[test]
    fn a_closed_open_tab_hands_over_to_its_neighbour() {
        let mut t = tabs(4);
        t.activate(1);
        t.close(1);
        assert_eq!((t.list.len(), t.active), (3, 1), "the right neighbour takes its place");
        assert_eq!(t.list[t.active].title, "Page 2");
        t.activate(2);
        t.close(2);
        assert_eq!(t.active, 1, "the last one's left neighbour opens");
        assert_eq!(t.list[t.active].title, "Page 2");
        t.close(0);
        assert_eq!(t.list[t.active].title, "Page 2", "closing a tab before the open one keeps the open one");
        t.close(0);
        assert!(t.list.is_empty() && t.active == 0, "the last close leaves none");
    }

    #[test]
    fn ctrl_tab_goes_round() {
        let mut t = tabs(3);
        t.activate(2);
        t.cycle(1);
        assert_eq!(t.active, 0);
        t.cycle(-1);
        assert_eq!(t.active, 2);
    }

    #[test]
    fn an_agents_run_keeps_one_tab_and_its_close_closes_it() {
        let mut t = tabs(1);
        t.step("run-1", || Mark::Lead, frame("https://a.example/", "open"), 1);
        assert_eq!(t.list.len(), 1 + 1, "a run's first page opens a tab");
        assert_eq!(t.list[1].by, Some(Mark::Lead), "the agent's tab carries its mark");
        assert_eq!(t.active, 0, "the person's open tab stays open");
        t.step("run-1", || Mark::Lead, frame("https://a.example/next", "click"), 2);
        assert_eq!(t.list.len(), 2, "its next step lands in its tab");
        assert_eq!(t.list[1].url, "https://a.example/next");
        t.activate(1);
        t.step("run-2", || Mark::Lead, frame("https://b.example/", "open"), 3);
        assert_eq!((t.list.len(), t.active), (3, 2), "another run opens its own, in front of an agent's");
        assert!(!t.shot("run-2", 2, None).0, "a late screenshot from an older step lands nowhere");
        assert!(t.shot("run-2", 3, None).0, "its own does");
        t.step("run-1", || Mark::Lead, frame("", "close"), 4);
        assert_eq!(t.list.len(), 2, "the run's close closes its tab");
        assert!(t.list.iter().all(|x| x.run.as_deref() != Some("run-1")));
    }

    use gpui::{px, size, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
    use nova_kit::typeface::TextSize;

    fn settle(vcx: &mut VisualTestContext) {
        for _ in 0..4 {
            vcx.run_until_parked();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        }
    }

    fn scene<'a>(cx: &'a mut TestAppContext, id: &str) -> &'a mut VisualTestContext {
        // The kit as the app starts it: its faces too, so the words measure as they draw.
        cx.update(nova_kit::init);
        let s = crate::registry::find(id).expect("the scene is registered");
        let route = (s.route)();
        let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), nova_shell::Chrome::Mac));
        vcx.simulate_resize(size(px(s.width), px(s.height)));
        settle(vcx);
        vcx
    }

    fn at(vcx: &mut VisualTestContext, sel: &str) -> Option<Bounds<Pixels>> {
        vcx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
    }

    fn click(vcx: &mut VisualTestContext, sel: &str) {
        let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
        vcx.simulate_click(b.center(), Modifiers::none());
        settle(vcx);
    }

    fn count(vcx: &mut VisualTestContext) -> usize {
        (0..40).take_while(|i| at(vcx, &format!("browser-tab-{i}")).is_some()).count()
    }

    fn open_one(vcx: &mut VisualTestContext) -> Option<usize> {
        let lit = at(vcx, "browser-tab-selected")?;
        (0..count(vcx)).find(|i| at(vcx, &format!("browser-tab-{i}")) == Some(lit))
    }

    #[gpui::test]
    fn the_strip_lists_its_tabs_and_marks_the_open_one(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-3");
        assert_eq!(count(vcx), 3, "three tabs, no more");
        assert_eq!(open_one(vcx), Some(0), "the first is open, in the selected fill");
        let strip = at(vcx, "browser-tabs").expect("the strip");
        let field = at(vcx, "browser-stream-url").expect("the address field");
        assert!(strip.bottom() <= field.top(), "the strip stands over the toolbar: {strip:?} over {field:?}");
        assert!(at(vcx, "browser-stream-url:localhost:5173").is_some(), "the address is the open tab's");
        click(vcx, "browser-tab-2");
        assert_eq!(open_one(vcx), Some(2), "a press opens a tab");
        assert!(at(vcx, "browser-stream-url:docs.example/launch/checklist").is_some(), "and the address follows it");
    }

    #[gpui::test]
    fn the_plus_adds_a_tab_and_opens_it(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-3");
        let plus = at(vcx, "browser-tabs-new").expect("the +");
        let last = at(vcx, "browser-tab-2").expect("the last tab");
        assert!(plus.left() >= last.right(), "the + stands at the strip's end: {plus:?} after {last:?}");
        click(vcx, "browser-tabs-new");
        assert_eq!(count(vcx), 4, "a fourth tab");
        assert_eq!(open_one(vcx), Some(3), "and it is open");
        assert!(at(vcx, "browser-blank-url").is_some(), "on its address field");
        assert!(at(vcx, "browser-stream-picture").is_none(), "not the page it left");
    }

    #[gpui::test]
    fn closing_the_open_tab_opens_its_neighbour(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-3");
        assert!(at(vcx, "browser-tab-0-close").is_some(), "the open tab shows its x");
        assert!(at(vcx, "browser-tab-2-close").is_none(), "a tab at rest does not");
        click(vcx, "browser-tab-0-close");
        assert_eq!(count(vcx), 2);
        assert_eq!(open_one(vcx), Some(0), "its right neighbour opens");
        assert!(at(vcx, "browser-tab-0-mark").is_some(), "Lead's tab, now first");
        assert!(at(vcx, "browser-stream-url:staging.example.com/signup").is_some(), "with its address");
    }

    #[gpui::test]
    fn an_agents_tab_carries_its_mark_in_the_favicons_box(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-3");
        let icon = at(vcx, "browser-tab-1-icon").expect("Lead's tab's favicon box");
        let m = at(vcx, "browser-tab-1-mark").expect("Lead's mark on it");
        assert_eq!(f32::from(icon.size.width), 16.0, "the favicon's box is 16 wide");
        let inside = m.left() >= icon.left() && m.top() >= icon.top() && m.right() <= icon.right() + px(0.01) && m.bottom() <= icon.bottom() + px(0.01);
        assert!(inside && m.center().x > icon.center().x && m.center().y > icon.center().y, "the mark is a badge in the box's bottom-right corner: {m:?} in {icon:?}");
        let inset = |vcx: &mut VisualTestContext, i: usize| {
            let (chip, words) = (at(vcx, &format!("browser-tab-{i}")).unwrap(), at(vcx, &format!("browser-tab-{i}-words")).unwrap());
            f32::from(words.left() - chip.left())
        };
        let (mine, lead, other) = (inset(vcx, 0), inset(vcx, 1), inset(vcx, 2));
        assert!((lead - mine).abs() < 0.5 && (lead - other).abs() < 0.5, "the words start at one place on every tab: Lead's {lead}, the person's {mine} and {other}");
        assert!(at(vcx, "browser-tab-0-mark").is_none() && at(vcx, "browser-tab-2-mark").is_none(), "the person's tabs carry none");
    }

    /// What eight characters of `title` and the ellipsis after them measure in the chip's type, or the whole of a title
    /// no longer than that.
    fn eight_of(vcx: &mut VisualTestContext, title: &str) -> f32 {
        let eight: String = title.chars().take(8).collect();
        let shown = if eight.len() < title.len() { format!("{eight}\u{2026}") } else { title.to_string() };
        vcx.update(|w, _| nova_kit::typeface::text_width(&shown, TEXT13, w))
    }

    #[gpui::test]
    fn three_tabs_are_as_wide_as_their_words_and_shrink_alike_when_cut(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-3");
        // Contract change (the pane usually takes up about 60% of the page): the pane
        // first opens at 40% of the page; this test is about the pane with the room it had, so it is widened to it
        // first.
        vcx.update(crate::pages::surfaces::widen_pane);
        settle(vcx);
        let width = |vcx: &mut VisualTestContext, i: usize| f32::from(at(vcx, &format!("browser-tab-{i}")).unwrap().size.width);
        for (i, (title, _)) in SAMPLE.iter().take(3).enumerate() {
            let need = vcx.update(|w, _| nova_kit::typeface::text_width(title, TEXT13, w));
            let room = f32::from(at(vcx, &format!("browser-tab-{i}-words")).unwrap().size.width);
            assert!(room >= need - 0.5, "tab {i} shows all of {title:?}: {room} for {need}");
            assert!(width(vcx, i) <= 200.5, "tab {i} stays within the widest a tab gets");
        }
        assert!(width(vcx, 1) < width(vcx, 2) - 8.0, "each tab is as wide as its words: Signup form under Launch checklist");
        let (last, plus) = (at(vcx, "browser-tab-2").unwrap(), at(vcx, "browser-tabs-new").unwrap());
        assert!(plus.left() - last.right() <= px(sp_2 + 0.5), "the + follows the last tab: {plus:?} after {last:?}");
        let wide: Vec<f32> = (0..3).map(|i| width(vcx, i)).collect();
        let least = crate::registry::find("ob-tabs-8-min").unwrap();
        vcx.simulate_resize(size(px(least.width), px(least.height)));
        settle(vcx);
        let narrow: Vec<f32> = (0..3).map(|i| width(vcx, i)).collect();
        assert!(at(vcx, "browser-tabs-more").is_none(), "control: at the least window three tabs still fit, narrowed");
        assert!(narrow.iter().zip(&wide).any(|(n, w)| n < &(w - 4.0)), "control: they narrowed: {narrow:?} from {wide:?}");
        let floor = narrow.iter().cloned().fold(f32::MAX, f32::min);
        let shares: Vec<f32> = narrow.iter().zip(&wide).filter(|(n, _)| **n > floor + 1.0).map(|(n, w)| n / w).collect();
        assert!(shares.len() >= 2 && shares.iter().all(|k| (k - shares[0]).abs() < 0.02), "the tabs above the narrowest shrink by one share: {narrow:?} from {wide:?}");
    }

    /// Whether the list of tabs is open (a shut one still draws while it fades).
    fn listed(vcx: &mut VisualTestContext) -> bool {
        vcx.update(|_, cx| nova_kit::overlays::is_open(MENU, cx))
    }

    /// Tab `i` is whole in the strip and clear of any soft edge drawn over it.
    fn in_view(vcx: &mut VisualTestContext, i: usize) {
        let (chip, row) = (at(vcx, &format!("browser-tab-{i}")).unwrap(), at(vcx, "browser-tabs-row").unwrap());
        let from = row.left() + px(if at(vcx, "browser-tabs-fade-start").is_some() { FADE_W } else { 0. });
        let to = row.right() - px(if at(vcx, "browser-tabs-fade-end").is_some() { FADE_W } else { 0. });
        assert!(chip.left() >= from - px(0.5) && chip.right() <= to + px(0.5), "tab {i} is in view, clear of the soft edges: {chip:?} in {from:?}..{to:?}");
    }

    #[gpui::test]
    fn eight_tabs_in_a_narrow_panel_stay_readable_and_scroll_under_a_soft_edge(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-3");
        assert!(at(vcx, "browser-tabs-more").is_none() && at(vcx, "browser-tabs-fade-end").is_none(), "control: three fit, no list and no edge");
        let vcx = scene(cx, "ob-tabs-8-min");
        assert_eq!(count(vcx), 8);
        let open = open_one(vcx).expect("one tab is open");
        for (i, (title, _)) in SAMPLE.iter().enumerate() {
            let (chip, words) = (at(vcx, &format!("browser-tab-{i}")).unwrap(), at(vcx, &format!("browser-tab-{i}-words")).unwrap());
            let (room, need) = (f32::from(words.size.width), eight_of(vcx, title));
            assert!(room >= need - 0.5, "tab {i} holds eight characters of {title:?} (all of a shorter one): {room} for {need}");
            assert!(words.right() >= chip.right() - px(sp_4 + 0.5), "tab {i} (open: {}) gives its words the chip's width, to its right inset: {words:?} in {chip:?}", i == open);
        }
        let row = at(vcx, "browser-tabs-row").unwrap();
        assert!(at(vcx, "browser-tab-7").unwrap().right() > row.right(), "control: the tabs run past the strip, so it scrolls");
        assert!(at(vcx, "browser-tabs-fade-end").is_some() && at(vcx, "browser-tabs-fade-start").is_none(), "the soft edge on the cut end only");
        in_view(vcx, 0);
        click(vcx, "browser-tabs-more");
        for i in 0..8 {
            assert!(at(vcx, &format!("{MENU}-{i}")).is_some(), "the list has tab {i}");
        }
        assert!(at(vcx, &format!("{MENU}-8")).is_none());
        click(vcx, &format!("{MENU}-4"));
        assert_eq!(open_one(vcx), Some(4), "a pick in the list opens it");
        assert!(at(vcx, "browser-tabs-fade-start").is_some() && at(vcx, "browser-tabs-fade-end").is_some(), "cut on both sides now");
        in_view(vcx, 4);
        click(vcx, "browser-tabs-more");
        click(vcx, &format!("{MENU}-7"));
        assert_eq!(open_one(vcx), Some(7));
        assert!(at(vcx, "browser-tabs-fade-start").is_some() && at(vcx, "browser-tabs-fade-end").is_none(), "at the end only the start is cut");
        in_view(vcx, 7);

        // At rest a cut strip's end falls on a tab, past its favicon and with its words running on half the soft edge
        // past it, so they are cut there and show there are more: never on the blank between two tabs (or a title's
        // end), where the edge would show nothing. The least window put it there.
        for id in ["ob-tabs-8-min", "ob-tabs-8"] {
            let vcx = scene(cx, id);
            let end = at(vcx, "browser-tabs-row").unwrap().right();
            assert!(at(vcx, "browser-tabs-more").is_some() && at(vcx, "browser-tabs-fade-end").is_some(), "control: {id} is cut, its end under the soft edge");
            let tabs: Vec<(Pixels, Pixels)> = SAMPLE
                .iter()
                .enumerate()
                .map(|(i, (title, _))| {
                    let (icon, b) = (at(vcx, &format!("browser-tab-{i}-icon")).unwrap(), at(vcx, &format!("browser-tab-{i}-words")).unwrap());
                    let drawn = vcx.update(|w, _| nova_kit::typeface::text_width(title, TEXT13, w)).min(f32::from(b.size.width));
                    (icon.right(), b.left() + px(drawn))
                })
                .collect();
            let on = tabs.iter().any(|(from, to)| *from <= end && end + px(FADE_W / 2.) <= *to);
            assert!(on, "{id}: the strip ends on a tab, not between two: it ends at {end:?}, the tabs run from their favicons to their words' ends {tabs:?}");
        }
        // And so at every room that cuts these tabs, laid out here from their measured words, half a pixel apart.
        let vcx = scene(cx, "ob-tabs-8-min");
        let fit: Vec<(f32, f32)> = SAMPLE
            .iter()
            .map(|(title, _)| {
                let words = vcx.update(|w, _| nova_kit::typeface::text_width(title, TEXT13, w));
                (least_of(words), words)
            })
            .collect();
        let all = fit.iter().map(|t| t.0).sum::<f32>() + sp_2 * 7.;
        let mut room = fit[0].0 + sp_2 + fit[1].0;
        while room < all - 0.5 {
            let extra = grow(&fit, room);
            assert!((0. ..=CHIP_MAX_W - least_w()).contains(&extra), "at {room}: the tabs grow {extra}, within the widest a tab gets");
            let mut left = 0.;
            let tabs: Vec<(f32, f32)> = fit
                .iter()
                .map(|&(least, words)| {
                    let (icon, from) = (left + sp_4 + ICON, left + sp_4 + ICON + sp_3);
                    left += least + extra + sp_2;
                    (icon, from + words.min(least + extra - sp_4 - ICON - sp_3 - sp_4))
                })
                .collect();
            assert!(tabs.iter().any(|(from, to)| *from <= room && room + FADE_W / 2. <= *to), "at {room}: the strip ends on a tab: {tabs:?}, grown {extra}");
            room += 0.5;
        }
    }

    #[gpui::test]
    fn opening_a_tab_moves_no_tab(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-8");
        // Each tab's place in the row (from the first tab's start, which a scroll moves with the rest) and its width.
        let laid = |vcx: &mut VisualTestContext| {
            let first = at(vcx, "browser-tab-0").unwrap().left();
            (0..8).map(|i| at(vcx, &format!("browser-tab-{i}")).map(|b| (b.left() - first, b.size.width))).collect::<Vec<_>>()
        };
        let before = laid(vcx);
        assert!(before.iter().all(Option::is_some) && at(vcx, "browser-tabs-more").is_some(), "control: eight tabs, cut, so a hidden one opens from the list");
        for i in (0..8).rev().chain(0..1) {
            let (chip, row) = (at(vcx, &format!("browser-tab-{i}")).unwrap(), at(vcx, "browser-tabs-row").unwrap());
            let edge = px(FADE_W);
            if chip.center().x > row.left() + edge && chip.center().x < row.right() - edge {
                click(vcx, &format!("browser-tab-{i}"));
            } else {
                click(vcx, "browser-tabs-more");
                click(vcx, &format!("{MENU}-{i}"));
            }
            assert_eq!(open_one(vcx), Some(i), "tab {i} opens");
            assert_eq!(laid(vcx), before, "opening tab {i} moves and resizes no tab");
            let (chip, x) = (at(vcx, &format!("browser-tab-{i}")).unwrap(), at(vcx, &format!("browser-tab-{i}-close")).expect("the open tab shows its x"));
            assert!(x.left() >= chip.left() && x.right() <= chip.right() - px(sp_3 - 0.5) && x.top() >= chip.top() && x.bottom() <= chip.bottom(), "tab {i}'s x sits inside its own box: {x:?} in {chip:?}");
        }
    }

    #[gpui::test]
    fn a_title_that_fits_shows_whole_at_rest_hovered_and_open(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-3");
        // Contract change (the pane usually takes up about 60% of the page): the pane
        // first opens at 40% of the page; this test is about the pane with the room it had, so it is widened to it
        // first.
        vcx.update(crate::pages::surfaces::widen_pane);
        settle(vcx);
        assert!(at(vcx, "browser-tabs-more").is_none(), "control: three tabs fit at the reference window");
        let need: Vec<f32> = SAMPLE.iter().take(3).map(|(t, _)| vcx.update(|w, _| nova_kit::typeface::text_width(t, TEXT13, w))).collect();
        let own = |n: f32| sp_4 + ICON + sp_3 + n + sp_2 + CLOSE_BOX + sp_3;
        assert!(need.iter().all(|n| own(*n) < CHIP_MAX_W), "control: each title fits with its favicon and x in the widest a tab gets: {need:?}");
        // A title shows whole when it is not cut and nothing is drawn over it: the x and its fade start after it.
        let whole = |vcx: &mut VisualTestContext, i: usize, state: &str| {
            let words = at(vcx, &format!("browser-tab-{i}-words")).unwrap();
            assert!(f32::from(words.size.width) >= need[i] - 0.5, "{state}: tab {i}'s title is not cut: {words:?} for {}", need[i]);
            if let Some(veil) = at(vcx, &format!("browser-tab-{i}-veil")) {
                let end = words.left() + px(need[i]);
                assert!(end <= veil.left() + px(0.5), "{state}: tab {i}'s x and its fade start after its title: the title ends at {end:?}, they start at {:?}", veil.left());
            }
            (0..3).map(|j| at(vcx, &format!("browser-tab-{j}")).unwrap()).collect::<Vec<_>>()
        };
        let away = gpui::point(px(1.), px(1.));
        let mut laid = None;
        for i in 0..3 {
            vcx.simulate_mouse_move(away, None, Modifiers::none());
            settle(vcx);
            let state = if open_one(vcx) == Some(i) { "open" } else { "at rest" };
            let rest = whole(vcx, i, state);
            let chip = rest[i];
            vcx.simulate_mouse_move(chip.center(), None, Modifiers::none());
            settle(vcx);
            assert!(at(vcx, &format!("browser-tab-{i}-close")).is_some(), "control: hovered, tab {i} shows its x");
            let hovered = whole(vcx, i, "hovered");
            click(vcx, &format!("browser-tab-{i}"));
            assert_eq!(open_one(vcx), Some(i), "control: a press opens tab {i}");
            let open = whole(vcx, i, "open and hovered");
            vcx.simulate_mouse_move(away, None, Modifiers::none());
            settle(vcx);
            let open_rest = whole(vcx, i, "open");
            for b in [&hovered, &open, &open_rest] {
                assert_eq!(b, &rest, "tab {i}'s state moves and resizes no tab");
            }
            assert!(laid.is_none_or(|l| l == rest), "no tab moves from one tab's turn to the next");
            laid = Some(rest);
        }
    }

    #[gpui::test]
    fn a_tab_at_rest_shows_its_x_over_its_words_tail_on_hover(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-hover");
        let (x, y) = crate::pages::foundations::stages::hover("ob-tabs-hover").expect("the shot points at a tab");
        let p = gpui::point(px(x), px(y));
        let i = (0..8).find(|i| at(vcx, &format!("browser-tab-{i}")).unwrap().contains(&p)).expect("the shot's pointer is on a tab");
        assert_ne!(Some(i), open_one(vcx), "a tab at rest, not the open one");
        let (chip, words) = (at(vcx, &format!("browser-tab-{i}")).unwrap(), at(vcx, &format!("browser-tab-{i}-words")).unwrap());
        assert!(at(vcx, &format!("browser-tab-{i}-close")).is_none(), "no x at rest");
        vcx.simulate_mouse_move(p, None, Modifiers::none());
        settle(vcx);
        let x = at(vcx, &format!("browser-tab-{i}-close")).expect("hover shows its x");
        assert!(x.left() < words.right() && x.right() <= chip.right() - px(sp_3 - 0.5) && chip.contains(&x.center()), "the x comes over the words' tail, inside the chip: {x:?} over {words:?} in {chip:?}");
        assert_eq!((at(vcx, &format!("browser-tab-{i}")), at(vcx, &format!("browser-tab-{i}-words"))), (Some(chip), Some(words)), "and nothing moves");
        click(vcx, &format!("browser-tab-{i}-close"));
        assert_eq!(count(vcx), 7, "its x closes it");
    }

    #[gpui::test]
    fn a_long_title_in_the_list_ends_in_an_ellipsis_before_its_check_and_x(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-menu");
        settle(vcx);
        assert!(listed(vcx), "the scene opens the list");
        let long = SAMPLE.iter().position(|(t, _)| t.starts_with("Release notes")).unwrap();
        let row = at(vcx, &format!("{MENU}-{long}")).expect("the long title's row");
        let words = at(vcx, &format!("{MENU}-{long}-words")).expect("its title");
        let end = at(vcx, &format!("{MENU}-{long}-end")).expect("its check and x slot");
        let need = vcx.update(|w, _| nova_kit::typeface::text_width(SAMPLE[long].0, nova_kit::overlays::menu::TEXT, w));
        assert!(f32::from(words.size.width) < need, "control: the title is longer than its room ({need})");
        assert!(words.left() >= row.left() && words.right() <= end.left() + px(0.5), "the title ends before the slot: {words:?} before {end:?}");
        assert!(end.right() <= row.right() && f32::from(row.right() - end.right()) >= 7.5, "the slot keeps inside the row's inset: {end:?} in {row:?}");
        let list = at(vcx, "overlay-surface").expect("the list's surface");
        let window = vcx.update(|w, _| w.viewport_size());
        let margin = px(8.);
        assert!(list.left() >= margin && list.top() >= margin && list.right() <= window.width - margin && list.bottom() <= window.height - margin, "the list keeps 8 inside the window: {list:?} in {window:?}");
        assert!(f32::from(list.size.width) <= 320.5, "and is at most 320 wide: {list:?}");
    }

    #[gpui::test]
    fn the_list_shows_each_tab_with_its_favicon_and_checks_the_open_one(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-menu");
        settle(vcx);
        assert!(listed(vcx), "the scene opens the list");
        for i in 0..8 {
            assert!(at(vcx, &format!("{MENU}-{i}")).is_some() && at(vcx, &format!("{MENU}-{i}-icon")).is_some(), "the scene opens the list: tab {i}, with its favicon");
        }
        assert!(at(vcx, &format!("{MENU}-0-check")).is_some() && (1..8).all(|i| at(vcx, &format!("{MENU}-{i}-check")).is_none()), "a check on the open tab only");
        assert!(at(vcx, &format!("{MENU}-1-mark")).is_some() && at(vcx, &format!("{MENU}-0-mark")).is_none(), "Lead's row carries its mark");
        assert!((0..8).all(|i| at(vcx, &format!("{MENU}-{i}-close")).is_none()), "no x at rest");
        let (x, y) = crate::pages::foundations::stages::hover("ob-tabs-menu").expect("the shot points into the list");
        let p = gpui::point(px(x), px(y));
        let row = (0..8).find(|i| at(vcx, &format!("{MENU}-{i}")).unwrap().contains(&p)).expect("the shot's pointer is on a row");
        assert_ne!(row, 0, "a row other than the open one, so the shot shows the check and the x");
        vcx.simulate_mouse_move(p, None, Modifiers::none());
        settle(vcx);
        assert!(at(vcx, &format!("{MENU}-{row}-close")).is_some(), "hover shows that row's x");
        click(vcx, &format!("{MENU}-{row}-close"));
        assert_eq!(count(vcx), 7, "its x closes the tab");
        assert!(at(vcx, &format!("{MENU}-6")).is_some() && at(vcx, &format!("{MENU}-7")).is_none(), "and the list stays open without it");
        vcx.simulate_keystrokes("escape");
        settle(vcx);
        assert!(!listed(vcx), "Escape shuts it");
        click(vcx, "browser-tabs-more");
        vcx.simulate_keystrokes("down");
        vcx.simulate_keystrokes("enter");
        settle(vcx);
        assert_eq!(open_one(vcx), Some(1), "the keys move from the open tab and pick");
        assert!(!listed(vcx), "and the pick shuts the list");
    }

    #[gpui::test]
    fn nothing_reaches_past_the_panel_at_the_least_window_and_large_text(cx: &mut TestAppContext) {
        for text in [TextSize::Default, TextSize::Large] {
            cx.update(|cx| nova_kit::theme::set_text_size(text, cx));
            let vcx = scene(cx, "ob-tabs-8-min");
            let panel = at(vcx, "browser-panel").expect("the panel");
            let width = vcx.update(|w, _| w.viewport_size().width);
            assert!(panel.right() <= width + px(0.5), "{text:?}: the panel ends in the window: {panel:?}");
            let drawn = vcx.debug_selectors();
            let shown = vcx.debug_selectors_visible();
            let mut seen = 0;
            for ((name, b), (_, v)) in drawn.iter().zip(shown.iter()) {
                if !name.starts_with("browser-tab") && !name.starts_with("browser-stream-url") {
                    continue;
                }
                seen += 1;
                let whole = v.size.width > px(0.) && v.size.height > px(0.);
                assert!(!whole || (v.left() >= panel.left() - px(0.5) && v.right() <= panel.right() + px(0.5) && v.top() >= panel.top() - px(0.5)), "{text:?}: {name} shows past the panel: {v:?} of {b:?} in {panel:?}");
            }
            assert!(seen > 8, "{text:?}: control: the strip's pieces were read ({seen})");
            for i in 0..8 {
                let (chip, words) = (at(vcx, &format!("browser-tab-{i}")).unwrap(), at(vcx, &format!("browser-tab-{i}-words")).unwrap());
                assert!(words.left() >= chip.left() && words.right() <= chip.right() && words.top() >= chip.top() && words.bottom() <= chip.bottom() + px(0.5), "{text:?}: tab {i}'s words stay in it: {words:?} in {chip:?}");
            }
            for sel in ["browser-tabs-new", "browser-tabs-more"] {
                let b = at(vcx, sel).unwrap_or_else(|| panic!("{sel} is drawn"));
                assert!(b.left() >= panel.left() && b.right() <= panel.right() + px(0.5), "{text:?}: {sel} in the panel: {b:?} in {panel:?}");
            }
            vcx.update(|w, _| w.remove_window());
            cx.run_until_parked();
        }
        cx.update(|cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    }

    /// No tab's title is drawn with an ellipsis: each is laid out as wide as its words (GPUI cuts a line with one only
    /// where its box is narrower), so a title that does not fit runs on under its tab's clip and fades there.
    fn no_ellipsis(vcx: &mut VisualTestContext, state: &str) {
        for (i, (tab, _)) in SAMPLE.iter().enumerate().take(count(vcx)) {
            let need = vcx.update(|w, _| nova_kit::typeface::text_width(tab, TEXT13, w));
            let title = at(vcx, &format!("browser-tab-{i}-title")).unwrap_or_else(|| panic!("{state}: tab {i}'s title is drawn"));
            assert!(f32::from(title.size.width) >= need - 0.5, "{state}: tab {i}'s title {tab:?} is laid out whole, not cut to an ellipsis: {} for {need}", f32::from(title.size.width));
        }
    }

    #[gpui::test]
    fn no_tab_title_ends_in_an_ellipsis_in_any_state(cx: &mut TestAppContext) {
        for id in ["ob-tabs-3", "ob-tabs-8", "ob-tabs-8-min"] {
            let vcx = scene(cx, id);
            no_ellipsis(vcx, &format!("{id} at rest"));
            let n = count(vcx);
            for i in 0..n {
                // Each tab hovered (where it shows) and then open, from the list when the strip hides it.
                let row = at(vcx, "browser-tabs-row").unwrap();
                let chip = at(vcx, &format!("browser-tab-{i}")).unwrap();
                if chip.left() >= row.left() && chip.right() <= row.right() {
                    vcx.simulate_mouse_move(chip.center(), None, Modifiers::none());
                    settle(vcx);
                    no_ellipsis(vcx, &format!("{id}, tab {i} hovered"));
                    click(vcx, &format!("browser-tab-{i}"));
                } else {
                    click(vcx, "browser-tabs-more");
                    click(vcx, &format!("{MENU}-{i}"));
                }
                assert_eq!(open_one(vcx), Some(i), "control: {id}, tab {i} opens");
                no_ellipsis(vcx, &format!("{id}, tab {i} open"));
            }
        }
    }

    #[gpui::test]
    fn the_tab_keys_work_while_the_panel_holds_the_keyboard(cx: &mut TestAppContext) {
        let vcx = scene(cx, "ob-tabs-3");
        click(vcx, "browser-tab-1");
        vcx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-t" } else { "ctrl-t" });
        settle(vcx);
        assert_eq!((count(vcx), open_one(vcx)), (4, Some(3)), "Cmd+T opens a tab");
        vcx.simulate_keystrokes("ctrl-tab");
        settle(vcx);
        assert_eq!(open_one(vcx), Some(0), "Ctrl+Tab steps round to the first");
        vcx.simulate_keystrokes("ctrl-shift-tab");
        settle(vcx);
        assert_eq!(open_one(vcx), Some(3), "Shift steps back");
        click(vcx, &format!("composer-{}-box", super::super::SAMPLE_THREAD));
        vcx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-t" } else { "ctrl-t" });
        settle(vcx);
        assert_eq!(count(vcx), 4, "control: with the chat box holding the keyboard, Cmd+T is not the panel's");
    }

    #[test]
    fn a_tab_reads_its_title_else_its_address() {
        let mut tab = BrowserTab::new("", "https://example.com/a/", Shows::Live, None);
        assert_eq!(tab.words(), "example.com/a");
        tab.title = "A".into();
        assert_eq!(tab.words(), "A");
        tab.by = Some(Mark::Lead);
        assert_eq!(tab.tip(), "Opened by Lead");
    }
}
