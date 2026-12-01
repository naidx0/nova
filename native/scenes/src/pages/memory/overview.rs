//! The Memory page's Overview and Requests, and the access sheet the Overview's Access line opens.
//! Overview: the counts (every one recomputable from the notes and the request log), the requests over the last 30
//! days, the latest searches and the newest notes, then one line each for who has access, the memory sources, how
//! search works and the dream, and where the notes are kept. Requests: who asked memory what, and what came back.
//! The access sheet: each Pilot's Read and Write switches on each side, and the dream's switch, set once.

use gpui::{div, AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::jiff;
use nova_data::sequence_core::memlayers::{AccessRow, MatchKind, Request, AUTO};
use nova_kit::controls::{dialog, Button, ButtonKind, Toggle};
use nova_kit::icons::icon;
use nova_kit::overlays::{self, Overlay, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_3, sp_4, sp_6, sp_7, sp_8};
use nova_kit::{u, ActiveTheme};

use super::kept::{self, Stored};
use super::{dream_does, dream_title, person_face, pilot_face, read, real, state, ui, who_reads, NoteRow, TeamRow, ITEM_TOP};
use crate::pages::home::chart;
use crate::pages::home::data::Range;
use crate::pages::settings::system::{STAT_GAP, STAT_MIN_W};
use crate::pages::settings::ui::{group_card, group_fill, list_section, meta, row, section_border, DETAIL_X};

/// The Overview's counts, in the order their cards stand.
pub const STATS: [&str; 5] = ["Notes", "Personal", "Workspace", "Searches this week", "Pilots reading"];
/// The latest searches and newest notes the Overview lists.
pub const LATEST: usize = 5;
/// The requests the Requests part lists (the log keeps up to the core's cap).
pub const REQUESTS_SHOWN: usize = 100;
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
        // A Pilot's write is in the log too (`wrote`), not a read: the chart counts reads.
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

/// What a Pilot's write did, in words: a new note, the same words kept again, or a note that replaced older ones on its
/// topic. `None` for a read.
pub fn wrote(via: &str) -> Option<&'static str> {
    match via {
        "write" => Some("added a note"),
        "keep" => Some("kept a note again"),
        "update" => Some("changed a note"),
        _ => None,
    }
}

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

/// The sample's requests, at fixed times before the sample's day.
fn sample_requests() -> Vec<Request> {
    use nova_data::sequence_core::memlayers::Asker;
    let end = jiff::civil::date(2026, 11, 29).at(15, 0, 0, 0).to_zoned(jiff::tz::TimeZone::system()).map(|z| z.timestamp().as_millisecond()).unwrap_or(0);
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
    let mut all: Vec<Request> = (0..24)
        .map(|i| {
            let (p, q, via, hits, remote, kind) = said[i % said.len()];
            Request { id: 100 - i as i64, at: end - (i as i64 * 29 % 23) * DAY_MS / 2 - i as i64 * 3_600_000, asker: Asker { kind: "pilot".into(), id: p.into() }, query: q.into(), hits, remote, kind, via: via.into(), note: None }
        })
        .collect();
    // Two writes among the reads, each naming a sample note.
    let wrote = |id: i64, p: &str, q: &str, via: &str, note: usize, back: i64| Request { id, at: end - back, asker: Asker { kind: "pilot".into(), id: p.into() }, query: q.into(), hits: 1, remote: 0, kind: MatchKind::None, via: via.into(), note: Some(format!("sample-{note}")) };
    all.insert(1, wrote(200, "scout", "deploy checklist: Run the smoke tests before every deploy.", "write", 0, 30 * 60_000));
    all.insert(3, wrote(201, "atlas", "release branches: Name them release/<version>.", "update", 1, 3 * 3_600_000));
    all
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
    let now = if ui(cx).real.is_some() { nova_data::now_ms() } else { reqs.first().map_or(0, |r| r.at) };
    let figures = counts(v.mine, v.shared, &reqs, now, reading);
    let stats = div().debug_selector(|| "memory-stats".into()).flex().flex_wrap().gap(u(STAT_GAP)).children((0..STATS.len()).map(|i| stat(i, figures[i], cx)));
    let searches: Vec<Request> = reqs.iter().filter(|r| r.via == "search").cloned().collect();
    let mut out: Vec<AnyElement> = vec![stats.into_any_element(), chart_card(&reqs, cx).into_any_element(), latest(&searches, cx).into_any_element(), recent(v.notes, v.team, cx).into_any_element()];
    out.extend(setup(v.told, v.access, &sources, vectors, cx).into_iter().map(IntoElement::into_any_element));
    out.extend(super::storage(v.told, home_dir, cx).map(IntoElement::into_any_element));
    out
}

/// The Requests part: one row per request, newest first: who asked, their words, a turn's recall or a search, what
/// came back and what found it, when. With it, its count for the part's row (the tab names the part; no head repeats it).
pub fn requests_part(cx: &mut App) -> (String, Div) {
    let reqs = requests(cx);
    let t = cx.theme().clone();
    let count = if reqs.len() == 1 { "1 request".to_string() } else { format!("{} requests", reqs.len()) };
    let mut sec = group_card("memory-requests", cx);
    if reqs.is_empty() {
        return (count, sec.child(row("memory-requests-none", "No requests yet").flush().role(Role::BODY).title_color(t.text3)));
    }
    for r in reqs.iter().take(REQUESTS_SHOWN) {
        let lead = asker_face(r, super::FACE, cx);
        let who = asker_name(r, cx);
        if let Some(did) = wrote(&r.via) {
            sec = sec.child(write_row(r, lead, format!("{who} {did}"), cx));
            continue;
        }
        let how = if r.via == "search" { "searched" } else { "recalled for a turn" };
        let words: SharedString = if r.query.is_empty() { "No words".into() } else { r.query.clone().into() };
        let kind = kind_word(r.kind).map(|w| {
            let sel = format!("memory-request-{}-kind:{}", r.id, r.kind.as_str());
            div().debug_selector(move || sel).child(label(w, Role::META, t.text2))
        });
        let end = div().flex().items_center().gap(u(sp_4)).child(meta(hits_word(r), cx)).children(kind).child(meta(real::when(r.at), cx));
        sec = sec.child(
            row(format!("memory-request-{}", r.id), words)
                .flush()
                .role(Role::BODY)
                .lead(lead, 0., super::FACE_TITLE_X)
                .sub(format!("{who} {how}"))
                .sub_meta()
                .right(end),
        );
    }
    (count, sec)
}

/// A Pilot's write: the note's words, who wrote it and what it did, the time; pressing it opens the note.
fn write_row(r: &Request, lead: AnyElement, by: String, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let words: SharedString = r.query.clone().into();
    let sel = format!("memory-request-{}-wrote:{}", r.id, r.via);
    let mark = div().debug_selector(move || sel).child(icon("pencil", 12., t.text3));
    let end = div().flex().items_center().gap(u(sp_4)).child(mark).child(meta(real::when(r.at), cx));
    let mut row = row(format!("memory-request-{}", r.id), words).flush().role(Role::BODY).lead(lead, 0., super::FACE_TITLE_X).sub(by).sub_meta().right(end);
    if let Some(uid) = r.note.clone() {
        row = row.chevron().on_click(move |_, w, cx| super::open_item(&uid, w, cx));
    }
    row.into_any_element()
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
    use nova_data::sequence_core::memlayers::Asker;

    fn req(at: i64, via: &str) -> Request {
        Request { id: 1, at, asker: Asker { kind: "pilot".into(), id: "scout".into() }, query: "q".into(), hits: 2, remote: 0, kind: MatchKind::Keyword, via: via.into(), note: None }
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
        assert_eq!([wrote("write"), wrote("update"), wrote("keep"), wrote("search")], [Some("added a note"), Some("changed a note"), Some("kept a note again"), None]);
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
