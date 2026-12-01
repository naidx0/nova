//! Automations (SCREENS 301 to 312): the list and table, templates, the draft from a sentence, the
//! new-automation form for each trigger with its icon picker, the detail page and a run's log.
//!
//! Every page is a path under `Route::Automation` ("" is the list, "table", "templates", "draft",
//! "new/<trigger>", "new/<trigger>/icon", "detail/<id>", "run/<id>/<n>"), so the sidebar, the scene
//! registry and in-page links all navigate the same way. The state lives in one [`store::Store`].

pub mod data;
mod detail;
mod draft;
mod form;
mod list;
pub use list::open_row_menu as open_row_menu_at;
pub mod real;
pub mod store;
mod widgets;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_real;

use gpui::{App, Window};
use nova_shell::Route;

use self::data::TriggerKind;
use super::Page;
use crate::Nova;

/// What a path shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    List,
    Table,
    Templates,
    Draft,
    Describe,
    New { kind: TriggerKind, picker: bool },
    Detail(String),
    Run(String, usize),
}

impl View {
    pub fn parse(path: &str) -> View {
        let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
        match parts.as_slice() {
            ["table"] => View::Table,
            ["templates"] => View::Templates,
            ["draft"] => View::Draft,
            ["describe"] => View::Describe,
            ["new", k] => TriggerKind::from_slug(k).map(|kind| View::New { kind, picker: false }).unwrap_or(View::List),
            ["new", k, "icon"] => TriggerKind::from_slug(k).map(|kind| View::New { kind, picker: true }).unwrap_or(View::List),
            ["detail", id] => View::Detail((*id).to_string()),
            ["run", id, n] => n.parse().map(|n| View::Run((*id).to_string(), n)).unwrap_or(View::List),
            _ => View::List,
        }
    }

    pub fn path(&self) -> String {
        match self {
            View::List => String::new(),
            View::Table => "table".into(),
            View::Templates => "templates".into(),
            View::Draft => "draft".into(),
            View::Describe => "describe".into(),
            View::New { kind, picker: false } => format!("new/{}", kind.slug()),
            View::New { kind, picker: true } => format!("new/{}/icon", kind.slug()),
            View::Detail(id) => format!("detail/{id}"),
            View::Run(id, n) => format!("run/{id}/{n}"),
        }
    }
}

/// The route for an automations path ("" is the sidebar's Automations route).
pub fn route(path: &str) -> Route {
    if path.is_empty() {
        Route::Automations
    } else {
        Route::Automation(path.to_string().into())
    }
}

/// Navigate the window's root view to an automations path.
pub fn go(path: &str, window: &mut Window, cx: &mut App) {
    go_to(route(path), window, cx);
}

/// Navigate the window's root view to any route.
pub fn go_to(route: Route, window: &mut Window, cx: &mut App) {
    if let Some(Some(nova)) = window.root::<Nova>() {
        nova.update(cx, |v, cx| {
            v.route = route;
            cx.notify();
        });
    }
}

pub fn page(path: &str, window: &mut Window, cx: &mut App) -> Page {
    let store = store::store(cx);
    match View::parse(path) {
        View::List => list::list(&store, false, window, cx),
        View::Table => list::list(&store, true, window, cx),
        View::Templates => list::templates(&store, window, cx),
        View::Draft => draft::page(&store, window, cx),
        View::Describe => list::describe(&store, window, cx),
        View::New { kind, picker } => form::page(&store, kind, picker, window, cx),
        View::Detail(id) => detail::detail(&store, &id, window, cx),
        View::Run(id, n) => detail::run_log(&store, &id, n, window, cx),
    }
}
