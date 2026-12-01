//! The Memory page's Overview and Requests, and the access sheet the Overview's Access line opens.
//! Overview: the counts (every one recomputable from the notes and the request log), the requests over the last 30
//! days, the latest searches and the newest notes, then one line each for who has access, the memory sources, how
//! search works and the dream, and where the notes are kept. Requests: a table of what each Pilot did with memory
//! (when, who, the action, the notes, the chat it came from), filtered by Pilot and by action; a row opens its details.
//! The access sheet: each Pilot's Read and Write switches on each side, and the dream's switch, set once.

use gpui::{div, AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::jiff;
use nova_data::sequence_core::memlayers::{AccessRow, Asker, MatchKind, Request, RequestNote, AUTO};
use nova_kit::controls::{dialog, Button, ButtonKind, Toggle};
use nova_kit::icons::icon;
use nova_kit::overlays::{self, Overlay, Toast};
use nova_kit::typeface::{clip_line, label, Role};
use nova_kit::units::{sp_3, sp_4, sp_6, sp_7, sp_8};
use nova_kit::{u, ActiveTheme};

use super::kept::{self, Stored};
use super::{dream_does, dream_title, fact, person_face, pilot_face, read, real, state, ui, who_reads, NoteRow, TeamRow, ITEM_TOP};
use crate::pages::home::chart;
use crate::pages::home::data::Range;
use crate::pages::settings::system::{STAT_GAP, STAT_MIN_W};
use crate::pages::settings::ui::{choice_of, group_card, group_fill, list_section, meta, row, section_border, table_head, DETAIL_X, ROW_PAD};

/// The Overview's counts, in the order their cards stand.
pub const STATS: [&str; 5] = ["Notes", "Personal", "Workspace", "Searches this week", "Pilots reading"];
/// The latest searches and newest notes the Overview lists.
pub const LATEST: usize = 5;
/// The requests the Requests part lists (the log keeps up to the core's cap).
pub const REQUESTS_SHOWN: usize = 100;
/// The table's columns from the card's inner edge: When is the row's title, then Pilot, Action, Notes and Where, which
/// has the room left to the card's other inner edge.
const PILOT_X: f32 = 176.0;
const ACTION_X: f32 = 320.0;
const NOTES_X: f32 = 408.0;
const WHERE_X: f32 = 668.0;
const WHERE_W: f32 = crate::pages::home::COLUMN - 2. * ROW_PAD - WHERE_X;
/// The filters' first choices: no filter.
const ALL_PILOTS: &str = "All Pilots";
const ALL_ACTIONS: &str = "All actions";
/// The open request's sheet.
const REQUEST: &str = "memory-request";
/// The access sheet.
const ACCESS: &str = "memory-access-sheet";
const ACCESS_W: f32 = 560.0;
const ACCESS_BODY_H: f32 = 560.0;
const ACCESS_FADE: f32 = 32.0;
/// The chart card's plot height.
const CHART_H: f32 = 168.0;
/// A chart key's dot.
const KEY_DOT: f32 = 8.0;
const DAY_MS: i64 = 86_400_000;

/// The Overview's counts: every note the person sees on either side, each side's, the searches of the last 7 days (a
/// Pilot's memory search, not a turn's recall: those are the chart's), and the Pilots that may read Personal.
pub fn counts(mine: usize, shared: usize, reqs: &[Request], now_ms: i64, reading: usize) -> [usize; 5] {
    let week = reqs.iter().filter(|r| r.via == "search" && r.at > now_ms - 7 * DAY_MS).count();
    [mine + shared, mine, shared, week, reading]
}

/// The requests per day over `days` days ending `today` (oldest first): a turn's recall, and a Pilot's search. A
/// request is counted on the day it was made in `tz`.
pub fn per_day(reqs: &[Request], today: jiff::civil::Date, days: usize, tz: &jiff::tz::TimeZone) -> (Vec<f64>, Vec<f64>) {
    let (mut turns, mut searches) = (vec![0.0; days], vec![0.0; days]);
    for r in reqs {
        let Ok(at) = jiff::Timestamp::from_millisecond(r.at) else { continue };
        let Ok(back) = at.to_zoned(tz.clone()).date().until(today) else { continue };
        let back = back.get_days();
        if back < 0 || back as usize >= days {
            continue;
        }
        let i = days - 1 - back as usize;
        // A Pilot's write is in the log too ([`is_write`]), not a read: the chart counts reads.
        match r.via.as_str() {
            "search" => searches[i] += 1.0,
            "turn" => turns[i] += 1.0,
            _ => {}
        }
    }
    (turns, searches)
}

/// The Access line: how many Pilots read and write Personal, in words.
pub fn access_line(pilots: usize, reads: usize, writes: usize) -> String {
    match pilots {
        0 => "No Pilots yet".into(),
        n if reads == n && writes == n => format!("{n} {} read and write", if n == 1 { "Pilot" } else { "Pilots" }),
        n => format!("{reads} of {n} read, {writes} write"),
    }
}

/// The Sources line: the local store first, then each memory source switched on.
pub fn sources_line(sources: &[SharedString]) -> String {
    std::iter::once("Local").chain(sources.iter().map(|s| s.as_ref())).collect::<Vec<_>>().join(", ")
}

/// What found a request's or a note's hits, in the words the Search line uses (meaning search is the vectors); nothing
/// when nothing was found (its "0 notes" says so).
pub fn kind_word(k: MatchKind) -> Option<&'static str> {
    match k {
        MatchKind::Keyword => Some("Keyword"),
        MatchKind::Vector => Some("Meaning"),
        MatchKind::Both => Some("Both"),
        MatchKind::None => None,
    }
}

/// The actions a request can be, in the order the filter lists them: the log's word, then the table's.
pub const ACTIONS: [(&str, &str); 5] = [("search", "Searched"), ("turn", "Recalled"), ("write", "Added"), ("update", "Changed"), ("keep", "Kept")];

/// What a request did, in one word: a Pilot's search, a turn's recall, or a write (a new note, a note that replaced
/// older ones on its topic, the same words kept again).
pub fn action_word(via: &str) -> &'static str {
    ACTIONS.iter().find(|(v, _)| *v == via).map_or("Asked", |(_, w)| w)
}

/// The same, as the details' title says it.
fn action_line(via: &str) -> &'static str {
    match via {
        "search" => "Searched memory",
        "turn" => "Recalled for a turn",
        "write" => "Added a note",
        "update" => "Changed a note",
        "keep" => "Kept a note again",
        _ => "Asked memory",
    }
}

/// Whether the request wrote a note, not read.
pub fn is_write(via: &str) -> bool {
    matches!(via, "write" | "update" | "keep")
}

/// A row's Notes cell: the note a write touched (its topic and words), or how many notes a read gave. Never the words
/// asked: those are in the row's details.
pub fn notes_word(r: &Request) -> String {
    if is_write(&r.via) {
        r.query.clone()
    } else {
        hits_word(r)
    }
}

/// A row's Where cell: the chat the action came from, by name; else that the chat was deleted since, or that the log
/// kept none (a row from before it did, a search no chat ran).
pub fn where_word(r: &Request) -> &str {
    match (r.place.as_deref(), r.thread) {
        (Some(p), _) => p,
        (None, Some(_)) => "Deleted chat",
        (None, None) => "Not recorded",
    }
}

/// A row's When: the day and the time on the person's clock, since an audit reads by time and several rows share a
/// day: "Today, 12:00", "29 Nov, 12:00", and the year only when it is not this one ("29 Dec 2025, 12:00").
pub fn when_word(ms: i64, now: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (Some(t), Some(n)) = (nova_data::local_time(ms), nova_data::local_time(now)) else { return String::new() };
    let clock = nova_kit::platform::clock(t.3, t.4);
    let day = format!("{} {}", t.2, MONTHS[(t.1.clamp(1, 12) - 1) as usize]);
    match ((t.0, t.1, t.2) == (n.0, n.1, n.2), t.0 == n.0) {
        (true, _) => format!("Today, {clock}"),
        (false, true) => format!("{day}, {clock}"),
        (false, false) => format!("{day} {}, {clock}", t.0),
    }
}

/// The time the page reads its requests' times against: now, or the sample's day (a render's never moves).
fn requests_now(cx: &mut App) -> i64 {
    if ui(cx).real.is_some() {
        nova_data::now_ms()
    } else {
        sample_end()
    }
}

/// The rows the filters leave: one asker's (`who`), one action's (`via`, the log's word), or both; none is every row.
pub fn filtered<'a>(reqs: &'a [Request], who: Option<&Asker>, via: Option<&str>) -> Vec<&'a Request> {
    reqs.iter().filter(|r| who.is_none_or(|a| *a == r.asker) && via.is_none_or(|v| v == r.via)).collect()
}

/// The Requests filters: one asker's rows and one action's (the log's word); none is all.
#[derive(Default)]
struct Filters {
    who: Option<Asker>,
    via: Option<&'static str>,
}
impl gpui::Global for Filters {}

/// What came back for a request: its notes, and how many of them a memory source gave.
pub fn hits_word(r: &Request) -> String {
    let n = if r.hits == 1 { "1 note".to_string() } else { format!("{} notes", r.hits) };
    match r.remote {
        0 => n,
        k => format!("{n}, {k} from sources"),
    }
}

/// Who asked, by name: a Pilot by its name, the person as You.
fn asker_name(r: &Request, cx: &mut App) -> SharedString {
    match (r.asker.kind.as_str(), r.asker.id.as_str()) {
        ("person", real::ME) => "You".into(),
        ("pilot", id) => ui(cx).pilots().iter().find(|p| p.slug.as_ref() == id).map(|p| p.name.clone()).unwrap_or_else(|| id.to_string().into()),
        (_, id) => id.to_string().into(),
    }
}

fn asker_face(r: &Request, size: f32, cx: &mut App) -> AnyElement {
    match r.asker.kind.as_str() {
        "pilot" => pilot_face(&r.asker.id, size, cx),
        "person" => {
            let name = asker_name(r, cx);
            person_face(&r.asker.id, &name, size)
        }
        _ => icon("bot", size, cx.theme().text2).into_any_element(),
    }
}

/// The requests the page shows: the person's log, or the sample's (a render has no store).
pub fn requests(cx: &mut App) -> Vec<Request> {
    match ui(cx).real.as_ref() {
        Some(r) => real::requests(&r.api, 1000),
        None => sample_requests(),
    }
}

/// The sample's requests, at fixed times before the sample's day, each from one of the sample's chats and naming the
/// sample notes it read.
fn sample_requests() -> Vec<Request> {
    let end = sample_end();
    let said: [(&str, &str, &str, i64, i64, MatchKind); 8] = [
        ("scout", "deploy checklist for the web app", "turn", 3, 1, MatchKind::Both),
        ("atlas", "how do we name release branches", "search", 2, 0, MatchKind::Keyword),
        ("researcher", "pricing page copy tone", "turn", 4, 0, MatchKind::Vector),
        ("scout", "staging reset schedule", "search", 1, 0, MatchKind::Keyword),
        ("atlas", "design review screenshots", "turn", 2, 0, MatchKind::Both),
        ("researcher", "which package manager", "turn", 1, 0, MatchKind::Keyword),
        ("scout", "standup time", "search", 0, 0, MatchKind::None),
        ("atlas", "linter before push", "turn", 2, 0, MatchKind::Keyword),
    ];
    let places = ["#site-launch", nova_data::sequence_core::memlayers::DM_PLACE, "#launch-film"];
    let from = |i: usize| (Some(i as i64 % 3 + 1), Some(places[i % 3].to_string()));
    let mut all: Vec<Request> = (0..24)
        .map(|i| {
            let (p, q, via, hits, remote, kind) = said[i % said.len()];
            let (thread, place) = from(i);
            let notes = (0..hits as usize).map(|k| format!("sample-{}", (i + k) % 4)).collect();
            Request { id: 100 - i as i64, at: end - (i as i64 * 29 % 23) * DAY_MS / 2 - i as i64 * 3_600_000, asker: Asker { kind: "pilot".into(), id: p.into() }, query: q.into(), hits, remote, kind, via: via.into(), note: None, thread, place, notes }
        })
        .collect();
    // Two writes among the reads, each a sample note in its own words.
    let wrote = |id: i64, p: &str, via: &str, note: usize, back: i64| {
        let (thread, place) = (Some(note as i64 + 1), Some(crate::pages::settings::data::MEMORY_NOTES[note].3.to_string()));
        Request { id, at: end - back, asker: Asker { kind: "pilot".into(), id: p.into() }, query: crate::pages::settings::data::MEMORY_NOTES[note].0.into(), hits: 1, remote: 0, kind: MatchKind::None, via: via.into(), note: Some(format!("sample-{note}")), thread, place, notes: vec![] }
    };
    all.push(wrote(200, "scout", "write", 2, 30 * 60_000));
    all.push(wrote(SAMPLE_CHANGE, "atlas", "update", 3, 3 * 3_600_000));
    // Newest first, as the store gives them.
    nova_data::sequence_core::sort::by_key(&mut all, |r| std::cmp::Reverse((r.at, r.id)));
    all
}

/// The sample's day: the time its newest request was made.
fn sample_end() -> i64 {
    jiff::civil::date(2026, 11, 29).at(15, 0, 0, 0).to_zoned(jiff::tz::TimeZone::system()).map(|z| z.timestamp().as_millisecond()).unwrap_or(0)
}

/// The sample's change (its id), and the words it replaced.
const SAMPLE_CHANGE: i64 = 201;
const SAMPLE_BEFORE: &str = "Launch film due Nov 14";

/// The notes a request read or wrote, as they stand now: the store's, or the sample's (a render has no store).
fn request_notes(r: &Request, cx: &mut App) -> Vec<RequestNote> {
    if let Some(real) = ui(cx).real.as_ref() {
        return real::request_notes(&real.api, r.id);
    }
    let (notes, _) = read(cx);
    let before = (r.via == "update").then(|| SAMPLE_BEFORE.to_string());
    r.note
        .iter()
        .chain(&r.notes)
        .filter_map(|uid| notes.iter().find(|n| n.uid == *uid))
        .map(|n| RequestNote { uid: n.uid.clone(), topic: n.topic.to_string(), text: n.text.to_string(), gone: false, before: before.clone() })
        .collect()
}

/// One count's card, as Usage's stat cards stand.
fn stat(i: usize, value: usize, cx: &App) -> Div {
    let t = cx.theme().clone();
    let sel = format!("memory-stat-{i}:{value}");
    nova_kit::controls::card(cx)
        .bg(group_fill(&t))
        .border_color(section_border(&t))
        .debug_selector(move || sel)
        .flex_grow(1.)
        .flex_basis(u(STAT_MIN_W))
        .min_w(u(STAT_MIN_W))
        .px(u(nova_kit::controls::card::PAD))
        .py(u(sp_7))
        .flex()
        .flex_col()
        .gap(u(sp_3))
        .child(meta(STATS[i], cx))
        .child(nova_kit::typeface::figures(value.to_string(), Role::STAT, t.text1).whitespace_nowrap())
}

/// The requests over the last 30 days: a turn's recall and a Pilot's search, stacked, with their key.
fn chart_card(reqs: &[Request], cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let real = ui(cx).real.is_some();
    let today = if real { jiff::Zoned::now().date() } else { jiff::civil::date(2026, 11, 29) };
    let (turns, searches) = per_day(reqs, today, Range::Month.days() as usize, &jiff::tz::TimeZone::system());
    let layers = vec![
        chart::Layer { key: "turns".into(), name: "Turns".into(), colour: t.primary, days: turns },
        chart::Layer { key: "searches".into(), name: "Searches".into(), colour: t.iris, days: searches },
    ];
    let key = div().flex().items_center().gap(u(sp_8)).children(layers.iter().map(|l| {
        div().flex().items_center().gap(u(sp_3)).child(div().size(u(KEY_DOT)).rounded_full().bg(l.colour)).child(meta(l.name.clone(), cx))
    }));
    let fmt: fn(f64) -> String = |v| format!("{}", v.round() as i64);
    let plot = chart::plot(chart::Chart { id: "memory-chart", range: Range::Month, today, layers, fmt, height: CHART_H }, cx);
    nova_kit::controls::card(cx)
        .bg(group_fill(&t))
        .border_color(section_border(&t))
        .debug_selector(|| "memory-chart-card".into())
        .px(u(nova_kit::controls::card::PAD))
        .pt(u(sp_7))
        .pb(u(sp_4))
        .flex()
        .flex_col()
        .gap(u(sp_6))
        .child(div().flex().items_center().justify_between().child(meta("Requests, last 30 days", cx)).child(key))
        // The axis's last date is centred on the plot's right edge: room for its half.
        .child(div().pr(u(sp_8)).child(plot))
}

/// The latest searches: who asked, their words, when.
fn latest(reqs: &[Request], cx: &mut App) -> Div {
    let mut sec = list_section("Latest searches", None, cx).debug_selector(|| "memory-latest".into());
    if reqs.is_empty() {
        let t = cx.theme().clone();
        return sec.child(row("memory-latest-none", "No searches yet").flush().role(Role::BODY).title_color(t.text3));
    }
    for (i, r) in reqs.iter().take(LATEST).enumerate() {
        let lead = asker_face(r, super::READER_MARK, cx);
        let words: SharedString = if r.query.is_empty() { "No words".into() } else { r.query.clone().into() };
        sec = sec.child(
            row(format!("memory-latest-{i}"), words)
                .flush()
                .role(Role::BODY)
                .lead(lead, super::READER_MARK_X, super::READER_TITLE_X)
                .detail_at(DETAIL_X + 160., hits_word(r))
                .right(meta(real::when(r.at), cx)),
        );
    }
    sec
}

/// The newest notes, either side: pressing one opens it.
fn recent(notes: &[NoteRow], team: Option<&TeamRow>, cx: &mut App) -> Div {
    let mut sec = list_section("Recent notes", None, cx).debug_selector(|| "memory-recent".into());
    if notes.is_empty() {
        let t = cx.theme().clone();
        return sec.child(row("memory-recent-none", "No notes yet").flush().role(Role::BODY).title_color(t.text3));
    }
    for n in notes.iter().take(LATEST) {
        let uid = n.uid.clone();
        let lead = super::author_face(n, team, super::READER_MARK, cx);
        sec = sec.child(
            row(format!("memory-recent-{}", n.uid), n.text.clone())
                .flush()
                .role(Role::BODY)
                .lead(lead, super::READER_MARK_X, super::READER_TITLE_X)
                .right(meta(n.when.clone(), cx))
                .on_click(move |_, w, cx| super::open_item(&uid, w, cx)),
        );
    }
    sec
}

/// One quiet line of the Setup section: its word, what stands, and one action.
fn line(id: &'static str, word: &'static str, said: impl Into<SharedString>, action: Option<AnyElement>) -> crate::pages::settings::ui::Row {
    let r = row(id, word).flush().role(Role::BODY).detail_at(DETAIL_X, said);
    match action {
        Some(a) => r.right(a),
        None => r,
    }
}

fn text_button(id: &'static str, word: &'static str, f: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    div().debug_selector(move || id.into()).child(Button::setting(id, word, ButtonKind::Text).on_click(move |_, w, cx| f(w, cx))).into_any_element()
}

/// How many of the Pilots that read the notes may read, and may write, Personal.
fn personal_access(s: &Stored, access: &[AccessRow]) -> (usize, usize, usize) {
    let mut out = (s.readers.len(), 0, 0);
    for (slug, _, _) in &s.readers {
        let a = access.iter().find(|r| r.pilot == slug.as_ref() && r.workspace.is_none()).map_or(AUTO, |r| r.access);
        out.1 += a.read as usize;
        out.2 += a.write as usize;
    }
    out
}

/// The Setup lines: who has access (Change opens the sheet), the memory sources (Settings > Tools), how search works
/// (meaning search turns on in Settings > Developer), and the dream's last run (its notes open under it).
fn setup(s: &Stored, access: &[AccessRow], sources: &[SharedString], vectors: bool, cx: &mut App) -> Vec<Div> {
    let (n, reads, writes) = personal_access(s, access);
    let change = text_button("memory-access-change", "Change", |w, cx| open_access(w, cx));
    let manage = text_button("memory-sources-manage", "Manage", |w, cx| crate::pages::settings::navigate(nova_shell::Route::SettingsPage("tools".into()), w, cx));
    let search = if vectors { "Keyword and meaning search" } else { "Keyword search" };
    let turn_on = (!vectors).then(|| text_button("memory-search-on", "Turn on meaning search", |w, cx| crate::pages::settings::navigate(nova_shell::Route::SettingsPage("developer".into()), w, cx)));
    let mut sec = list_section("Setup", None, cx)
        .debug_selector(|| "memory-setup".into())
        .child(line("memory-access-line", "Access", access_line(n, reads, writes), Some(change)))
        .child(line("memory-sources", "Sources", sources_line(sources), Some(manage)))
        .child(line("memory-search-mode", "Search", search, turn_on));
    let d = &s.dream;
    let open = !d.notes.is_empty() && cx.default_global::<super::DreamShown>().0;
    let see = (!d.notes.is_empty()).then(|| {
        text_button("memory-dream-see", if open { "Hide notes" } else { "See notes" }, |w, cx| {
            let s = cx.default_global::<super::DreamShown>();
            s.0 = !s.0;
            w.refresh();
        })
    });
    let said = match (d.on, d.memory_line()) {
        (false, _) => "Off".to_string(),
        (true, l) if l.is_empty() => dream_title(d),
        (true, l) => l,
    };
    sec = sec.child(div().debug_selector(|| "memory-dream-line".into()).child(line("memory-dream", "Dream", said, see)));
    let mut out = vec![sec];
    if open {
        let undo = d.undo.map(|id| {
            div().debug_selector(|| "memory-dream-undo".into()).child(Button::setting("memory-dream-undo", "Undo", ButtonKind::Text).on_click(move |_, w, cx| {
                let e = ui(cx).real.as_ref().and_then(|r| real::undo_dream(&r.api, id).err());
                cx.default_global::<super::DreamShown>().0 = false;
                state::update(w, cx, |s| s.memory_stale());
                if let Some(e) = e {
                    overlays::toast(Toast::error("Could not undo that dream").detail(e), cx);
                }
            }))
        });
        let sec = list_section("Last dream", undo.map(|u| u.into_any_element()), cx).debug_selector(|| "memory-dream-notes".into());
        out.push(d.notes.iter().enumerate().fold(sec, |sec, (i, (text, why))| sec.child(row(format!("memory-dream-note-{i}"), text.clone()).flush().role(Role::BODY).right(meta(why.clone(), cx)))));
    }
    out
}

/// What the Overview shows.
pub struct Seen<'a> {
    pub notes: &'a [NoteRow],
    pub mine: usize,
    pub shared: usize,
    pub team: Option<&'a TeamRow>,
    pub told: &'a Stored,
    pub access: &'a [AccessRow],
}

/// The Overview, top to bottom: counts, the chart, latest searches, newest notes, Setup, then Storage.
pub fn overview(v: Seen, home_dir: &std::path::Path, cx: &mut App) -> Vec<AnyElement> {
    let reqs = requests(cx);
    let (sources, vectors) = match ui(cx).real.as_ref() {
        Some(r) => (real::memory_sources(&r.api), real::vectors_on(&r.api)),
        None => (vec![], false),
    };
    let (_, reading, _) = personal_access(v.told, v.access);
    let now = requests_now(cx);
    let figures = counts(v.mine, v.shared, &reqs, now, reading);
    let stats = div().debug_selector(|| "memory-stats".into()).flex().flex_wrap().gap(u(STAT_GAP)).children((0..STATS.len()).map(|i| stat(i, figures[i], cx)));
    let searches: Vec<Request> = reqs.iter().filter(|r| r.via == "search").cloned().collect();
    let mut out: Vec<AnyElement> = vec![stats.into_any_element(), chart_card(&reqs, cx).into_any_element(), latest(&searches, cx).into_any_element(), recent(v.notes, v.team, cx).into_any_element()];
    out.extend(setup(v.told, v.access, &sources, vectors, cx).into_iter().map(IntoElement::into_any_element));
    out.extend(super::storage(v.told, home_dir, cx).map(IntoElement::into_any_element));
    out
}

/// The filters at the end of the part's row: by Pilot (everyone in the log, by name) and by action.
fn filters(reqs: &[Request], who: Option<&Asker>, via: Option<&'static str>, cx: &mut App) -> Div {
    let mut askers: Vec<(SharedString, Asker)> = Vec::new();
    for r in reqs {
        if !askers.iter().any(|(_, a)| *a == r.asker) {
            askers.push((asker_name(r, cx), r.asker.clone()));
        }
    }
    nova_data::sequence_core::sort::by_key(&mut askers, |a| a.0.clone());
    let shown = who.and_then(|w| askers.iter().find(|(_, a)| a == w)).map_or(ALL_PILOTS.into(), |(n, _)| n.clone());
    let names = std::iter::once(SharedString::from(ALL_PILOTS)).chain(askers.iter().map(|(n, _)| n.clone())).collect();
    let by_pilot = choice_of("memory-requests-pilot", shown, names).tall().on_pick(move |name, w, cx| {
        cx.default_global::<Filters>().who = askers.iter().find(|(n, _)| *n == name).map(|(_, a)| a.clone());
        w.refresh();
    });
    let actions = std::iter::once(ALL_ACTIONS).chain(ACTIONS.iter().map(|(_, w)| *w)).map(SharedString::from).collect();
    let by_action = choice_of("memory-requests-action", via.map_or(ALL_ACTIONS, action_word), actions).tall().on_pick(|word, w, cx| {
        cx.default_global::<Filters>().via = ACTIONS.iter().find(|(_, w)| *w == &*word).map(|(v, _)| *v);
        w.refresh();
    });
    div()
        .flex()
        .items_center()
        .gap(u(sp_4))
        .child(div().debug_selector(|| "memory-requests-pilot".into()).child(by_pilot))
        .child(div().debug_selector(|| "memory-requests-action".into()).child(by_action))
}

/// The Requests part, an audit table: one row per action, newest first, all one height: when, the Pilot, what it did
/// (searched, recalled, added, changed, kept), the notes (how many a read gave, or the note a write touched) and the
/// chat it came from. The words asked are in the row's details ([`open_request`]), never its title. With it, the
/// part's count and its filters for the part's row (the tab names the part; no head repeats it).
pub fn requests_part(cx: &mut App) -> (String, Option<AnyElement>, Div) {
    let reqs = requests(cx);
    let t = cx.theme().clone();
    let (who, via) = {
        let f = cx.default_global::<Filters>();
        // A Pilot whose rows have all aged out filters nothing.
        (f.who.clone().filter(|w| reqs.iter().any(|r| r.asker == *w)), f.via)
    };
    let shown = filtered(&reqs, who.as_ref(), via);
    let count = match (shown.len(), reqs.len()) {
        (1, 1) => "1 request".to_string(),
        (n, all) if n == all => format!("{n} requests"),
        (n, all) => format!("{n} of {all} requests"),
    };
    let tools = (!reqs.is_empty()).then(|| filters(&reqs, who.as_ref(), via, cx).into_any_element());
    let mut sec = group_card("memory-requests", cx);
    if shown.is_empty() {
        let none = if reqs.is_empty() { "No requests yet" } else { "No requests match" };
        return (count, tools, sec.child(row("memory-requests-none", none).flush().role(Role::BODY).title_color(t.text3)));
    }
    sec = sec.child(table_head(&[(0., "When"), (PILOT_X, "Pilot"), (ACTION_X, "Action"), (NOTES_X, "Notes"), (WHERE_X, "Where")], cx).mx(u(ROW_PAD)));
    let now = requests_now(cx);
    // A cell's words end in an ellipsis at its column's edge.
    let fit = |l: Div| clip_line(l, 0.).w_auto().flex_shrink(1.).min_w_0();
    for r in shown.into_iter().take(REQUESTS_SHOWN) {
        let who = asker_name(r, cx);
        let pilot = div().min_w_0().flex().items_center().gap(u(sp_4)).child(div().flex_none().child(asker_face(r, super::READER_MARK, cx))).child(fit(label(who, Role::BODY, t.text1)));
        let sel = format!("memory-request-{}-action:{}", r.id, r.via);
        let action = label(action_word(&r.via), Role::BODY, t.text1).debug_selector(move || sel);
        let notes = fit(label(notes_word(r), Role::BODY, t.text2));
        let place = clip_line(label(where_word(r).to_string(), Role::BODY, t.text2), WHERE_W);
        let open = r.clone();
        sec = sec.child(
            row(format!("memory-request-{}", r.id), when_word(r.at, now))
                .flush()
                .role(Role::BODY)
                .title_color(t.text2)
                .col(PILOT_X, pilot)
                .col(ACTION_X, action)
                .col(NOTES_X, notes)
                .col(WHERE_X, place)
                .on_click(move |_, w, cx| open_request(&open, w, cx)),
        );
    }
    (count, tools, sec)
}

/// Opens request `r`'s details over the page: who did what, when and from which chat, the words asked and what found
/// the notes, then the notes it read or wrote (a change with the words it replaced). A note opens from there.
pub fn open_request(r: &Request, window: &mut Window, cx: &mut App) {
    let r = r.clone();
    overlays::open(Overlay::sheet(REQUEST, ITEM_TOP, super::ITEM_W, move |_, cx| request_sheet(&r, cx)), window, cx);
}

/// Scenes: the sample's change, open.
pub fn open_sample_request(window: &mut Window, cx: &mut App) {
    if let Some(r) = sample_requests().iter().find(|r| r.id == SAMPLE_CHANGE) {
        open_request(r, window, cx);
    }
}

/// The open request, as its sheet draws it each frame.
fn request_sheet(r: &Request, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let notes = request_notes(r, cx);
    let now = requests_now(cx);
    let wrote = is_write(&r.via);
    // Words that may run past one line wrap in the fact's column.
    let said = |s: String, ink| label(s, Role::SECONDARY, ink).whitespace_normal().flex_1().min_w_0();
    let pilot = div().flex().items_center().gap(u(sp_3)).child(asker_face(r, super::FACT_FACE, cx)).child(label(asker_name(r, cx), Role::SECONDARY, t.text1));
    // The chat opens from here while it is still there (a render has none to open).
    let place = match (r.thread, r.place.clone(), ui(cx).real.is_some()) {
        (Some(id), Some(name), true) => Button::quiet_text("memory-request-source", name)
            .on_click(move |_, w, cx| {
                overlays::close(w, cx);
                if let Some(api) = nova_data::api(cx) {
                    crate::pages::home::ui::go(crate::real::route_of(&api, id), w, cx);
                }
            })
            .into_any_element(),
        _ => label(where_word(r).to_string(), Role::SECONDARY, t.text1).into_any_element(),
    };
    let mut facts = div()
        .flex()
        .flex_col()
        .gap(u(sp_4))
        .child(fact("memory-request-pilot", "Pilot", pilot, cx))
        .child(fact("memory-request-when", "When", label(when_word(r.at, now), Role::SECONDARY, t.text1), cx))
        .child(fact("memory-request-where", "Where", place, cx));
    if !wrote {
        let words = if r.query.is_empty() { "No words".to_string() } else { r.query.clone() };
        facts = facts.child(fact("memory-request-asked", "Asked", said(words, t.text1), cx).items_start());
        if let Some(k) = kind_word(r.kind) {
            let sel = format!("memory-request-{}-kind:{}", r.id, r.kind.as_str());
            facts = facts.child(fact("memory-request-found", "Found by", label(k, Role::SECONDARY, t.text1).debug_selector(move || sel), cx));
        }
    }
    for n in notes.iter().filter(|_| r.via == "update") {
        if let Some(b) = &n.before {
            facts = facts.child(fact("memory-request-before", "Before", said(b.clone(), t.text2), cx).items_start());
        }
        facts = facts.child(fact("memory-request-after", "After", said(n.text.clone(), t.text1), cx).items_start());
    }
    let mut list = div().debug_selector(|| "memory-request-notes".into()).flex().flex_col().child(label(if wrote { "Note" } else { "Notes read" }, Role::SECONDARY, t.text3));
    for n in &notes {
        let uid = n.uid.clone();
        let line = row(format!("memory-request-note-{}", n.uid), n.text.clone()).flush().edge().role(Role::BODY);
        list = list.child(match n.gone {
            true => line.title_color(t.text2).right(meta("No longer kept", cx)),
            false => line.chevron().on_click(move |_, w, cx| super::open_item(&uid, w, cx)),
        });
    }
    // What the list leaves out, said plainly: a read lists at most the first notes it gave, and a note purged since
    // is gone from it.
    let listed = notes.len() as i64;
    let rest = match (wrote, r.hits) {
        (true, _) if listed == 0 => Some("This note is no longer kept.".to_string()),
        (true, _) => None,
        (false, 0) => Some("No notes matched.".to_string()),
        (false, _) if listed == 0 => Some("The notes were not recorded for this request.".to_string()),
        (false, hits) if hits > listed => Some(format!("{} more not listed", hits - listed)),
        _ => None,
    };
    let rest = rest.map(|s| label(s, Role::SECONDARY, t.text3).debug_selector(|| "memory-request-rest".into()));
    let body = dialog::body().pb(u(dialog::PAD)).gap(u(sp_8)).child(facts).child(list.children(rest));
    dialog::shell(REQUEST, action_line(&r.via), None, body, div(), cx).debug_selector(|| "memory-request-card".into()).into_any_element()
}

/// Opens the access sheet over the page.
pub fn open_access(window: &mut Window, cx: &mut App) {
    let sheet = Overlay::sheet(ACCESS, ITEM_TOP, ACCESS_W, |window, cx| access_sheet(window, cx));
    overlays::open(sheet, window, cx);
}

/// The access sheet: each side's people and Pilots with their Read and Write switches, then the dream's switch and
/// what a dream does.
fn access_sheet(_window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let (_, team) = read(cx);
    let home_dir = cx.try_global::<nova_data::Data>().map(|d| d.paths.home.clone()).unwrap_or_default();
    let told = if ui(cx).real.is_some() { cx.global_mut::<state::Ui>().stored(&home_dir) } else { None };
    let told = told.unwrap_or_else(|| kept::sample_stored(cx));
    let access = ui(cx).real.as_ref().map(|r| real::access(&r.api)).unwrap_or_default();
    let d = &told.dream;
    let switch = Toggle::new("memory-dream-switch", d.on).on_change(|on, w, cx| {
        if let Err(e) = kept::set_dream(on, cx) {
            overlays::toast(Toast::error("Could not change that").detail(e), cx);
        }
        w.refresh();
    });
    let dream = list_section("Dream", None, cx)
        .debug_selector(|| "memory-dream-set".into())
        .child(row("memory-dream-row", dream_title(d)).flush().role(Role::BODY).right(div().debug_selector(|| "memory-dream-switch".into()).child(switch)))
        .child(div().px(u(crate::pages::settings::ui::ROW_PAD)).pb(u(sp_4)).debug_selector(|| "memory-dream-does".into()).child(label(dream_does(), Role::META, t.text3).whitespace_normal()));
    let mut body = div().id("memory-access-body").debug_selector(|| "memory-access-body".into()).max_h(u(ACCESS_BODY_H)).overflow_y_scroll().px(u(dialog::PAD)).pt(u(dialog::GAP)).pb(u(ACCESS_FADE)).flex().flex_col().gap(u(sp_8));
    body = body.child(who_reads(None, &told, &access, cx));
    if let Some(team) = team.as_ref() {
        body = body.child(who_reads(Some(team), &told, &access, cx));
    }
    body = body.child(dream);
    div()
        .debug_selector(|| "memory-access-card".into())
        .relative()
        .flex()
        .flex_col()
        .child(dialog::head("memory-access", "Access", None, cx))
        // The foot's padding sits outside the scroll, so a long list scrolls inside it and its fade stays clear of the
        // sheet's round corners; the list ends a fade's height lower, so its last row scrolls clear of the fade.
        .child(div().pb(u(dialog::PAD)).child(div().relative().child(body).child(fade(&t))))
        .child(dialog::close("memory-access-close"))
        .into_any_element()
}

/// The access sheet's foot: its rows fade into the sheet's fill (raised) where the scroll cuts them, rather than stopping at an edge.
fn fade(t: &nova_kit::Theme) -> Div {
    let (clear, solid) = (t.raised.opacity(0.), t.raised);
    div()
        .debug_selector(|| "memory-access-fade".into())
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(u(ACCESS_FADE))
        .bg(gpui::linear_gradient(180., gpui::linear_color_stop(clear, 0.), gpui::linear_color_stop(solid, 1.)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(at: i64, via: &str) -> Request {
        Request { id: 1, at, asker: Asker { kind: "pilot".into(), id: "scout".into() }, query: "q".into(), hits: 2, remote: 0, kind: MatchKind::Keyword, via: via.into(), note: None, thread: None, place: None, notes: vec![] }
    }

    /// The counts add up from the notes and the log: the week is the last 7 days of searches (a turn's recall is not
    /// one).
    #[test]
    fn the_overview_counts_are_recomputable() {
        let now = 100 * DAY_MS;
        let reqs = [req(now - DAY_MS, "turn"), req(now - 6 * DAY_MS, "search"), req(now - 2 * DAY_MS, "search"), req(now - 8 * DAY_MS, "search")];
        assert_eq!(counts(4, 3, &reqs, now, 2), [7, 4, 3, 2, 2]);
    }

    /// Each request lands on its own day, oldest first, today last; turns and searches apart; older ones fall off.
    #[test]
    fn requests_per_day_land_on_their_day() {
        let tz = jiff::tz::TimeZone::UTC;
        let today = jiff::civil::date(2026, 11, 30);
        let ms = |d: i8, h: i8| jiff::civil::date(2026, 11, d).at(h, 0, 0, 0).to_zoned(tz.clone()).unwrap().timestamp().as_millisecond();
        let reqs = [req(ms(30, 9), "turn"), req(ms(30, 23), "search"), req(ms(29, 1), "turn"), req(ms(1, 1), "turn")];
        let (turns, searches) = per_day(&reqs, today, 30, &tz);
        assert_eq!((turns[29], searches[29], turns[28]), (1.0, 1.0, 1.0));
        assert_eq!(turns.iter().sum::<f64>() + searches.iter().sum::<f64>(), 4.0, "Nov 1 is the 30th day back, still in");
        let (old, _) = per_day(&[req(ms(1, 1), "turn")], jiff::civil::date(2026, 12, 1), 30, &tz);
        assert_eq!(old.iter().sum::<f64>(), 0.0, "31 days back is out");
    }

    /// A Pilot's write is in the log but not a read: the chart and the week's searches leave it out, and
    /// it says what it did in words.
    #[test]
    fn a_write_is_not_a_read() {
        let tz = jiff::tz::TimeZone::UTC;
        let today = jiff::civil::date(2026, 11, 30);
        let at = jiff::civil::date(2026, 11, 30).at(9, 0, 0, 0).to_zoned(tz.clone()).unwrap().timestamp().as_millisecond();
        let reqs = [req(at, "write"), req(at, "update"), req(at, "keep"), req(at, "search")];
        let (turns, searches) = per_day(&reqs, today, 30, &tz);
        assert_eq!((turns.iter().sum::<f64>(), searches.iter().sum::<f64>()), (0.0, 1.0));
        assert_eq!(counts(0, 0, &reqs, at + 1, 0)[3], 1);
        // Contract change: the table says each action in one word in its Action column (a write's row said "added a
        // note" on a second line).
        assert_eq!(["write", "update", "keep", "search", "turn"].map(action_word), ["Added", "Changed", "Kept", "Searched", "Recalled"]);
        assert_eq!(["write", "update", "keep", "search", "turn"].map(is_write), [true, true, true, false, false]);
    }

    /// The words asked are never in a row's cells: a read's Notes cell counts its notes and a write's names its note;
    /// Where says the chat, that it was deleted since, or that none was recorded.
    #[test]
    fn a_rows_cells_never_hold_the_words_asked() {
        let mut r = req(0, "search");
        r.query = "which package manager".into();
        (r.thread, r.place) = (Some(7), Some("#site-launch".into()));
        assert_eq!((action_word(&r.via), notes_word(&r), where_word(&r)), ("Searched", "2 notes".to_string(), "#site-launch"));
        r.place = None;
        assert_eq!(where_word(&r), "Deleted chat");
        r.thread = None;
        assert_eq!(where_word(&r), "Not recorded");
        let mut w = req(0, "update");
        (w.query, w.hits) = ("deploy window: Deploys go out on Tuesdays.".into(), 1);
        assert_eq!((action_word(&w.via), notes_word(&w)), ("Changed", "deploy window: Deploys go out on Tuesdays.".to_string()));
    }

    /// When says the day and the time on the person's clock: Today for today, the year only when it is another one.
    #[test]
    fn when_says_the_day_and_the_time() {
        let ms = |y: i16, mo: i8, d: i8, h: i8, m: i8| jiff::civil::date(y, mo, d).at(h, m, 0, 0).to_zoned(jiff::tz::TimeZone::system()).unwrap().timestamp().as_millisecond();
        let now = ms(2026, 11, 29, 15, 0);
        let clock = nova_kit::platform::clock;
        assert_eq!(when_word(ms(2026, 11, 29, 9, 5), now), format!("Today, {}", clock(9, 5)));
        assert_eq!(when_word(ms(2026, 11, 28, 23, 59), now), format!("28 Nov, {}", clock(23, 59)), "yesterday is a date");
        assert_eq!(when_word(ms(2025, 12, 31, 12, 0), now), format!("31 Dec 2025, {}", clock(12, 0)), "another year says so");
        assert_ne!(when_word(ms(2026, 11, 29, 9, 5), now), when_word(ms(2026, 11, 29, 9, 6), now), "two rows of one day read apart");
    }

    /// The filters narrow the rows to one Pilot's, one action's, or both; none is every row.
    #[test]
    fn the_filters_narrow_by_pilot_and_by_action() {
        let by = |id: &str, via: &str, n: i64| Request { id: n, asker: Asker { kind: "pilot".into(), id: id.into() }, ..req(0, via) };
        let reqs = [by("scout", "search", 1), by("atlas", "search", 2), by("scout", "write", 3), by("scout", "turn", 4)];
        let ids = |who: Option<&str>, via: Option<&str>| {
            let who = who.map(|id| Asker { kind: "pilot".into(), id: id.into() });
            filtered(&reqs, who.as_ref(), via).iter().map(|r| r.id).collect::<Vec<_>>()
        };
        assert_eq!(ids(None, None), [1, 2, 3, 4]);
        assert_eq!(ids(Some("scout"), None), [1, 3, 4]);
        assert_eq!(ids(None, Some("search")), [1, 2]);
        assert_eq!(ids(Some("scout"), Some("search")), [1]);
        assert!(ids(Some("atlas"), Some("write")).is_empty());
        assert_eq!(ACTIONS.map(|(_, w)| w), ["Searched", "Recalled", "Added", "Changed", "Kept"], "the action filter's order");
    }

    /// The quiet lines in words.
    #[test]
    fn the_setup_lines_say_access_sources_and_hits_in_words() {
        assert_eq!(access_line(4, 4, 4), "4 Pilots read and write");
        assert_eq!(access_line(1, 1, 1), "1 Pilot read and write");
        assert_eq!(access_line(4, 3, 4), "3 of 4 read, 4 write");
        assert_eq!(access_line(0, 0, 0), "No Pilots yet");
        assert_eq!(sources_line(&[]), "Local");
        assert_eq!(sources_line(&["Supermemory".into()]), "Local, Supermemory");
        let mut r = req(0, "turn");
        assert_eq!(hits_word(&r), "2 notes");
        r.remote = 1;
        assert_eq!(hits_word(&r), "2 notes, 1 from sources");
        assert_eq!(kind_word(MatchKind::Vector), Some("Meaning"), "the Search line's word for vectors");
        assert_eq!(kind_word(MatchKind::None), None, "0 notes says it");
    }
}
