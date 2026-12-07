//! The Browser panel's live picture (the Pilot's side pane holds Pages and the live browser): a stream of
//! frames drawn as one image, replaced as each frame lands, and the person's clicks and keys sent back through a sink.
//! The picture is a staged loop (`motion::stand_in`): the page lays out its box, the panel's whole body as a browser's
//! page fills its window, and each frame redraws the picture alone, never the page. It asks its source for a frame only while it is drawn, once a frame; hidden (another panel,
//! the pane shut, another page) it asks nothing, so the browser behind it can stop sending. A browser's screencast plugs
//! in through [`attach`]; scenes and tests feed [`Fake`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{canvas, div, img, px, AnyElement, App, Bounds, Div, Entity, ImageSource, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ObjectFit, ParentElement, Pixels, RenderImage, SharedString, Size, Styled, StyledImage, Window};
use nova_kit::controls::Button;
use nova_kit::icons::icon;
use nova_kit::typeface::label;
use nova_kit::units::{radius, sp_4, sp_5, sp_6};
use nova_kit::{u, ActiveTheme};

use super::widgets::{notice, TEXT14};
use super::{tokens, PaneState, Tab};

/// Where the frames come from: a browser's screencast, or [`Fake`].
pub trait FrameSource {
    /// The newest frame when one landed since the last ask, else `None` (the picture on screen stays). Asked once each
    /// time the picture draws, and never while it is hidden.
    fn next_frame(&mut self) -> Option<Arc<RenderImage>>;
    /// The panel's viewport in device pixels, told before the first ask at that size and whenever it changes: a browser
    /// lays its page out at that size, so its frames fill the panel. A source that cannot is drawn stretched into it.
    fn viewport(&mut self, _w: u32, _h: u32) {}
}

/// What the person did on the picture (at a point in the frame's own pixels) or on its toolbar.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// A press of the main button.
    Click { x: f32, y: f32 },
    /// A key typed while the picture holds the keyboard (a press on it takes it).
    Key(gpui::Keystroke),
    /// The toolbar's back, forward and reload.
    Back,
    Forward,
    Reload,
}

/// Where the person's input goes.
pub type InputSink = Rc<dyn Fn(Input, &mut App)>;

/// A live picture in a pane: its source, its sink and the frame on screen.
pub struct Stream {
    source: Box<dyn FrameSource>,
    sink: InputSink,
    frame: Option<Arc<RenderImage>>,
    /// The picture's place in the window as last painted: where a press lands in the frame.
    drawn: Rc<Cell<Bounds<Pixels>>>,
    /// The viewport last told to the source, in device pixels.
    viewport: (u32, u32),
}

impl Stream {
    pub fn new(source: impl FrameSource + 'static, sink: impl Fn(Input, &mut App) + 'static) -> Self {
        Self { source: Box::new(source), sink: Rc::new(sink), frame: None, drawn: Default::default(), viewport: (0, 0) }
    }

    /// The frame on screen's size in its own pixels, `None` before the first.
    pub fn frame_size(&self) -> Option<(f32, f32)> {
        self.frame.as_deref().map(natural)
    }
}

/// Shows `stream` in `st`'s Browser panel, in place of the one there.
pub fn attach(st: &Entity<PaneState>, stream: Stream, window: &mut Window, cx: &mut App) {
    let old = st.update(cx, |s, cx| {
        cx.notify();
        s.stream.replace(stream).and_then(|old| old.frame)
    });
    if let Some(old) = old {
        let _ = window.drop_image(old);
    }
    window.refresh();
}

/// A frame's size in its own pixels.
fn natural(f: &RenderImage) -> (f32, f32) {
    let s = f.size(0);
    (s.width.0 as f32, s.height.0 as f32)
}

/// A point in the window, on the picture drawn at `drawn`, in the frame's own pixels; `None` off the picture.
pub fn to_frame(at: gpui::Point<Pixels>, drawn: Bounds<Pixels>, frame: (f32, f32)) -> Option<(f32, f32)> {
    let (w, h) = (f32::from(drawn.size.width), f32::from(drawn.size.height));
    if w <= 0. || h <= 0. || !drawn.contains(&at) {
        return None;
    }
    let (x, y) = (f32::from(at.x - drawn.origin.x), f32::from(at.y - drawn.origin.y));
    Some((x / w * frame.0, y / h * frame.1))
}

/// The Browser panel with a stream attached, `None` without one: 212's toolbar, then the viewport down to the panel's
/// bottom (review of r6: the page stopped two thirds down with bare grey under it), the newest frame drawn in it on
/// every frame, a press and the keys sent to the sink.
pub fn panel(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let (size, sink, drawn) = {
        let stream = st.read(cx).stream.as_ref()?;
        (stream.frame.as_deref().map(natural), stream.sink.clone(), stream.drawn.clone())
    };
    // The picture is the open tab's page; a browser streaming before any tab is its one tab, at the thread's server.
    let server = address(st, cx);
    if st.read(cx).browser_tabs.list.is_empty() {
        let at = server.clone().unwrap_or_default();
        st.update(cx, |s, _| {
            s.browser_tabs.open("", at, super::browser_tabs::Shows::Live, None);
        });
    }
    let shown = st.read(cx).browser_tabs.active().map(|t| t.url.clone()).filter(|u| !u.is_empty());
    let shown = shown.map(|u| SharedString::from(u.split_once("://").map_or(u.as_ref(), |(_, rest)| rest).trim_end_matches('/').to_string()));
    let bar = toolbar(&sink, shown.or(server), cx);
    let s = tokens(cx);
    let focus = st.read(cx).focus.clone().unwrap_or_else(|| cx.focus_handle());
    let host = st.clone();
    let at = drawn.clone();
    let probe = canvas(move |b, _, _| at.set(b), |_, _, _, _| {}).absolute().size_full();
    let picture = div().absolute().top_0().left_0().size_full().debug_selector(|| "browser-stream-picture".into()).child(probe);
    let picture = nova_kit::motion::stand_in(picture, move |size, window, cx| draw(&host, size, window, cx));
    let (press, keys, f2, read) = (sink.clone(), sink, focus.clone(), st.clone());
    let page = div()
        .id("browser-stream")
        .debug_selector(|| "browser-stream".into())
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .relative()
        .overflow_hidden()
        .bg(s.well)
        .flex()
        .justify_center()
        .items_start()
        .track_focus(&focus)
        .when(size.is_none(), |d| d.child(notice("Waiting for the browser", cx).bg(s.well)))
        .child(picture)
        .on_mouse_down(MouseButton::Left, move |e, w, cx| {
            f2.focus(w, cx);
            let frame_px = read.read(cx).stream.as_ref().and_then(Stream::frame_size).unwrap_or_default();
            if let Some((x, y)) = to_frame(e.position, drawn.get(), frame_px) {
                press(Input::Click { x, y }, cx);
            }
        })
        .on_key_down(move |e: &KeyDownEvent, _, cx| keys(Input::Key(e.keystroke.clone()), cx));
    Some(super::browser_tabs::framed(st, div().size_full().flex().flex_col().child(bar).child(page), window, cx))
}

/// Where the browser stands: the server of the thread it opened from (its run card's server row), `None` without one.
fn address(st: &Entity<PaneState>, cx: &mut App) -> Option<SharedString> {
    let key = st.read(cx).panel_key.clone()?;
    let view = crate::chat::thread(&key, cx);
    let run = crate::chat::obs::run(view.read(cx), cx);
    run.servers.into_iter().next().map(|s| s.at)
}

/// 212's toolbar over the page (review of r7: an empty strip read as broken): back, forward and reload, sent to the
/// browser, and its address.
fn toolbar(sink: &InputSink, address: Option<SharedString>, cx: &App) -> Div {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let tool = |id: &'static str, glyph: &'static str, input: Input| {
        let sink = sink.clone();
        div().debug_selector(move || id.into()).child(Button::icon_only(id, glyph).icon_size(14.).on_click(move |_, _, cx| sink(input.clone(), cx)))
    };
    let words = address.map(|at| {
        let sel = format!("browser-stream-url:{at}");
        div().debug_selector(move || sel).ml(u(sp_4)).min_w_0().child(label(at, TEXT14, t.text1).truncate())
    });
    div()
        .flex_none()
        .w_full()
        .h(u(super::remote::BROWSER_BAR_H))
        .bg(s.pane)
        .border_b(u(1.))
        .border_color(t.hairline)
        .flex()
        .items_center()
        .gap(u(sp_5))
        .px(u(sp_6))
        .child(tool("browser-stream-back", "chevron-left", Input::Back))
        .child(tool("browser-stream-forward", "chevron-right", Input::Forward))
        .child(tool("browser-stream-reload", super::tokens::glyph::RELOAD, Input::Reload))
        .child(
            div()
                .debug_selector(|| "browser-stream-url".into())
                .flex_1()
                .min_w_0()
                .h(u(super::remote::URL_FIELD_H))
                .rounded(u(radius::INPUT))
                .border(u(0.5))
                .border_color(t.border_input)
                .bg(t.input_bg)
                .flex()
                .items_center()
                .pl(u(sp_6))
                .pr(u(sp_6))
                .overflow_hidden()
                .cursor_text()
                .child(icon("globe", 12., t.text2))
                .children(words),
        )
}

/// The picture, once a frame: the viewport told to the source when it changed, the source's newest frame (the one it
/// replaces leaves the window's atlas) stretched across it, and the next frame asked for. A frame of another size lays
/// the panel out again.
fn draw(st: &Entity<PaneState>, size: Option<Size<Pixels>>, window: &mut Window, cx: &mut App) -> AnyElement {
    let scale = window.scale_factor();
    let (frame, replaced) = st.update(cx, |s, cx| {
        let Some(stream) = s.stream.as_mut() else { return (None, None) };
        // The viewport: the stand-in's box, else where the picture last painted.
        let room = size.unwrap_or(stream.drawn.get().size);
        let want = ((f32::from(room.width) * scale).round() as u32, (f32::from(room.height) * scale).round() as u32);
        if want.0 > 0 && want.1 > 0 && want != stream.viewport {
            stream.viewport = want;
            stream.source.viewport(want.0, want.1);
        }
        let Some(fresh) = stream.source.next_frame() else { return (stream.frame.clone(), None) };
        if stream.frame.as_deref().map(natural) != Some(natural(&fresh)) {
            cx.notify();
        }
        let replaced = stream.frame.replace(fresh);
        (stream.frame.clone(), replaced)
    });
    if let Some(old) = replaced {
        let _ = window.drop_image(old);
    }
    window.request_animation_frame();
    let Some(frame) = frame else { return div().into_any_element() };
    let image = img(ImageSource::Render(frame)).object_fit(ObjectFit::Fill);
    match size {
        Some(sz) => image.w(sz.width).h(sz.height).into_any_element(),
        None => image.size_full().into_any_element(),
    }
}

/// A stand-in browser for scenes and tests: the sample browser's page, loaded, with a ring where the last press landed;
/// a reload shows its skeleton under a progress line for a moment first. It counts every ask.
pub struct Fake {
    asks: Rc<Cell<usize>>,
    pressed: Rc<RefCell<Vec<Input>>>,
    /// The viewport it lays its page out at, in pixels.
    size: (u32, u32),
    /// The ask the load under way began at; `None` with the page loaded (it opens loaded).
    loading: Option<usize>,
    /// The reloads already seen.
    reloads: usize,
    /// The loaded page at `size`, kept until the viewport changes.
    page: Option<((u32, u32), Vec<u8>)>,
}

/// The fake page's size in pixels before a viewport is told: a 2x frame of a 480 by 300 viewport.
pub const FAKE_W: u32 = 960;
pub const FAKE_H: u32 = 600;

/// A load's length in asks: half a second of frames.
const LOAD_ASKS: usize = 30;

/// A fake's counters: how many times it was asked for a frame, and what reached its sink.
pub type Counters = (Rc<Cell<usize>>, Rc<RefCell<Vec<Input>>>);

impl Fake {
    /// The fake's stream: its frames, its sink keeping what the person did.
    pub fn stream() -> (Stream, Counters) {
        let (asks, pressed) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
        let fake = Self { asks: asks.clone(), pressed: pressed.clone(), size: (FAKE_W, FAKE_H), loading: None, reloads: 0, page: None };
        let into = pressed.clone();
        (Stream::new(fake, move |i, _| into.borrow_mut().push(i)), (asks, pressed))
    }
}

impl FrameSource for Fake {
    fn next_frame(&mut self) -> Option<Arc<RenderImage>> {
        let n = self.asks.get();
        self.asks.set(n + 1);
        let (ring, reloads) = {
            let pressed = self.pressed.borrow();
            let ring = pressed.iter().rev().find_map(|i| match i {
                Input::Click { x, y } => Some((*x, *y)),
                _ => None,
            });
            (ring, pressed.iter().filter(|i| **i == Input::Reload).count())
        };
        if reloads > self.reloads {
            self.reloads = reloads;
            self.loading = Some(n);
        }
        self.loading = self.loading.filter(|from| n - from < LOAD_ASKS);
        let mut px = match self.loading {
            Some(from) => skeleton(n - from, self.size),
            None => {
                if self.page.as_ref().map(|(at, _)| *at) != Some(self.size) {
                    self.page = Some((self.size, demo_page(self.size)));
                }
                self.page.as_ref().map(|(_, px)| px.clone()).unwrap_or_default()
            }
        };
        if let Some(at) = ring {
            draw_ring(&mut px, self.size, at);
        }
        let buf = image::RgbaImage::from_raw(self.size.0, self.size.1, px).expect("w * h * 4 bytes");
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
    }

    fn viewport(&mut self, w: u32, h: u32) {
        self.size = (w.clamp(1, 8192), h.clamp(1, 8192));
    }
}

/// BGRA, as GPUI's RenderImage holds it.
fn bgra(c: [u8; 3]) -> [u8; 4] {
    [c[2], c[1], c[0], 255]
}

/// The progress line's and the ring's blue.
const ACCENT: [u8; 3] = [59, 130, 246];

/// The page loading, `step` asks in, `size` pixels: a progress line along the top over a white page with its heading and
/// lines of text as grey bars and a button.
fn skeleton(step: usize, size: (u32, u32)) -> Vec<u8> {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let (ink, line, button) = (bgra([60, 64, 72]), bgra([214, 217, 222]), bgra([24, 24, 27]));
    let mut px = vec![255u8; w * h * 4];
    let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, c: [u8; 4]| {
        let x0 = x0.min(w);
        let x1 = x1.min(w).max(x0);
        for y in y0.min(h)..y1.min(h) {
            for p in px[(y * w + x0) * 4..(y * w + x1) * 4].as_chunks_mut::<4>().0 {
                *p = c;
            }
        }
    };
    fill(0, 0, (w * (step + 1) / LOAD_ASKS).max(1), 4, bgra(ACCENT));
    fill(64, 56, 520, 92, ink);
    for (i, len) in [760, 700, 735, 540].into_iter().enumerate() {
        fill(64, 128 + i * 36, (64 + len).min(w.saturating_sub(64)), 144 + i * 36, line);
    }
    fill(64, 308, 280, 364, button);
    px
}

/// The loaded page, `size` pixels: the sample browser's signup page (a 2x picture), at its own size or narrower to fit,
/// centred on its own ground to the viewport's bottom.
fn demo_page(size: (u32, u32)) -> Vec<u8> {
    let (w, h) = size;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join("frames").join("staging-signup.png");
    // Read once for the stream, which keeps the page it makes: BGRA, as a frame is.
    let shot = image::open(&path).ok().map(|i| {
        let mut b = i.to_rgba8();
        for p in b.pixels_mut() {
            p.0.swap(0, 2);
        }
        b
    });
    let ground = shot.as_ref().map_or([255; 4], |s| s.get_pixel(0, 0).0);
    let mut px = ground.repeat((w * h) as usize);
    if let Some(shot) = shot {
        let k = (w as f32 / shot.width() as f32).min(1.);
        let (fw, fh) = (((shot.width() as f32 * k).round() as u32).clamp(1, w), ((shot.height() as f32 * k).round() as u32).max(1));
        let fit = image::imageops::resize(&shot, fw, fh, image::imageops::FilterType::Triangle);
        let x0 = ((w - fw) / 2) as usize;
        for (y, row) in fit.as_raw().chunks_exact(fw as usize * 4).take(h as usize).enumerate() {
            let at = (y * w as usize + x0) * 4;
            px[at..at + row.len()].copy_from_slice(row);
        }
    }
    px
}

/// A ring around `at` where the last press landed.
fn draw_ring(px: &mut [u8], size: (u32, u32), (cx, cy): (f32, f32)) {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let (x0, y0) = ((cx - 24.).max(0.) as usize, (cy - 24.).max(0.) as usize);
    for y in y0..((cy + 24.).max(0.) as usize).min(h) {
        for x in x0..((cx + 24.).max(0.) as usize).min(w) {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            if (18. ..22.).contains(&d) {
                px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&bgra(ACCENT));
            }
        }
    }
}

thread_local! {
    /// A scene's fake browser, for the pane its route opens.
    static STAGED: RefCell<Option<(String, Stream)>> = const { RefCell::new(None) };
    /// The last staged fake's counters, for a test.
    static LAST: RefCell<Option<Counters>> = const { RefCell::new(None) };
}

/// A scene: the pane `route` opens shows the Browser panel with a fake stream.
pub fn stage_fake(route: &nova_shell::Route) {
    let (stream, counters) = Fake::stream();
    LAST.with(|l| *l.borrow_mut() = Some(counters));
    STAGED.with(|s| *s.borrow_mut() = Some((format!("{route:?}"), stream)));
}

/// Every other scene: no fake.
pub(super) fn unstage() {
    STAGED.with(|s| *s.borrow_mut() = None);
    super::browser_tabs::unstage();
}

/// A pane made for `route`: the fake staged for it, the pane open on the Browser panel.
pub(super) fn take_staged(route: &str, s: &mut PaneState) {
    let Some(stream) = STAGED.with(|c| {
        let mut c = c.borrow_mut();
        if c.as_ref().is_some_and(|(r, _)| r == route) {
            c.take().map(|(_, st)| st)
        } else {
            None
        }
    }) else {
        return;
    };
    s.stream = Some(stream);
    s.open = true;
    s.tab = Tab::Remote;
    s.remote_desktop = false;
    super::browser_tabs::take_staged(s);
}

/// The last staged fake's counters, for a test.
pub fn staged_counters() -> Option<Counters> {
    LAST.with(|l| l.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_lands_in_frame_pixels() {
        let drawn = Bounds::new(gpui::point(gpui::px(100.), gpui::px(50.)), gpui::size(gpui::px(480.), gpui::px(300.)));
        assert_eq!(to_frame(gpui::point(gpui::px(220.), gpui::px(200.)), drawn, (960., 600.)), Some((240., 300.)));
        assert_eq!(to_frame(gpui::point(gpui::px(90.), gpui::px(200.)), drawn, (960., 600.)), None, "off the picture");
    }

    #[test]
    fn the_fake_counts_each_ask_and_draws_a_new_frame() {
        let (mut stream, (asks, _)) = Fake::stream();
        let (a, b) = (stream.source.next_frame().expect("a frame"), stream.source.next_frame().expect("another"));
        assert_eq!(asks.get(), 2);
        assert_ne!(a.id, b.id, "each ask is a new frame");
        assert_eq!(natural(&a), (FAKE_W as f32, FAKE_H as f32));
        stream.source.viewport(400, 900);
        let c = stream.source.next_frame().expect("a frame at the viewport");
        assert_eq!(natural(&c), (400., 900.), "told a viewport, it lays its page out at that size");
    }

    /// The large text sweep at the smallest window: a panel narrower than the page's margins still gets its page.
    #[test]
    fn a_viewport_narrower_than_the_pages_margins_still_draws() {
        let (mut stream, _) = Fake::stream();
        for (w, h) in [(100, 40), (30, 300), (1, 1)] {
            stream.source.viewport(w, h);
            let f = stream.source.next_frame().expect("a frame");
            assert_eq!(natural(&f), (w as f32, h as f32));
        }
    }

    /// Review of r7: the page was grey skeleton bars for good, which read as broken. The fake opens on its loaded page;
    /// a reload shows the skeleton under a progress line along the top while it loads, then the page again.
    #[test]
    fn the_fake_opens_loaded_and_a_reload_runs_a_progress_line_to_the_page() {
        let (mut stream, (_, pressed)) = Fake::stream();
        stream.source.viewport(800, 600);
        let at = |f: &RenderImage, x: usize, y: usize| {
            let i = (y * 800 + x) * 4;
            f.as_bytes(0).expect("a frame's pixels")[i..i + 3].to_vec()
        };
        let white = vec![255u8; 3];
        let page = stream.source.next_frame().expect("a frame");
        assert_ne!(at(&page, 0, 300), white, "it opens loaded: the page's own ground, not a skeleton on white");
        pressed.borrow_mut().push(Input::Reload);
        let loading = stream.source.next_frame().expect("a frame");
        assert_eq!(at(&loading, 0, 300), white, "a reload loads: the skeleton");
        assert!(at(&loading, 0, 0) != white && at(&loading, 0, 0) != at(&page, 0, 0), "under a progress line along the top");
        assert_eq!(at(&loading, 0, 12), white, "a line, not a bar");
        let back = (0..600).find(|_| stream.source.next_frame().is_some_and(|f| at(&f, 0, 300) == at(&page, 0, 300)));
        assert!(back.is_some(), "then the page again");
    }
}
