//! The ACP registry on Settings > Agents > Add agent (Nov 20, OpenBot's install list): every agent the public registry
//! lists, as an open table under the Custom coding app card, each with Add. Add runs `Api::agent_add_registry` off the UI
//! thread (its runner on PATH, else its program for this computer, downloaded and checked), and the row says in words
//! what came of it: added, and whether its download had a checksum to match, or what stopped it.

use gpui::{div, App, Div, ElementId, Global, InteractiveElement, IntoElement, ParentElement, SharedString};
use nova_kit::controls::Button;
use nova_kit::typeface::{label, Role};
use nova_kit::ActiveTheme;

use super::clis;
use super::ui::{row, table, DETAIL_X};

/// One agent as the table lists it.
#[derive(Clone)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
}

/// The table's state: the list once read (Err keeps the words of why it could not be), which agent Add is working on,
/// and what the last Add said, by agent id.
#[derive(Default)]
pub struct Registry {
    pub list: Option<Result<Vec<Listed>, String>>,
    pub loading: bool,
    pub adding: Option<String>,
    pub said: Option<(String, bool, String)>,
}

impl Global for Registry {}

/// What a scene shows the table in (the `i-agent-new-registry*` stages), set before its window opens.
pub struct RegistryPose {
    pub list: Result<Vec<(&'static str, &'static str, &'static str, &'static str)>, &'static str>,
    pub adding: Option<&'static str>,
    pub said: Option<(&'static str, bool, &'static str)>,
}

thread_local! {
    static POSE: std::cell::RefCell<Option<RegistryPose>> = const { std::cell::RefCell::new(None) };
}

/// Pose the table for a scene; the table takes it when it is first drawn.
pub fn pose_registry(pose: RegistryPose) {
    POSE.with(|p| *p.borrow_mut() = Some(pose));
}

fn state(cx: &mut App) -> &mut Registry {
    if !cx.has_global::<Registry>() {
        let mut r = Registry::default();
        if let Some(p) = POSE.with(|p| p.borrow_mut().take()) {
            r.list = Some(
                p.list
                    .map(|l| l.into_iter().map(|(id, name, version, description)| Listed { id: id.into(), name: name.into(), version: version.into(), description: description.into() }).collect())
                    .map_err(String::from),
            );
            r.adding = p.adding.map(String::from);
            r.said = p.said.map(|(id, ok, w)| (id.to_string(), ok, w.to_string()));
        }
        cx.set_global(r);
    }
    cx.global_mut::<Registry>()
}

/// Read the registry once, off the UI thread, on the person's data. A scene without data keeps what it was posed with.
fn load(cx: &mut App) {
    let s = state(cx);
    if s.list.is_some() || s.loading {
        return;
    }
    s.loading = true;
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::rt::block_on(nova_data::Api::agent_registry()) });
    cx.spawn(async move |cx| {
        let read = task.await;
        cx.update(|cx| {
            let list = read.map(|l| l.into_iter().map(|a| Listed { id: a.id, name: a.name, version: a.version, description: a.description }).collect());
            let s = state(cx);
            (s.loading, s.list) = (false, Some(list));
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The words a finished Add leaves on its row.
pub fn added_words(name: &str, source: &str) -> String {
    // Brand rule 13: say what was done, what was skipped, and what to do next.
    match source {
        "unchecked" => format!("Added {name}. Its download was not checked: the list gives no checksum for it. Pick it in Runs on."),
        "checked" => format!("Added {name}. Its download matched the list's checksum. Pick it in Runs on."),
        _ => format!("Added {name}. Pick it in Runs on."),
    }
}

/// Add one agent: one at a time; the agent list reloads after a save, and any failure keeps its own words.
pub fn add(id: String, name: String, cx: &mut App) {
    let s = state(cx);
    if s.adding.is_some() {
        return;
    }
    (s.adding, s.said) = (Some(id.clone()), None);
    cx.refresh_windows();
    let ask = id.clone();
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::rt::block_on(nova_data::Api::agent_add_registry(ask)) });
    cx.spawn(async move |cx| {
        let done = task.await;
        cx.update(|cx| settle(id, done.map(|a| added_words(&name, a.source)), cx));
    })
    .detach();
}

/// What Add ended with, on its row.
pub fn settle(id: String, said: Result<String, String>, cx: &mut App) {
    let ok = said.is_ok();
    let s = state(cx);
    (s.adding, s.said) = (None, Some((id.clone(), ok, said.unwrap_or_else(|e| e))));
    if ok {
        clis::refresh_one(&id, cx);
    }
    cx.refresh_windows();
}

/// The table's title: the agents a person can add from the public list, beside the one they set up by hand.
pub const REGISTRY_TITLE: &str = "More coding apps";

/// The column the description starts in, right of the widest name.
pub const REGISTRY_DETAIL_X: f32 = DETAIL_X;

/// The registry table: one row per agent, its name, then its version and description in a column, then Add (or what
/// the last Add said). Read on first draw; before then, and when it cannot be read, one row says so.
pub fn registry_card(cx: &mut App) -> Div {
    use nova_kit::controls::ButtonKind;
    if nova_data::api(cx).is_some() {
        load(cx);
    }
    let t = cx.theme().clone();
    let (list, loading, adding, said) = {
        let s = state(cx);
        (s.list.clone(), s.loading, s.adding.clone(), s.said.clone())
    };
    // Brand rule 13: plain words, no jargon ("ACP registry" is the list's technical name).
    let mut card = table(REGISTRY_TITLE, cx);
    let note = |id: &'static str, words: String, c| row(id, words).flush().role(Role::BODY).title_color(c).last(true);
    let rows = match list {
        None if loading || nova_data::api(cx).is_some() => return card.child(note("registry-loading", "Getting the list of coding apps".into(), t.text3)),
        None => return card.child(note("registry-none", "The list of coding apps shows on your own data.".into(), t.text3)),
        Some(Err(e)) => return card.child(div().debug_selector(|| "registry-failed".into()).child(note("registry-failed-row", e, t.bad_text))),
        Some(Ok(rows)) if rows.is_empty() => return card.child(note("registry-empty", "There are no coding apps to add right now.".into(), t.text3)),
        Some(Ok(rows)) => rows,
    };
    let n = rows.len();
    for (i, a) in rows.into_iter().enumerate() {
        let sel = format!("registry-{}", a.id);
        let detail: SharedString = if a.description.is_empty() { a.version.clone().into() } else { format!("{}  {}", a.version, a.description).into() };
        let busy = adding.as_deref() == Some(a.id.as_str());
        let r = row(ElementId::Name(sel.clone().into()), a.name.clone()).flush().role(Role::BODY).last(i + 1 == n);
        // The last Add's words take the detail's place, on a line of their own under the name, so a long failure reads whole.
        let r = match said.as_ref().filter(|(id, _, _)| *id == a.id) {
            Some((_, ok, words)) => r.sub_lead(words.clone(), if *ok { t.ok } else { t.bad_text }).sub(""),
            None => r.detail_at(REGISTRY_DETAIL_X, detail),
        };
        let right: gpui::AnyElement = if busy {
            label("Adding", Role::SECONDARY, t.text3).into_any_element()
        } else {
            let (id, name) = (a.id.clone(), a.name.clone());
            let add_sel = format!("{sel}-add");
            let mut b = Button::setting(ElementId::Name(add_sel.clone().into()), "Add", ButtonKind::Secondary).icon("plus").on_click(move |_, _, cx| add(id.clone(), name.clone(), cx));
            if adding.is_some() {
                b = b.disabled();
            }
            div().debug_selector(move || add_sel.clone()).child(b).into_any_element()
        };
        card = card.child(div().debug_selector(move || sel.clone()).child(r.right(right)));
    }
    card
}
