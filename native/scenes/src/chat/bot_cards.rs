//! What a Pilot does, in four quiet cards after the Grok Bot reference (openbot.run): it takes initiative (its
//! morning message and what came of it), works on its own computer (a live screen), learns when shown (a recording),
//! and sits in meetings (notes after). Drawn on an empty Pilot DM's home and on the Pilot's settings page.
//!
//! Each card draws only when it has data. The sample draws all four; the person's data has no Api for any of them yet
//! (lane 2 builds `pilot_morning` and `computer_frame`; teach and meetings come later), so on it none draws. One
//! adapter per card is where its Api lands.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, prelude::FluentBuilder, relative, AnyElement, App, Div, ImageSource, InteractiveElement, IntoElement, ParentElement, RenderImage, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{dot, pill_tag, Button, PillSize};
use nova_kit::typeface::{clip_line, label, Role};
use nova_kit::units::{hair, radius, sp_2, sp_3, sp_4, sp_6, sp_8};
use nova_kit::{u, ActiveTheme};

/// A morning result's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Done,
    Waiting,
    NeedsYou,
    Failed,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Done => "Done",
            Status::Waiting => "Waiting",
            Status::NeedsYou => "Needs you",
            Status::Failed => "Failed",
        }
    }
}

/// One thing the morning message reports, and the thread it happened in.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub title: SharedString,
    pub detail: SharedString,
    pub status: Status,
    pub thread_id: Option<i64>,
}

/// "Takes initiative": the Pilot's own first message of the day, and what came of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Morning {
    pub message: SharedString,
    pub at: SharedString,
    pub results: Vec<Outcome>,
}

/// "Own computer": the latest screen of the Pilot's machine and what it is doing there.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub working: bool,
    /// The screen as PNG bytes; `None` draws the quiet window placeholder.
    pub png: Option<Vec<u8>>,
    pub at: SharedString,
    pub caption: SharedString,
}

/// "Show a Bot how": a recording the person makes for the Pilot to learn from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Teach {
    pub recording: bool,
    pub secs: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeetingStatus {
    Joining,
    NotesReady,
}

/// A meeting the Pilot joins or joined.
#[derive(Clone, Debug, PartialEq)]
pub struct Meeting {
    pub title: SharedString,
    pub at: SharedString,
    pub status: MeetingStatus,
    /// The notes a row opens to.
    pub notes: Option<SharedString>,
}

/// The four cards' data for one Pilot: a card with none does not draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cards {
    pub morning: Option<Morning>,
    pub frame: Option<Frame>,
    pub teach: Option<Teach>,
    pub meetings: Option<Vec<Meeting>>,
}

impl Cards {
    pub fn is_empty(&self) -> bool {
        self.morning.is_none() && self.frame.is_none() && self.teach.is_none() && self.meetings.as_ref().is_none_or(|m| m.is_empty())
    }
}

/// The Pilot's morning message.
pub fn morning(slug: &str, cx: &App) -> Option<Morning> {
    match nova_data::source(cx) {
        nova_data::Source::Sample => Some(sample_morning()),
        nova_data::Source::Real(api) => api.pilot_morning(slug).ok().flatten().map(|m| morning_from_api(m, crate::pages::settings::real::when)),
        nova_data::Source::Empty => None,
    }
}

/// Api::pilot_morning to the card: the run's reply, its time as the app writes store times, and each spawned thread
/// with its state ("done", "needs_you", "failed"; anything else reads as waiting). `None` upstream hides the card.
pub fn morning_from_api(m: nova_data::sequence_core::pilot_morning::Morning, when: impl Fn(i64) -> String) -> Morning {
    let status = |s: &str| match s {
        "done" => Status::Done,
        "needs_you" => Status::NeedsYou,
        "failed" => Status::Failed,
        _ => Status::Waiting,
    };
    Morning {
        message: m.message.into(),
        at: if m.at > 0 { when(m.at).into() } else { SharedString::default() },
        results: m.results.into_iter().map(|r| Outcome { status: status(&r.status), title: r.title.into(), detail: r.detail.into(), thread_id: r.thread_id }).collect(),
    }
}

/// The Pilot's latest screen.
pub fn frame(slug: &str, cx: &App) -> Option<Frame> {
    match nova_data::source(cx) {
        nova_data::Source::Sample => Some(sample_frame()),
        nova_data::Source::Real(api) => api.computer_frame(slug).ok().and_then(|f| from_api(f, crate::pages::settings::real::when)),
        nova_data::Source::Empty => None,
    }
}

/// Api::computer_frame to the card: no run and no screen draws no card; a live run with no screen yet draws the
/// placeholder; the time reads as the app writes store times.
pub fn from_api(f: nova_data::seq_shell::computer::ComputerFrame, when: impl Fn(i64) -> String) -> Option<Frame> {
    if !f.working && f.png.is_empty() {
        return None;
    }
    let caption = if f.working { "Working on its computer" } else { "Last screen" };
    let at = if f.at > 0 { when(f.at).into() } else { SharedString::default() };
    Some(Frame { working: f.working, png: (!f.png.is_empty()).then_some(f.png), at, caption: caption.into() })
}

/// Whether the person is showing the Pilot how, and for how long.
pub fn teach(slug: &str, cx: &App) -> Option<Teach> {
    match nova_data::source(cx) {
        nova_data::Source::Sample => Some(run_of(slug).map_or(Teach { recording: false, secs: 0 }, |r| Teach { recording: true, secs: r.secs() })),
        // TODO(teach_start): Api::teach_start / teach_stop / teach_status(slug) -> {recording, secs}.
        _ => None,
    }
}

/// The Pilot's meetings, upcoming and past.
pub fn meetings(_slug: &str, cx: &App) -> Option<Vec<Meeting>> {
    match nova_data::source(cx) {
        nova_data::Source::Sample => Some(sample_meetings()),
        // TODO(meetings_list): Api::meetings_list(slug) -> [{title, at, status, notes}].
        _ => None,
    }
}

pub fn cards(slug: &str, cx: &App) -> Cards {
    Cards { morning: morning(slug, cx), frame: frame(slug, cx), teach: teach(slug, cx), meetings: meetings(slug, cx) }
}

pub fn sample_morning() -> Morning {
    Morning {
        message: "Morning. I went through last night's launch threads and finished what I could. Two are done; the launch headline needs your pick before noon.".into(),
        at: "7:30 AM".into(),
        results: vec![
            Outcome { title: "Competitor scan".into(), detail: "Three launches this week, summed up in #site-launch".into(), status: Status::Done, thread_id: None },
            Outcome { title: "Press list".into(), detail: "Waiting on replies from two editors".into(), status: Status::Waiting, thread_id: None },
            Outcome { title: "Launch headline".into(), detail: "Two drafts, pick one".into(), status: Status::NeedsYou, thread_id: None },
        ],
    }
}

pub fn sample_frame() -> Frame {
    Frame { working: true, png: None, at: "9:41".into(), caption: "Comparing launch pages in the browser".into() }
}

pub fn sample_meetings() -> Vec<Meeting> {
    vec![
        Meeting { title: "Launch sync".into(), at: "10:00 AM".into(), status: MeetingStatus::Joining, notes: None },
        Meeting {
            title: "Design review".into(),
            at: "Yesterday".into(),
            status: MeetingStatus::NotesReady,
            notes: Some("Kept the dark hero. Reviewer owns the feature table. Ship Thursday.".into()),
        },
        Meeting { title: "Weekly planning".into(), at: "Mon".into(), status: MeetingStatus::NotesReady, notes: Some("Launch moves to Thursday. Press list due Wednesday.".into()) },
    ]
}

/// A recording under way: the seconds it started from and when.
#[derive(Clone, Copy)]
struct Run {
    base: u32,
    since: Instant,
}

impl Run {
    fn secs(self) -> u32 {
        self.base + self.since.elapsed().as_secs() as u32
    }
}

thread_local! {
    static RUNS: RefCell<HashMap<String, Run>> = RefCell::new(HashMap::new());
    static OPEN: RefCell<HashMap<String, usize>> = RefCell::new(HashMap::new());
}

fn run_of(slug: &str) -> Option<Run> {
    RUNS.with(|r| r.borrow().get(slug).copied())
}

fn recording(slug: &str) -> bool {
    run_of(slug).is_some()
}

/// Starts a recording for `slug` at `secs` (a scene stages one under way).
pub fn start_recording(slug: &str, secs: u32) {
    RUNS.with(|r| r.borrow_mut().insert(slug.to_string(), Run { base: secs, since: Instant::now() }));
}

pub fn stop_recording(slug: &str) {
    RUNS.with(|r| r.borrow_mut().remove(slug));
}

/// Forgets every recording and opened meeting (a scene starts clean).
pub fn reset() {
    RUNS.with(|r| r.borrow_mut().clear());
    OPEN.with(|o| o.borrow_mut().clear());
}

fn open_meeting(slug: &str) -> Option<usize> {
    OPEN.with(|o| o.borrow().get(slug).copied())
}

fn toggle_meeting(slug: &str, i: usize) {
    OPEN.with(|o| {
        let mut o = o.borrow_mut();
        if o.get(slug) == Some(&i) {
            o.remove(slug);
        } else {
            o.insert(slug.to_string(), i);
        }
    });
}

/// "0:42", "12:05".
pub fn clock(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Redraws whatever holds the cards (a cached thread view is notified, not only the window).
pub type Redraw = Rc<dyn Fn(&mut Window, &mut App)>;

/// Gap between the cards.
const GAP: f32 = sp_6;
/// A card's inset.
const PAD: f32 = sp_8;
/// A result or meeting row's vertical inset.
const ROW_Y: f32 = sp_4;
/// The screen frame's shape, 16:10.
const FRAME_RATIO: f32 = 16. / 10.;
/// The frame's width as an open row on the settings page: about a DM card's, so a wide page does not blow it up.
const OPEN_FRAME_W: f32 = 480.;
/// A wrapped paragraph's line, over its size.
const PARA_LINE: f32 = 1.45;
/// The placeholder window's title bar.
const CHROME_H: f32 = 14.;
/// A placeholder text line.
const LINE_H: f32 = 6.;
/// The placeholder's traffic-light dots.
const CHROME_DOT: f32 = 5.;

/// The four cards in two rows of two, as wide as the caller lets them; `None` when there is nothing to draw.
pub fn grid(slug: &str, name: &str, data: &Cards, redraw: Redraw, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    cells(slug, name, data, redraw, false, window, cx)
}

/// The same four parts as open rows (open rows with hairlines, not cards), one under another, each
/// flush with the page and closed by a hairline: the Pilot's settings page. The DM keeps [`grid`]'s cards.
pub fn open_list(slug: &str, name: &str, data: &Cards, redraw: Redraw, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    cells(slug, name, data, redraw, true, window, cx)
}

fn cells(slug: &str, name: &str, data: &Cards, redraw: Redraw, open: bool, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if data.frame.as_ref().and_then(|f| f.png.as_ref()).is_none() {
        forget_screen(slug, window, cx);
    }
    if data.is_empty() {
        return None;
    }
    let mut cells: Vec<AnyElement> = Vec::new();
    if let Some(m) = &data.morning {
        cells.push(morning_card(m, open, cx).into_any_element());
    }
    if let Some(f) = &data.frame {
        cells.push(frame_card(slug, f, open, window, cx).into_any_element());
    }
    if let Some(t) = data.teach {
        cells.push(teach_card(slug, name, t, redraw.clone(), open, cx).into_any_element());
    }
    if let Some(ms) = data.meetings.as_ref().filter(|m| !m.is_empty()) {
        cells.push(meetings_card(slug, ms, redraw, open, cx).into_any_element());
    }
    if open {
        return Some(div().debug_selector(|| "bot-cards".into()).w_full().flex().flex_col().children(cells).into_any_element());
    }
    let mut out = div().debug_selector(|| "bot-cards".into()).w_full().flex().flex_col().gap(u(GAP));
    let mut cells = cells.into_iter().peekable();
    while cells.peek().is_some() {
        out = out.child(div().w_full().flex().gap(u(GAP)).children(cells.by_ref().take(2)));
    }
    Some(out.into_any_element())
}

/// One part: a bordered card in the DM, or an open block on the settings page (flush sides, a hairline under it).
fn card(id: &'static str, open: bool, cx: &App) -> Div {
    let t = cx.theme();
    let d = div().debug_selector(move || id.into()).flex_1().min_w_0().flex().flex_col().gap(u(sp_4));
    if open {
        d.py(u(PAD)).border_b(hair(0.5)).border_color(t.hairline)
    } else {
        d.p(u(PAD)).rounded(u(radius::GROUP)).border(hair(0.5)).border_color(t.border_card)
    }
}

/// A card's head: its name, and a quiet right side.
fn head(title: impl Into<SharedString>, right: Option<AnyElement>, cx: &App) -> Div {
    let t = cx.theme();
    div().w_full().flex().items_center().justify_between().gap(u(sp_4)).child(label(title, Role::CONTROL, t.text1)).children(right)
}

/// A short paragraph that wraps at the card's width.
fn para(text: impl Into<SharedString>, cx: &App) -> Div {
    label(text, Role::SECONDARY, cx.theme().text2).whitespace_normal().flex_shrink(1.).w_full().line_height(relative(PARA_LINE))
}

fn meta(text: impl Into<SharedString>, cx: &App) -> Div {
    label(text, Role::META, cx.theme().text3)
}

/// A row's title over its one-line detail, both cut at the row's width.
fn two_lines(title: SharedString, detail: SharedString, cx: &App) -> Div {
    let t = cx.theme();
    nova_kit::controls::card::title_detail(clip_line(label(title, Role::SECONDARY, t.text1), 0.).w_full(), Some(clip_line(label(detail, Role::META, t.text3), 0.).w_full())).flex_1().min_w_0()
}

fn status_pill(s: Status, cx: &App) -> AnyElement {
    match s {
        // BRAND.md 2 and 14: the one that waits on the person carries the needs-you glyph; no status dot.
        Status::NeedsYou => pill_tag(s.word(), Some(nova_kit::icons::NEEDS_YOU), cx).into_any_element(),
        _ => pill_tag(s.word(), None, cx).into_any_element(),
    }
}

fn divided(i: usize, cx: &App) -> Div {
    let t = cx.theme();
    div().w_full().py(u(ROW_Y)).when(i > 0, |d| d.border_t(hair(0.5)).border_color(t.hairline))
}

fn morning_card(m: &Morning, open: bool, cx: &App) -> Div {
    let mut rows = div().w_full().flex().flex_col();
    for (i, r) in m.results.iter().enumerate() {
        let sel = format!("bot-morning-row-{i}");
        rows = rows.child(divided(i, cx).debug_selector(move || sel).flex().items_center().gap(u(sp_6)).child(two_lines(r.title.clone(), r.detail.clone(), cx)).child(status_pill(r.status, cx)));
    }
    card("bot-card-morning", open, cx)
        .child(head("Takes initiative", Some(meta(m.at.clone(), cx).into_any_element()), cx))
        // The results follow the message at the card's one gap (no spacer: beside a taller card the slack falls
        // under the content, never between the message and its results).
        .child(para(m.message.clone(), cx).debug_selector(|| "bot-morning-message".into()))
        .child(rows)
}

/// A Pilot's screen as its card draws it: the decoded frame and its PNG's hash, and the hash being decoded.
#[derive(Default)]
struct Screen {
    shown: Option<(u64, Option<Arc<RenderImage>>)>,
    decoding: Option<u64>,
    /// The views that draw the card: a decoded frame redraws these, not the window.
    viewers: Vec<gpui::EntityId>,
}

/// A card with no screen any more lets its decoded frame go, from memory and every window's atlas.
fn forget_screen(slug: &str, window: &mut Window, cx: &mut App) {
    if let Some(Some(old)) = SCREENS.with_borrow_mut(|m| m.remove(slug)).and_then(|s| s.shown).map(|(_, r)| r) {
        cx.drop_image(old, Some(window));
    }
}

thread_local! {
    static SCREENS: RefCell<HashMap<String, Screen>> = RefCell::new(HashMap::new());
}

fn png_key(png: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    png.hash(&mut h);
    h.finish()
}

fn decode_png(png: &[u8]) -> Option<Arc<RenderImage>> {
    let mut rgba = image::load_from_memory(png).ok()?.to_rgba8();
    // GPUI's RenderImage is BGRA.
    for p in rgba.pixels_mut() {
        p.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
}

/// `slug`'s screen to draw for `png`: a new PNG decodes off the UI thread, as the browser panel's frames do, while the
/// card keeps the frame before; once decoded it replaces that frame, which leaves the GPU, and the views that draw the
/// card draw again.
fn screen(slug: &str, png: &[u8], window: &Window, cx: &App) -> Option<Arc<RenderImage>> {
    let key = png_key(png);
    let viewer = window.current_view();
    SCREENS.with_borrow_mut(|m| {
        let s = m.entry(slug.to_string()).or_default();
        if !s.viewers.contains(&viewer) {
            s.viewers.push(viewer);
        }
        let shown = s.shown.as_ref().and_then(|(_, r)| r.clone());
        if s.shown.as_ref().is_some_and(|(k, _)| *k == key) {
            // Back on the frame it shows: a decode still under way for another one lands nowhere.
            s.decoding = None;
            return shown;
        }
        if s.decoding == Some(key) {
            return shown;
        }
        s.decoding = Some(key);
        let (bytes, slug) = (png.to_vec(), slug.to_string());
        let decode = cx.background_executor().spawn(async move { decode_png(&bytes) });
        cx.spawn(async move |cx| {
            let image = decode.await;
            cx.update(|cx| {
                let landed = SCREENS.with_borrow_mut(|m| {
                    let s = m.get_mut(&slug).filter(|s| s.decoding == Some(key))?;
                    s.decoding = None;
                    let old = s.shown.replace((key, image)).and_then(|(_, r)| r);
                    Some((old, std::mem::take(&mut s.viewers)))
                });
                let Some((old, viewers)) = landed else { return };
                if let Some(old) = old {
                    cx.drop_image(old, None);
                }
                for v in viewers {
                    cx.notify(v);
                }
            });
        })
        .detach();
        shown
    })
}

fn frame_card(slug: &str, f: &Frame, open: bool, window: &Window, cx: &App) -> Div {
    let t = cx.theme().clone();
    let pill = pill_tag(if f.working { "Working" } else { "Idle" }, None, cx);
    let screen: AnyElement = match f.png.as_deref().and_then(|png| screen(slug, png, window, cx)) {
        Some(r) => gpui::img(ImageSource::Render(r)).size_full().into_any_element(),
        None => placeholder(cx).into_any_element(),
    };
    card("bot-card-computer", open, cx)
        .child(head("Own computer", Some(pill.into_any_element()), cx))
        .child(
            div()
                .debug_selector(|| "bot-computer-frame".into())
                .when(!open, |d| d.w_full())
                .when(open, |d| d.w(u(OPEN_FRAME_W)).max_w_full())
                .aspect_ratio(FRAME_RATIO)
                .rounded(u(radius::CARD))
                .border(hair(0.5))
                .border_color(t.border_card)
                .overflow_hidden()
                .child(screen),
        )
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(u(sp_4))
                .child(clip_line(label(f.caption.clone(), Role::SECONDARY, t.text1), 0.).flex_1().min_w_0())
                .child(meta(f.at.clone(), cx)),
        )
}

/// A drawn stand-in for the screen: a muted window, its title bar and a few lines of a page.
fn placeholder(cx: &App) -> Div {
    let t = cx.theme();
    let bar = |w: f32| div().flex_none().h(u(LINE_H)).w(relative(w)).rounded_full().bg(t.border_control);
    let lights = div().flex().gap(u(sp_2)).children((0..3).map(|_| dot(CHROME_DOT, t.border_control)));
    div()
        .size_full()
        .bg(t.fill)
        .flex()
        .flex_col()
        .child(div().h(u(CHROME_H)).flex_none().px(u(sp_3)).flex().items_center().border_b(hair(0.5)).border_color(t.hairline).child(lights))
        .child(
            div()
                .flex_1()
                .p(u(sp_6))
                .flex()
                .flex_col()
                .gap(u(sp_4))
                .child(bar(0.42))
                .child(bar(0.86))
                .child(bar(0.74))
                .child(bar(0.8))
                .child(bar(0.55))
                .child(div().flex_1().mt(u(sp_2)).w_full().rounded(u(radius::PILL_TAG)).bg(t.pill).border(hair(0.5)).border_color(t.hairline)),
        )
}

fn teach_card(slug: &str, name: &str, teach: Teach, redraw: Redraw, open: bool, cx: &App) -> Div {
    let t = cx.theme().clone();
    let control: AnyElement = if teach.recording {
        let stop = {
            let (slug, redraw) = (slug.to_string(), redraw.clone());
            Button::secondary("bot-teach-stop", "Stop").size(PillSize::Small).on_click(move |_, w, cx| {
                stop_recording(&slug);
                redraw(w, cx);
            })
        };
        div()
            .flex()
            .items_center()
            .gap(u(sp_4))
            .child(
                div()
                    .debug_selector(|| "bot-teach-chip".into())
                    .h(u(PillSize::Small.height()))
                    .px(u(sp_6))
                    .flex()
                    .items_center()
                    .gap(u(sp_3))
                    .rounded_full()
                    .border(hair(0.5))
                    .border_color(t.border_control)
                    .child(label(format!("Recording {}", clock(teach.secs)), Role::CONTROL, t.text1)),
            )
            .child(div().debug_selector(|| "bot-teach-stop".into()).child(stop))
            .into_any_element()
    } else {
        let (slug, redraw) = (slug.to_string(), redraw.clone());
        let start = Button::secondary("bot-teach-start", "Show it how").size(PillSize::Small).on_click(move |_, w, cx| {
            start_recording(&slug, 0);
            redraw(w, cx);
            tick(slug.clone(), redraw.clone(), w, cx);
        });
        div().flex().child(div().debug_selector(|| "bot-teach-start".into()).child(start)).into_any_element()
    };
    card("bot-card-teach", open, cx)
        .child(head(format!("Show {name} how"), None, cx))
        .child(para(format!("Do it once while {name} watches. It learns the steps and does them after."), cx).debug_selector(|| "bot-teach-text".into()))
        // The button sits right under its words, not at the foot of a stretched card.
        .child(control)
}

/// Redraws the timer once a second while the recording runs.
fn tick(slug: String, redraw: Redraw, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if !recording(&slug) {
                break;
            }
            if cx.update(|w, cx| redraw(w, cx)).is_err() {
                break;
            }
        })
        .detach();
}

fn meetings_card(slug: &str, ms: &[Meeting], redraw: Redraw, flat: bool, cx: &App) -> Div {
    let t = cx.theme().clone();
    let open = open_meeting(slug);
    let mut rows = div().w_full().flex().flex_col();
    for (i, m) in ms.iter().enumerate() {
        let pill = match m.status {
            MeetingStatus::Joining => pill_tag("Joining", None, cx).into_any_element(),
            MeetingStatus::NotesReady => pill_tag("Notes ready", None, cx).into_any_element(),
        };
        let shown = (open == Some(i)).then(|| m.notes.clone()).flatten();
        let (slug, redraw, sel, has) = (slug.to_string(), redraw.clone(), format!("bot-meeting-{i}"), m.notes.is_some());
        let notes_sel = format!("bot-meeting-{i}-notes");
        rows = rows.child(
            divided(i, cx)
                .id(gpui::ElementId::NamedInteger("bot-meeting".into(), i as u64))
                .debug_selector(move || sel)
                .flex()
                .flex_col()
                .gap(u(sp_3))
                .when(has, |d| d.cursor_pointer())
                .on_click(move |_, w, cx| {
                    if has {
                        toggle_meeting(&slug, i);
                        redraw(w, cx);
                    }
                })
                .child(div().w_full().flex().items_center().gap(u(sp_6)).child(two_lines(m.title.clone(), m.at.clone(), cx)).child(pill))
                .children(shown.map(|n| label(n, Role::META, t.text2).whitespace_normal().flex_shrink(1.).w_full().line_height(relative(PARA_LINE)).debug_selector(move || notes_sel))),
        );
    }
    card("bot-card-meetings", flat, cx).child(head("Meetings", Some(meta("Joins and takes notes", cx).into_any_element()), cx)).child(rows)
}

/// The cards' title over the grid, for a page that has room for one.
pub fn title(name: &str) -> String {
    format!("What {name} does")
}

/// The computer frame `slug`'s card draws now, and how many decoded frames all cards hold.
#[cfg(test)]
pub(crate) fn shown_frame(slug: &str) -> Option<Arc<RenderImage>> {
    SCREENS.with_borrow(|m| m.get(slug).and_then(|s| s.shown.as_ref()).and_then(|(_, r)| r.clone()))
}

#[cfg(test)]
pub(crate) fn frames_held() -> usize {
    SCREENS.with_borrow(|m| m.values().filter(|s| s.shown.as_ref().is_some_and(|(_, r)| r.is_some())).count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_reads_minutes_and_seconds() {
        assert_eq!((clock(0), clock(42), clock(65), clock(725)), ("0:00".into(), "0:42".into(), "1:05".into(), "12:05".into()));
    }

    #[test]
    fn a_recording_starts_and_stops_per_pilot() {
        reset();
        start_recording("a", 42);
        assert!(recording("a") && !recording("b"));
        assert!(run_of("a").unwrap().secs() >= 42);
        stop_recording("a");
        assert!(!recording("a"));
    }

    #[test]
    fn the_real_frame_hides_when_idle_and_keeps_the_screen_when_there_is_one() {
        use nova_data::seq_shell::computer::ComputerFrame;
        let when = |ms: i64| format!("t{ms}");
        assert_eq!(from_api(ComputerFrame::default(), when), None, "no run and no screen: no card");
        let live = from_api(ComputerFrame { working: true, png: vec![], at: 0 }, when).unwrap();
        assert!(live.working && live.png.is_none() && live.at.is_empty(), "a live run with no screen yet draws the placeholder");
        let last = from_api(ComputerFrame { working: false, png: b"png".to_vec(), at: 5 }, when).unwrap();
        assert!(!last.working);
        assert_eq!((last.png.as_deref(), last.at.as_ref()), (Some(&b"png"[..]), "t5"));
    }

    #[test]
    fn the_real_morning_maps_each_state_and_keeps_its_threads() {
        use nova_data::sequence_core::pilot_morning::{Morning as M, MorningResult as R};
        let r = |s: &str, id| R { title: format!("t-{s}"), detail: "d".into(), status: s.into(), thread_id: id };
        let m = morning_from_api(M { message: "Morning.".into(), at: 9, results: vec![r("done", Some(1)), r("needs_you", None), r("failed", Some(3)), r("odd", None)] }, |ms| format!("t{ms}"));
        assert_eq!((m.message.as_ref(), m.at.as_ref()), ("Morning.", "t9"));
        let got: Vec<_> = m.results.iter().map(|o| (o.status, o.thread_id)).collect();
        assert_eq!(got, vec![(Status::Done, Some(1)), (Status::NeedsYou, None), (Status::Failed, Some(3)), (Status::Waiting, None)]);
        assert_eq!(morning_from_api(M { message: "x".into(), at: 0, results: vec![] }, |_| "never".into()).at.as_ref(), "");
    }

    #[test]
    fn cards_with_nothing_are_empty() {
        assert!(Cards::default().is_empty());
        assert!(Cards { meetings: Some(vec![]), ..Cards::default() }.is_empty());
        assert!(!Cards { teach: Some(Teach { recording: false, secs: 0 }), ..Cards::default() }.is_empty());
    }

    use super::super::data::{self, ChatSource};
    use super::super::view::ThreadView;
    use super::super::{stage, Moment};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    const FOUR: [&str; 4] = ["bot-card-morning", "bot-card-computer", "bot-card-teach", "bot-card-meetings"];

    fn sample_dm(cx: &mut TestAppContext) -> &mut VisualTestContext {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        stage(Moment::Hero105h);
        let (_, vcx) = cx.add_window_view(|_, cx| {
            let mut m = data::Fixtures.thread("dm:Lead");
            m.items = vec![];
            ThreadView::new(m, cx)
        });
        vcx.run_until_parked();
        vcx
    }

    fn click(cx: &mut VisualTestContext, sel: &'static str) {
        let at = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn")).center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    }

    /// Grok Bot's feature cards: a Pilot's empty DM on the sample draws all four under its prompts, inside the
    /// window (the home scrolls before it pushes anything off).
    #[gpui::test]
    fn an_empty_pilot_dm_draws_the_four_cards(cx: &mut TestAppContext) {
        let cx = sample_dm(cx);
        for sel in FOUR {
            assert!(cx.debug_bounds(sel).is_some(), "{sel} draws on the sample");
        }
        let (title, cards) = (cx.debug_bounds("dm-hero-title").unwrap(), cx.debug_bounds("bot-cards").unwrap());
        assert!(cards.top() > title.bottom(), "the cards sit under the hero: {title:?} {cards:?}");
        let (m, c) = (cx.debug_bounds("bot-card-morning").unwrap(), cx.debug_bounds("bot-card-computer").unwrap());
        assert!((m.top() - c.top()).abs() < gpui::px(1.) && m.right() < c.left(), "two to a row: {m:?} {c:?}");
        assert!(cx.debug_bounds("bot-morning-row-2").is_some(), "three results");
        let f = cx.debug_bounds("bot-computer-frame").unwrap();
        assert!((f32::from(f.size.width) / f32::from(f.size.height) - FRAME_RATIO).abs() < 0.02, "the screen is 16:10: {f:?}");
    }

    /// ui-w24 (a hollow gap between Takes initiative's message and its results, an empty middle in Show how):
    /// a card's content stacks from the top at the card's one gap, the results right under the message and the
    /// button right under its words, whatever the height of the card beside it.
    #[gpui::test]
    fn a_cards_content_stacks_at_one_gap_with_no_hollow_middle(cx: &mut TestAppContext) {
        let cx = sample_dm(cx);
        let gap = |cx: &mut VisualTestContext, a: &'static str, b: &'static str| {
            let (a, b) = (cx.debug_bounds(a).unwrap_or_else(|| panic!("{a} drawn")), cx.debug_bounds(b).unwrap_or_else(|| panic!("{b} drawn")));
            f32::from(b.top() - a.bottom())
        };
        let m = gap(cx, "bot-morning-message", "bot-morning-row-0");
        assert!((m - sp_4).abs() <= 1., "the results sit {m} under the message, not {sp_4}");
        let t = gap(cx, "bot-teach-text", "bot-teach-start");
        assert!((t - sp_4).abs() <= 1., "Show it how sits {t} under its words, not {sp_4}");
    }

    /// "Show it how" turns into the recording chip (red dot, timer, Stop); Stop ends it.
    #[gpui::test]
    fn show_it_how_records_until_stop(cx: &mut TestAppContext) {
        let cx = sample_dm(cx);
        assert!(cx.debug_bounds("bot-teach-chip").is_none(), "not recording at first");
        click(cx, "bot-teach-start");
        assert!(cx.debug_bounds("bot-teach-chip").is_some(), "the recording chip");
        assert!(cx.debug_bounds("bot-teach-start").is_none(), "in place of the button");
        assert!(recording("Lead"), "the recording runs");
        click(cx, "bot-teach-stop");
        assert!(!recording("Lead"), "Stop ends it");
        assert!(cx.debug_bounds("bot-teach-chip").is_none() && cx.debug_bounds("bot-teach-start").is_some(), "the button again");
    }

    /// A meeting with notes opens them under its row, and a second click closes them.
    #[gpui::test]
    fn a_meeting_row_opens_its_notes(cx: &mut TestAppContext) {
        let cx = sample_dm(cx);
        assert!(cx.debug_bounds("bot-meeting-1-notes").is_none());
        click(cx, "bot-meeting-1");
        assert!(cx.debug_bounds("bot-meeting-1-notes").is_some(), "the notes open");
        click(cx, "bot-meeting-1");
        assert!(cx.debug_bounds("bot-meeting-1-notes").is_none(), "and close");
    }

    /// On the person's data no card has an Api yet, so none draws: an empty Pilot DM keeps its plain hero.
    #[gpui::test]
    fn on_real_data_no_card_draws(cx: &mut TestAppContext) {
        use nova_data::sequence_core::teammates::Draft;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("bot-cards-real"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot");
        api.teammate_dm(mate.id.clone(), None).unwrap();
        assert!(cx.update(|cx| cards(&mate.id, cx)).is_empty(), "no card has data");
        let key = format!("dm:{}", mate.id);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| v.model.items.is_empty() && v.model.real.is_some()), "an empty DM on the store");
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("dm-hero-title").is_some(), "the hero draws");
        for sel in FOUR.into_iter().chain(["bot-cards", "dm-home"]) {
            assert!(cx.debug_bounds(sel).is_none(), "{sel} does not draw on real data");
        }
    }
}
