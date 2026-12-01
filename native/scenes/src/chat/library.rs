//! A Pilot's Library, the second tab of its Details pane: what this Pilot made or shared (core `pilot_library`: the
//! docs it wrote and the links it shared), newest first, each with its kind's icon, its name and when, opening on a
//! press. A search field stands over a long list. Empty, it is the kit's quiet empty state.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::sequence_core::library::LibraryItem;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_1, sp_12, sp_4};
use nova_kit::{u, ActiveTheme};

use super::details::{group, group_corners, row, ROW_H};
use super::view::ThreadView;
use crate::pages::home::data::DocRow;

/// The tabs under the Pilot's face and name.
pub const TABS: [&str; 2] = ["Details", "Library"];
/// A search field stands over the list past this many.
pub const SEARCH_PAST: usize = 12;
/// The search field's key.
pub const SEARCH: &str = "pilot-library";

/// What a row opens: a doc (as Home's Docs opens it) or a link (in the browser).
#[derive(Clone, Debug, PartialEq)]
pub enum Open {
    Doc(Box<DocRow>),
    Link(String),
}

/// One row: its kind's icon, its name and when it was made.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub icon: &'static str,
    pub name: SharedString,
    pub when: SharedString,
    pub open: Open,
}

/// The rows for `items` (already newest first), with when each was made as of `now`.
pub fn rows(items: Vec<LibraryItem>, roster: &[nova_data::sequence_core::teammates::Teammate], now: i64) -> Vec<Row> {
    use crate::pages::home::backend::since;
    items
        .into_iter()
        .filter_map(|i| {
            let when: SharedString = since(i.at, now).into();
            match (i.doc, i.url) {
                (Some(d), _) => {
                    let doc = crate::pages::home::real::docs(&[d], roster, now).pop()?;
                    Some(Row { icon: crate::pages::home::docs::kind_icon(doc.kind), name: doc.name.clone(), when, open: Open::Doc(Box::new(doc)) })
                }
                (None, Some(url)) => Some(Row { icon: "link", name: i.title.into(), when, open: Open::Link(url) }),
                (None, None) => None,
            }
        })
        .collect()
}

/// The Pilot's Library as the store has it now: none for a chat that is not a Pilot's or with no store.
pub fn load(v: &ThreadView, cx: &App) -> Vec<Row> {
    let Some(b) = crate::pages::home::backend::back(cx) else { return Vec::new() };
    let Some(pilot) = v.model.real.as_ref().and_then(|r| r.teammate.clone()) else { return Vec::new() };
    let (items, roster) = super::real::ui_read(&b.api, |s| (s.pilot_library(&pilot).unwrap_or_default(), s.teammates().unwrap_or_default()));
    rows(items, &roster, nova_data::now_ms())
}

/// The rows whose name has every word of `q`.
pub fn found(rows: &[Row], q: &str) -> Vec<Row> {
    rows.iter().filter(|r| nova_kit::controls::search_matches(q, &[r.name.as_ref()])).cloned().collect()
}

fn open(o: &Open, window: &mut Window, cx: &mut App) {
    match o {
        Open::Doc(d) => crate::pages::home::docs::open((**d).clone(), window, cx),
        Open::Link(url) => cx.open_url(url),
    }
}

/// The tab's body: the search field over a long list, the rows in one group, or the quiet empty state.
pub fn body(v: &ThreadView, _view: &Entity<ThreadView>, _window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    if v.details_library.is_empty() {
        return div()
            .debug_selector(|| "library-empty".into())
            .h(u(LIBRARY_EMPTY_H))
            .child(nova_kit::controls::empty_state("bookmark", "", None::<gpui::Div>, cx))
            .into_any_element();
    }
    let search = (v.details_library.len() > SEARCH_PAST).then(|| nova_kit::controls::search_input(SEARCH, "Search", cx));
    let q = nova_kit::controls::search_query(SEARCH, cx);
    let shown = found(&v.details_library, &q);
    let n = shown.len();
    let list = group(cx).debug_selector(|| "library-list".into()).children(shown.into_iter().enumerate().map(|(i, r)| {
        let what = r.open.clone();
        group_corners(row(format!("library-row-{i}"), i == 0, cx), i == 0, i + 1 == n)
            .id(gpui::ElementId::Name(format!("library-row-{i}").into()))
            .h(u(ROW_H))
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .on_click(move |_, window, cx| open(&what, window, cx))
            .child(nova_kit::icons::icon(r.icon, 16., t.text2))
            .child(label(r.name, Role::SECONDARY, t.text1).flex_1().min_w_0().pb(u(sp_1)).whitespace_nowrap().text_ellipsis().overflow_hidden())
            .child(label(r.when, Role::CAPTION, t.text3).flex_none().whitespace_nowrap())
    }));
    div().flex().flex_col().gap(u(sp_4)).children(search).when(n > 0, |d| d.child(list)).pb(u(sp_12)).into_any_element()
}

/// The empty Library's height: room for the kit's empty state under the tabs.
const LIBRARY_EMPTY_H: f32 = 240.0;
