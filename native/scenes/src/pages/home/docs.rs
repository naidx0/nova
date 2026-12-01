//! 403 Docs: search, chat and sort selects, then the library: one card per doc and canvas, five to a row (review 6:
//! "like Claude's artifact library").

use std::rc::Rc;

use gpui::{
    div, AnyElement, App, Div, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{
    dialog, hover_mix, hover_state, mix, row_fade_listener, search_input, search_matches, search_query,
};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_4, sp_5, nav::ICON_GAP};
use nova_kit::{u, ActiveTheme};

use super::data::{DocKind, DocRow};
use super::ui::{clipped, column, glyph, go, select_menu, Menu, ROW};
use super::{update, HomeState, COLUMN, SELECTS, SORTS, TOP};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const DOCS_SEARCH_H: f32 = 34.;
const DOC_PREVIEW_MAX_H: f32 = 380.;
const DOC_PREVIEW_PAD: f32 = 12.;
const DOC_EMPTY_PAD: f32 = 24.;
/// A card's meta line: the card less its author's 14 px face and the gap after it.
const META_W: f32 = CARD_W - 14. - ICON_GAP;

/// Cards to a row.
pub const PER_ROW: usize = 5;
/// The gap between cards in a row, and between rows (the name and meta under a card need the extra room).
pub const LIB_GAP: f32 = 16.;
const LIB_ROW_GAP: f32 = 24.;
/// A card's width: five cards and four gaps fill the 880 column, in whole pixels so a row never runs over.
pub const CARD_W: f32 = ((COLUMN - LIB_GAP * (PER_ROW as f32 - 1.)) / PER_ROW as f32) as i32 as f32;
/// The thumbnail: 4:3 like the artifact library's, the card radius scaled down to its size.
const THUMB_H: f32 = 122.;
const THUMB_R: f32 = 14.;
/// The doc's page inside the thumbnail: inset on three sides, running off the bottom edge like a sheet in a tray.
const PAGE_INSET: f32 = 14.;
const PAGE_PAD: f32 = 10.;
const PAGE_R: f32 = 6.;
/// The page's words are a picture of the doc at a glance, not text to read, so they draw under the UI's 12.
const PAGE_TEXT: f32 = 10.;
const PAGE_LINE: f32 = 14.;
/// The page fades into the tray over the thumbnail's last stretch, where the sheet runs off its edge.
const FADE_H: f32 = 40.;
/// How far a hover moves the thumbnail's outline towards the strong border: a lift, not a selection.
const HOVER_EDGE: f32 = 0.45;
/// The kind's glyph when a doc has no words to show.
const KIND_GLYPH: f32 = 22.;
/// The name's top margin under the thumbnail (the meta goes the kit's detail gap under the name).
const NAME_GAP: f32 = 10.;

/// The rows after the chat filter and the sort (pure, for the tests).
pub fn visible(mut rows: Vec<DocRow>, chat: &str, sort: &str) -> Vec<DocRow> {
    match chat {
        "All chats" => {}
        "Direct" => rows.retain(|r| r.chat.starts_with("DM")),
        c => rows.retain(|r| r.chat.as_ref() == c),
    }
    match sort {
        "Name" => nova_data::sequence_core::sort::by(&mut rows, &|a, b| a.name.cmp(&b.name)),
        "Chat" => nova_data::sequence_core::sort::by(&mut rows, &|a, b| {
            a.chat
                .trim_start_matches('#')
                .cmp(b.chat.trim_start_matches('#'))
        }),
        _ => {}
    }
    rows
}

/// The search field's key, and what the table says when the words match nothing.
pub const SEARCH: &str = "docs";
pub const NO_MATCH: &str = "No docs match";

/// The rows the search words are in: a doc's name, its chat or who wrote it.
pub fn found(mut rows: Vec<DocRow>, q: &str) -> Vec<DocRow> {
    rows.retain(|r| {
        let by = r.by.name();
        search_matches(q, &[r.name.as_ref(), r.chat.as_ref(), by.as_ref()])
    });
    rows
}

pub(crate) fn kind_icon(k: DocKind) -> &'static str {
    match k {
        DocKind::Canvas => "layout",
        DocKind::Sheet => "table",
        DocKind::Spec => glyph("notepad", "file-text"),
        DocKind::Deck => "monitor",
        DocKind::Tool => nova_kit::icons::TOOLS_ICON,
        DocKind::Doc => "file-text",
        DocKind::Page => "globe",
    }
}

/// T26 (owner: "these are visual artifacts, but they're showing not like that"): where a page-kind artifact opens, the
/// thread's preview, which renders it; `None` for any other doc (it opens as its text).
pub fn page_route(d: &DocRow) -> Option<nova_shell::Route> {
    if d.kind != DocKind::Page {
        return None;
    }
    let (tid, _) = d.id.strip_prefix("artifact:")?.split_once(':')?;
    Some(crate::chat::items::artifact_route(
        tid.parse().ok()?,
        "html",
        std::path::Path::new(""),
    ))
}

/// A row's click: a page renders in the preview, anything else shows its text first.
pub fn open(d: DocRow, window: &mut Window, cx: &mut App) {
    match page_route(&d) {
        Some(to) => go(to, window, cx),
        None => preview(d, window, cx),
    }
}

/// The chat select's options: the sample's channels, or the chats the person's docs were written in (then Direct).
pub fn chats(s: &HomeState) -> Vec<SharedString> {
    if !s.real {
        return SELECTS[6]
            .1
            .iter()
            .map(|o| SharedString::from(*o))
            .collect();
    }
    let mut v: Vec<SharedString> = vec!["All chats".into()];
    for d in s.docs.iter().filter(|d| !d.chat.starts_with("DM, ")) {
        if !v.contains(&d.chat) {
            v.push(d.chat.clone());
        }
    }
    if s.docs.iter().any(|d| d.chat.starts_with("DM, ")) {
        v.push("Direct".into());
    }
    v
}

/// The chat picked, within the options there are now.
fn chat(s: &HomeState) -> (Vec<SharedString>, usize) {
    let o = chats(s);
    let i = s.picks[6].min(o.len() - 1);
    (o, i)
}

fn menu(s: &HomeState, id: &'static str, options: Vec<SharedString>, selected: usize) -> Menu {
    Menu {
        id,
        value: options
            .get(selected)
            .cloned()
            .unwrap_or_else(|| s.value(id).into()),
        options,
        selected,
        open: s.open_menu == Some(id),
        on_toggle: Rc::new(move |open, w, cx| update(w, cx, |s| s.open_menu = open.then_some(id))),
        on_pick: Rc::new(move |i, w, cx| update(w, cx, |s| s.pick(id, i))),
    }
}

fn toolbar(s: &HomeState, window: &mut Window, cx: &mut App) -> Div {
    let (options, i) = chat(s);
    let chats = menu(s, "docs-chat", options, i);
    let sorts = menu(
        s,
        "docs-sort",
        SORTS.iter().map(|o| SharedString::from(*o)).collect(),
        s.sort,
    );
    div()
        .flex()
        .items_center()
        .child(
            search_input(SEARCH, "Search docs and canvases", cx)
                .w(u(702.))
                .h(u(DOCS_SEARCH_H)),
        )
        .child(div().ml(u(sp_5)).child(select_menu(chats, window, cx)))
        .child(div().ml(u(sp_4)).child(select_menu(sorts, window, cx)))
}

/// A card's meta line: when it was last edited, then the chat it was written in.
pub fn meta(d: &DocRow) -> String {
    if d.chat.is_empty() {
        d.edited.to_string()
    } else {
        format!("{} in {}", d.edited, d.chat)
    }
}

/// A card's thumbnail: the doc's first lines on a page fading into the tray; the kind's glyph when it has no words.
fn thumbnail(d: &DocRow, i: usize, k: f32, cx: &App) -> Div {
    let t = cx.theme().clone();
    let thumb = div()
        .relative()
        .w(u(CARD_W))
        .h(u(THUMB_H))
        .rounded(u(THUMB_R))
        .overflow_hidden()
        .bg(t.fill)
        .border(u(1.))
        .border_color(mix(t.border_card, t.border_strong, k * HOVER_EDGE))
        .debug_selector(move || format!("doc-thumb-{i}"));
    if d.preview.trim().is_empty() {
        return thumb.flex().items_center().justify_center().child(icon(
            kind_icon(d.kind),
            KIND_GLYPH,
            t.text3,
        ));
    }
    let (head, rest) = d
        .preview
        .split_once('\n')
        .unwrap_or((d.preview.as_ref(), ""));
    let page = div()
        .absolute()
        .left(u(PAGE_INSET))
        .right(u(PAGE_INSET))
        .top(u(PAGE_INSET))
        .h(u(THUMB_H))
        .p(u(PAGE_PAD))
        .rounded(u(PAGE_R))
        .overflow_hidden()
        // The sheet is the ground colour on the grey tray: paper, not a filled card (UI-RULES 1 and 10).
        .bg(t.bg)
        .border(u(0.5))
        .border_color(t.hairline)
        .text_size(u(PAGE_TEXT))
        .line_height(u(PAGE_LINE))
        .child(
            div()
                .text_color(t.text1)
                .font_weight(FontWeight::MEDIUM)
                .child(head.to_string()),
        )
        .child(div().text_color(t.text3).child(rest.to_string()));
    let fade = div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(u(FADE_H))
        // Inside the 1 px outline, so its corners follow the thumbnail's (GPUI clips to the box, not its radius).
        .rounded_b(u(THUMB_R - 1.))
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(t.fill.opacity(0.), 0.),
            gpui::linear_color_stop(t.fill, 1.),
        ));
    thumb.child(page).child(fade)
}

/// One doc's card: its thumbnail, its kind and name, then who wrote it, when, and in which chat. A click opens it as
/// `open` does (a page renders, anything else shows its text first).
fn doc_card(
    d: DocRow,
    i: usize,
    pinned: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let id = ElementId::Name(format!("doc-{i}").into());
    let hs = hover_state(id.clone(), window, cx);
    let k = if pinned {
        1.0
    } else {
        hover_mix(&hs, window, cx)
    };
    let (name_sel, chat_sel, by_sel) = (
        format!("doc-name-{i}"),
        format!("doc-chat-{i}"),
        format!("doc-by-{i}"),
    );
    let name = div()
        .flex()
        .items_center()
        // BRAND 6: 10 between an icon and its word (it was 6).
        .gap(u(ICON_GAP))
        .child(
            div()
                .flex_none()
                .debug_selector(move || format!("doc-kind-{i}"))
                .child(icon(kind_icon(d.kind), 14., t.text2)),
        )
        .child(
            clipped(label(d.name.clone(), ROW, t.text1), CARD_W - 14. - ICON_GAP)
                .debug_selector(move || name_sel),
        );
    // A meta too long for its line breaks before "in", when and then where, rather than lose its chat's name to an
    // ellipsis (no Home label is cut) or break the name at its hyphen; the face stays on the first line.
    let said = meta(&d);
    let said = if d.chat.is_empty() || nova_kit::typeface::text_width(&said, Role::META, window) <= META_W {
        said
    } else {
        format!("{}\nin {}", d.edited, d.chat)
    };
    let words = label(said, Role::META, t.text3).whitespace_normal();
    let line = div()
        .flex()
        .items_start()
        .gap(u(ICON_GAP))
        .child(
            div()
                .flex_none()
                .h(u(nova_kit::typeface::line_px(Role::META)))
                .flex()
                .items_center()
                .debug_selector(move || by_sel)
                .child(d.by.glyph(14., &t)),
        )
        .child(words.w(u(META_W)).debug_selector(move || chat_sel));
    div()
        .id(id)
        .debug_selector(move || format!("doc-{i}"))
        .w(u(CARD_W))
        .flex_none()
        .flex()
        .flex_col()
        .cursor_pointer()
        .on_hover(row_fade_listener(hs))
        .child(thumbnail(&d, i, k, cx))
        .child(
            div()
                .mt(u(NAME_GAP))
                .child(nova_kit::controls::card::title_detail(name, Some(line))),
        )
        .on_click(move |_, w, cx| open(d.clone(), w, cx))
}

/// The library: the docs the chat select, the sort and the search words leave, five cards to a row.
fn library(s: &HomeState, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let (options, i) = chat(s);
    let q = search_query(SEARCH, cx);
    let rows = found(
        visible(s.docs.clone(), &options[i], s.value("docs-sort")),
        &q,
    );
    // Search words that match nothing say so; a chat with no docs shows nothing (minimal text, no "No docs yet").
    if rows.is_empty() && q.is_empty() {
        return div();
    }
    if rows.is_empty() {
        return div()
            .debug_selector(|| "docs-none".into())
            .py(u(DOC_EMPTY_PAD))
            .child(label(NO_MATCH, ROW, t.text3));
    }
    let cards: Vec<(usize, DocRow)> = rows.into_iter().enumerate().collect();
    let mut grid = div().flex().flex_col().gap(u(LIB_ROW_GAP));
    for chunk in cards.chunks(PER_ROW) {
        let mut line = div().flex().gap(u(LIB_GAP));
        for (i, d) in chunk {
            line = line.child(doc_card(
                d.clone(),
                *i,
                s.pinned_hover == Some(*i),
                window,
                cx,
            ));
        }
        grid = grid.child(line);
    }
    grid
}

/// The preview sheet's id.
pub const PREVIEW: &str = "doc-preview";

/// The doc's text from the person's store: the latest version of an artifact, or a canvas item's body; at most 6,000
/// characters. `None` on the sample or when nothing is stored.
pub fn content(id: &str, cx: &App) -> Option<String> {
    let api = nova_data::api(cx)?;
    let s = api.store.lock().ok()?;
    let text = if let Some(rest) = id.strip_prefix("artifact:") {
        let (tid, key) = rest.split_once(':')?;
        s.artifacts(tid.parse().ok()?)
            .ok()?
            .into_iter()
            .rev()
            .find(|a| a.key == key)?
            .content
    } else if let Some(uid) = id.strip_prefix("shared:") {
        s.doc(uid).ok()??.text
    } else {
        s.canvas_item(id.strip_prefix("canvas:")?.parse().ok()?)
            .ok()??
            .body
    };
    // A page reads as its words, not its markup or its blocks' JSON.
    let text = if text.trim_start().starts_with('<') {
        plain_text(&text)
    } else if text.trim_start().starts_with('{') && text.contains("\"blocks\"") {
        nova_data::sequence_core::docs::page_words(&text)
    } else {
        text
    };
    Some(match text.char_indices().nth(6000) {
        Some((i, _)) => text[..i].to_string(),
        None => text,
    })
}

/// An HTML page's words (`sequence_core::docs`, where the library's previews read pages too).
pub use nova_data::sequence_core::docs::plain_text;

/// What Send to carries for library doc `id`: an artifact (`artifact:<thread>:<key>`) goes as a copy; other docs
/// have no Send to yet.
pub fn send_payload(id: &str) -> Option<crate::chat::send_to::Payload> {
    let (tid, key) = id.strip_prefix("artifact:")?.split_once(':')?;
    Some(crate::chat::send_to::Payload::Artifact {
        from: tid.parse().ok()?,
        key: key.to_string(),
    })
}

/// A doc's preview in the one pop-up shell: its name, where and who, its text, and Open chat (when it was written in
/// one) beside Send to; the x closes it.
pub fn preview(d: DocRow, window: &mut Window, cx: &mut App) {
    let text = content(&d.id, cx);
    let sheet = nova_kit::overlays::Overlay::sheet(PREVIEW, 80., 640., move |_, cx| {
        use nova_kit::controls::card::{DECISION_PRIMARY_WEIGHT, DECISION_QUIET_WEIGHT, PILL_GAP};
        let t = cx.theme().clone();
        // The one pop-up foot: the primary first, the quiet action after it, stretched 60:40; the x closes it.
        let cell = |weight: f32| div().flex_1().flex_grow(weight).min_w_0().flex().relative();
        let mut actions = div().w_full().flex().items_center().gap(u(PILL_GAP));
        if let Some(to) = d.target() {
            let open = nova_kit::controls::Button::primary("doc-preview-open", "Open chat")
                .icon("arrow-up-right")
                .on_click(move |_, w, cx| {
                    nova_kit::overlays::close(w, cx);
                    go(to.clone(), w, cx)
                });
            actions = actions.child(cell(DECISION_PRIMARY_WEIGHT).debug_selector(|| "doc-preview-open".into()).child(open.fill()));
        }
        // Send to (pages-share-plan slice 4): a doc a Pilot made goes to a Pilot's DM or a group chat as a copy.
        if let Some(what) = send_payload(&d.id) {
            let slot = nova_kit::overlays::AnchorSlot::new();
            let at = slot.clone();
            let send = nova_kit::controls::Button::secondary(
                "doc-preview-send",
                crate::chat::send_to::LABEL,
            )
            .icon("share")
            .on_click(move |_, w, cx| {
                let Some(rect) = at.rect(cx) else { return };
                crate::chat::send_to::open(what.clone(), None, rect, w, cx);
            });
            actions = actions.child(cell(DECISION_QUIET_WEIGHT).debug_selector(|| "doc-preview-send".into()).child(send.fill()).child(slot.probe()));
        }
        let meta = [
            d.chat.to_string(),
            d.by.name().to_string(),
            d.edited.to_string(),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
        let body = match &text {
            Some(x) if !x.trim().is_empty() => div()
                .id("doc-preview-body")
                .debug_selector(|| "doc-preview-body".into())
                .max_h(u(DOC_PREVIEW_MAX_H))
                .overflow_y_scroll()
                .p(u(DOC_PREVIEW_PAD))
                .rounded(u(nova_kit::units::radius::CARD))
                .bg(t.fill)
                .text_size(u(Role::SECONDARY.size))
                .line_height(u(nova_kit::typeface::line_of(Role::SECONDARY)))
                .text_color(t.text1)
                .child(x.clone()),
            _ => div()
                .id("doc-preview-body")
                .child(label("No preview for this doc", ROW, t.text3)),
        };
        let foot = div().flex_none().p(u(dialog::PAD)).child(actions);
        dialog::shell("doc-preview", d.name.clone(), Some(meta.into()), dialog::body().child(body), foot, cx).into_any_element()
    });
    nova_kit::overlays::open(sheet, window, cx);
}

pub fn body(s: &HomeState, window: &mut Window, cx: &mut App) -> AnyElement {
    // No docs is an empty column (minimal text, no "No docs yet"); the switch above says which view this is.
    if s.docs.is_empty() {
        return column("home-docs", COLUMN, TOP, Vec::new()).into_any_element();
    }
    // 403: the toolbar is 34 tall and the library starts a card gap below it.
    let block = div()
        .flex()
        .flex_col()
        .gap(u(super::ui::CARD_GAP))
        .child(toolbar(s, window, cx))
        .child(library(s, window, cx));
    column("home-docs", COLUMN, TOP, vec![block.into_any_element()]).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A card's meta line: when, then where; a canvas note with no chat says only when.
    #[test]
    fn a_cards_meta_says_when_then_where() {
        let all = {
            use super::super::data::HomeSource;
            super::super::data::Fixtures.docs()
        };
        assert_eq!(meta(&all[0]), "2m ago in #site-launch");
        let mut note = all[0].clone();
        note.chat = "".into();
        assert_eq!(meta(&note), "2m ago");
    }

    /// Five cards and their gaps fill the column without running over it.
    #[test]
    fn five_cards_fill_the_column() {
        let row = CARD_W * PER_ROW as f32 + LIB_GAP * (PER_ROW as f32 - 1.);
        assert!(
            row <= COLUMN && COLUMN - row < PER_ROW as f32,
            "{row} in {COLUMN}"
        );
    }

    /// The search words narrow the table by name, chat or author.
    #[test]
    fn the_search_words_narrow_the_rows() {
        let all = {
            use super::super::data::HomeSource;
            super::super::data::Fixtures.docs()
        };
        assert_eq!(found(all.clone(), "").len(), 7, "no words: every doc");
        assert_eq!(
            found(all.clone(), "launch")
                .iter()
                .map(|r| r.name.as_ref())
                .collect::<Vec<_>>(),
            ["Launch brief", "Launch checklist", "Launch deck"]
        );
        assert_eq!(
            found(all.clone(), "scout")
                .iter()
                .map(|r| r.name.as_ref())
                .collect::<Vec<_>>(),
            ["App store listing"],
            "by who wrote it"
        );
        assert_eq!(
            found(all.clone(), "launch shipper")
                .iter()
                .map(|r| r.name.as_ref())
                .collect::<Vec<_>>(),
            ["Launch checklist"],
            "every word counts"
        );
        assert!(found(all, "nothing-like-this").is_empty());
    }

    #[test]
    fn the_chat_filter_and_sort_narrow_and_order_the_rows() {
        let all = {
            use super::super::data::HomeSource;
            super::super::data::Fixtures.docs()
        };
        assert_eq!(visible(all.clone(), "All chats", "Recent").len(), 7);
        let launch = visible(all.clone(), "#site-launch", "Recent");
        assert_eq!(
            launch.iter().map(|r| r.name.as_ref()).collect::<Vec<_>>(),
            ["Launch brief", "Launch checklist"]
        );
        assert_eq!(visible(all.clone(), "Direct", "Recent").len(), 1);
        let by_name = visible(all, "All chats", "Name");
        assert_eq!(by_name[0].name, "App store listing");
        assert!(by_name.windows(2).all(|w| w[0].name <= w[1].name));
    }
}
