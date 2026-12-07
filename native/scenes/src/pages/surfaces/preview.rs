//! COMPONENTS G "Preview frames" (202 desktop, 204 mobile): the sample site's signup page before
//! and after the thread's change, side by side; and "Generated tool card" (214). The page is drawn
//! from fixtures until the preview is a live page.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, relative, AnyElement, App, AppContext, Div, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{Button, Segmented};
use nova_kit::icons::icon;
use nova_kit::typeface::label;
use nova_kit::units::{sp_2, sp_3, sp_4, sp_5, sp_6};
use nova_kit::{u, ActiveTheme, Theme};

use super::data::thousands;
use super::real::Page;
use super::tokens::glyph;
use super::widgets::{at, crow, hover_box, role, sub_toolbar, TEXT12, TEXT13, TEXT14};
use super::{tokens, update, PaneState, PreviewOf};

/// The Desktop/Mobile device bar.
const DEVICE_BAR_H: f32 = 30.0;
/// The URL bar row.
const URL_BAR_H: f32 = 46.0;
/// The URL field.
const URL_FIELD_H: f32 = 30.0;
/// A pricing tier card in the preview mock.
const TIER_CARD_H: f32 = 126.0;
/// The tier card's action bar.
const TIER_CTA_H: f32 = 30.0;
/// The tier card's tag.
const TIER_TAG_H: f32 = 14.0;
/// The title bar of the browser frame mock.
const FRAME_BAR_H: f32 = 28.0;
/// The slider row of the browser frame mock.
const FRAME_SLIDER_H: f32 = 16.0;
/// The slider track of the browser frame mock.
const FRAME_TRACK_H: f32 = 2.0;
/// The browser frames before and after.
const BROWSERS_H: f32 = 470.0;
/// The phone mock header.
const PHONE_HEAD_H: f32 = 52.6;
/// The phone mock status bar.
const PHONE_BAR_H: f32 = 22.0;
/// The phone mock.
const PHONE_H: f32 = 500.0;
/// The phones before and after.
const PHONES_H: f32 = 530.0;
/// A field of the generated tool.
const TOOL_FIELD_H: f32 = 34.0;
/// The tool's billing toggle hit area.
const TOOL_BILLING_H: f32 = 34.0;
/// The tool's lift slider.
const TOOL_SLIDER_H: f32 = 16.0;
/// The lift slider track.
const TOOL_TRACK_H: f32 = 3.0;
/// The tool card.
const TOOL_CARD_H: f32 = 240.0;
/// A result row of the tool.
const TOOL_ROW_H: f32 = 46.0;
/// The lift percentage label.
const TOOL_LIFT_H: f32 = 20.0;
/// The rule above the totals.
const TOOL_RULE_H: f32 = 1.0;
/// The signups total.
const TOOL_TOTAL_H: f32 = 44.0;

/// The signup page's three options: name, when, how.
const TIERS: [(&str, &str, &str); 3] = [
    ("Updates", "Weekly", "by email"),
    ("Early access", "Nov 20", "invite"),
    ("Beta", "Spring", "waitlist"),
];

/// What the sample's preview says when its local app is not answering (the commonest way a preview breaks: the dev
/// server stopped, or the build failed before it could serve).
pub const DOWN: &str = "The page would not load.";

thread_local! {
    /// The sample's preview staged as down (scene 202d).
    static STAGED_DOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// The sample thread's Page staged in the preview (scene 218).
    static STAGED_PAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Only the sample Page's media half, from its "From the build" heading (scene 219).
    static STAGED_MEDIA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The sample Page with its drawing board open (scene 220).
    static STAGED_PEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Stage the sample's Page in the preview, or the sample site again.
pub fn stage_page(on: bool, media: bool) {
    STAGED_PAGE.with(|c| c.set(on));
    STAGED_MEDIA.with(|c| c.set(media));
}

/// Stage the person drawing on the sample Page (scene 220): a sketch half done on the board.
pub fn stage_pen(on: bool) {
    STAGED_PEN.with(|c| c.set(on));
}

/// The half-done sketch scene 220 shows: an arrow into a box.
fn sample_pen() -> Vec<Vec<(f32, f32)>> {
    let wave: Vec<(f32, f32)> = (0..=40)
        .map(|i| (60. + i as f32 * 8., 160. + (i as f32 / 4.).sin() * 30.))
        .collect();
    vec![
        wave,
        vec![
            (400., 120.),
            (560., 120.),
            (560., 220.),
            (400., 220.),
            (400., 120.),
        ],
        vec![(560., 170.), (640., 170.)],
        vec![(625., 158.), (640., 170.), (625., 182.)],
    ]
}

/// Where a Page in this pane finds its files: the thread's folder.
fn doc_ctx(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> super::doc::Ctx {
    super::doc::Ctx {
        folder: st.read(cx).real.as_ref().and_then(|r| r.folder.clone()),
        st: Some(st.clone()),
        chat: None,
        drawer: Some(nova_kit::frame_cache::Drawer::new(window, cx)),
    }
}

/// Where the sample Page's media sit: beside its fixture.
fn sample_folder() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("pages")
}

/// The sample's Page (scene 218): a launch report with one block of most kinds.
pub fn sample_page() -> nova_data::serde_json::Value {
    crate::json_from_str(include_str!("../../../fixtures/pages/launch-report.json"))
        .expect("the sample page parses")
}

/// Stage the sample's preview as down, or back up.
pub fn stage_down(on: bool) {
    STAGED_DOWN.with(|c| c.set(on));
}

/// The page is the app's own (a light product page in both themes, SCREENS dark notes).
fn page_theme() -> Theme {
    Theme::light()
}

pub fn web(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> AnyElement {
    if !st.read(cx).sample {
        return real(st, window, cx);
    }
    if STAGED_PAGE.with(|c| c.get()) {
        let mut page = sample_page();
        if STAGED_MEDIA.with(|c| c.get()) {
            if let Some(blocks) = page["blocks"].as_array_mut() {
                let from = blocks
                    .iter()
                    .position(|b| b["data"]["text"] == "From the build")
                    .unwrap_or(0);
                blocks.drain(..from);
            }
        }
        if STAGED_PEN.with(|c| c.take()) {
            st.update(cx, |s, _| s.pen = Some(sample_pen()));
        }
        let title = page["title"].as_str().unwrap_or_default().to_string();
        let doc = super::doc::view(
            "sample",
            &page,
            &super::doc::Ctx {
                folder: Some(sample_folder()),
                st: Some(st.clone()),
                chat: None,
                drawer: Some(nova_kit::frame_cache::Drawer::new(window, cx)),
            },
            cx,
        );
        return div()
            .size_full()
            .flex()
            .flex_col()
            .child(sub_toolbar("layout", title, Some(pen_tools(st, cx)), cx))
            .child(div().flex_1().min_h(px(0.)).child(doc))
            .into_any_element();
    }
    let mobile = st.read(cx).preview == PreviewOf::Mobile;
    let s = tokens(cx);
    let st2 = st.clone();
    let seg = Segmented::view("preview-device", ["Desktop", "Mobile"], mobile as usize)
        .icons(&["laptop", glyph::PHONE])
        .on_change(move |i, w, cx| {
            update(&st2, w, cx, |s| {
                s.preview = if i == 1 {
                    PreviewOf::Mobile
                } else {
                    PreviewOf::Desktop
                }
            })
        });
    let toolbar: AnyElement = if mobile {
        let t = cx.theme().clone();
        let device = div()
            .h(u(DEVICE_BAR_H))
            .pl(u(sp_6))
            .pr(u(sp_5))
            .flex()
            .items_center()
            .rounded(u(nova_kit::units::radius::BUTTON))
            .border(u(0.5))
            .border_color(t.border_control)
            .cursor_pointer()
            .child(label("iPhone 17", TEXT13, t.text1))
            .child(
                nova_kit::centered(8., 8.)
                    .ml(u(8.))
                    .child(icon("chevron-down", 12., t.text1)),
            );
        sub_toolbar(
            glyph::PHONE,
            "localhost:3000/signup",
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(u(sp_5))
                    .child(seg)
                    .child(device)
                    .into_any_element(),
            ),
            cx,
        )
        .into_any_element()
    } else {
        url_bar(st, seg.into_any_element(), window, cx)
    };
    let stage: AnyElement = if mobile { phones(cx) } else { browsers(cx) };
    let stage: AnyElement = match STAGED_DOWN.with(|c| c.get()) {
        true => failed(
            DOWN.to_string(),
            Some(Box::new(|w, _| {
                stage_down(false);
                w.refresh();
            })),
            cx,
        ),
        false => stage,
    };
    #[cfg(feature = "webview")]
    let stage: AnyElement = match super::web::slot(st, "preview", cx) {
        Some(slot) => super::web::area(slot, window, cx).into_any_element(),
        None => stage,
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(toolbar)
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .relative()
                .bg(s.well)
                .child(stage),
        )
        .into_any_element()
}

/// The person's preview: the local app a turn announced, else the thread's newest page, in the lazy webview. A page
/// that cannot open says why in one plain line (T87: the pane stayed black).
fn real(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> AnyElement {
    let s = tokens(cx);
    let Some(page) = st.read(cx).real.as_ref().and_then(|r| r.page.clone()) else {
        // Nothing to preview: nothing (it said "No preview yet").
        return div().size_full().into_any_element();
    };
    let name = match &page {
        Page::App(url) => url
            .split_once("://")
            .map_or(url.as_str(), |(_, rest)| rest)
            .to_string(),
        Page::Html(title, _) | Page::Doc(title, _) | Page::Failed(title, _) => title.to_string(),
    };
    // The person's app: the address they typed over the announced one, until a turn announces another.
    let page = match (&page, &st.read(cx).typed_url) {
        (Page::App(base), Some((over, typed))) if base == over => Page::App(typed.clone()),
        _ => page,
    };
    let app = matches!(page, Page::App(_));
    let mobile = app && st.read(cx).preview == PreviewOf::Mobile;
    let tools = real_tools(st, &page, cx);
    let stage: AnyElement = match (failure_line(&page), &page) {
        (Some(line), _) => failed(line, None, cx),
        // A Page is drawn natively, with no web view.
        (None, Page::Doc(title, v)) => {
            let ctx = doc_ctx(st, window, cx);
            super::doc::view(title, v, &ctx, cx)
        }
        // The web view is a native child that takes every press over it: it stands clear of the divider's grab strip
        // (the page was hard to move). `preview-web` is its place, the same whether the
        // view opened or said why it could not (a test window hosts none).
        (None, _) => div()
            .size_full()
            .pl(u(crate::chat::side::WEB_CLEAR))
            .child(div().debug_selector(|| "preview-web".into()).size_full().child(live(st, page.clone(), window, cx)))
            .into_any_element(),
    };
    // Mobile: the page at a phone's width, centred on the well.
    let stage: AnyElement = match mobile {
        true => div()
            .size_full()
            .flex()
            .justify_center()
            .child(div().debug_selector(|| "preview-mobile-frame".into()).w(u(MOBILE_W)).h_full().child(stage))
            .into_any_element(),
        false => stage,
    };
    let bar: AnyElement = match &page {
        Page::App(url) => live_url_bar(st, url, mobile, tools, window, cx),
        _ => sub_toolbar(glyph::EYE, name, Some(tools), cx).into_any_element(),
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(bar)
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .relative()
                .bg(s.well)
                .child(stage),
        )
        .into_any_element()
}

/// The live preview's phone width (Mobile).
const MOBILE_W: f32 = 390.0;

/// What the person typed in the URL bar, as an address the preview can open: a bare port is the local app on it, a host
/// without a scheme gets http. `None` for an empty field or one with spaces in it.
pub fn typed_address(typed: &str) -> Option<String> {
    let s = typed.trim();
    if s.is_empty() || s.contains(char::is_whitespace) {
        return None;
    }
    if s.chars().all(|c| c.is_ascii_digit()) {
        return Some(format!("http://localhost:{s}/"));
    }
    if let Some(rest) = s.strip_prefix(':') {
        return rest.chars().all(|c| c.is_ascii_digit()).then(|| format!("http://localhost:{rest}/"));
    }
    if s.contains("://") {
        return Some(s.to_string());
    }
    Some(format!("http://{s}"))
}

/// The URL bar takes the person's address and opens it in the live preview, over the app a turn announced.
pub fn go_to(st: &Entity<PaneState>, typed: &str, cx: &mut App) -> bool {
    let Some(address) = typed_address(typed) else { return false };
    let Some(Page::App(base)) = st.read(cx).real.as_ref().and_then(|r| r.page.clone()) else { return false };
    st.update(cx, |s, cx| {
        s.typed_url = (address != base).then_some((base, address));
        cx.notify();
    });
    true
}

/// The live preview's bar (Round 2b): reload, the address as an editable field, Desktop/Mobile, then the page tools.
fn live_url_bar(st: &Entity<PaneState>, url: &str, mobile: bool, tools: AnyElement, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let shown = url.split_once("://").map_or(url, |(_, rest)| rest).to_string();
    let field = match st.read(cx).url_field.clone() {
        Some(f) => f,
        None => {
            let f = cx.new(|cx| nova_kit::controls::TextField::new("localhost:3000", nova_kit::typeface::Role::BODY, cx).with_text(shown.clone()));
            let on = st.clone();
            f.update(cx, |f, _| f.on_submit(move |text, w, cx| {
                if go_to(&on, text, cx) {
                    w.refresh();
                }
            }));
            st.update(cx, |s, _| s.url_field = Some(f.clone()));
            f
        }
    };
    // The field follows the page unless the person is typing in it.
    if !field.read(cx).is_focused(window) && field.read(cx).text() != shown {
        field.update(cx, |f, cx| f.set_text(shown.clone(), cx));
    }
    let st2 = st.clone();
    let seg = Segmented::view("preview-device", ["Desktop", "Mobile"], mobile as usize)
        .icons(&["laptop", glyph::PHONE])
        .on_change(move |i, w, cx| update(&st2, w, cx, |s| s.preview = if i == 1 { PreviewOf::Mobile } else { PreviewOf::Desktop }));
    div()
        .flex_none()
        .w_full()
        .h(u(URL_BAR_H))
        .bg(s.pane)
        .border_b(u(1.))
        .border_color(t.hairline)
        .flex()
        .items_center()
        .gap(u(sp_3))
        .pl(u(sp_6))
        .pr(u(sp_5))
        .child(
            div()
                .debug_selector(|| "preview-url-field".into())
                .flex_1()
                .min_w_0()
                .h(u(URL_FIELD_H))
                .px(u(sp_5))
                .rounded(u(nova_kit::units::radius::INPUT))
                .bg(t.fill)
                .flex()
                .items_center()
                .cursor_text()
                .child(field),
        )
        .child(div().flex_none().child(seg))
        .child(div().flex_none().child(tools))
        .into_any_element()
}

/// Where "Open outside" sends the person's preview: the local app's address to the browser, a page to a file the
/// browser opens. `None` for a page that did not open.
#[derive(Clone, Debug, PartialEq)]
pub enum Outside {
    Url(String),
    Page { title: String, html: String },
}

pub fn outside(page: &Page) -> Option<Outside> {
    match page {
        Page::App(url) => Some(Outside::Url(url.clone())),
        Page::Html(title, html) => Some(Outside::Page {
            title: title.to_string(),
            html: html.clone(),
        }),
        Page::Doc(..) | Page::Failed(..) => None,
    }
}

/// The file on disk of the page titled `title`, when the run wrote it into the folder.
fn on_disk(st: &Entity<PaneState>, title: &str, cx: &App) -> Option<std::path::PathBuf> {
    let r = st.read(cx).real.as_ref()?;
    r.outputs
        .here
        .iter()
        .filter(|o| o.title == title && (o.kind == "html" || o.path.ends_with(".html") || o.path.ends_with(".htm")))
        .map(|o| std::path::PathBuf::from(&o.path))
        .find(|p| p.is_absolute() && p.exists())
}

/// Reload (drops the webview; the next draw opens the same page afresh) and Open outside.
/// The person's strokes become a drawing block at the end of the Page, saved as its next version; the preview
/// shows that version at once. Nothing drawn: the board just closes.
fn save_drawing(st: &Entity<PaneState>, cx: &mut App) {
    let s = st.read(cx);
    let strokes = s.pen.clone().unwrap_or_default();
    let board = s.pen_board.get().size;
    let Some((api, thread, Page::Doc(title, v))) = s
        .real
        .as_ref()
        .and_then(|r| Some((r.api.clone(), r.thread_id, r.page.clone()?)))
    else {
        return;
    };
    if strokes.iter().all(Vec::is_empty) {
        st.update(cx, |s, cx| {
            s.pen = None;
            cx.notify();
        });
        return;
    }
    let mut page = (*v).clone();
    if let Some(blocks) = page["blocks"].as_array_mut() {
        blocks.push(super::doc::drawn_block(&strokes, board));
    }
    let key = page["key"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| nova_data::sequence_core::artifacts::slug(&title));
    let saved = nova_data::sequence_core::artifacts::check_page(&page).and_then(|_| {
        api.store
            .lock()
            .map_err(|e| e.to_string())?
            .add_artifact(thread, &key, &title, "", "page", "page", &page.to_string())
            .map_err(|e| e.to_string())
    });
    match saved {
        Ok(_) => st.update(cx, |s, cx| {
            s.pen = None;
            if let Some(r) = s.real.as_mut() {
                r.page = Some(Page::Doc(title, std::sync::Arc::new(page)));
            }
            cx.notify();
        }),
        Err(e) => nova_kit::overlays::toast(
            nova_kit::overlays::Toast::error(format!("Could not save the drawing: {e}")),
            cx,
        ),
    }
}

fn real_tools(st: &Entity<PaneState>, page: &Page, cx: &App) -> AnyElement {
    let reload = {
        let st = st.clone();
        Button::icon_only("preview-reload", glyph::RELOAD)
            .icon_size(14.)
            .on_click(move |_, w, cx| {
                #[cfg(feature = "webview")]
                super::web::reopen(&st, "preview", cx);
                let _ = (&st, &cx);
                w.refresh();
            })
    };
    let thread = st.clone();
    let out = outside(page).map(|o| {
        Button::secondary("preview-external", "Open in browser")
            .icon("external-link")
            .size(nova_kit::controls::PillSize::Small)
            .on_click(move |_, _, cx| match &o {
                Outside::Url(u) => cx.open_url(u),
                Outside::Page { title, html } => {
                    // A page the run left on disk opens as itself, so its own styles and images load beside it.
                    if let Some(file) = on_disk(&thread, title, cx) {
                        return cx.open_with_system(&file);
                    }
                    let id = thread.read(cx).real.as_ref().map_or(0, |r| r.thread_id);
                    let key = nova_data::sequence_core::artifacts::slug(title);
                    match crate::chat::products::artifact_file(id, &key, "html", html, cx) {
                        Ok(p) => cx.open_with_system(&p),
                        Err(e) => nova_kit::overlays::toast(
                            nova_kit::overlays::Toast::error(e.to_string()),
                            cx,
                        ),
                    }
                }
            })
    });
    let pen = matches!(page, Page::Doc(..)).then(|| pen_tools(st, cx));
    let send = send_tool(st, page, cx);
    div()
        .flex()
        .items_center()
        .gap(u(sp_3))
        .children(pen)
        .children(send)
        .child(
            div()
                .debug_selector(|| "preview-reload".into())
                .child(reload),
        )
        .children(out.map(|b| div().debug_selector(|| "preview-external".into()).child(b)))
        .into_any_element()
}

/// Send to (pages-share-plan slice 4): a Page goes to a Pilot's DM or a group chat as a copy; hidden while drawing.
fn send_tool(st: &Entity<PaneState>, page: &Page, cx: &App) -> Option<AnyElement> {
    let Page::Doc(title, v) = page else {
        return None;
    };
    let s = st.read(cx);
    if s.pen.is_some() {
        return None;
    }
    let from = s.real.as_ref()?.thread_id;
    let key = v["key"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| nova_data::sequence_core::artifacts::slug(title));
    let what = crate::chat::send_to::Payload::Artifact { from, key };
    let slot = nova_kit::overlays::AnchorSlot::new();
    let at = slot.clone();
    Some(
        div()
            .id("preview-send-tip")
            .relative()
            .debug_selector(|| "preview-send".into())
            .tooltip(nova_kit::overlays::Tooltip::text(
                crate::chat::send_to::LABEL,
            ))
            .child(
                Button::icon_only("preview-send", "share")
                    .icon_size(14.)
                    .on_click(move |_, w, cx| {
                        let Some(rect) = at.rect(cx) else { return };
                        crate::chat::send_to::open(what.clone(), Some(from), rect, w, cx);
                    }),
            )
            .child(slot.probe())
            .into_any_element(),
    )
}

/// A Page's pen: Draw opens the board; while drawing, Save keeps it as a new version and X drops it.
fn pen_tools(st: &Entity<PaneState>, cx: &App) -> AnyElement {
    let drawing = st.read(cx).pen.is_some();
    {
        if drawing {
            let (save, drop) = (st.clone(), st.clone());
            div()
                .flex()
                .items_center()
                .gap(u(sp_2))
                .child(
                    div().debug_selector(|| "preview-pen-save".into()).child(
                        Button::frequent(
                            "preview-pen-save",
                            "Save",
                            nova_kit::controls::ButtonKind::Secondary,
                        )
                        .icon("check")
                        .on_click(move |_, _, cx| save_drawing(&save, cx)),
                    ),
                )
                .child(
                    div().debug_selector(|| "preview-pen-drop".into()).child(
                        Button::icon_only("preview-pen-drop", "x")
                            .icon_size(14.)
                            .on_click(move |_, _, cx| {
                                drop.update(cx, |s, cx| {
                                    s.pen = None;
                                    cx.notify();
                                })
                            }),
                    ),
                )
                .into_any_element()
        } else {
            let open = st.clone();
            div()
                .debug_selector(|| "preview-draw".into())
                .child(
                    Button::icon_only("preview-draw", "pencil")
                        .icon_size(14.)
                        .on_click(move |_, _, cx| {
                            open.update(cx, |s, cx| {
                                s.pen = Some(Vec::new());
                                cx.notify();
                            })
                        }),
                )
                .into_any_element()
        }
    }
}

/// The one plain line for a page that cannot open, `None` for one that can.
pub fn failure_line(page: &Page) -> Option<String> {
    match page {
        Page::Failed(_, why) => Some(format!("Could not open the preview: {why}")),
        _ => None,
    }
}

type Retry = Box<dyn Fn(&mut Window, &mut App)>;

/// A preview that did not open: why, in one plain line, and Try again when asking again can help (a local app that
/// was not answering). A page with nothing to show has no button: asking again would say the same.
fn failed(line: String, retry: Option<Retry>, cx: &App) -> AnyElement {
    let again = retry.map(|go| {
        div().debug_selector(|| "preview-retry".into()).child(
            Button::secondary("preview-retry", "Try again").on_click(move |_, w, cx| go(w, cx)),
        )
    });
    nova_kit::controls::empty_state(glyph::EYE, line, again, cx)
        .debug_selector(|| "preview-failed".into())
        .into_any_element()
}

/// The page's title and its text without markup (scripts and styles left out), for the stub drawn without a webview.
#[cfg(any(test, not(feature = "webview")))]
pub fn stub_text(page: &Page) -> (String, String) {
    let (title, html) = match page {
        Page::Html(t, h) => (t.to_string(), h.as_str()),
        Page::Failed(t, _) | Page::Doc(t, _) => (t.to_string(), ""),
        Page::App(u) => (u.clone(), ""),
    };
    let (mut text, mut rest) = (String::new(), html);
    while let Some(i) = rest.find('<') {
        text.push_str(&rest[..i]);
        text.push(' ');
        rest = &rest[i..];
        let skip = ["<script", "<style"].iter().find(|t| {
            rest.get(..t.len())
                .is_some_and(|h| h.eq_ignore_ascii_case(t))
        });
        let end = match skip {
            Some(t) => rest
                .to_ascii_lowercase()
                .find(&format!("</{}", &t[1..]))
                .unwrap_or(rest.len()),
            None => 0,
        };
        rest = rest[end..].find('>').map_or("", |j| &rest[end + j + 1..]);
    }
    text.push_str(rest);
    (title, text.split_whitespace().collect::<Vec<_>>().join(" "))
}

#[cfg(feature = "webview")]
fn live(st: &Entity<PaneState>, page: Page, window: &mut Window, cx: &mut App) -> AnyElement {
    use nova_surfaces::webview::Source;
    let source = match page {
        // An artifact's page wears Nova's tokens under its own design (a plain page reads as the app).
        Page::Html(_, html) => Source::Html(super::nova_css::with_tokens(&html, cx.theme())),
        Page::App(url) => Source::Url(url),
        Page::Failed(_, why) => {
            return failed(format!("Could not open the preview: {why}"), None, cx)
        }
        Page::Doc(title, v) => {
            let ctx = doc_ctx(st, window, cx);
            return super::doc::view(&title, &v, &ctx, cx);
        }
    };
    match super::web::slot(st, "preview", cx) {
        Some(slot) if slot.borrow().source == source => {
            let error = slot.borrow().error.clone();
            match error {
                Some(e) => {
                    // Asking again drops the webview; the next draw opens the same address afresh.
                    let st = st.clone();
                    failed(
                        format!("Could not open the preview: {e}"),
                        Some(Box::new(move |w, cx| {
                            super::web::reopen(&st, "preview", cx);
                            w.refresh();
                        })),
                        cx,
                    )
                }
                None => div()
                    .debug_selector(|| "preview-page".into())
                    .size_full()
                    .child(super::web::area(slot, window, cx))
                    .into_any_element(),
            }
        }
        _ => {
            let st = st.clone();
            cx.defer(move |cx| super::web::open(&st, "preview".into(), source, cx));
            div().size_full().into_any_element()
        }
    }
}

/// Without the webview (tests, a build without it): the page's title and text on the light page.
#[cfg(not(feature = "webview"))]
fn live(_st: &Entity<PaneState>, page: Page, _window: &mut Window, _cx: &mut App) -> AnyElement {
    let t = page_theme();
    let (title, text) = stub_text(&page);
    div()
        .debug_selector(|| "preview-page".into())
        .size_full()
        .bg(t.bg)
        .p(u(nova_kit::units::sp_12))
        .flex()
        .flex_col()
        .gap(u(10.))
        .child(label(title, nova_kit::typeface::Role::PAGE_TITLE, t.text1).whitespace_normal())
        .child(label(text, TEXT14, t.text2).whitespace_normal())
        .into_any_element()
}

/// 202: back and reload, the URL field (host text-3, path text-1), Desktop/Mobile, open outside.
fn url_bar(
    st: &Entity<PaneState>,
    seg: AnyElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let tool = |id: &'static str, g: &'static str, _window: &mut Window, _cx: &mut App| {
        Button::icon_only(id, g).icon_size(14.)
    };
    div()
        .flex_none()
        .relative()
        .w_full()
        .h(u(URL_BAR_H))
        .bg(s.pane)
        .border_b(u(1.))
        .border_color(t.hairline)
        .flex()
        .items_center()
        .pl(u(sp_6))
        .pr(u(sp_5))
        .child(tool("url-forward", "chevron-right", window, cx))
        .child(
            div()
                .ml(u(sp_3))
                .child(tool("url-reload", glyph::RELOAD, window, cx).on_click({
                    // Reload shows the live page in the lazy webview (feature `webview`).
                    let st = st.clone();
                    move |_, _, cx| {
                        #[cfg(feature = "webview")]
                        super::web::open(
                            &st,
                            "preview".into(),
                            nova_surfaces::webview::Source::Url(
                                "http://localhost:3000/signup".into(),
                            ),
                            cx,
                        );
                        let _ = (&st, &cx);
                    }
                })),
        )
        .child(
            div()
                .ml(u(10.))
                .flex_1()
                .h(u(URL_FIELD_H))
                .rounded(u(nova_kit::units::radius::INPUT))
                .bg(t.fill)
                .flex()
                .items_center()
                .justify_center()
                .cursor_text()
                .child(label("localhost:3000/", TEXT14, t.text3))
                .child(label("signup", TEXT14, t.text1).ml(u(4.))),
        )
        .child(div().ml(u(sp_3)).child(seg))
        .child(
            div()
                .ml(u(10.))
                .child(tool("url-external", "external-link", window, cx)),
        )
        .into_any_element()
}

/// A tier card in a desktop frame: 91 wide, 126 tall.
fn tier(name: &str, price: &str, unit: &str, highlight: bool, t: &Theme) -> Div {
    div()
        .relative()
        .w(u(91.))
        .h(u(TIER_CARD_H))
        .rounded(u(nova_kit::units::radius::CARD))
        .border(u(if highlight { 2. } else { 0.5 }))
        .border_color(if highlight { t.primary } else { t.border_card })
        .bg(t.bg)
        .child(crow(14., 18., 16.).child(label(name.to_string(), TEXT13, t.text2)))
        .child(crow(14., 41., 26.).child(label(
            price.to_string(),
            role(22., FontWeight::BOLD, false),
            t.text1,
        )))
        .child(crow(14., 64., 16.).child(label(unit.to_string(), TEXT12, t.text3)))
        .child(
            at(10., 86.)
                .w(u(71.))
                .h(u(TIER_CTA_H))
                .rounded(u(nova_kit::units::radius::BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .when(highlight, |d| d.bg(t.text1))
                .when(!highlight, |d| {
                    d.border(u(0.5)).border_color(t.border_secondary)
                })
                .child(label(
                    "Join",
                    TEXT13,
                    if highlight { t.bg } else { t.text1 },
                )),
        )
        .when(highlight, |d| {
            d.child(
                at(-2., -9.)
                    .h(u(TIER_TAG_H))
                    .px(u(sp_2))
                    .bg(t.primary)
                    .flex()
                    .items_center()
                    .child(label(
                        "New",
                        role(9., FontWeight::MEDIUM, false),
                        t.on_primary,
                    )),
            )
        })
}

fn browser_frame(after: bool, top: f32, left: f32, cx: &App) -> Div {
    let t = page_theme();
    let ui = cx.theme();
    let h = if after { 275. } else { 242. };
    let dots = (0..3).fold(div().flex().gap(u(sp_3)), |d, _| {
        d.child(div().size(u(6.)).rounded_full().bg(t.border_card))
    });
    let mut cards = div().flex().gap(u(10.));
    for (i, (n, p, unit)) in TIERS.iter().enumerate() {
        cards = cards.child(tier(n, p, unit, after && i == 1, &t));
    }
    let mut frame = at(left, top)
        .w(u(326.))
        .h(u(h))
        .rounded(u(nova_kit::units::radius::WINDOW_MAC))
        .border(u(0.5))
        .border_color(t.border_card)
        .bg(t.bg)
        .overflow_hidden()
        .child(
            at(0., 0.)
                .w_full()
                .h(u(FRAME_BAR_H))
                .bg(t.sidebar)
                .flex()
                .items_center()
                .pl(u(sp_6))
                .child(dots),
        )
        .child(crow(0., 75.5, 22.).w_full().justify_center().child(label(
            "Join the launch",
            role(17., FontWeight::SEMIBOLD, false),
            t.text1,
        )))
        .child(crow(0., 97.5, 18.).w_full().justify_center().child(label(
            "Get early access to the new site.",
            TEXT12,
            t.text2,
        )))
        .child(at(15.5, 112.).child(cards));
    if after {
        frame = frame.child(
            crow(16., 253., 20.)
                .w(u(294.))
                .child(label("Invites", TEXT13, t.text2))
                .child(
                    div()
                        .ml(u(12.))
                        .flex_1()
                        .h(u(FRAME_SLIDER_H))
                        .relative()
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top(u(7.))
                                .w_full()
                                .h(u(FRAME_TRACK_H))
                                .rounded(u(nova_kit::units::radius::PILL))
                                .bg(t.slider_rest),
                        )
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top(u(7.))
                                .w(relative(0.4))
                                .h(u(FRAME_TRACK_H))
                                .rounded(u(nova_kit::units::radius::PILL))
                                .bg(t.text1),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(relative(0.4))
                                .ml(u(-8.))
                                .top_0()
                                .size(u(16.))
                                .rounded_full()
                                .bg(t.bg)
                                .border(u(0.5))
                                .border_color(t.border_secondary),
                        ),
                )
                .child(label("40", role(13., FontWeight::SEMIBOLD, false), t.text1).ml(u(16.)))
                .child(
                    label(
                        format!("{} waiting", thousands(480)),
                        role(13., FontWeight::SEMIBOLD, false),
                        t.text1,
                    )
                    .ml(u(16.)),
                ),
        );
    }
    let _ = ui;
    frame
}

/// Two desktop frames on the well, "Before" and "After" labels above them.
fn browsers(cx: &App) -> AnyElement {
    let ui = cx.theme().clone();
    div()
        .size_full()
        .relative()
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(relative(0.5))
                .h(px(0.))
                .child(
                    div()
                        .absolute()
                        .left(u(20.))
                        .top(u(-235.))
                        .w(u(666.))
                        .h(u(BROWSERS_H))
                        .child(crow(0., 109.2, 16.).child(label("Before", TEXT12, ui.text3)))
                        .child(browser_frame(false, 124.3, 0., cx))
                        .child(crow(340.4, 93.3, 16.).child(label("After", TEXT12, ui.text3)))
                        .child(browser_frame(true, 107.5, 340.4, cx)),
                ),
        )
        .into_any_element()
}

fn phone(after: bool, cx: &App) -> Div {
    let t = page_theme();
    let _ = cx;
    let mut rows = div().flex().flex_col().gap(u(sp_4));
    for (i, (n, p, _)) in TIERS.iter().enumerate() {
        let hi = after && i == 1;
        rows = rows.child(
            div()
                .relative()
                .w(u(196.))
                .h(u(PHONE_HEAD_H))
                .rounded(u(nova_kit::units::radius::CARD))
                .border(u(if hi { 2. } else { 0.5 }))
                .border_color(if hi { t.primary } else { t.border_card })
                .child(crow(12., 16.6, 12.).child(label(
                    n.to_string(),
                    role(10., FontWeight::NORMAL, false),
                    t.text2,
                )))
                .child(crow(12., 32.4, 20.).child(label(
                    p.to_string(),
                    role(18., FontWeight::BOLD, false),
                    t.text1,
                )))
                .child(
                    div()
                        .absolute()
                        .right(u(11.))
                        .top(u(15.3))
                        .w(u(54.))
                        .h(u(PHONE_BAR_H))
                        .rounded(u(nova_kit::units::radius::BUTTON))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(hi, |d| d.bg(t.text1))
                        .when(!hi, |d| d.border(u(0.5)).border_color(t.border_secondary))
                        .child(label(
                            "Join",
                            role(10., FontWeight::NORMAL, false),
                            if hi { t.bg } else { t.text1 },
                        )),
                ),
        );
    }
    div()
        .relative()
        .w(u(240.))
        .h(u(PHONE_H))
        .rounded(u(40.))
        .border(u(8.))
        .border_color(t.text1)
        .bg(t.bg)
        .shadow(t.shadow_popover())
        .child(crow(0., 40.2, 22.).w(u(224.)).justify_center().child(label(
            "Join the launch",
            role(15., FontWeight::SEMIBOLD, false),
            t.text1,
        )))
        .child(crow(0., 59.7, 14.).w(u(224.)).justify_center().child(label(
            "Early access",
            role(10., FontWeight::NORMAL, false),
            t.text3,
        )))
        .child(at(14., 77.).child(rows))
}

/// 204: two phones, "Before" and "(sparkle) After".
fn phones(cx: &App) -> AnyElement {
    let t = cx.theme().clone();
    div()
        .size_full()
        .relative()
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(relative(0.5))
                .h(px(0.))
                .child(
                    div()
                        .absolute()
                        .left(u(89.))
                        .top(u(-260.))
                        .w(u(528.))
                        .h(u(PHONES_H))
                        .child(crow(0., 6.9, 16.).child(label("Before", TEXT12, t.text3)))
                        .child(at(0., 21.3).child(phone(false, cx)))
                        .child(
                            crow(288.4, 6.9, 16.)
                                .child(icon("spark", 12., t.text3))
                                .child(label("After", TEXT12, t.text3).ml(u(6.))),
                        )
                        .child(at(288., 21.3).child(phone(true, cx))),
                ),
        )
        .into_any_element()
}

/// 214: the generated tool, the signup planner, on the well.
pub fn tool(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) -> AnyElement {
    // Generated tools have no back end yet.
    if !st.read(cx).sample {
        return div().size_full().into_any_element();
    }
    let t = cx.theme().clone();
    let s = tokens(cx);
    let calc = st.read(cx).calc;
    let right = div()
        .flex()
        .items_center()
        .gap(u(8.))
        .child(label("Made by Lead", TEXT13, t.text3))
        .child(Button::secondary("tool-edit", "Edit with chat").icon("spark"))
        .into_any_element();
    let field = |x: f32, name: &str, value: String| {
        at(x, 69.)
            .child(label(name.to_string(), TEXT13, t.text3))
            .child(
                nova_kit::controls::field_well(&t)
                    .mt(u(6.))
                    .w(u(165.))
                    .h(u(TOOL_FIELD_H))
                    .pl(u(sp_6))
                    .child(label(value, role(15., FontWeight::NORMAL, false), t.text1)),
            )
    };
    let st_bill = st.clone();
    let billing = hover_box("tool-window", t.hover, window, cx)
        .absolute()
        .left(u(375.))
        .top(u(87.))
        .w(u(165.))
        .h(u(TOOL_BILLING_H))
        .rounded(u(nova_kit::units::radius::INPUT))
        .on_click(move |_, w, cx| {
            update(&st_bill, w, cx, |s| s.calc.four_weeks = !s.calc.four_weeks)
        });
    let st_slide = st.clone();
    let pct = calc.lift_pct() as f32 / 100.0;
    let slider = div()
        .id("tool-lift")
        .absolute()
        .left(u(116.))
        .top(u(139.))
        .w(u(386.))
        .h(u(TOOL_SLIDER_H))
        .cursor_pointer()
        .on_click(move |e, w, cx| {
            // One more launch day per click, wrapping after six.
            let _ = e;
            update(&st_slide, w, cx, |s| {
                s.calc.launch_days = (s.calc.launch_days + 1) % 7
            })
        })
        .child(
            div()
                .absolute()
                .left_0()
                .top(u(6.5))
                .w_full()
                .h(u(TOOL_TRACK_H))
                .rounded(u(nova_kit::units::radius::PILL))
                .bg(t.slider_rest),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .top(u(6.5))
                .w(relative(pct))
                .h(u(TOOL_TRACK_H))
                .rounded(u(nova_kit::units::radius::PILL))
                .bg(t.text1),
        );
    let card = div()
        .relative()
        .w(u(560.))
        .h(u(TOOL_CARD_H))
        .rounded(u(nova_kit::units::radius::CARD))
        .border(u(0.5))
        .border_color(t.border_card)
        .child(
            at(0., 0.)
                .w_full()
                .h(u(TOOL_ROW_H))
                .border_b(u(1.))
                .border_color(t.hairline)
                .child(
                    crow(20., 23., 20.)
                        .child(icon("wrench", 14., t.text2))
                        .child(
                            label(
                                "Signup planner",
                                role(14.5, FontWeight::MEDIUM, false),
                                t.text1,
                            )
                            .ml(u(sp_6)),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .right(u(14.))
                        .top(u(9.))
                        .child(Button::secondary("tool-save", "Save to sidebar").icon("plus")),
                ),
        )
        .child(field(20., "Visitors a day", thousands(calc.visitors)))
        .child(field(197.4, "Signup rate", format!("{}%", calc.rate_pct)))
        .child(field(
            375.,
            "Window",
            if calc.four_weeks {
                "4 weeks".into()
            } else {
                "2 weeks".into()
            },
        ))
        .child(billing)
        .child(crow(20., 146.2, 20.).child(label("Launch lift", TEXT14, t.text2)))
        .child(slider)
        .child(
            div()
                .absolute()
                .right(u(20.))
                .top(u(136.2))
                .h(u(TOOL_LIFT_H))
                .flex()
                .items_center()
                .child(label(format!("{}%", calc.lift_pct()), TEXT13, t.text2)),
        )
        .child(at(20., 170.).w(u(520.)).h(u(TOOL_RULE_H)).bg(t.hairline))
        .child(crow(20., 208.8, 20.).child(label(
            if calc.four_weeks {
                "Signups in 4 weeks"
            } else {
                "Signups in 2 weeks"
            },
            TEXT13,
            t.text3,
        )))
        .child(
            div()
                .absolute()
                .right(u(20.))
                .top(u(186.))
                .h(u(TOOL_TOTAL_H))
                .flex()
                .items_center()
                .child(label(
                    thousands(calc.signups()),
                    role(32., FontWeight::SEMIBOLD, false),
                    t.text1,
                )),
        );
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(sub_toolbar("wrench", "Signup planner", Some(right), cx))
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .bg(s.well)
                .flex()
                .items_center()
                .justify_center()
                .child(card),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Open outside: the local app by its address, a page by its markup (written out first), nothing for a failure.
    #[test]
    fn open_outside_sends_the_app_address_or_the_page() {
        assert_eq!(
            outside(&Page::App("http://localhost:5173/".into())),
            Some(Outside::Url("http://localhost:5173/".into()))
        );
        assert_eq!(
            outside(&Page::Html("Tiers".into(), "<h1>x</h1>".into())),
            Some(Outside::Page {
                title: "Tiers".into(),
                html: "<h1>x</h1>".into()
            })
        );
        assert_eq!(outside(&Page::Failed("Tiers".into(), "gone".into())), None);
    }

    #[test]
    fn the_page_stays_light_in_dark_mode() {
        assert_eq!(page_theme().bg, Theme::light().bg);
        assert_eq!(TIERS.len(), 3);
        let c = super::super::data::Calculator {
            launch_days: 0,
            ..super::super::data::Calculator::FIXTURE
        };
        assert_eq!(c.signups(), 400 * 12 * 14 / 100);
    }

    /// A local app that is not answering says so in the pane with one way out; Try again brings the page back.
    #[gpui::test]
    fn a_preview_that_is_down_says_why_and_offers_one_retry(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (_nova, vcx) = cx.add_window_view(|_, _| {
            crate::Nova::new(
                super::super::scene_route("preview/down"),
                nova_shell::Chrome::Mac,
            )
        });
        vcx.run_until_parked();
        assert!(
            vcx.debug_bounds("preview-failed").is_some(),
            "the pane says the preview did not open"
        );
        let again = vcx.debug_bounds("preview-retry").expect("one way out");
        vcx.simulate_click(again.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(
            vcx.debug_bounds("preview-failed").is_none()
                && vcx.debug_bounds("preview-retry").is_none(),
            "the page is back"
        );
        // Every other scene key puts the sample back up.
        stage_down(true);
        let _ = super::super::scene_route("preview");
        assert!(!STAGED_DOWN.with(|c| c.get()));
    }

    /// T87: GPUI's DirectComposition tree must sit behind the window's child windows, or it covers the webview and
    /// the pane shows GPUI's black fill where the page should be.
    #[test]
    fn gpuis_composition_sits_behind_the_child_webview() {
        let renderer = include_str!("../../../../vendor/gpui-pre-windows/src/directx_renderer.rs");
        assert!(
            renderer.contains("CreateTargetForHwnd(hwnd, false)"),
            "topmost must be false"
        );
        assert!(!renderer.contains("CreateTargetForHwnd(hwnd, true)"));
    }
}
