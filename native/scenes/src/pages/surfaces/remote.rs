//! COMPONENTS G "Browser surface" (212) and "Remote desktop surface" (216). The browser tool
//! drives a real browser and sends screenshot frames; a remote screen sends frames too. Both are
//! drawn as images (no webview), with the pilot's target ring over the browser frame. "Take
//! over" hands control to the user.

use gpui::prelude::FluentBuilder;
use gpui::{div, img, px, AnyElement, App, Div, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::Button;
use nova_kit::icons::{icon, mark, Mark};
use nova_kit::typeface::label;
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_5, sp_6};

use super::data::DiskWorkspace;
use super::files::picture;
use super::tokens::glyph;
use super::widgets::{notice, sub_toolbar, TEXT13, TEXT14};
use super::{tokens, update, PaneState};

/// The "is driving" chip beside Take over.
const DRIVING_CHIP_H: f32 = 28.0;
/// The browser toolbar row.
pub(super) const BROWSER_BAR_H: f32 = 44.0;
/// The URL field in the browser toolbar.
pub(super) const URL_FIELD_H: f32 = 29.0;
/// The ring that marks the click target on the remote frame.
const TARGET_RING_H: f32 = 32.0;

/// Frames from the browser tool and the remote screen (fixture images until seq-shell streams
/// them).
fn frames() -> DiskWorkspace {
    DiskWorkspace::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join("frames"))
}

/// A frame image filling the area from its top-left (the frame is 2x, so 706 CSS wide).
fn frame_image(name: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let pic = picture(&frames(), name, nova_kit::frame_cache::Drawer::new(window, cx));
    match pic {
        Some((src, w, h)) => div().size_full().overflow_hidden().child(img(src).w(u(w)).h(u(h))).into_any_element(),
        None => div().size_full().into_any_element(),
    }
}

/// "Lead is driving" or "You are driving", and Take over / Hand back.
fn control(st: &Entity<PaneState>, who: Mark, verb: &str, cx: &App) -> Div {
    let taken = st.read(cx).taken_over;
    let words = if taken { "You are driving".to_string() } else { format!("{} {verb}", who.name()) };
    let st2 = st.clone();
    let face = mark(who, 13., cx.theme()).into_any_element();
    drive_control("remote-take-over", face, words.into(), taken, move |_, w, cx| update(&st2, w, cx, |s| s.taken_over = !s.taken_over), cx)
}

/// A chip saying who is driving and its Take over / Hand back button (`taken`: the person has it): the browser and
/// remote surfaces' control, and the top bar's while an agent uses this computer (`crate::takeover`).
pub(crate) fn drive_control(id: &'static str, face: AnyElement, words: SharedString, taken: bool, on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static, cx: &App) -> Div {
    let t = cx.theme().clone();
    // The chip's words give way in a narrow pane (an ellipsis), its face and Take over never do.
    let chip = div()
        .h(u(DRIVING_CHIP_H))
        .px(u(sp_5))
        .min_w_0()
        .flex_shrink(1.)
        .flex()
        .items_center()
        .rounded(u(nova_kit::units::radius::CHIP))
        .bg(t.fill)
        .child(face)
        .child(label(words, TEXT13, t.text2).ml(u(6.)).min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis());
    let button = Button::secondary(id, if taken { "Hand back" } else { "Take over" }).icon("hand").on_click(on_click);
    div().min_w_0().flex().items_center().gap(u(sp_5)).child(chip).child(div().flex_none().debug_selector(move || id.into()).child(button))
}

/// 212's toolbar: forward and reload, the URL field with a lock, the driving chip, Take over.
fn browser_toolbar(st: &Entity<PaneState>, right_clear: f32, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let tool = |id: &'static str, g: &'static str, _window: &mut Window, _cx: &mut App| Button::icon_only(id, g).icon_size(14.);
    div()
        .flex_none()
        .relative()
        .w_full()
        .h(u(BROWSER_BAR_H))
        .bg(s.pane)
        .border_b(u(1.))
        .border_color(t.hairline)
        .flex()
        .items_center()
        .pl(u(sp_6))
        .pr(u(right_clear))
        .child(tool("browser-forward", "chevron-right", window, cx))
        .child(div().ml(u(10.)).child(tool("browser-reload", glyph::RELOAD, window, cx)))
        .child(
            div()
                .ml(u(10.))
                .flex_1()
                .h(u(URL_FIELD_H))
                .rounded(u(nova_kit::units::radius::INPUT))
                .border(u(0.5))
                .border_color(t.border_input)
                .bg(t.input_bg)
                .flex()
                .items_center()
                .pl(u(sp_6))
                .cursor_text()
                .child(icon("lock", 12., t.text2))
                .child(label("staging.example.com/signup", TEXT14, t.text1).ml(u(8.))),
        )
        .child(div().ml(u(sp_5)).child(control(st, Mark::Lead, "is driving", cx)))
}

/// The pilot's target on the page: a blue ring where it is about to click, and its pointer.
fn target(cx: &App) -> Div {
    let t = cx.theme();
    div()
        .absolute()
        .left(u(1165. - 698.))
        .top(u(146. - 44.))
        .child(div().w(u(72.)).h(u(TARGET_RING_H)).rounded(u(nova_kit::units::radius::PILL)).border(u(2.)).border_color(t.primary))
        .child(div().absolute().left(u(55.)).top(u(15.)).child(icon("pointer", 16., gpui::white())))
}

/// The browser frame under its toolbar; `outside` keeps the toolbar's right end clear of the
/// window's caption buttons.
fn browser(st: &Entity<PaneState>, outside: f32, window: &mut Window, cx: &mut App) -> Div {
    let taken = st.read(cx).taken_over;
    let inner = if outside > 0. { 8. } else { 13. };
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(div().flex_none().w_full().pr(u(outside)).child(browser_toolbar(st, inner, window, cx)))
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .relative()
                .bg(gpui::rgb(0x08090a))
                .child(frame_image("staging-signup.png", window, cx))
                .when(!taken, |d| d.child(target(cx))),
        )
}

/// The browser's settings (Tools > Browser: its switch and which browser), from the panel.
fn browser_settings(button: Button) -> Div {
    let button = button.on_click(|_, w, cx| super::go(nova_shell::Route::SettingsPage(crate::pages::settings::browser::PAGE.into()), w, cx));
    div().flex_none().debug_selector(|| "browser-settings".into()).child(button)
}

/// The browser before the Pilot has browsed, with the way into its settings, and the remote screen on the person's data
/// (its frames do not reach this app yet).
fn idle(st: &Entity<PaneState>, desktop: bool, cx: &App) -> Option<AnyElement> {
    if st.read(cx).sample {
        return None;
    }
    if desktop {
        return Some(nova_kit::controls::empty_state("monitor", "No screen shared", None::<Div>, cx).into_any_element());
    }
    let settings = browser_settings(Button::secondary("browser-settings", "Browser settings").icon("settings"));
    Some(nova_kit::controls::empty_state("globe", "No browser open", Some(settings), cx).into_any_element())
}

/// The Pilot's browser on the person's data: its last step's page (address, title, what it did) and screenshot. The
/// person takes it over by opening the page in their own browser, or ends it with Stop while a browser runs.
fn live(f: &super::real::Frame, st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let url = f.url.clone();
    let open = Button::secondary("browser-open-outside", "Open in browser").icon("external-link").on_click(move |_, _, cx| cx.open_url(&url));
    let st2 = st.clone();
    let stop = Button::secondary("browser-stop", "Stop").icon("x").on_click(move |_, _, cx| super::real::stop_browser(&st2, cx));
    let running = st.read(cx).real.as_ref().is_some_and(|r| r.browser_running);
    let shown = f.url.split_once("://").map_or(f.url.as_str(), |(_, rest)| rest).to_string();
    let doing = match f.action.as_str() {
        "" => String::new(),
        a => format!("Pilot: {a}"),
    };
    let bar = div()
        .flex_none()
        .w_full()
        .h(u(BROWSER_BAR_H))
        .bg(s.pane)
        .border_b(u(1.))
        .border_color(t.hairline)
        .flex()
        .items_center()
        .pl(u(sp_6))
        .pr(u(sp_5))
        .gap(u(sp_5))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .h(u(URL_FIELD_H))
                .rounded(u(nova_kit::units::radius::INPUT))
                .bg(t.fill)
                .flex()
                .items_center()
                .pl(u(sp_6))
                .overflow_hidden()
                .debug_selector(|| "browser-url".into())
                .child(icon(if f.url.starts_with("https://") { "lock" } else { "globe" }, 12., t.text2))
                .child(label(shown, TEXT14, t.text1).ml(u(8.)).truncate()),
        )
        .when(!doing.is_empty(), |d| d.child(label(doing, TEXT13, t.text3)))
        .child(div().debug_selector(|| "browser-open-outside".into()).child(open))
        .when(running, |d| d.child(div().debug_selector(|| "browser-stop".into()).child(stop)))
        .child(browser_settings(Button::icon_only("browser-settings", "settings").icon_size(14.)));
    let body: AnyElement = match &f.image {
        Some(r) => {
            let sz = r.size(0);
            // Screenshots are taken at the device scale; draw them at CSS px, top-left, like the page itself.
            let (w, h) = (sz.width.0 as f32 / 2.0, sz.height.0 as f32 / 2.0);
            div()
                .id("browser-frame")
                .debug_selector(|| "browser-frame".into())
                .size_full()
                .overflow_y_scroll()
                .child(img(gpui::ImageSource::Render(r.clone())).w(u(w)).h(u(h)))
                .into_any_element()
        }
        None => notice(if f.title.is_empty() { "No screenshot of this step".to_string() } else { f.title.clone() }, cx).into_any_element(),
    };
    let page = div().size_full().flex().flex_col().child(bar).child(div().flex_1().min_h(px(0.)).relative().bg(s.well).child(body));
    super::browser_tabs::framed(st, page, window, cx)
}


/// A web page opened inside the Browser tab (a provider artifact link) in the platform web view. It is not the
/// Pilot-driven browser: no screenshots or control, just the page inside Nova.
pub fn url_in_pane(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> AnyElement {
    let Some(url) = st.read(cx).browser_url.clone() else {
        return notice("No web page open", cx).into_any_element();
    };
    let t = cx.theme().clone();
    let s = tokens(cx);
    let shown = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest).to_string();
    let bar = div()
        .flex_none()
        .w_full()
        .h(u(BROWSER_BAR_H))
        .bg(s.pane)
        .border_b(u(1.))
        .border_color(t.hairline)
        .flex()
        .items_center()
        .pl(u(sp_6))
        .pr(u(sp_5))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .h(u(URL_FIELD_H))
                .rounded(u(nova_kit::units::radius::INPUT))
                .bg(t.fill)
                .flex()
                .items_center()
                .pl(u(sp_6))
                .overflow_hidden()
                .debug_selector(|| "browser-url".into())
                .child(icon(if url.starts_with("https://") { "lock" } else { "globe" }, 12., t.text2))
                .child(label(shown, TEXT14, t.text1).ml(u(8.)).truncate()),
        );
    #[cfg(feature = "webview")]
    {
        let key = format!("url:{url}");
        if let Some(slot) = super::web::slot(st, &key, cx) {
            let page = div().size_full().flex().flex_col().child(bar).child(div().flex_1().min_h(px(0.)).child(super::web::area(slot, window, cx)));
            return super::browser_tabs::framed(st, page, window, cx);
        }
        let st2 = st.clone();
        let source = nova_surfaces::webview::Source::Url(url.to_string());
        cx.defer(move |cx| super::web::open(&st2, key, source, cx));
        let page = div().size_full().flex().flex_col().child(bar).child(div().flex_1().min_h(px(0.)).bg(s.well));
        super::browser_tabs::framed(st, page, window, cx)
    }
    #[cfg(not(feature = "webview"))]
    {
        let page = div().size_full().flex().flex_col().child(bar).child(div().flex_1().min_h(px(0.)).child(notice("This build cannot open web pages here.", cx)));
        super::browser_tabs::framed(st, page, window, cx)
    }
}

/// The Browser panel by its open tab: a blank one's address field, the live picture, or the agent's last step.
pub fn browser_in_pane(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> AnyElement {
    let open = st.read(cx).browser_tabs.active().cloned();
    if open.as_ref().is_some_and(|t| t.shows == super::browser_tabs::Shows::Blank) {
        return super::browser_tabs::blank(st, window, cx);
    }
    // A browser streaming to the panel: its live picture.
    if let Some(e) = super::stream::panel(st, window, cx) {
        return e;
    }
    if let Some(f) = open.and_then(|t| t.frame) {
        return live(&f, st, window, cx);
    }
    if let Some(e) = idle(st, false, cx) {
        return e;
    }
    browser(st, 0., window, cx).into_any_element()
}

/// 212: the pane reaches up into the header row (its toolbar is 44 tall and the frame starts under
/// it), keeping clear of the Windows caption buttons.
pub fn browser_beside_dm(_name: &str, st: &Entity<PaneState>, win: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    if let Some(e) = idle(st, false, cx) {
        return e;
    }
    let clear = if win { 3.0 * nova_kit::theme::chrome::CAPTION_W } else { 0. };
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(u(-(nova_kit::units::HEADER_H + 1.)))
        .bottom_0()
        .child(browser(st, clear, window, cx))
        .into_any_element()
}

/// 216: the remote screen with "Shipper is using this screen" and Take over.
pub fn desktop(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> AnyElement {
    if let Some(e) = idle(st, true, cx) {
        return e;
    }
    let right = control(st, Mark::Shipper, "is using this screen", cx).into_any_element();
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(sub_toolbar("monitor", "Mac mini, screen", Some(right), cx))
        .child(div().flex_1().min_h(px(0.)).relative().bg(gpui::rgb(0x3b4766)).child(frame_image("mac-mini.png", window, cx)))
        .into_any_element()
}
