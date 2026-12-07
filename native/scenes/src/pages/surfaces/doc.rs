//! Pages (docs/plans/pages-plan.md): Nova's own document, `{title, blocks: [{kind, data}]}` (core `artifacts::check_page`),
//! drawn natively, never as code. One column at reading width on the pane, the same in light and dark. A block kind
//! this build does not know is left out rather than drawn wrong.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, AnyElement, App, Div, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window,
};
use nova_data::serde_json::Value;
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_16, sp_2, sp_3, sp_4, sp_5, sp_6, sp_8};
use nova_kit::{u, ActiveTheme, Theme};

use super::tokens::SurfaceTokens;
use super::widgets::{role, TEXT12, TEXT13};

/// The reading column's widest.
const COLUMN_W: f32 = 720.0;
/// A table or grid row.
const ROW_H: f32 = 34.0;
/// The chart's plot height.
const CHART_H: f32 = 160.0;
/// Room above the chart's tallest bar.
const CHART_TOP: f64 = 8.0;
/// Space under the page's last block.
const PAGE_BOTTOM: f32 = 48.0;
/// A controls option pill.
const OPTION_H: f32 = 26.0;
/// Drops a checklist mark onto its label's first line.
const MARK_NUDGE: f32 = 2.0;
/// A stat's bar strip, and its tallest bar.
const STRIP_H: f32 = 24.0;
const STRIP_BAR_H: f64 = 22.0;
/// A compare card's bar: its thickness, the label column's share, and the most of the rest the longest bar takes (its
/// value is written after it).
const COMPARE_BAR_H: f32 = 8.0;
const COMPARE_LABEL: f32 = 0.3;
const COMPARE_REACH: f32 = 0.8;
/// The shortest bar drawn, so a zero still shows.
const MIN_BAR: f64 = 1.0;
/// A divider block's hairline.
const RULE_H: f32 = 1.0;
/// The person's drawing board and pen.
const PEN_H: f32 = 320.0;
const PEN_W: f32 = 3.0;
/// The drawing board's margin around its strokes.
const DRAWING_INSET: f32 = 16.0;
/// A line chart's stroke and its value dots.
const LINE_W: f32 = 2.0;
const DOT_R: f32 = 3.0;
/// A media card's leading tile.
const TILE: f32 = 40.0;
/// A drawing's tallest.
const DRAWING_MAX_H: f32 = 520.0;

/// Where a page is shown: the chat's folder (media blocks name files in it) and the pane that opens them, when there is
/// one (a page in the chat has none: its media open with the system).
#[derive(Clone, Default)]
pub struct Ctx {
    pub folder: Option<std::path::PathBuf>,
    pub st: Option<gpui::Entity<super::PaneState>>,
    /// The chat a card is shown in: a link to a ticket, Page or file opens beside it.
    pub chat: Option<gpui::WeakEntity<crate::chat::ThreadView>>,
    /// The view drawing the page, which its pictures are kept for; with none, a picture draws as missing.
    pub drawer: Option<nova_kit::frame_cache::Drawer>,
}

impl Ctx {
    /// `path` in the chat's folder (a relative path), or as given (an absolute one).
    pub fn resolve(&self, path: &str) -> std::path::PathBuf {
        let p = std::path::Path::new(path);
        match (&self.folder, p.is_absolute()) {
            (Some(f), false) => f.join(p),
            _ => p.to_path_buf(),
        }
    }

    /// `path` relative to the folder when it is inside it (the pane's Files tab shows it), else `None`.
    pub fn inside(&self, path: &str) -> Option<String> {
        let f = self.folder.as_ref()?;
        let abs = self.resolve(path);
        abs.strip_prefix(f)
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/"))
    }
}

/// The page: its title over its blocks, scrolling, centred at reading width.
pub fn view(id: &str, page: &Value, ctx: &Ctx, cx: &App) -> AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let mut col = div()
        .w_full()
        .max_w(u(COLUMN_W))
        .flex()
        .flex_col()
        .gap(u(sp_8));
    if let Some(title) = page["title"].as_str().filter(|x| !x.trim().is_empty()) {
        col = col.child(
            nova_kit::controls::card::title_detail(
                para(title, 26., 34., FontWeight::SEMIBOLD, t.text1),
                meta(page).map(|m| nova_kit::typeface::parted(m, TEXT13, t.text3)),
            ),
        );
    }
    // Drawing: the board sits under the title, in view, until Save adds it to the page.
    if let Some(st) = ctx.st.as_ref().filter(|st| st.read(cx).pen.is_some()) {
        col = col.child(pen_board(st, &t, cx));
    }
    for (i, b) in page["blocks"].as_array().into_iter().flatten().enumerate() {
        if let Some(el) = block(i, b, ctx, &t, &s, cx) {
            col = col.child(
                div()
                    .debug_selector(move || format!("page-block-{i}"))
                    .child(el),
            );
        }
    }
    div()
        .id(gpui::ElementId::Name(format!("page-{id}").into()))
        .debug_selector(|| "page-view".into())
        .size_full()
        .overflow_y_scroll()
        .bg(t.bg)
        .flex()
        .justify_center()
        .px(u(sp_16))
        .pt(u(sp_16))
        .pb(u(PAGE_BOTTOM))
        .child(col)
        .into_any_element()
}

/// The line under the title: type, source and when, as the page gave them.
fn meta(page: &Value) -> Option<String> {
    let parts: Vec<&str> = ["type", "source", "updated"]
        .iter()
        .filter_map(|k| page[*k].as_str())
        .filter(|x| !x.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(nova_kit::typeface::SEP))
}

fn tokens(cx: &App) -> SurfaceTokens {
    SurfaceTokens::for_theme(cx.theme())
}

/// Wrapping text.
fn para(text: &str, size: f32, line: f32, weight: FontWeight, color: Hsla) -> Div {
    div()
        .text_size(u(size))
        .line_height(u(line))
        .font_weight(weight)
        .text_color(color)
        .child(text.to_string())
}

/// Where a `links` item's in-app address goes: a Settings page by its slug, or a stored thread.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Opens {
    Settings(String),
    Thread(i64),
    /// Beside the thread the card is shown in (slice 7c).
    Ticket(i64),
    Page(String),
    File(String),
}

/// The place a `links` item's in-app address opens, with the words under its label; `None` for a web link.
pub(crate) fn link_place(href: &str) -> Option<(Opens, String)> {
    use nova_data::sequence_core::applink::{parse_in, AppLink};
    // A card reaches the app only after core checked it in its chat, so a place beside a thread is read as one here.
    Some(match parse_in(href, Some(0))? {
        AppLink::SettingsPage(slug) => {
            let words = settings_page_name(&slug).map_or("Settings".into(), |p| format!("Settings, {p}"));
            (Opens::Settings(slug), words)
        }
        AppLink::Setting(key) => {
            let (_, slug, page) = crate::chat::items::setting_meta(&key);
            (Opens::Settings(slug.into()), format!("Settings, {}", settings_page_name(slug).unwrap_or(page)))
        }
        AppLink::Thread(id) => (Opens::Thread(id), "Thread".into()),
        AppLink::Ticket(id) => (Opens::Ticket(id), "Ticket".into()),
        AppLink::Page(key) => (Opens::Page(key), "Page".into()),
        AppLink::File(path) => {
            let name = path.rsplit('/').next().unwrap_or(&path).to_string();
            (Opens::File(path), name)
        }
    })
}

/// A card's ticket, Page or file, opened in the pane beside the thread the card is shown in (the route the app is on).
/// Opens `href` as a links item does: a place in this app (Settings, a thread, or beside the chat `chat`), else the
/// system browser. A shown card's action button opens its href the same way.
pub fn open_href(href: &str, chat: Option<&gpui::WeakEntity<crate::chat::ThreadView>>, window: &mut Window, cx: &mut App) {
    match link_place(href) {
        Some((Opens::Settings(slug), _)) => crate::pages::settings::open_sheet(&slug, window, cx),
        // A thread opens only on the person's data; the sample screens have no stored thread.
        Some((Opens::Thread(id), _)) => {
            if let nova_data::Source::Real(api) = nova_data::source(cx) {
                super::go(crate::real::route_of(&api, id), window, cx);
            }
        }
        Some((beside, _)) => open_beside(&beside, chat, window, cx),
        None => cx.open_url(href),
    }
}

fn open_beside(place: &Opens, chat: Option<&gpui::WeakEntity<crate::chat::ThreadView>>, window: &mut Window, cx: &mut App) {
    let Some(view) = chat.and_then(|v| v.upgrade()) else { return };
    let Some(thread) = view.read(cx).model.real.as_ref().and_then(|r| r.thread_id) else { return };
    match place {
        Opens::File(path) => super::go(super::real_route(thread, &super::Open::File(path.clone().into())), window, cx),
        // A Page opens where a chip naming it does: the side pane in a DM or chat, the thread's pane otherwise.
        Opens::Page(key) => {
            let key = format!("artifact/{key}");
            crate::chat::items::open_link(crate::chat::items::Link::Chip(&key), &view.downgrade(), window, cx);
        }
        Opens::Ticket(id) => view.update(cx, |v, cx| {
            let at = v.model.items.iter().position(|i| matches!(i, crate::chat::data::Item::Ticket { id: Some(t), .. } if t == id));
            if let Some(ix) = at {
                v.list.scroll_to(gpui::ListOffset { item_ix: ix, offset_in_item: px(0.) });
                cx.notify();
            }
        }),
        Opens::Settings(_) | Opens::Thread(_) => {}
    }
}

/// The name the Settings rail gives the page `slug` opens (its first segment), so a card says what the person will see.
pub(crate) fn settings_page_name(slug: &str) -> Option<&'static str> {
    let head = slug.split('/').next()?;
    crate::pages::settings::GROUPS.iter().flat_map(|g| g.1.iter()).find(|p| p.0 == head).map(|p| p.3)
}

fn str_of<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}

/// A cell's text: a string as it is, a number or bool printed.
fn cell_text(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A light frame for the blocks that are objects (stats, tables, charts, lists).
/// A card on the page: a hairline at the brand's 16 corner, on the page ground (no fill).
fn frame(t: &Theme) -> Div {
    div()
        .debug_selector(|| "block-frame".into())
        .rounded(u(nova_kit::units::radius::INPUT))
        .border(u(1.))
        .border_color(t.hairline)
        .overflow_hidden()
}

/// The drawing board under a Page while the person draws: their strokes in ink, a press-and-drag adds one.
fn pen_board(st: &gpui::Entity<super::PaneState>, t: &Theme, cx: &App) -> AnyElement {
    let strokes = st.read(cx).pen.clone().unwrap_or_default();
    let cell = st.read(cx).pen_board.clone();
    let ink = t.text1;
    let (down, moved) = (st.clone(), st.clone());
    let (c1, c2) = (cell.clone(), cell.clone());
    let local = |c: &std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
                 p: gpui::Point<gpui::Pixels>| {
        let o = c.get().origin;
        (f32::from(p.x - o.x), f32::from(p.y - o.y))
    };
    frame(t)
        .id("page-pen")
        .debug_selector(|| "page-pen".into())
        .w_full()
        .flex_none()
        .h(u(PEN_H))
        .cursor_crosshair()
        .on_mouse_down(gpui::MouseButton::Left, move |e, _, cx| {
            let at = local(&c1, e.position);
            down.update(cx, |s, cx| {
                s.pen.get_or_insert_with(Vec::new).push(vec![at]);
                cx.notify();
            });
        })
        .on_mouse_move(move |e, _, cx| {
            if e.pressed_button != Some(gpui::MouseButton::Left) {
                return;
            }
            let at = local(&c2, e.position);
            moved.update(cx, |s, cx| {
                if let Some(last) = s.pen.as_mut().and_then(|p| p.last_mut()) {
                    last.push(at);
                    cx.notify();
                }
            });
        })
        .child(
            gpui::canvas(
                move |bounds, _, _| cell.set(bounds),
                move |bounds, _, window, _| {
                    for pts in &strokes {
                        let mut b = gpui::PathBuilder::stroke(px(PEN_W));
                        let at = |p: &(f32, f32)| {
                            gpui::point(bounds.origin.x + px(p.0), bounds.origin.y + px(p.1))
                        };
                        let Some(first) = pts.first() else { continue };
                        b.move_to(at(first));
                        b.line_to(at(&(first.0 + 0.5, first.1 + 0.5)));
                        for p in &pts[1..] {
                            b.line_to(at(p));
                        }
                        if let Ok(path) = b.build() {
                            window.paint_path(path, ink);
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

/// The drawing block a person's strokes become: their points, the board's size so it scales the same everywhere.
pub fn drawn_block(strokes: &[Vec<(f32, f32)>], board: gpui::Size<gpui::Pixels>) -> Value {
    let strokes: Vec<Value> = strokes
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| nova_data::serde_json::json!({ "points": s.iter().map(|(x, y)| [x.round(), y.round()]).collect::<Vec<_>>(), "width": PEN_W }))
        .collect();
    nova_data::serde_json::json!({ "kind": "drawing", "data": { "strokes": strokes, "width": f32::from(board.width).round().max(1.), "height": f32::from(board.height).round().max(1.) } })
}

/// The cards a Pilot `show`s in a chat; each is drawn the way a Page draws that block.
pub const CHAT_CARDS: [&str; 10] = [
    "stats",
    "trend",
    "compare",
    "rows",
    "table",
    "explorer",
    "chart",
    "checklist",
    "links",
    "sources",
];

/// One shown card in a chat: the Page block of the same kind, with no folder (a card names no files).
/// Whether the chat card of `kind` draws its own frame (a hairline group), so the chat adds none round it.
pub fn frames_itself(kind: &str) -> bool {
    CHAT_CARDS.contains(&kind) && !matches!(kind, "links" | "sources")
}

pub fn card(
    kind: &str,
    data: &Value,
    chat: Option<gpui::WeakEntity<crate::chat::ThreadView>>,
    cx: &App,
) -> Option<AnyElement> {
    if !CHAT_CARDS.contains(&kind) {
        return None;
    }
    let t = cx.theme().clone();
    let s = tokens(cx);
    let b = nova_data::serde_json::json!({ "kind": kind, "data": data });
    block(
        0,
        &b,
        &Ctx {
            folder: None,
            st: None,
            chat,
            drawer: None,
        },
        &t,
        &s,
        cx,
    )
}

/// One block, drawn as it is in a Page (and in the chat, for the card kinds).
pub fn block(
    i: usize,
    b: &Value,
    ctx: &Ctx,
    t: &Theme,
    s: &SurfaceTokens,
    cx: &App,
) -> Option<AnyElement> {
    let d = &b["data"];
    Some(match b["kind"].as_str()? {
        "heading" => {
            let (size, line) = match d["level"].as_u64() {
                Some(3) => (15., 22.),
                Some(2) => (18., 26.),
                _ => (21., 30.),
            };
            para(str_of(d, "text"), size, line, FontWeight::SEMIBOLD, t.text1)
                .pt(u(sp_4))
                .into_any_element()
        }
        "text" => super::files::md_blocks(&format!("page-text-{i}"), &super::parse::markdown(str_of(d, "text")), cx)
            .into_any_element(),
        "controls" => {
            let mut row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(u(sp_3))
                .child(label(str_of(d, "label").to_string(), TEXT13, t.text3).mr(u(sp_2)));
            for (n, o) in d["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .enumerate()
            {
                let on = n == 0;
                row = row.child(
                    div()
                        .px(u(sp_5))
                        .h(u(OPTION_H))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .border(u(1.))
                        .border_color(if on { t.primary } else { t.hairline })
                        .bg(if on { t.selected } else { t.card })
                        .child(label(
                            o.to_string(),
                            TEXT13,
                            if on { t.text1 } else { t.text2 },
                        )),
                );
            }
            row.into_any_element()
        }
        "stats" => {
            let mut row = div().flex().flex_wrap().gap(u(sp_4));
            for it in d["items"].as_array().into_iter().flatten() {
                row = row.child(
                    frame(t)
                        .flex_1()
                        .min_w(u(140.))
                        .p(u(sp_6))
                        .flex()
                        .flex_col()
                        .gap(u(sp_2))
                        .child(nova_kit::controls::card::title_detail(
                            label(str_of(it, "k").to_string(), TEXT13, t.text3),
                            Some(label(str_of(it, "v").to_string(), Role::STAT, t.text1)),
                        ))
                        .when(!str_of(it, "d").is_empty(), |c| {
                            c.child(label(str_of(it, "d").to_string(), TEXT12, t.text3))
                        })
                        .when_some(bars(it, t), |c, b| c.child(b)),
                );
            }
            row.into_any_element()
        }
        "table" => {
            let cols: Vec<String> = d["cols"]
                .as_array()
                .into_iter()
                .flatten()
                .map(cell_text)
                .collect();
            let rows: Vec<Vec<String>> = d["rows"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| r.as_array().into_iter().flatten().map(cell_text).collect())
                .collect();
            grid(&cols, &rows, t, s).into_any_element()
        }
        "explorer" => {
            let mut col = div().flex().flex_col().gap(u(sp_6));
            if !str_of(d, "name").is_empty() {
                col = col.child(para(
                    str_of(d, "name"),
                    15.,
                    22.,
                    FontWeight::MEDIUM,
                    t.text1,
                ));
            }
            for tb in d["tables"].as_array().into_iter().flatten() {
                let cols: Vec<String> = tb["cols"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| c.get(0).map(cell_text).unwrap_or_else(|| cell_text(c)))
                    .collect();
                let rows: Vec<Vec<String>> = tb["sample"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|r| r.as_array().into_iter().flatten().map(cell_text).collect())
                    .collect();
                let count = tb["rows"]
                    .as_u64()
                    .map(|n| format!("{n} rows"))
                    .unwrap_or_default();
                col = col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(u(sp_3))
                        .child(
                            div()
                                .flex()
                                .gap(u(sp_4))
                                .child(label(
                                    str_of(tb, "name").to_string(),
                                    role(13.5, FontWeight::MEDIUM, true),
                                    t.text1,
                                ))
                                .child(label(count, TEXT13, t.text3)),
                        )
                        .child(grid(&cols, &rows, t, s)),
                );
            }
            col.into_any_element()
        }
        "chart" => chart(d, t).into_any_element(),
        "trend" => trend(d, t).into_any_element(),
        "compare" => compare(d, t).into_any_element(),
        "rows" => list_rows(d, t).into_any_element(),
        "checklist" => {
            let mut list = frame(t).flex().flex_col();
            if !str_of(d, "title").is_empty() {
                list = list.child(div().px(u(sp_6)).pt(u(sp_6)).pb(u(sp_3)).child(para(
                    str_of(d, "title"),
                    14.,
                    20.,
                    FontWeight::MEDIUM,
                    t.text1,
                )));
            }
            for (n, it) in d["items"].as_array().into_iter().flatten().enumerate() {
                let (glyph, color) = match str_of(it, "state") {
                    "done" => ("check", t.ok),
                    "running" => ("loader", t.primary),
                    _ => ("circle", t.text3),
                };
                list = list.child(
                    div()
                        .px(u(sp_6))
                        .py(u(sp_4))
                        .flex()
                        .gap(u(sp_5))
                        .when(n > 0, |r| r.border_t(u(1.)).border_color(t.hairline))
                        .child(div().pt(u(MARK_NUDGE)).child(icon(glyph, 16., color)))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(para(
                                    str_of(it, "label"),
                                    14.,
                                    21.,
                                    FontWeight::NORMAL,
                                    if str_of(it, "state") == "done" {
                                        t.text2
                                    } else {
                                        t.text1
                                    },
                                ))
                                .when(!str_of(it, "note").is_empty(), |c| {
                                    c.child(para(
                                        str_of(it, "note"),
                                        12.5,
                                        18.,
                                        FontWeight::NORMAL,
                                        t.text3,
                                    ))
                                }),
                        ),
                );
            }
            list.into_any_element()
        }
        "links" => {
            let mut list = div().flex().flex_col().gap(u(sp_2));
            if !str_of(d, "title").is_empty() {
                list = list.child(
                    para(str_of(d, "title"), 14., 20., FontWeight::MEDIUM, t.text1).pb(u(sp_2)),
                );
            }
            for (n, it) in d["items"].as_array().into_iter().flatten().enumerate() {
                let chat = ctx.chat.clone();
                let href = str_of(it, "href").to_string();
                let place = link_place(&href);
                let shown = match &place {
                    Some((_, page)) => page.clone(),
                    None => href
                        .split_once("://")
                        .map_or(href.as_str(), |(_, r)| r)
                        .trim_end_matches('/')
                        .to_string(),
                };
                list = list.child(
                    div()
                        .id(gpui::ElementId::Name(format!("page-{i}-link-{n}").into()))
                        .debug_selector(move || format!("page-{i}-link-{n}"))
                        .px(u(sp_5))
                        .py(u(sp_4))
                        .rounded(u(nova_kit::units::radius::ROW))
                        .cursor_pointer()
                        .hover(|h| h.bg(t.hover))
                        .flex()
                        .items_center()
                        .gap(u(sp_5))
                        .child(icon(if matches!(place, Some((Opens::Settings(_), _))) { "settings" } else { "link" }, 14., t.primary))
                        .child(
                            nova_kit::controls::card::title_detail(
                                para(str_of(it, "label"), 14., 20., FontWeight::MEDIUM, t.text1),
                                Some(
                                    label(
                                        if str_of(it, "note").is_empty() {
                                            shown
                                        } else {
                                            str_of(it, "note").to_string()
                                        },
                                        TEXT12,
                                        t.text3,
                                    )
                                    .truncate(),
                                ),
                            )
                            .flex_1()
                            .min_w(px(0.)),
                        )
                        .on_click(move |_, window, cx| open_href(&href, chat.as_ref(), window, cx)),
                );
            }
            list.into_any_element()
        }
        "sources" => {
            let mut list = div()
                .flex()
                .flex_col()
                .gap(u(sp_3))
                .pt(u(sp_4))
                .border_t(u(1.))
                .border_color(t.hairline);
            for (n, it) in d["items"].as_array().into_iter().flatten().enumerate() {
                let num = it["n"]
                    .as_u64()
                    .map(|x| x.to_string())
                    .unwrap_or_else(|| (n + 1).to_string());
                list = list.child(
                    div()
                        .flex()
                        .gap(u(sp_4))
                        .child(
                            div()
                                .w(u(22.))
                                .flex_none()
                                .child(label(num, TEXT12, t.text3)),
                        )
                        .child(
                            para(str_of(it, "label"), 13., 19., FontWeight::NORMAL, t.text2)
                                .flex_1(),
                        ),
                );
            }
            list.into_any_element()
        }
        "image" => image(i, d, ctx, t, cx),
        "video" | "pdf" | "file" => media_card(i, b["kind"].as_str()?, d, ctx, t),
        "web" => web_card(i, d, ctx, t),
        "code" => div()
            .flex()
            .flex_col()
            .gap(u(sp_2))
            .when(!str_of(d, "language").is_empty(), |c| {
                c.child(label(str_of(d, "language").to_string(), TEXT12, t.text3))
            })
            .child(
                // A hairline box at the code-block corner, no fill (BRAND.md 6: no box in a box, no fills).
                div()
                    .rounded(u(nova_kit::units::radius::INPUT))
                    .border(u(1.))
                    .border_color(t.hairline)
                    .p(u(sp_8))
                    .text_size(u(nova_kit::typeface::Role::CODE.size))
                    .line_height(u(nova_kit::typeface::line_of(nova_kit::typeface::Role::CODE)))
                    .font_family(nova_kit::typeface::MONO)
                    .text_color(t.text1)
                    .child(str_of(d, "text").trim_end().to_string()),
            )
            .into_any_element(),
        // A quote is a voice, not a stripe: the second ink one size up, its source under it.
        "quote" => div()
            .debug_selector(move || format!("page-quote-{i}"))
            .flex()
            .flex_col()
            .gap(u(sp_4))
            .child(para(
                str_of(d, "text"),
                17.,
                26.,
                FontWeight::NORMAL,
                t.text2,
            ))
            .when(!str_of(d, "by").is_empty(), |c| {
                c.child(label(str_of(d, "by").to_string(), TEXT13, t.text3))
            })
            .into_any_element(),
        "divider" => div()
            .h(u(RULE_H))
            .w_full()
            .bg(t.hairline)
            .into_any_element(),
        "drawing" => drawing(d, t).into_any_element(),
        _ => return None,
    })
}

/// The tile a media card leads with: the kind's glyph on a soft fill.
fn tile(glyph: &'static str, t: &Theme) -> Div {
    div()
        .size(u(TILE))
        .flex_none()
        .rounded(u(nova_kit::units::radius::ROW))
        .bg(t.fill)
        .flex()
        .items_center()
        .justify_center()
        .child(icon(glyph, 18., t.text2))
}

/// An image in the chat's folder at its own size, fitted to the column, with its caption.
fn image(i: usize, d: &Value, ctx: &Ctx, t: &Theme, _cx: &App) -> AnyElement {
    let path = str_of(d, "path");
    let caption = str_of(d, "caption");
    let Some(img) = ctx.drawer.and_then(|by| super::files::decoded(&ctx.resolve(path), by)) else {
        return missing(i, "image", path, t);
    };
    let sz = img.size(0);
    // 2x assets: pixels / 2 is the CSS size; fit to the column.
    let (w, h) = (sz.width.0 as f32 / 2.0, sz.height.0 as f32 / 2.0);
    let k = (COLUMN_W / w.max(1.0)).min(1.0);
    div()
        .flex()
        .flex_col()
        .gap(u(sp_3))
        .child(
            gpui::img(gpui::ImageSource::Render(img))
                .w(u(w * k))
                .h(u(h * k))
                .rounded(u(nova_kit::units::radius::ROW)),
        )
        .when(!caption.is_empty(), |c| {
            c.child(label(caption.to_string(), TEXT13, t.text3))
        })
        .into_any_element()
}

/// A block whose file is gone: says which, in one line.
fn missing(i: usize, kind: &str, path: &str, t: &Theme) -> AnyElement {
    frame(t)
        .id(gpui::ElementId::Name(format!("page-{i}-missing").into()))
        .p(u(sp_6))
        .flex()
        .items_center()
        .gap(u(sp_5))
        .child(tile("alert-circle", t))
        .child(label(
            format!("Cannot find the {kind} {path}"),
            TEXT13,
            t.text2,
        ))
        .into_any_element()
}

/// A video, PDF or other file: its card (glyph, name, caption); a click opens it beside the chat in its own viewer (the
/// pane's Files tab, the platform's player and PDF view), or with the system when the pane cannot show it.
fn media_card(i: usize, kind: &str, d: &Value, ctx: &Ctx, t: &Theme) -> AnyElement {
    let path = str_of(d, "path").to_string();
    let abs = ctx.resolve(&path);
    if !abs.exists() {
        return missing(i, kind, &path, t);
    }
    let (glyph, verb) = match kind {
        "video" => ("film", "Play"),
        "pdf" => ("file-text", "Open"),
        _ => ("file", "Open"),
    };
    let name = abs
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.clone());
    let size = std::fs::metadata(&abs)
        .map(|m| human_size(m.len()))
        .unwrap_or_default();
    let caption = str_of(d, "caption").to_string();
    let sub = [caption, size]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(nova_kit::typeface::SEP);
    let (inside, st) = (ctx.inside(&path), ctx.st.clone());
    let viewer = kind != "file"
        || inside
            .as_deref()
            .is_some_and(|r| super::data::Kind::of(r) != super::data::Kind::Text);
    frame(t)
        .id(gpui::ElementId::Name(format!("page-{i}-{kind}").into()))
        .p(u(sp_6))
        .flex()
        .items_center()
        .gap(u(sp_6))
        .cursor_pointer()
        .hover(|h| h.bg(t.hover))
        .child(tile(glyph, t))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .child(label(name, role(14., FontWeight::MEDIUM, false), t.text1).truncate())
                .when(!sub.is_empty(), |c| {
                    c.child(nova_kit::typeface::parted(sub, TEXT12, t.text3).truncate())
                }),
        )
        .child(label(verb.to_string(), TEXT13, t.primary))
        .on_click(move |_, w, cx| match (&inside, &st) {
            (Some(rel), Some(st)) if viewer => {
                super::update(st, w, cx, |s| s.open_file(rel.clone().into()))
            }
            _ => cx.open_with_system(&abs),
        })
        .into_any_element()
}

/// A web page: its card; a local app opens in the Preview beside the chat, anything else in the browser.
fn web_card(i: usize, d: &Value, ctx: &Ctx, t: &Theme) -> AnyElement {
    let url = str_of(d, "url").to_string();
    let shown = url
        .split_once("://")
        .map_or(url.as_str(), |(_, r)| r)
        .trim_end_matches('/')
        .to_string();
    let caption = str_of(d, "caption").to_string();
    let has_caption = !caption.is_empty();
    let local = [
        "http://localhost",
        "http://127.0.0.1",
        "https://localhost",
        "http://[::1]",
    ]
    .iter()
    .any(|p| url.starts_with(p));
    let st = ctx.st.clone();
    frame(t)
        .id(gpui::ElementId::Name(format!("page-{i}-web").into()))
        .p(u(sp_6))
        .flex()
        .items_center()
        .gap(u(sp_6))
        .cursor_pointer()
        .hover(|h| h.bg(t.hover))
        .child(tile("globe", t))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .child(
                    label(
                        if has_caption { caption } else { shown.clone() },
                        role(14., FontWeight::MEDIUM, false),
                        t.text1,
                    )
                    .truncate(),
                )
                .when(has_caption, |c| {
                    c.child(label(shown, TEXT12, t.text3).truncate())
                }),
        )
        .child(label("Open".to_string(), TEXT13, t.primary))
        .on_click(move |_, w, cx| match &st {
            Some(st) if local => super::update(st, w, cx, |s| {
                if let Some(r) = s.real.as_mut() {
                    r.page = Some(super::real::Page::App(url.clone()));
                }
                s.tab = super::Tab::Preview;
            }),
            _ => cx.open_url(&url),
        })
        .into_any_element()
}

/// Bytes as the person reads them.
pub fn human_size(n: u64) -> String {
    match n {
        n if n >= 1 << 30 => format!("{:.1} GB", n as f64 / (1u64 << 30) as f64),
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1u64 << 20) as f64),
        n if n >= 1 << 10 => format!("{} KB", n >> 10),
        n => format!("{n} B"),
    }
}

/// Pen strokes, scaled into the column at the drawing's own aspect (its `width` and `height`, else the strokes' extent).
fn drawing(d: &Value, t: &Theme) -> Div {
    type Stroke = (Vec<(f32, f32)>, Hsla, f32);
    let strokes: Vec<Stroke> = d["strokes"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(n, k)| {
            let pts = k["points"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|xy| Some((xy.get(0)?.as_f64()? as f32, xy.get(1)?.as_f64()? as f32)))
                .collect();
            let w = k["width"].as_f64().unwrap_or(3.0) as f32;
            let c = if k["color"].is_string() {
                series_color(&k["color"], n, t)
            } else {
                t.text1
            };
            (pts, c, w)
        })
        .collect();
    let max_x = strokes
        .iter()
        .flat_map(|s| s.0.iter().map(|p| p.0))
        .fold(1.0, f32::max);
    let max_y = strokes
        .iter()
        .flat_map(|s| s.0.iter().map(|p| p.1))
        .fold(1.0, f32::max);
    let (bw, bh) = (
        d["width"].as_f64().map_or(max_x, |x| x as f32).max(1.0),
        d["height"].as_f64().map_or(max_y, |y| y as f32).max(1.0),
    );
    let h = (COLUMN_W * bh / bw).min(DRAWING_MAX_H);
    let caption = str_of(d, "caption").to_string();
    let pad = strokes.iter().map(|s| s.2).fold(0.0, f32::max);
    let board = frame(t)
        .w_full()
        .h(u(h + DRAWING_INSET + DRAWING_INSET))
        .p(u(DRAWING_INSET))
        .child(
            gpui::canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    // Inset by the widest pen so a stroke on the edge is never clipped.
                    let o = gpui::point(bounds.origin.x + px(pad), bounds.origin.y + px(pad));
                    let k = ((f32::from(bounds.size.width) - 2. * pad) / bw)
                        .min((f32::from(bounds.size.height) - 2. * pad) / bh)
                        .max(0.01);
                    for (pts, color, width) in &strokes {
                        let mut b = gpui::PathBuilder::stroke(px(*width));
                        let at = |p: &(f32, f32)| gpui::point(o.x + px(p.0 * k), o.y + px(p.1 * k));
                        let Some(first) = pts.first() else { continue };
                        b.move_to(at(first));
                        if pts.len() == 1 {
                            b.line_to(at(&(first.0 + 0.5, first.1 + 0.5)));
                        }
                        for p in &pts[1..] {
                            b.line_to(at(p));
                        }
                        if let Ok(path) = b.build() {
                            window.paint_path(path, *color);
                        }
                    }
                },
            )
            .size_full(),
        );
    div()
        .flex()
        .flex_col()
        .gap(u(sp_3))
        .child(board)
        .when(!caption.is_empty(), |c| {
            c.child(label(caption, TEXT13, t.text3))
        })
}

/// A stat's little bar series, when it has one.
fn bars(it: &Value, t: &Theme) -> Option<Div> {
    let v: Vec<f64> = it["bars"]
        .as_array()?
        .iter()
        .filter_map(Value::as_f64)
        .collect();
    let max = v.iter().cloned().fold(0.0, f64::max);
    if v.is_empty() || max <= 0.0 {
        return None;
    }
    let mut row = div()
        .h(u(STRIP_H))
        .flex()
        .items_end()
        .gap(u(2.))
        .pt(u(sp_2));
    for x in v {
        row = row.child(
            div()
                .flex_1()
                .h(u((x / max * STRIP_BAR_H).max(MIN_BAR) as f32))
                .rounded(u(1.5))
                .bg(t.primary.opacity(0.55)),
        );
    }
    Some(row)
}

/// Rows under a header, numbers right-aligned.
fn grid(cols: &[String], rows: &[Vec<String>], t: &Theme, s: &SurfaceTokens) -> Div {
    let n = cols
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0))
        .max(1);
    let numeric: Vec<bool> = (0..n)
        .map(|c| {
            rows.iter()
                .all(|r| r.get(c).is_none_or(|v| super::parse::numeric(v)))
        })
        .collect();
    let cell = |text: String, c: usize, head: bool| {
        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .px(u(sp_5))
            .flex()
            .items_center()
            .when(numeric[c], |d| d.justify_end())
            .overflow_hidden()
            .child(
                label(
                    text,
                    if head { TEXT12 } else { TEXT13 },
                    if head { t.text3 } else { t.text1 },
                )
                .truncate(),
            )
    };
    let mut g = frame(t).flex().flex_col();
    let mut head = div().flex().h(u(ROW_H)).bg(s.table_head);
    for c in 0..n {
        head = head.child(cell(cols.get(c).cloned().unwrap_or_default(), c, true));
    }
    g = g.child(head);
    for r in rows.iter().take(500) {
        let mut row = div()
            .flex()
            .h(u(ROW_H))
            .border_t(u(1.))
            .border_color(t.hairline);
        for c in 0..n {
            row = row.child(cell(r.get(c).cloned().unwrap_or_default(), c, false));
        }
        g = g.child(row);
    }
    g
}

/// `#rrggbb` as a colour, else the theme's primary at series `n`'s weight.
fn series_color(v: &Value, n: usize, t: &Theme) -> Hsla {
    v.as_str()
        .and_then(|c| c.strip_prefix('#'))
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .map(|x| gpui::rgb(x).into())
        .unwrap_or_else(|| t.primary.opacity([1.0, 0.6, 0.35][n % 3]))
}

/// A trend (one number moving): its label, the value large with the value before struck through, the change in percent,
/// and a sparkline. The change and the line are the success colour when the number moved the good way, warn otherwise.
fn trend(d: &Value, t: &Theme) -> Div {
    frame(t).p(u(sp_6)).child(trend_figure(d, t))
}

/// A trend without its own frame, for a card that already is one (a waiting ask's card on Home).
pub fn trend_figure(d: &Value, t: &Theme) -> Div {
    let vals: Vec<f64> = d["series"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
    let delta = d["delta"].as_f64().unwrap_or(0.0);
    let good = (delta >= 0.0) == (d["better"].as_str() != Some("down"));
    let tone = if good { t.ok } else { t.warn };
    let sign = if delta > 0.0 { "+" } else if delta < 0.0 { "\u{2212}" } else { "" };
    let (lo, hi) = vals.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let line = gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let span = if hi > lo { hi - lo } else { 1.0 };
            let at = |i: usize, v: f64| {
                let x = w * i as f32 / (vals.len() - 1).max(1) as f32;
                let y = h - ((v - lo) / span) as f32 * (h - LINE_W) - LINE_W / 2.;
                gpui::point(bounds.origin.x + px(x), bounds.origin.y + px(y))
            };
            let mut b = gpui::PathBuilder::stroke(px(LINE_W));
            for (i, v) in vals.iter().enumerate() {
                if i == 0 { b.move_to(at(i, *v)) } else { b.line_to(at(i, *v)) }
            }
            if let Ok(path) = b.build() {
                window.paint_path(path, tone);
            }
        },
    )
    .w_full()
    .h(u(STRIP_H));
    div()
        .flex()
        .flex_col()
        .gap(u(sp_2))
        .when(!str_of(d, "label").is_empty(), |c| c.child(label(str_of(d, "label").to_string(), TEXT12, t.text3)))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(u(sp_4))
                .child(label(str_of(d, "value").to_string(), Role::STAT, t.text1))
                .when(!str_of(d, "previous").is_empty(), |c| {
                    c.child(div().line_through().child(label(str_of(d, "previous").to_string(), TEXT12, t.text3)))
                })
                .child(label(format!("{sign}{:.1}%", delta.abs()), TEXT12, tone)),
        )
        .child(div().pt(u(sp_2)).child(line))
}

/// One measure across a few things: a row each with its label, a bar as long as its share of the largest, and the
/// value at the bar's end. No axis: the values are written.
fn compare(d: &Value, t: &Theme) -> Div {
    let items: Vec<&Value> = d["items"].as_array().into_iter().flatten().collect();
    let max = items.iter().filter_map(|i| i["value"].as_f64()).fold(0.0, f64::max).max(f64::MIN_POSITIVE);
    let mut col = frame(t).p(u(sp_6)).flex().flex_col().gap(u(sp_4));
    if !str_of(d, "label").is_empty() {
        col = col.child(label(str_of(d, "label").to_string(), TEXT12, t.text3));
    }
    for (ix, it) in items.iter().enumerate() {
        let v = it["value"].as_f64().unwrap_or(0.0);
        let shown = match str_of(it, "shown") {
            "" => cell_text(&it["value"]),
            s => s.to_string(),
        };
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(u(sp_4))
                .child(div().w(gpui::relative(COMPARE_LABEL)).flex_none().overflow_hidden().child(
                    label(str_of(it, "label").to_string(), TEXT13, t.text1).truncate(),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .items_center()
                        .gap(u(sp_3))
                        .child(
                            div()
                                .debug_selector(move || format!("compare-bar-{ix}"))
                                .w(gpui::relative((v / max) as f32 * COMPARE_REACH))
                                .min_w(u(MIN_BAR as f32))
                                .h(u(COMPARE_BAR_H))
                                .rounded(u(COMPARE_BAR_H / 2.))
                                .bg(t.primary),
                        )
                        .child(label(shown, Role::MONO, t.text1)),
                ),
        );
    }
    col
}

/// A short table as BRAND's list: one hairline round the group and between rows, no fills; the head in the small grey,
/// the cells in reading type, a column of numbers to the right.
fn list_rows(d: &Value, t: &Theme) -> Div {
    let cols: Vec<String> = d["cols"].as_array().into_iter().flatten().map(cell_text).collect();
    let rows: Vec<Vec<String>> = d["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| r.as_array().into_iter().flatten().map(cell_text).collect())
        .collect();
    let numeric: Vec<bool> =
        (0..cols.len()).map(|c| rows.iter().all(|r| r.get(c).is_some_and(|v| super::parse::numeric(v)))).collect();
    let line = |r: usize, cells: &[String], head: bool| {
        let mut row = div().flex().h(u(ROW_H)).when(r > 0, |d| d.border_t(u(1.)).border_color(t.hairline));
        for (c, text) in cells.iter().enumerate().take(cols.len()) {
            row = row.child(
                div()
                    .debug_selector(move || format!("rows-cell-{r}-{c}"))
                    .flex_1()
                    .min_w(px(0.))
                    .px(u(sp_5))
                    .flex()
                    .items_center()
                    .when(numeric[c], |d| d.justify_end())
                    .overflow_hidden()
                    .child(
                        label(text.clone(), if head { TEXT12 } else { Role::BODY }, if head { t.text3 } else { t.text1 })
                            .truncate(),
                    ),
            );
        }
        row
    };
    let mut g = frame(t).flex().flex_col().child(line(0, &cols, true));
    for (r, cells) in rows.iter().enumerate() {
        g = g.child(line(r + 1, cells, false));
    }
    g
}

/// Grouped bars: one group per label, one bar per series, a legend under it.
fn chart(d: &Value, t: &Theme) -> Div {
    let labels: Vec<String> = d["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .map(cell_text)
        .collect();
    let series: Vec<&Value> = d["series"].as_array().into_iter().flatten().collect();
    let max = series
        .iter()
        .flat_map(|s| {
            s["values"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
        })
        .fold(0.0, f64::max);
    let mut plot = div()
        .h(u(CHART_H))
        .flex()
        .items_end()
        .gap(u(sp_4))
        .border_b(u(1.))
        .border_color(t.hairline);
    let mut names = div().flex().gap(u(sp_4));
    let line = d["type"].as_str() == Some("line");
    if line {
        // One line per series through each label's centre, a dot on each value.
        let n = labels.len().max(1);
        let lines: Vec<(Vec<f64>, Hsla)> = series
            .iter()
            .enumerate()
            .map(|(si, s)| {
                (
                    s["values"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|v| v.as_f64().unwrap_or(0.0))
                        .collect(),
                    series_color(&s["color"], si, t),
                )
            })
            .collect();
        plot = plot.child(
            gpui::canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    let at = |i: usize, v: f64| {
                        let x = w * (i as f32 + 0.5) / n as f32;
                        let y = if max > 0.0 {
                            h - ((v / max) * (h as f64 - CHART_TOP)) as f32
                        } else {
                            h
                        };
                        gpui::point(bounds.origin.x + px(x), bounds.origin.y + px(y))
                    };
                    for (vals, color) in &lines {
                        let mut b = gpui::PathBuilder::stroke(px(LINE_W));
                        for (i, v) in vals.iter().take(n).enumerate() {
                            if i == 0 {
                                b.move_to(at(i, *v));
                            } else {
                                b.line_to(at(i, *v));
                            }
                        }
                        if vals.len() > 1 {
                            if let Ok(path) = b.build() {
                                window.paint_path(path, *color);
                            }
                        }
                        for (i, v) in vals.iter().take(n).enumerate() {
                            let c = at(i, *v);
                            let r = px(DOT_R);
                            window.paint_quad(
                                gpui::fill(
                                    gpui::Bounds::new(
                                        gpui::point(c.x - r, c.y - r),
                                        gpui::size(r * 2., r * 2.),
                                    ),
                                    *color,
                                )
                                .corner_radii(r),
                            );
                        }
                    }
                },
            )
            .size_full(),
        );
    }
    for (li, l) in labels.iter().enumerate() {
        if !line {
            let mut group = div()
                .flex_1()
                .h_full()
                .flex()
                .items_end()
                .justify_center()
                .gap(u(2.));
            for (si, s) in series.iter().enumerate() {
                let v = s["values"].get(li).and_then(Value::as_f64).unwrap_or(0.0);
                let h = if max > 0.0 {
                    (v / max * (CHART_H as f64 - CHART_TOP)).max(MIN_BAR)
                } else {
                    MIN_BAR
                };
                group = group.child(
                    div()
                        .flex_1()
                        .max_w(u(28.))
                        .h(u(h as f32))
                        .rounded_t(u(3.))
                        .bg(series_color(&s["color"], si, t)),
                );
            }
            plot = plot.child(group);
        }
        names = names.child(
            div()
                .flex_1()
                .flex()
                .justify_center()
                .overflow_hidden()
                .child(label(l.clone(), TEXT12, t.text3).truncate()),
        );
    }
    let mut legend = div().flex().flex_wrap().gap(u(sp_6));
    for (si, s) in series.iter().enumerate() {
        legend = legend.child(
            div()
                .flex()
                .items_center()
                .gap(u(sp_3))
                .child(
                    div()
                        .size(u(8.))
                        .rounded(u(2.))
                        .bg(series_color(&s["color"], si, t)),
                )
                .child(label(str_of(s, "name").to_string(), TEXT12, t.text3)),
        );
    }
    frame(t)
        .p(u(sp_6))
        .flex()
        .flex_col()
        .gap(u(sp_4))
        .when(!str_of(d, "title").is_empty(), |c| {
            c.child(para(
                str_of(d, "title"),
                14.,
                20.,
                FontWeight::MEDIUM,
                t.text1,
            ))
        })
        .child(plot)
        .child(names)
        .child(legend)
        .when(!str_of(d, "source").is_empty(), |c| {
            c.child(label(str_of(d, "source").to_string(), TEXT12, t.text3))
        })
}

#[cfg(test)]
mod tests {
    /// A shown card is not a report. No bold title (600 names or presses, BRAND 5) and
    /// every size on BRAND's ramp; a figure is the kit's stat role. Only the page's own title and its heading blocks stay
    /// bold.
    #[test]
    fn a_shown_card_keeps_brands_type_ramp() {
        let src = include_str!("doc.rs");
        let src = &src[..src.find("mod tests {").unwrap()];
        let bold: Vec<&str> = src.lines().filter(|l| l.contains("SEMIBOLD")).map(str::trim).collect();
        assert_eq!(
            bold,
            [
                "para(title, 26., 34., FontWeight::SEMIBOLD, t.text1),",
                "para(str_of(d, \"text\"), size, line, FontWeight::SEMIBOLD, t.text1)"
            ],
            "only the page title and a heading block are bold"
        );
        for (n, line) in src.lines().enumerate() {
            if let Some(at) = line.find("para(").filter(|_| !line.contains("fn para")) {
                let args: Vec<&str> = line[at + 5..].split(',').map(str::trim).collect();
                if let Some(size) = args.get(1).and_then(|a| a.strip_suffix('.')).and_then(|a| a.parse::<f32>().ok()) {
                    assert!([12., 13., 14., 15., 17., 26.].contains(&size), "line {}: size {size} is off the ramp", n + 1);
                }
            }
        }
    }

    /// A link to a place in this app opens the Settings page that holds it, or a stored thread (slice 7b, so the
    /// expectation names where it opens, not only a slug); a web link is no place.
    #[test]
    fn an_in_app_link_names_its_place() {
        use super::{link_place, Opens};
        let s = |slug: &str, words: &str| Some((Opens::Settings(slug.into()), words.to_string()));
        assert_eq!(link_place("sequence://setting/theme"), s("appearance", "Settings, Appearance"));
        assert_eq!(link_place("sequence://setting/tool.browser"), s("tools", "Settings, Tools"));
        // A page address names the page as the Settings rail does; a setting's page takes the rail's name too.
        assert_eq!(link_place("sequence://settings/tools"), s("tools", "Settings, Tools"));
        // Contract change: permission is a new chat's, on Chats; Members (where its "Limits" link went) left Settings.
        assert_eq!(link_place("sequence://setting/permission"), s("threads", "Settings, Chats"));
        assert_eq!(link_place("sequence://setting/delete_after"), s("privacy", "Settings, Security"));
        assert_eq!(link_place("sequence://settings/agents/models"), s("agents/models", "Settings"));
        assert_eq!(link_place("sequence://thread/42"), Some((Opens::Thread(42), "Thread".to_string())));
        assert_eq!(link_place("https://example.com"), None);
        assert_eq!(link_place("sequence://setting/not_a_key"), None);
        assert_eq!(link_place("sequence://thread/0"), None);
        assert_eq!(link_place("sequence://file/src/form.tsx"), Some((Opens::File("src/form.tsx".into()), "form.tsx".to_string())));
        assert_eq!(link_place("sequence://page/weekly-report"), Some((Opens::Page("weekly-report".into()), "Page".to_string())));
        assert_eq!(link_place("sequence://ticket/7"), Some((Opens::Ticket(7), "Ticket".to_string())));
    }

    /// A compare card's bars start in one column and are as long as their share of the largest (scene 109j: 14, 6, 21, 3).
    #[gpui::test]
    fn a_compare_cards_bars_are_their_share_of_the_largest(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        crate::chat::stage(crate::chat::Moment::Shown109j);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let bars: Vec<gpui::Bounds<gpui::Pixels>> = (0..4)
            .map(|i| cx.debug_bounds(Box::leak(format!("compare-bar-{i}").into_boxed_str())).expect("a bar per item"))
            .collect();
        let w = |i: usize| f32::from(bars[i].size.width);
        for (i, v) in [14., 6., 21., 3.].into_iter().enumerate() {
            assert!((w(i) / w(2) - v / 21.).abs() < 0.01, "bar {i}: {} of {}", w(i), w(2));
            assert_eq!(bars[i].left(), bars[0].left(), "bar {i} starts in the bars' column");
        }
    }

    /// A rows card's cells line up under their head, each row one line of the same height (scene 109k: Folder, Files, Lines).
    #[gpui::test]
    fn a_rows_cards_cells_line_up_under_their_head(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        crate::chat::stage(crate::chat::Moment::Shown109k);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let at = |cx: &mut gpui::VisualTestContext, r: usize, c: usize| {
            cx.debug_bounds(Box::leak(format!("rows-cell-{r}-{c}").into_boxed_str())).unwrap_or_else(|| panic!("cell {r} {c}"))
        };
        for c in 0..3 {
            let head = at(cx, 0, c);
            for r in 1..=4 {
                let cell = at(cx, r, c);
                assert_eq!((cell.left(), cell.size.width), (head.left(), head.size.width), "cell {r} {c} under its head");
                // A body row's hairline sits above its cells, so rows match each other (the head has none).
                assert_eq!(cell.size.height, at(cx, 1, c).size.height, "row {r} is one line");
            }
        }
        assert!(cx.debug_bounds("rows-cell-5-0").is_none(), "four rows");
    }

    /// A shown card whose block draws its own frame gets no second one round it (BRAND: never a box inside a box).
    #[gpui::test]
    fn a_shown_card_that_frames_itself_is_one_box(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        for m in [crate::chat::Moment::Shown109j, crate::chat::Moment::Shown109k] {
            crate::chat::stage(m);
            let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
            cx.run_until_parked();
            let card = cx.debug_bounds("shown-card-2").expect("the shown card");
            let frame = cx.debug_bounds("block-frame").expect("its block's frame");
            // Contract change (genui slice 8): 109j's card has its action under the frame, so the frame is the card's
            // top, its whole width, and no inset; with no action (109k) it is the whole card.
            assert_eq!((frame.origin, frame.size.width), (card.origin, card.size.width), "its block's frame is the card");
            assert!(frame.size.height <= card.size.height);
        }
    }

    /// A links card's ticket in the person's thread scrolls the chat back to that ticket.
    #[gpui::test]
    fn a_ticket_link_scrolls_the_chat_to_its_ticket(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("doc-ticket-link"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            let scope = nova_data::sequence_core::threadtools::Scope { thread_id: t, pilot: "mate:ada".into(), read_only: false, on_its_own: false };
            let id = s.tool_tickets_create(&scope, "Fix the signup page", "Rename the plan.").unwrap()["ticket_id"].as_i64().unwrap();
            for n in 0..40 {
                s.add_message(t, if n % 2 == 0 { "user" } else { "assistant" }, "text", &format!("Step {n} of the launch.")).unwrap();
            }
            let w = nova_data::serde_json::json!({"type": "widget", "kind": "links", "data": {"items": [{"label": "The ticket", "href": format!("sequence://ticket/{id}")}]}});
            s.add_message(t, "agent", "widget", &w.to_string()).unwrap();
            t
        };
        let (_view, cx) = cx.add_window_view(|_, cx| {
            crate::chat::ThreadView::new(crate::chat::data::source(cx).thread(&crate::real::thread_key(t)), cx)
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("ticket-card").is_none(), "the ticket is far above the tail");
        let link = cx.debug_bounds("page-0-link-0").expect("the links card at the tail");
        cx.simulate_click(link.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("ticket-card").is_some(), "the chat scrolled back to the ticket");
    }

    /// The block kinds this renderer draws, in core's `PAGE_BLOCKS` order.
    const DRAWN: [&str; 22] = [
        "heading",
        "text",
        "controls",
        "stats",
        "trend",
        "compare",
        "rows",
        "table",
        "explorer",
        "chart",
        "checklist",
        "links",
        "sources",
        "image",
        "video",
        "pdf",
        "file",
        "web",
        "code",
        "quote",
        "divider",
        "drawing",
    ];

    /// The renderer draws every block kind core accepts on a page: a kind added to core needs its block here (and the
    /// pane test `a_page_opens_beside_the_chat_and_draws_every_block` proves each one draws).
    #[test]
    fn every_page_block_core_accepts_is_drawn() {
        assert_eq!(DRAWN, nova_data::sequence_core::artifacts::PAGE_BLOCKS);
        // Every card a chat draws is a show kind and a Page block.
        for k in super::CHAT_CARDS {
            assert!(
                nova_data::sequence_core::artifacts::SHOW_KINDS.contains(&k) && DRAWN.contains(&k),
                "{k}"
            );
        }
        // And every show kind that is not a page, setting card, or ask is a chat card.
        for k in nova_data::sequence_core::artifacts::SHOW_KINDS {
            assert!(
                super::CHAT_CARDS.contains(&k) || matches!(k, "page" | "voice_start" | "setting"),
                "{k} is shown but not drawn"
            );
        }
    }
}
