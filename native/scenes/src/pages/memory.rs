//! Memory, the fourth view of Home's switch beside Home, Docs and Usage (memory matters a lot, and there is a personal
//! memory and a workspace-based one). Two sides, side by side:
//! Personal, what the person's Pilots remember about them and their work, which only they see; and the team
//! workspace's, what its members' Pilots share, with who can read it and who can add to it, from the people in it.
//! Every note says who added it, a person or a Pilot, and when. Hovered or focused, a note's row offers pin, move and
//! forget (Undo brings it back); opened, it shows where it came from and can be edited too. Moving it to the workspace
//! first says who will see it. The notes read as a list or as a graph of what they share.
//! The page has four parts under one switch (one page: Overview, Notes, Graph, Requests): Overview's
//! counts, chart and quiet Setup lines ([`overview`]); the notes on their two sides; the notes as a graph ([`graph`]);
//! and who asked memory what. Who may read and write is set once, in the access sheet the Access line opens: each
//! side's people, and each Pilot with a Read and a Write switch (Auto, the default, is both), which the core holds the
//! Pilot to wherever it is given or keeps notes; with them the dream's switch.
//! On the person's data it is the core's memory commands (`memapi`, read as "me"), read again on `memory://changed`;
//! a render has the sample's.

use std::path::Path;

use gpui::prelude::FluentBuilder;
use gpui::{div, px, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::sequence_core::memlayers::{Access, AccessRow, MatchKind, AUTO, UNUSED_DAYS};
use nova_kit::controls::{avatar, dialog, face_stack, hover_state, row_fade_listener, search_input, search_matches, search_query, stack_face, Button, ButtonKind, Segmented, StatusMark};
use nova_kit::controls::focus::KeyRing;
use nova_kit::icons::icon;
use nova_kit::overlays::{self, Overlay, Toast};
use nova_kit::typeface::{figures, label, Role};
use nova_kit::units::{radius, sp_2, sp_3, sp_4, sp_6, sp_7, sp_8};
use nova_kit::{u, ActiveTheme};
use nova_shell::HeaderTitle;

use super::home::{self, MEMORY_VIEW};
use super::settings::memory::{self as kept, Dreaming, Stored};
use super::settings::real::{self, Memory, NoteRow, PersonRow, TeamRow};
use super::settings::state::{self, ui, update};
use super::settings::system::{STAT_GAP, STAT_MIN_W};
use super::settings::ui::{face, group_fill, list_head, list_section, meta, row, tile, DETAIL_X};
use super::Page;

mod graph;
mod overview;
pub use graph::{cluster_of, depth, dot_size, layout, tilt, Cluster, Dot, GRAPH_H, GRAPH_MAX};
pub use overview::{access_line, counts, hits_word, kind_word, open_access, per_day, sources_line, when_word, LATEST, STATS};

/// The search field's key, and what the page says when the words are in no note.
pub const SEARCH: &str = "memory";
pub const NO_MATCH: &str = "No notes match";

/// The two sides, in the order their cards stand.
pub const SIDES: [&str; 2] = ["Personal", "Workspace"];

/// What Auto means, said where the Pilots' switches stand.
pub const AUTO_LINE: &str = "Every Pilot reads and adds until you turn it off.";

/// The page's four parts, in the order the switch shows them.
pub const PARTS: [&str; 4] = ["Overview", "Notes", "Graph", "Requests"];
/// The column's width, for the graph's first frame (before its canvas has been measured).
const COLUMN_W: f32 = home::COLUMN;

/// A note row's face: who added it, the size a two-line row's lead takes, its words one gap after it.
const FACE: f32 = 24.0;
const FACE_TITLE_X: f32 = FACE + sp_6;
/// A reader or a person row's mark, as the Tools page's Pilot rows place it.
const READER_MARK: f32 = 18.0;
const READER_MARK_X: f32 = 14.0;
const READER_TITLE_X: f32 = 44.0;
/// A side card's faces: one Pilot list face's square, three at most.
const STACK: f32 = 28.0;
/// The notes' search field at its widest, in the Notes head beside New note.
const SEARCH_W: f32 = 240.0;
/// The notes a side lists before Show all.
pub const SHOWN: usize = 50;
/// The open note's sheet: the settings sheets' top, a little wider for the note's words and its actions.
const ITEM: &str = "memory-item";
const ITEM_TOP: f32 = 90.0;
const ITEM_W: f32 = 520.0;
/// The open note's facts: the word, then its value at one column.
const FACT_X: f32 = 96.0;
const FACT_FACE: f32 = 16.0;

/// What the person's notes show under the search words `q`: the notes and the timeline lines the words are in. No
/// words: everything.
pub fn found(mut m: Memory, q: &str) -> Memory {
    m.notes.retain(|n| search_matches(q, &[n.text.as_ref(), n.topic.as_ref(), n.place.as_ref()]));
    m.timeline.retain(|(what, _)| search_matches(q, &[what.as_ref()]));
    m
}

/// The notes one side lists: Personal is every note no team workspace shares; the workspace side is `team`'s.
pub fn side(notes: &[NoteRow], team: Option<&str>, workspace: bool) -> Vec<NoteRow> {
    notes.iter().filter(|n| if workspace { team.is_some() && n.workspace.as_deref() == team } else { n.workspace.is_none() }).cloned().collect()
}

/// Who can read a team workspace's memory and who can add to it, from its people (a guest's Pilots read it, a guest
/// adds nothing): "5 can read, 4 can add".
pub fn reach(team: &TeamRow) -> String {
    let add = team.people.iter().filter(|p| !p.guest).count();
    format!("{} can read, {add} can add", team.people.len())
}

/// Who a note moved into `team` shows to, the person aside: "Priya Shah, Jonas Weber and Sam Ito will see it."
pub fn will_see(team: &TeamRow) -> String {
    let others: Vec<&str> = team.people.iter().filter(|p| p.id != real::ME).map(|p| p.name.as_ref()).collect();
    match others.as_slice() {
        [] => format!("Only you are in {}.", team.name),
        [one] => format!("{one} will see it."),
        [first @ .., last] if others.len() <= 4 => format!("{} and {last} will see it.", first.join(", ")),
        [a, b, rest @ ..] => format!("{a}, {b} and {} others will see it.", rest.len()),
    }
}

/// Whether the person is a guest in `team`: their Pilots read its memory, and they change nothing in it.
fn guest(team: Option<&TeamRow>) -> bool {
    team.and_then(|t| t.people.iter().find(|p| p.id == real::ME)).is_some_and(|p| p.guest)
}

/// Whether the person may move `n` to the other side: their own note or a Pilot's (never another person's), into a
/// workspace they can add to.
pub fn movable(n: &NoteRow, team: Option<&TeamRow>) -> bool {
    let theirs = !(n.owner.0 == "person" && n.owner.1 != real::ME);
    theirs && team.is_some() && !guest(team)
}

/// The name of whoever added `n`: "You", a person in the team, or a Pilot.
fn author(n: &NoteRow, team: Option<&TeamRow>, cx: &mut App) -> SharedString {
    let (kind, id) = &n.added_by;
    match kind.as_str() {
        "person" if id == real::ME => "You".into(),
        "person" => team.and_then(|t| t.people.iter().find(|p| &p.id == id)).map(|p| p.name.clone()).unwrap_or_else(|| id.clone().into()),
        _ => ui(cx).pilots().iter().find(|p| p.slug.as_ref() == id.as_str()).map(|p| p.name.clone()).unwrap_or_else(|| id.clone().into()),
    }
}

/// A person's face: the person here wears their own, another their colour in the workspace.
fn person_face(id: &str, name: &str, size: f32) -> AnyElement {
    let initials = if id == real::ME { nova_kit::platform::me().initials } else { nova_kit::marks::initials(name) };
    avatar(initials, size, crate::people::fill(id)).into_any_element()
}

/// A Pilot's face: the mark the sidebar drew for it, so it wears the same face here; else the settings' mark (a render).
fn pilot_face(id: &str, size: f32, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    match nova_kit::icons::known_pilot(id) {
        Some(m) => nova_kit::icons::mark(m, size, &t).into_any_element(),
        None => face(id, size, group_fill(&t), cx),
    }
}

/// The face of whoever added `n`: a person's disc, or the Pilot's mark.
fn author_face(n: &NoteRow, team: Option<&TeamRow>, size: f32, cx: &mut App) -> AnyElement {
    let (kind, id) = n.added_by.clone();
    if kind == "person" {
        return person_face(&id, &author(n, team, cx), size);
    }
    pilot_face(&id, size, cx)
}

/// A note row's second line: who added it, and where from.
fn byline(n: &NoteRow, team: Option<&TeamRow>, cx: &mut App) -> String {
    let who = author(n, team, cx);
    note_line(n, &who)
}

/// A note row's second line, in one order for every note: a fact's type, then where it came from (nothing for a note
/// typed into Memory), then who (`who`, or for a fact the Pilot of its exchange).
pub fn note_line(n: &NoteRow, who: &str) -> String {
    let kind = n.fact.as_deref().and_then(real::fact_word);
    let place = Some(n.place.as_ref()).filter(|p| !matches!(*p, "Memory" | ""));
    let who = match kind {
        Some(_) => n.from_pilot.as_deref().filter(|p| !p.is_empty()).unwrap_or(who),
        None => who,
    };
    let mut parts: Vec<&str> = kind.into_iter().chain(place).collect();
    parts.push(if !parts.is_empty() && who == "You" { "you" } else { who });
    parts.join(", ")
}

/// A searched note's byline: a note its words were found in by its topic alone shows that topic too, so the reason it
/// came back is on its row.
pub fn hit_byline(byline: String, topic: &str, hit: Option<&real::Hit>) -> String {
    match hit {
        Some(h) if h.words_in == "topic" && !topic.is_empty() => format!("{byline}, {topic}"),
        _ => byline,
    }
}

/// What a searched note's row says found it: an agent's aliases are never shown, so a hit by them alone says Alias,
/// not Keyword.
pub fn found_word(h: &real::Hit) -> Option<&'static str> {
    match (h.kind, h.words_in.as_str()) {
        (MatchKind::Keyword, "aliases") => Some("Alias"),
        (k, _) => overview::kind_word(k),
    }
}

/// The sample's notes and workspace (a render has no store): the sample notes, the workspace one shared in Harbor.
fn sample() -> (Vec<NoteRow>, Option<TeamRow>) {
    let notes = super::settings::data::MEMORY_NOTES
        .iter()
        .enumerate()
        .map(|(i, (text, pilot, layer, place, when, chained, fact))| {
            let by = pilot.map_or(("person".to_string(), real::ME.to_string()), |p| ("teammate".to_string(), p.to_string()));
            NoteRow {
                uid: format!("sample-{i}"),
                id: i as i64,
                text: (*text).into(),
                topic: SharedString::default(),
                pinned: false,
                place: (*place).into(),
                when: (*when).into(),
                pilot: pilot.map(str::to_string),
                layer: (*layer).into(),
                uses: 0,
                unverified: false,
                chained: *chained,
                workspace: (*layer == "Workspace").then(|| "harbor".to_string()),
                added_by: by.clone(),
                owner: by,
                thread: None,
                fact: fact.map(SharedString::from),
                from_pilot: fact.map(|_| "Scout".to_string()),
                from_turn: None,
            }
        })
        .collect();
    let people = super::settings::data::members()
        .into_iter()
        .map(|m| match m.role {
            "Owner" => PersonRow { id: real::ME.into(), name: "You".into(), guest: false },
            _ => PersonRow { id: m.name.to_string(), name: m.name, guest: m.role == "Guest" },
        })
        .collect();
    (notes, Some(TeamRow { id: "harbor".into(), name: "Harbor".into(), people }))
}

/// The notes and the team workspace the page draws: the person's, or the sample's.
fn read(cx: &mut App) -> (Vec<NoteRow>, Option<TeamRow>) {
    if ui(cx).real.is_none() {
        return sample();
    }
    let u = cx.global_mut::<state::Ui>();
    (u.memory().map(|m| m.notes).unwrap_or_default(), u.memory_team())
}

/// One side's card: its glyph and name, its count of notes, and who sees it. Pressing it shows its notes.
#[allow(clippy::too_many_arguments)] // one card, its parts named where they are drawn
fn side_card(i: usize, on: bool, glyph: &'static str, name: SharedString, count: Option<usize>, line: AnyElement, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let sel = format!("memory-side-{}", SIDES[i].to_lowercase());
    let n = count.map(|c| figures(c.to_string(), Role::STAT, t.text1).debug_selector({
        let sel = sel.clone();
        move || format!("{sel}-count")
    }));
    let card = tile(ElementId::Name(sel.clone().into()), on, window, cx)
        .size_full()
        .px(u(sp_8))
        .py(u(sp_7))
        .flex()
        .flex_col()
        .gap(u(sp_3))
        .when(count.is_some(), |d| d.on_click(move |_, w, cx| update(w, cx, |s| s.memory_scope = i)))
        .child(div().flex().items_center().gap(u(sp_4)).child(icon(glyph, 16., t.text2)).child(label(name, Role::NAME, t.text1)))
        .children(n)
        .child(line);
    div()
        .debug_selector(move || sel)
        .flex_grow(1.)
        .flex_basis(u(STAT_MIN_W))
        .min_w(u(STAT_MIN_W))
        .rounded(u(radius::CARD))
        .bg(group_fill(&t))
        .child(card)
}

/// The two sides side by side: Personal, only the person; the team workspace, its people's faces and who can read
/// and add. With no team workspace the second card makes one.
fn sides(scope: usize, personal: usize, shared: usize, team: Option<&TeamRow>, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let only = meta("Only you", cx).debug_selector(|| "memory-side-personal-reach".into()).into_any_element();
    let mine = side_card(0, scope == 0, "lock", SIDES[0].into(), Some(personal), only, window, cx);
    let theirs = match team {
        Some(team) => {
            let d = stack_face(STACK) - 3.;
            let faces: Vec<AnyElement> = team.people.iter().map(|p| person_face(&p.id, &p.name, d)).collect();
            let line = div()
                .flex()
                .items_center()
                .gap(u(sp_4))
                .child(face_stack(faces, STACK, group_fill(&t)))
                .child(meta(reach(team), cx).debug_selector(|| "memory-side-workspace-reach".into()))
                .into_any_element();
            side_card(1, scope == 1, "users", team.name.clone(), Some(shared), line, window, cx)
        }
        // Nothing to share with yet: the card makes the workspace the notes would be shared in.
        None => {
            let make = div().debug_selector(|| "memory-side-workspace-new".into()).child(
                Button::setting("memory-side-workspace-new", "New workspace", ButtonKind::Secondary)
                    .icon("plus")
                    .on_click(|_, w, cx| super::settings::navigate(nova_shell::Route::SettingsPage("workspaces".into()), w, cx)),
            );
            side_card(1, false, "users", SIDES[1].into(), None, make.into_any_element(), window, cx)
        }
    };
    div().debug_selector(|| "memory-sides".into()).flex().flex_wrap().gap(u(STAT_GAP)).child(mine).child(theirs)
}

/// New note, on the side the page shows (the sample's sheet draws and saves nothing).
fn new_button(team: Option<&TeamRow>, on_team: bool) -> Div {
    let team = team.map(|t| (t.id.clone(), t.name.clone()));
    div().debug_selector(|| "memory-new".into()).child(
        Button::setting("memory-new", "New note", ButtonKind::Secondary)
            .icon("plus")
            .on_click(move |_, w, cx| super::settings::memory_note::open(nova_data::api(cx), None, team.clone(), on_team, w, cx)),
    )
}

thread_local! {
    /// Scenes: the New note sheet opens once the page is drawn (the overlay layer cannot be asked mid-draw).
    static NOTE_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Scenes: the last dream's notes draw open.
    static DREAM_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Scenes: the access sheet opens once the page is drawn.
    static ACCESS_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Scenes: the page opens on its Requests part.
    static REQUESTS_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Scenes: a request's details open over the Requests part.
    static REQUEST_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Scenes: a fold's list opens over the Requests part.
    static FOLD_STAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Scenes: the page opens on its Requests part with the sample's fold of note changes open.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_fold() {
    REQUESTS_STAGE.with(|b| b.set(true));
    FOLD_STAGE.with(|b| b.set(true));
}

/// Scenes: the page opens on its Requests part with the sample's change open.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_request() {
    REQUESTS_STAGE.with(|b| b.set(true));
    REQUEST_STAGE.with(|b| b.set(true));
}

/// Scenes: the page opens on its Requests part (the sample's reads and Pilots' writes).
#[cfg(any(test, feature = "catalog"))]
pub fn stage_requests() {
    REQUESTS_STAGE.with(|b| b.set(true));
}

/// Scenes: the New note sheet opens once the page is drawn.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_note() {
    NOTE_STAGE.with(|b| b.set(true));
}

/// Scenes: the page draws with the last dream's notes open, as See notes leaves them.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_dream() {
    DREAM_STAGE.with(|b| b.set(true));
}

/// Scenes: the access sheet opens over the page.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_access() {
    ACCESS_STAGE.with(|b| b.set(true));
}

/// Whether a long side lists every note, not the first [`SHOWN`].
#[derive(Default)]
struct ShowAll(bool);
impl gpui::Global for ShowAll {}

/// Whether the last dream's notes are open under its row.
#[derive(Default)]
struct DreamShown(bool);
impl gpui::Global for DreamShown {}

/// Stops a press on a row's control from reaching the row (which opens the note).
fn swallow() -> Div {
    div().on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_mouse_up(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// One round 28 action with its name as a tooltip, under the handle `sel`.
fn action(sel: String, glyph: &'static str, tip: String, f: impl Fn(&mut Window, &mut App) + 'static) -> Div {
    let tip_id = ElementId::Name(format!("{sel}-tip").into());
    let button = Button::icon_only(ElementId::Name(sel.clone().into()), glyph).on_click(move |_, w, cx| f(w, cx));
    div().debug_selector(move || sel.clone()).child(div().id(tip_id).tooltip(nova_kit::overlays::Tooltip::text(tip)).child(button))
}

/// A note's own actions, each a round 28 button named `<at>-pin`, `<at>-move` and `<at>-forget`: pin or unpin, move to
/// the other side (when the person may: never another person's note), and forget, which Undo brings back. A guest in
/// the workspace changes nothing there.
fn note_actions(n: &NoteRow, team: Option<&TeamRow>, at: &str) -> Vec<Div> {
    let mut out = Vec::new();
    if n.workspace.is_some() && guest(team) {
        return out;
    }
    let (id, pinned) = (n.id, n.pinned);
    out.push(action(format!("{at}-pin"), "pin", if pinned { "Unpin" } else { "Pin" }.into(), move |w, cx| {
        act("Could not pin that note", w, cx, |api| real::pin(api, id, !pinned));
    }));
    if let Some(team) = team.filter(|_| movable(n, team)) {
        let (note, team) = (n.clone(), team.clone());
        let (to, glyph) = if n.workspace.is_some() { ("Move to Personal".to_string(), "lock") } else { (format!("Move to {}", team.name), "users") };
        out.push(action(format!("{at}-move"), glyph, to, move |w, cx| move_note(&note, &team, w, cx)));
    }
    let uid = n.uid.clone();
    out.push(action(format!("{at}-forget"), "trash", "Forget".into(), move |w, cx| forget(&uid, w, cx)));
    out
}

/// One note: who added it, its words on one line, who and where on the next; pinned is a mark, what found it when
/// searched (`kind`), the time at the end.
/// Hovered, or focused from the keyboard (Tab), its end holds its actions instead ([`note_actions`]), so nothing
/// common hides in a menu. Pressing the row, or Return on it, opens the note.
fn note_row(n: &NoteRow, team: Option<&TeamRow>, hit: Option<&real::Hit>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let uid = n.uid.clone();
    let at = format!("memory-note-{uid}");
    let hs = hover_state(ElementId::Name(format!("{at}-hover").into()), window, cx);
    let focus = window.use_keyed_state(ElementId::Name(format!("{at}-focus").into()), cx, |_, cx| cx.focus_handle().tab_stop(true).tab_index(0)).read(cx).clone();
    let acting = hs.read(cx).target() > 0.5 || focus.contains_focused(window, cx);
    let lead = author_face(n, team, FACE, cx);
    let unverified = n.unverified.then(|| StatusMark::neutral(format!("memory-unverified-{uid}"), "Unverified").into_any_element());
    let mut r = row(ElementId::Name(format!("memory-row-{uid}").into()), n.text.clone())
        .flush()
        .role(Role::BODY)
        .lead(lead, 0., FACE_TITLE_X)
        .sub(hit_byline(byline(n, team, cx), &n.topic, hit))
        .sub_meta()
        .when_some(unverified, |r, m| r.right(m));
    if acting {
        let sel = format!("{at}-actions");
        r = r.right(swallow().debug_selector(move || sel).flex().items_center().gap(u(sp_2)).children(note_actions(n, team, &at)));
    } else {
        let pin = n.pinned.then(|| {
            let sel = format!("memory-pinned-{uid}");
            div().debug_selector(move || sel).child(icon("pin", 12., t.text3)).into_any_element()
        });
        // Searched: what found the note, before its time.
        let found = hit.map(|h| {
            let sel = format!("memory-found-{uid}:{}", h.kind.as_str());
            let word = found_word(h);
            let word_sel = format!("memory-found-{uid}-word");
            div().debug_selector(move || sel).children(word.map(|w| label(w, Role::META, t.text2).debug_selector(move || word_sel))).into_any_element()
        });
        r = r.when_some(pin, |r, p| r.right(p)).when_some(found, |r, f| r.right(f)).right(meta(n.when.clone(), cx));
    }
    let (o, f) = (uid.clone(), focus.clone());
    let wid = ElementId::Name(at.clone().into());
    let wrap = div()
        .id(wid.clone())
        .debug_selector(move || at)
        .on_hover(row_fade_listener(hs))
        .on_key_down(move |e: &gpui::KeyDownEvent, w, cx| {
            if e.keystroke.key == "enter" && f.is_focused(w) {
                open_item(&o, w, cx);
            }
        })
        .child(r.on_click(move |_, w, cx| open_item(&uid, w, cx)));
    KeyRing::new(&wid, Some(focus), window, cx).on(wrap, radius::ROW, px(0.), &t).into_any_element()
}

/// The graph's lines: what two notes share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// Both came from the same chat.
    Channel,
    /// The same person or Pilot added both.
    Author,
    /// Both are on the same topic.
    Topic,
}

/// What joins the notes in the graph: for each thing notes share (the chat they came from, who added them, their
/// topic), each note to the one before it that shares it, so a group reads as a chain, not a tangle. A pair joined
/// once is not joined again.
pub fn links(notes: &[NoteRow]) -> Vec<(usize, usize, Link)> {
    type Key = fn(&NoteRow) -> Option<String>;
    let keys: [(Link, Key); 3] = [
        (Link::Channel, |n| n.thread.map(|t| t.to_string())),
        (Link::Author, |n| Some(format!("{}:{}", n.added_by.0, n.added_by.1))),
        (Link::Topic, |n| (!n.topic.is_empty()).then(|| n.topic.to_lowercase())),
    ];
    let mut out: Vec<(usize, usize, Link)> = Vec::new();
    for (kind, key) in keys {
        let mut last: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for (i, n) in notes.iter().enumerate() {
            let Some(k) = key(n) else { continue };
            if let Some(j) = last.insert(k, i) {
                if !out.iter().any(|(a, b, _)| (*a, *b) == (j, i)) {
                    out.push((j, i, kind));
                }
            }
        }
    }
    out
}

/// Which part of the page shows.
#[derive(Default)]
struct Part(usize);
impl gpui::Global for Part {}

/// Scenes and tests: the page opens on part `i` of [`PARTS`].
pub fn show_part(i: usize, cx: &mut App) {
    cx.default_global::<Part>().0 = i.min(PARTS.len() - 1);
}

/// How often a note was used, in words.
fn uses_word(n: i64) -> String {
    match n {
        0 => "Not used yet".into(),
        1 => "Used once".into(),
        n => format!("Used {n} times"),
    }
}

/// What the page search found, kept per words and notes so a frame does not search again: the notes best first, and
/// what found each.
#[derive(Default)]
struct Found {
    key: (String, u64),
    hits: Vec<real::Hit>,
}
impl gpui::Global for Found {}

/// The person's notes the words `q` find, best first, each with what found it: the core's ranking (the one a Pilot's
/// search and a turn's recall use) on the person's data; the sample's words matched plainly.
fn found_in(q: &str, notes: &[NoteRow], team: Option<&TeamRow>, cx: &mut App) -> Vec<real::Hit> {
    use std::hash::{Hash, Hasher};
    let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) else {
        return notes.iter().filter(|n| search_matches(q, &[n.text.as_ref(), n.topic.as_ref(), n.place.as_ref(), &author(n, team, cx)])).map(|n| real::Hit { uid: n.uid.to_string(), kind: MatchKind::Keyword, words_in: String::new() }).collect();
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for n in notes {
        (&n.uid, n.text.as_ref()).hash(&mut h);
    }
    let key = (q.to_string(), h.finish());
    if cx.default_global::<Found>().key != key {
        let hits = real::search_in(&api, q);
        *cx.default_global::<Found>() = Found { key, hits };
    }
    cx.default_global::<Found>().hits.clone()
}

/// The side's notes under their head (search and New note): the first [`SHOWN`] in a list, then Show all. Searched,
/// the notes the core's recall finds, best first, each saying what found it (keyword, vector or both). With none, the
/// head alone, its New note.
fn notes_section(notes: &[NoteRow], team: Option<&TeamRow>, on_team: bool, window: &mut Window, cx: &mut App) -> Div {
    if notes.is_empty() {
        return list_head("Notes", Some(new_button(team, on_team).into_any_element()), cx).debug_selector(|| "memory-notes".into());
    }
    let q = search_query(SEARCH, cx);
    let hint = if notes.len() == 1 { "Search 1 note".to_string() } else { format!("Search {} notes", notes.len()) };
    let tools = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(u(sp_4))
        .child(div().flex_1().min_w_0().max_w(u(SEARCH_W)).child(search_input(SEARCH, hint, cx)))
        .child(div().flex_none().child(new_button(team, on_team)));
    let shown: Vec<(&NoteRow, Option<real::Hit>)> = if q.trim().is_empty() {
        notes.iter().map(|n| (n, None)).collect()
    } else {
        found_in(&q, notes, team, cx).into_iter().filter_map(|h| notes.iter().find(|n| n.uid == h.uid).map(|n| (n, Some(h)))).collect()
    };
    let sec = list_section("Notes", Some(tools.into_any_element()), cx).debug_selector(|| "memory-notes".into());
    if shown.is_empty() {
        return sec.child(row("memory-none", NO_MATCH).flush().role(Role::BODY).title_color(cx.theme().text3));
    }
    let all = cx.default_global::<ShowAll>().0;
    let more = shown.len().saturating_sub(SHOWN);
    let mut sec = sec;
    for (n, kind) in shown.iter().take(if all { usize::MAX } else { SHOWN }) {
        sec = sec.child(note_row(n, team, kind.as_ref(), window, cx));
    }
    if more > 0 && !all {
        let show = div().debug_selector(|| "memory-more".into()).child(Button::setting("memory-more", format!("Show all {}", shown.len()), ButtonKind::Text).on_click(|_, w, cx| {
            cx.default_global::<ShowAll>().0 = true;
            w.refresh();
        }));
        sec = sec.child(row("memory-more-row", "").flush().right(show));
    }
    sec
}

/// Where a side's rows are named: Personal's `memory-`, the workspace's `memory-ws-` (both stand in the access sheet).
fn at_side(ws: Option<&str>) -> &'static str {
    if ws.is_some() {
        "memory-ws"
    } else {
        "memory"
    }
}

/// A side's access choice for `who` (a Pilot's slug, or `all`), showing `word`: `<side>-access-<who>`, its state
/// `<side>-access-<who>:<word>` (`reads-only`). A pick sets the Pilots in `pilots` (one, or every Pilot for All).
fn access_choice(who: &str, ws: Option<&str>, word: &'static str, pilots: Vec<String>) -> Div {
    let id = format!("{}-access-{who}", at_side(ws));
    let state = format!("{id}:{}", word.to_lowercase().replace(' ', "-"));
    let ws = ws.map(str::to_string);
    let options = ACCESS_CHOICES.iter().map(|w| SharedString::from(*w)).collect();
    let pick = crate::pages::settings::ui::choice_of(id.clone(), word, options).on_pick(move |w, win, cx| {
        let Some(a) = access_of(&w) else { return };
        let (ws, pilots) = (ws.clone(), pilots.clone());
        act("Could not change that", win, cx, move |api| pilots.iter().try_for_each(|p| real::set_access(api, ws.as_deref(), p, a)));
    });
    swallow().debug_selector(move || id).child(div().debug_selector(move || state).child(pick))
}

/// A Pilot's access in the access sheet, one choice each so it is easy to handle, in the words the
/// You row uses.
pub const ACCESS_CHOICES: [&str; 3] = ["Reads and adds", "Reads only", "Off"];
/// What All Pilots says when the Pilots on a side differ.
pub const ACCESS_MIXED: &str = "Mixed";

/// The read and write flags a choice holds the Pilot to.
pub fn access_of(word: &str) -> Option<Access> {
    match word {
        "Reads and adds" => Some(Access { read: true, write: true }),
        "Reads only" => Some(Access { read: true, write: false }),
        "Off" => Some(Access { read: false, write: false }),
        _ => None,
    }
}

/// A Pilot's access in words; a write-only grant (made before the choice) says so.
pub fn access_word(a: Access) -> &'static str {
    match (a.read, a.write) {
        (true, true) => "Reads and adds",
        (true, false) => "Reads only",
        (false, false) => "Off",
        (false, true) => "Adds only",
    }
}

/// All Pilots' word: theirs when they agree, Mixed when they differ.
pub fn all_word(all: &[Access]) -> &'static str {
    match all.first() {
        Some(a) if all.iter().all(|b| b == a) => access_word(*a),
        Some(_) => ACCESS_MIXED,
        None => access_word(AUTO),
    }
}

/// Who reads a side, and what each may do there (the access sheet has one per side): its people (Personal: only you; a workspace: each
/// person, a guest reading only), what Auto means, then All Pilots and each Pilot with its access choice, which the core
/// holds the Pilot to wherever it is given notes or keeps one. On Personal, each other grant follows, with Revoke.
fn who_reads(team: Option<&TeamRow>, s: &Stored, access: &[AccessRow], cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let me = [PersonRow { id: real::ME.into(), name: "You".into(), guest: false }];
    let (sel, people, title) = match team {
        Some(team) => ("memory-people", team.people.as_slice(), team.name.clone()),
        None => ("memory-readers", &me[..], SharedString::from(SIDES[0])),
    };
    let mut sec = list_section(title, None, cx).debug_selector(move || sel.into());
    let side = team.map(|t| t.id.clone());
    let pre = at_side(side.as_deref());
    for p in people {
        let can = if p.guest { "Guest, reads" } else { "Reads and adds" };
        sec = sec.child(
            row(format!("{pre}-person-{}", p.id), p.name.clone())
                .flush()
                .role(Role::BODY)
                .lead(person_face(&p.id, &p.name, READER_MARK), READER_MARK_X, READER_TITLE_X)
                .right(meta(can, cx)),
        );
    }
    if !s.readers.is_empty() {
        sec = sec.child(row(format!("{pre}-auto"), AUTO_LINE).flush().role(Role::SECONDARY).title_color(t.text2));
    }
    let of = |slug: &str| access.iter().find(|r| r.pilot == slug && r.workspace == side).map_or(AUTO, |r| r.access);
    if s.readers.len() > 1 {
        let all: Vec<Access> = s.readers.iter().map(|(slug, _, _)| of(slug)).collect();
        let every: Vec<String> = s.readers.iter().map(|(slug, _, _)| slug.to_string()).collect();
        sec = sec.child(
            row(format!("{pre}-reader-all"), "All Pilots")
                .flush()
                .role(Role::BODY)
                .lead(icon("users", READER_MARK, t.text2), READER_MARK_X, READER_TITLE_X)
                .right(access_choice("all", side.as_deref(), all_word(&all), every)),
        );
    }
    for (slug, name, _) in &s.readers {
        let choice = access_choice(slug, side.as_deref(), access_word(of(slug)), vec![slug.to_string()]);
        sec = sec.child(
            row(format!("{pre}-reader-{slug}"), name.clone())
                .flush()
                .role(Role::BODY)
                .lead(pilot_face(slug, READER_MARK, cx), READER_MARK_X, READER_TITLE_X)
                .right(choice),
        );
    }
    if team.is_some() {
        return sec;
    }
    for (i, g) in s.grants.iter().enumerate() {
        let g2 = g.clone();
        // Revoke cannot be undone from here (the grant was made elsewhere), so it asks first.
        let sel = format!("memory-revoke-{i}");
        let button = Button::setting(sel.clone(), "Revoke", ButtonKind::Text).on_click(move |_, w, cx| {
            let g3 = g2.clone();
            let go = move |w: &mut Window, cx: &mut App| {
                let e = ui(cx).real.as_ref().and_then(|r| real::revoke_grant(&r.api, &g3).err());
                update(w, cx, |s| s.memory_stale());
                if let Some(e) = e {
                    overlays::toast(Toast::error("Could not revoke that").detail(e), cx);
                }
            };
            let title = format!("Revoke {}'s access?", g2.bot);
            overlays::context::confirm("memory-revoke", title, None, "Revoke", true, go, w, cx);
        });
        let revoke = div().debug_selector(move || sel.clone()).child(button);
        sec = sec.child(
            row(format!("memory-grant-{i}"), g.bot.clone())
                .flush()
                .role(Role::BODY)
                .lead(icon("bot", READER_MARK, t.text2), READER_MARK_X, READER_TITLE_X)
                .detail_at(DETAIL_X, format!("{} {}", real::layer_label(&g.layer), g.layer_key))
                .right(revoke),
        );
    }
    sec
}

/// What a dream does, in the words its row says it.
pub fn dream_does() -> String {
    format!("A dream forgets notes past their date, repeats, and notes a run wrote that no chat used in {UNUSED_DAYS} days (never yours or a pinned one). Undo brings a dream's notes back.")
}

/// The dream row's name: how often it runs ("Dream daily", "Dream every 3 days").
fn dream_title(d: &Dreaming) -> String {
    match d.every.as_str() {
        "" => "Dream".into(),
        e => format!("Dream {}", e.to_lowercase()),
    }
}

/// Where the notes are kept: the store's files on one row, Show in Finder and Export acting on the folder they share.
fn storage(s: &Stored, home_dir: &Path, cx: &mut App) -> Option<Div> {
    let names: Vec<&str> = s.places.iter().map(|at| kept::file_name(at)).collect();
    if names.is_empty() {
        return None;
    }
    // The folder is the store's own parent when known, else the first file's parent (the sample).
    let folder = s.folder.as_ref().map(|f| kept::tilde(f, home_dir)).or_else(|| s.places.first().and_then(|at| at.rsplit_once(std::path::MAIN_SEPARATOR).map(|(p, _)| p.to_string())));
    let mut r = row("memory-store", names.join(", ")).role(Role::BODY);
    if let Some(at) = folder {
        r = r.detail_at(DETAIL_X, at);
    }
    // No folder (the sample, an in-memory store): no buttons. Export writes the whole store as a JSON file next to it.
    if let Some(dir) = s.folder.clone() {
        let open = dir.clone();
        let finder = div()
            .debug_selector(|| "memory-show-in-finder".into())
            .child(Button::setting("memory-show-in-finder", "Show in Finder", ButtonKind::Text).on_click(move |_, _, cx| cx.open_with_system(&open)));
        let export = div().debug_selector(|| "memory-export".into()).child(Button::setting("memory-export", "Export", ButtonKind::Text).on_click(move |_, w, cx| {
            match ui(cx).real.as_ref().map(|r| real::export_memory(&r.api, &dir)) {
                Some(Ok(p)) => overlays::toast(Toast::done(format!("Exported {p}")), cx),
                Some(Err(e)) => overlays::toast(Toast::error("Could not export memory").detail(e), cx),
                None => {}
            }
            update(w, cx, |s| s.memory_stale());
        }));
        r = r.right(finder).right(export);
    }
    Some(list_section("Storage", None, cx).debug_selector(|| "memory-storage".into()).child(r.flush()))
}

/// The open note's facts: a word, then its value at one column.
fn fact(sel: &'static str, word: &'static str, value: impl IntoElement, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .debug_selector(move || sel.into())
        .flex()
        .items_center()
        .child(div().flex_none().w(u(FACT_X)).child(label(word, Role::SECONDARY, t.text3)))
        .child(div().flex_1().min_w_0().flex().items_center().gap(u(sp_3)).child(value))
}

/// Runs `f` on the person's store, then reads the notes again; a refusal is said in a toast that begins `failed`.
fn act(failed: &'static str, w: &mut Window, cx: &mut App, f: impl FnOnce(&nova_data::Api) -> Result<(), String>) -> bool {
    let e = match ui(cx).real.as_ref() {
        Some(r) => f(&r.api).err(),
        None => None,
    };
    update(w, cx, |s| s.memory_stale());
    if let Some(e) = e {
        overlays::toast(Toast::error(failed).detail(e), cx);
        return false;
    }
    true
}

/// Moves `uid` to the other side and says so, with Undo taking it back. Into the workspace it asks first, naming
/// who will see it.
fn move_note(n: &NoteRow, team: &TeamRow, w: &mut Window, cx: &mut App) {
    let (uid, ws, name) = (n.uid.clone(), team.id.clone(), team.name.clone());
    if n.workspace.is_some() {
        overlays::close(w, cx);
        if act("Could not move that note", w, cx, |api| real::move_note(api, &uid, None)) {
            overlays::toast(
                Toast::done("Moved to Personal").action("Undo", None, move |w, cx| {
                    act("Could not move that note back", w, cx, |api| real::move_note(api, &uid, Some(&ws)));
                }),
                cx,
            );
        }
        return;
    }
    let go = move |w: &mut Window, cx: &mut App| {
        let (uid, ws) = (uid.clone(), ws.clone());
        if act("Could not move that note", w, cx, |api| real::move_note(api, &uid, Some(&ws))) {
            overlays::toast(
                Toast::done(format!("Moved to {name}")).action("Undo", None, move |w, cx| {
                    act("Could not move that note back", w, cx, |api| real::move_note(api, &uid, None));
                }),
                cx,
            );
        }
    };
    overlays::context::confirm("memory-move", format!("Move to {}?", team.name), Some(will_see(team).into()), "Move", false, go, w, cx);
}

/// Forgets `uid` (kept 30 days) and says so, with Undo bringing it straight back.
fn forget(uid: &str, w: &mut Window, cx: &mut App) {
    overlays::close(w, cx);
    let uid = uid.to_string();
    if act("Could not forget that note", w, cx, |api| real::forget(api, &uid)) {
        overlays::toast(
            Toast::done("Note forgotten").action("Undo", None, move |w, cx| {
                act("Could not bring that note back", w, cx, |api| real::restore(api, &uid));
            }),
            cx,
        );
    }
}

/// The open note's actions: Edit, and Accept on one a run wrote, then its own round actions as its row has them (pin,
/// move to the other side, forget). A guest in the workspace changes nothing there, and nobody moves another person's
/// note.
fn item_actions(n: &NoteRow, team: Option<&TeamRow>) -> Div {
    let fixed = n.workspace.is_some() && guest(team);
    let mut left = div().flex().items_center().gap(u(sp_4));
    if !fixed {
        let edit = n.clone();
        left = left.child(div().debug_selector(|| "memory-item-edit".into()).child(Button::setting("memory-item-edit", "Edit", ButtonKind::Secondary).icon("pencil").on_click(move |_, w, cx| {
            super::settings::memory_note::open(nova_data::api(cx), Some(edit.clone()), None, false, w, cx)
        })));
    }
    if n.unverified && !fixed {
        let uid = n.uid.clone();
        left = left.child(div().debug_selector(|| "memory-item-accept".into()).child(Button::decision("memory-item-accept", "Accept", false).on_click(move |_, w, cx| {
            act("Could not accept that note", w, cx, |api| real::accept(api, &uid));
        })));
    }
    let right = div().flex().items_center().gap(u(sp_2)).children(note_actions(n, team, "memory-item"));
    div().debug_selector(|| "memory-item-actions".into()).flex().items_center().justify_between().gap(u(sp_4)).child(left).child(right)
}

/// The open note, as the sheet draws it each frame from what the page last read: gone (forgotten elsewhere), nothing.
fn item(uid: &str, cx: &mut App) -> Option<AnyElement> {
    let (notes, team) = read(cx);
    let n = notes.into_iter().find(|n| n.uid == uid)?;
    let team = team.as_ref();
    let t = cx.theme().clone();
    let side = match (&n.workspace, team) {
        (Some(_), Some(team)) => team.name.clone(),
        _ => SharedString::from(SIDES[0]),
    };
    let who = author(&n, team, cx);
    let added = div().flex().items_center().gap(u(sp_3)).child(author_face(&n, team, FACT_FACE, cx)).child(label(format!("{who}, {}", n.when), Role::SECONDARY, t.text1));
    let sees = match (&n.workspace, team) {
        (Some(_), Some(team)) => reach(team),
        _ => "Only you".to_string(),
    };
    let from = n.thread.zip(Some(n.place.clone())).map(|(id, place)| {
        let place: SharedString = match &n.from_pilot {
            Some(p) => format!("{place}, {p}").into(),
            None => place,
        };
        let turn = n.from_turn;
        let link = Button::quiet_text("memory-item-source", place).on_click(move |_, w, cx| {
            overlays::close(w, cx);
            if let Some(api) = nova_data::api(cx) {
                if let Some(from) = turn.filter(|from| real::is_line_of(&api, id, *from)) {
                    cx.set_global(crate::chat::view::Landing { thread: id, from });
                }
                super::home::ui::go(crate::real::route_of(&api, id), w, cx);
            }
        });
        div().debug_selector(|| "memory-item-source".into()).child(link)
    });
    let mut facts = div().flex().flex_col().gap(u(sp_4));
    if let Some(word) = n.fact.as_deref().and_then(real::fact_word) {
        facts = facts.child(fact("memory-item-type", "Type", label(word, Role::SECONDARY, t.text1), cx));
    }
    facts = facts.child(fact("memory-item-added", "Added by", added, cx)).child(fact("memory-item-sees", "Seen by", label(sees, Role::SECONDARY, t.text1), cx));
    if let Some(from) = from {
        facts = facts.child(fact("memory-item-from", "From", from, cx));
    }
    facts = facts.child(fact("memory-item-used", "Used", label(uses_word(n.uses), Role::SECONDARY, t.text1), cx));
    let api = ui(cx).real.as_ref().map(|r| r.api.clone());
    let mut earlier = api.map(|a| real::chain(&a, uid)).unwrap_or_default();
    earlier.pop();
    let versions = (!earlier.is_empty()).then(|| {
        earlier.into_iter().fold(div().debug_selector(|| "memory-item-earlier".into()).flex().flex_col().gap(u(sp_2)).child(label("Earlier", Role::SECONDARY, t.text3)), |d, (text, at, _)| {
            d.child(label(format!("{text} ({at})"), Role::SECONDARY, t.text2).whitespace_normal())
        })
    });
    let body = dialog::body()
        .pb(u(dialog::PAD))
        .gap(u(sp_8))
        .child(label(n.text.clone(), Role::BODY, t.text1).whitespace_normal().debug_selector(|| "memory-item-text".into()))
        .child(facts)
        .children(versions)
        .child(item_actions(&n, team));
    Some(dialog::shell("memory-item", side, None, body, div(), cx).debug_selector(|| "memory-item-card".into()).into_any_element())
}

/// Opens note `uid` over the page: its words whole, who added it and when, where it came from, who sees it, how often
/// it was used, and what can be done with it.
pub fn open_item(uid: &str, window: &mut Window, cx: &mut App) {
    let uid = uid.to_string();
    // Opened counts as used, as a recall into a turn does (the graph sizes a dot by it).
    if let Some(api) = ui(cx).real.as_ref().map(|r| r.api.clone()) {
        let _ = real::opened(&api, &uid);
    }
    update(window, cx, |s| {
        s.memory_note = Some(uid.clone());
        s.memory_stale();
    });
    let sheet = Overlay::sheet(ITEM, ITEM_TOP, ITEM_W, move |_, cx| item(&uid, cx).unwrap_or_else(|| div().into_any_element())).on_close(|_, cx| {
        if cx.has_global::<state::Ui>() {
            cx.global_mut::<state::Ui>().memory_note = None;
        }
    });
    overlays::open(sheet, window, cx);
}

/// Memory's page: the header's switch on Memory, then the page's own switch over its four parts ([`PARTS`]).
pub fn page(window: &mut Window, cx: &mut App) -> Page {
    state::ensure(cx);
    if NOTE_STAGE.with(|b| b.replace(false)) {
        cx.default_global::<Part>().0 = 1;
        window.defer(cx, |w, cx| super::settings::memory_note::open(nova_data::api(cx), None, None, false, w, cx));
    }
    if DREAM_STAGE.with(|b| b.replace(false)) {
        cx.default_global::<DreamShown>().0 = true;
    }
    if ACCESS_STAGE.with(|b| b.replace(false)) {
        window.defer(cx, overview::open_access);
    }
    if REQUESTS_STAGE.with(|b| b.replace(false)) {
        cx.default_global::<Part>().0 = 3;
    }
    if REQUEST_STAGE.with(|b| b.replace(false)) {
        window.defer(cx, overview::open_sample_request);
    }
    if FOLD_STAGE.with(|b| b.replace(false)) {
        window.defer(cx, overview::open_sample_fold);
    }
    let (notes, team) = read(cx);
    // A render has no home; the sample's folder reads from its paths' parent.
    let home_dir = cx.try_global::<nova_data::Data>().map(|d| d.paths.home.clone()).unwrap_or_default();
    let told = if ui(cx).real.is_some() { cx.global_mut::<state::Ui>().stored(&home_dir) } else { None };
    let told = told.unwrap_or_else(|| kept::sample_stored(cx));
    let scope = if team.is_some() { ui(cx).memory_scope.min(1) } else { 0 };
    let tid = team.as_ref().map(|t| t.id.as_str());
    let (mine, shared) = (side(&notes, tid, false), side(&notes, tid, true));
    let part = cx.default_global::<Part>().0.min(PARTS.len() - 1);
    // Every part fits the page beside the sidebar, down to the smallest window, so none scrolls sideways.
    let width = home::ui::fit(home::COLUMN);
    let switch = Segmented::view("memory-part", PARTS, part).on_change(|i, w, cx| {
        cx.default_global::<Part>().0 = i;
        w.refresh();
    });
    let gap = |e: AnyElement| div().mt(u(sp_8)).child(e).into_any_element();
    let mut parts: Vec<AnyElement> = vec![];
    // The part's own count stands at the end of the switch's row (the tab names the part; no head repeats it), after
    // the part's filters when it has them.
    let mut count: Option<String> = None;
    let mut tools: Option<AnyElement> = None;
    match part {
        0 => {
            // Read each frame, as the open note's history is: a switch flipped elsewhere shows at once.
            let access = ui(cx).real.as_ref().map(|r| real::access(&r.api)).unwrap_or_default();
            // Both sides, newest first as the core gives them.
            let all: Vec<NoteRow> = notes.iter().filter(|n| n.workspace.is_none() || n.workspace.as_deref() == tid).cloned().collect();
            let seen = overview::Seen { notes: &all, mine: mine.len(), shared: shared.len(), team: team.as_ref(), told: &told, access: &access };
            parts.extend(overview::overview(seen, &home_dir, cx).into_iter().map(gap));
        }
        1 => {
            let shown = if scope == 1 { &shared } else { &mine };
            parts.push(gap(sides(scope, mine.len(), shared.len(), team.as_ref(), window, cx).into_any_element()));
            parts.push(gap(notes_section(shown, team.as_ref(), scope == 1, window, cx).into_any_element()));
        }
        2 => {
            let all: Vec<&NoteRow> = notes.iter().filter(|n| n.workspace.is_none() || n.workspace.as_deref() == tid).collect();
            count = Some(match all.len() {
                1 => "1 note".to_string(),
                n if n > GRAPH_MAX => format!("The newest {GRAPH_MAX} of {n} notes"),
                n => format!("{n} notes"),
            });
            parts.push(gap(graph_section(&all, team.as_ref(), window, cx).into_any_element()));
        }
        _ => {
            let (n, filters, list) = overview::requests_part(width, window, cx);
            (count, tools) = (Some(n), filters);
            parts.push(gap(list.into_any_element()));
        }
    }
    let head = div()
        .debug_selector(|| "memory-part".into())
        .flex()
        .items_center()
        .justify_between()
        // A narrow page puts the filters and the count on a line of their own under the switch.
        .flex_wrap()
        .gap(u(sp_4))
        .child(switch)
        .child(div().flex().flex_wrap().items_center().gap(u(sp_6)).children(tools).children(count.map(|c| meta(c, cx).debug_selector(|| "memory-part-count".into()))));
    parts.insert(0, head.into_any_element());
    let body = home::ui::column("memory-page", width, home::TOP, parts).into_any_element();
    Page { title: HeaderTitle::Custom(home::view_switch(MEMORY_VIEW, window, cx)), right: None, body }
}

/// The Graph part: the graph on its card; with no notes, says so.
fn graph_section(notes: &[&NoteRow], team: Option<&TeamRow>, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let card = super::settings::ui::group_card("memory-graph-section", cx);
    if notes.is_empty() {
        return card.child(row("memory-graph-none", "No notes yet").flush().role(Role::BODY).title_color(t.text3));
    }
    card.child(graph::graph(notes, team, window, cx))
}

#[cfg(test)]
mod tests {
    /// One choice per Pilot, so access is easy to handle, in the words the
    /// You row uses, each the read and write flags the core holds it to.
    #[test]
    fn each_access_choice_is_its_read_and_write_flags_and_all_pilots_says_mixed() {
        use nova_data::sequence_core::memlayers::Access;
        let (ra, ro, off) = (Access { read: true, write: true }, Access { read: true, write: false }, Access { read: false, write: false });
        assert_eq!(super::ACCESS_CHOICES, ["Reads and adds", "Reads only", "Off"]);
        for (w, a) in [("Reads and adds", ra), ("Reads only", ro), ("Off", off)] {
            assert_eq!(super::access_of(w), Some(a), "{w}");
            assert_eq!(super::access_word(a), w, "{w}");
        }
        assert_eq!(super::access_of("Mixed"), None);
        assert_eq!(super::all_word(&[ra, ra]), "Reads and adds");
        assert_eq!(super::all_word(&[off, off, off]), "Off");
        assert_eq!(super::all_word(&[ra, ro]), "Mixed", "Pilots that differ");
    }

    use super::*;

    fn team(people: &[(&str, &str, bool)]) -> TeamRow {
        TeamRow { id: "northwind".into(), name: "Northwind".into(), people: people.iter().map(|(id, name, guest)| PersonRow { id: (*id).into(), name: (*name).into(), guest: *guest }).collect() }
    }

    fn note(workspace: Option<&str>, owner: (&str, &str)) -> NoteRow {
        NoteRow {
            uid: "u".into(),
            id: 1,
            text: "t".into(),
            topic: SharedString::default(),
            pinned: false,
            place: "Memory".into(),
            when: "Now".into(),
            pilot: None,
            layer: "Personal".into(),
            uses: 0,
            unverified: false,
            chained: false,
            workspace: workspace.map(str::to_string),
            added_by: (owner.0.into(), owner.1.into()),
            owner: (owner.0.into(), owner.1.into()),
            thread: None,
            fact: None,
            from_pilot: None,
            from_turn: None,
        }
    }

    /// A note row's second line has one order whatever the note: its type when it is a fact, then where it came from,
    /// then who (the Pilot of the exchange for a fact); "you" in lower case once something stands before it.
    #[test]
    fn a_note_line_is_type_then_place_then_who() {
        let fact = NoteRow { place: "#site-launch".into(), fact: Some("feedback".into()), from_pilot: Some("Scout".into()), ..note(None, ("person", "me")) };
        assert_eq!(note_line(&fact, "You"), "Feedback, #site-launch, Scout");
        let pilots = NoteRow { place: "#site-launch".into(), ..note(None, ("teammate", "lead")) };
        assert_eq!(note_line(&pilots, "Lead"), "#site-launch, Lead");
        let dm = NoteRow { place: "DM".into(), ..note(None, ("person", "me")) };
        assert_eq!(note_line(&dm, "You"), "DM, you");
        assert_eq!(note_line(&note(None, ("person", "me")), "You"), "You", "typed into Memory: who added it alone");
    }

    /// The Workspace side says who can read and who can add from the people in it: a guest's Pilots read it, a guest
    /// adds nothing; moving a note there names who will see it, the person aside.
    #[test]
    fn the_workspace_says_who_reads_who_adds_and_who_will_see_a_move() {
        let nw = team(&[("me", "You", false), ("priya", "Priya Shah", false), ("jonas", "Jonas Weber", false), ("lena", "Lena Ortiz", false), ("sam", "Sam Ito", true)]);
        assert_eq!(reach(&nw), "5 can read, 4 can add");
        assert_eq!(will_see(&nw), "Priya Shah, Jonas Weber, Lena Ortiz and Sam Ito will see it.");
        assert_eq!(will_see(&team(&[("me", "You", false), ("priya", "Priya Shah", false)])), "Priya Shah will see it.");
        assert_eq!(will_see(&team(&[("me", "You", false)])), "Only you are in Northwind.");
        let many: Vec<(String, String)> = (0..6).map(|i| (format!("p{i}"), format!("P{i}"))).collect();
        let crowd = team(&std::iter::once(("me", "You", false)).chain(many.iter().map(|(a, b)| (a.as_str(), b.as_str(), false))).collect::<Vec<_>>());
        assert_eq!(will_see(&crowd), "P0, P1 and 4 others will see it.");
        assert_eq!(reach(&crowd), "7 can read, 7 can add");
    }

    /// Personal holds every note no team workspace shares; the Workspace side holds the shown workspace's; a note in
    /// another workspace is on neither. Nobody moves another person's note, a guest moves nothing, and with no team
    /// workspace there is nowhere to move to.
    #[test]
    fn the_sides_split_the_notes_and_say_who_may_move_one() {
        let mine = note(None, ("person", "me"));
        let shared = note(Some("northwind"), ("person", "priya"));
        let elsewhere = note(Some("acme"), ("person", "me"));
        let all = [mine.clone(), shared.clone(), elsewhere];
        assert_eq!(side(&all, Some("northwind"), false), vec![mine.clone()]);
        assert_eq!(side(&all, Some("northwind"), true), vec![shared.clone()]);
        assert!(side(&all, None, true).is_empty(), "no team workspace: no Workspace notes");
        let nw = team(&[("me", "You", false), ("priya", "Priya Shah", false)]);
        assert!(movable(&mine, Some(&nw)), "the person's own");
        assert!(movable(&note(None, ("teammate", "scout")), Some(&nw)), "a Pilot's");
        assert!(!movable(&shared, Some(&nw)), "another person's");
        assert!(!movable(&mine, None), "nowhere to go");
        let as_guest = team(&[("me", "You", true), ("priya", "Priya Shah", false)]);
        assert!(!movable(&mine, Some(&as_guest)), "a guest adds nothing to the workspace");
    }

    /// The graph joins notes by what they share (the chat they came from, who added them, their topic in any case),
    /// each to the one before it in its group; a pair joined once is not joined again, and a note that shares nothing
    /// stands alone.
    #[test]
    fn the_graph_joins_notes_that_share_a_chat_an_author_or_a_topic() {
        let mut a = note(None, ("person", "me"));
        a.thread = Some(7);
        let mut b = note(None, ("teammate", "scout"));
        (b.thread, b.topic) = (Some(7), "deploys".into());
        let mut c = note(None, ("teammate", "scout"));
        c.topic = "Deploys".into();
        let d = note(None, ("person", "priya"));
        let e = note(None, ("person", "me"));
        assert_eq!(links(&[a, b, c, d, e]), vec![(0, 1, Link::Channel), (1, 2, Link::Author), (0, 4, Link::Author)]);
        assert!(links(&[note(None, ("person", "me"))]).is_empty(), "one note: no lines");
    }

    /// What Auto means, said once at the top of a side's Pilots.
    #[test]
    fn what_auto_means_is_said_once() {
        // Contract change (one control per row): the switches say what a Pilot may do, so its row
        // has no words for it; one quiet line says what Auto means.
        assert_eq!(AUTO_LINE, "Every Pilot reads and adds until you turn it off.");
    }

    /// A note's second line is the same quiet line wherever it is drawn: the Overview's Recent rows draw it at the role
    /// the Notes part's rows do.
    #[gpui::test]
    fn recent_and_notes_draw_a_notes_line_alike(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let roles = |cx: &mut gpui::TestAppContext, part: usize, row: &str| {
            cx.update(|cx| show_part(part, cx));
            let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::sidebar::memory(), nova_shell::Chrome::Mac));
            vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
            vcx.run_until_parked();
            crate::pages::settings::ui::DRAWN_DETAILS.with(|d| d.borrow_mut().clear());
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            });
            let prefix = format!("{row}sample-0-detail");
            crate::pages::settings::ui::DRAWN_DETAILS.with(|d| d.borrow().iter().filter(|(sel, _, _)| *sel == prefix).map(|(_, _, r)| *r).collect::<Vec<_>>())
        };
        let recent = roles(cx, 0, "memory-recent-");
        let notes = roles(cx, 1, "memory-row-");
        assert!(!recent.is_empty() && !notes.is_empty(), "both parts draw the sample's first note: {recent:?} {notes:?}");
        assert_eq!(recent, notes, "the same role for the same line");
    }

    /// Who reads your notes, in the access sheet: each Pilot's row leads with its mark and a reader that is not a Pilot with the agent
    /// glyph, all the same size and with their names on one column.
    #[gpui::test]
    fn each_reader_wears_its_mark(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        stage_access();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::sidebar::memory(), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        for _ in 0..3 {
            nova_kit::motion::run_out();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            vcx.run_until_parked();
        }
        let at = |vcx: &mut gpui::VisualTestContext, s: String| vcx.debug_bounds(Box::leak(s.into_boxed_str())).unwrap_or_else(|| panic!("drawn"));
        let mut titles = Vec::new();
        for sel in ["memory-reader-researcher", "memory-reader-scout", "memory-reader-atlas", "memory-grant-0"] {
            let lead = vcx.debug_bounds(Box::leak(format!("{sel}-lead").into_boxed_str())).unwrap_or_else(|| panic!("{sel} leads with a mark"));
            let row = at(vcx, sel.to_string());
            assert!(lead.left() > row.left() && lead.right() < at(vcx, format!("{sel}-text")).left(), "{sel}: the mark sits before the name");
            titles.push(at(vcx, format!("{sel}-text")).left());
        }
        assert!(titles.windows(2).all(|w| w[0] == w[1]), "the names share one column: {titles:?}");
    }
}
