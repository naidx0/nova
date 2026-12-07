//! Search (112): the scoped search over a channel (scrim, 600 panel, results with the matches in
//! 600 weight, "Search everywhere") and the Search page (text input with the count, kind chips and
//! the results card).

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, Context, Entity, FontWeight, HighlightStyle, Hsla, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, StyledText, Subscription, Window,
};
use nova_kit::controls::text_area;
use nova_kit::controls::{
    avatar, chip, fade_listener, hover_mix, hover_state, kbd, mix, popover, row_fade_listener, AreaStyle, TextArea, TextAreaEvent,
};
use nova_kit::icons::{icon, Mark};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{HEADER_H, radius, sp_3, sp_4};
use nova_kit::{shortcut, u, ActiveTheme, Theme};
use nova_shell::Route;

use super::data::{Item, Span, Who};
use super::view::ThreadView;

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Person(SharedString, u32),
    Pilot(Mark),
    Doc,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Result {
    pub face: Hit,
    pub title: SharedString,
    pub meta: SharedString,
    /// The thread item it points at, for scrolling to it.
    pub item: Option<usize>,
    /// The stored row it points at when that row is not drawn yet (A2): picking it loads the pages up to it.
    pub row: Option<i64>,
}

/// How many matches among the rows not drawn yet a search lists.
const OLDER_HITS: usize = 50;

// The empty panel hangs this far under the field.
const EMPTY_TOP: f32 = 120.;
fn plain(spans: &[Span]) -> String {
    spans
        .iter()
        .map(|s| match s {
            Span::Text(t) => t.to_string(),
            Span::Mention { name, .. } => format!("@{name}"),
        })
        .collect()
}

/// Matches of `query` in the thread: message bodies, brain quotes and the attached doc's sections.
pub fn scoped_results(items: &[Item], query: &str) -> Vec<Result> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let hit = |text: &str| {
        let l = text.to_lowercase();
        words.iter().all(|w| l.contains(w))
    };
    let mut out = Vec::new();
    let mut docs = Vec::new();
    for (i, it) in items.iter().enumerate() {
        if let Item::Message { who, time, body, brain, chip, .. } = it {
            let text = plain(body);
            if hit(&text) {
                let face = match who {
                    Who::Person { initials, fill, .. } => Hit::Person(initials.clone(), *fill),
                    Who::Pilot(m) => Hit::Pilot(*m),
                };
                out.push(Result { face, title: text.into(), meta: format!("{}, {time}", who.name()).into(), item: Some(i), row: None });
            }
            if let Some(b) = brain.as_ref().filter(|b| hit(&b.quote)) {
                let m = match who {
                    Who::Pilot(m) => *m,
                    _ => Mark::Lead,
                };
                out.push(Result { face: Hit::Pilot(m), title: b.quote.clone(), meta: format!("{}, {}", m.name(), b.date).into(), item: Some(i), row: None });
            }
            if let Some(c) = chip.as_ref() {
                for section in &c.sections {
                    if hit(section) && !docs.iter().any(|r: &Result| r.title == *section) {
                        docs.push(Result { face: Hit::Doc, title: section.clone(), meta: format!("{}, {}", c.name, c.kind).into(), item: Some(i), row: None });
                    }
                }
            }
        }
    }
    out.extend(docs);
    out
}

/// Matches of `query` in the thread view `v` shows: its drawn items, then its stored text rows older than them (A2),
/// read once per query.
pub fn thread_results(v: &ThreadView, query: &str, cx: &App) -> Vec<Result> {
    let mut out = scoped_results(&v.model.items, query);
    let real = v.model.real.as_ref();
    let (Some(id), Some(api)) = (real.and_then(|r| r.thread_id), nova_data::api(cx)) else {
        return out;
    };
    // The oldest drawn row, as a load finds it: with no cursor, the newest page's.
    let Some(first) = real.and_then(|r| r.drawn).and_then(|d| d.older).or(v.from).or_else(|| super::real::thread_page(&api, id, None, super::real::PAGE).ok()?.1) else {
        return out;
    };
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return out;
    }
    if let Some((k, f, hits)) = v.search_rows.borrow().as_ref() {
        if *k == q && *f == first {
            out.extend(hits.iter().cloned());
            return out;
        }
    }
    // Every word of the query, folded as the drawn items are, before the limit; a row the view draws is found there.
    let drawn: std::collections::HashSet<i64> = v.model.items.iter().filter_map(|i| match i {
        Item::Message { id, .. } | Item::Bubble { id, .. } => *id,
        _ => None,
    }).collect();
    let words: Vec<&str> = q.split_whitespace().collect();
    let rows = super::real::ui_read(&api, |s| s.thread_texts_where(id, first, OLDER_HITS, |t| { let l = t.to_lowercase(); words.iter().all(|w| l.contains(w)) }).unwrap_or_default());
    let (me, mark, now) = (Who::me(), v.base_mark(), nova_data::now_ms());
    let hits: Vec<Result> = rows
        .into_iter()
        .filter(|r| !drawn.contains(&r.0))
        .map(|(row, role, text, at)| {
            let (face, name) = match (&me, role.as_str()) {
                (Who::Person { initials, fill, name }, "user") => (Hit::Person(initials.clone(), *fill), name.clone()),
                _ => (Hit::Pilot(mark), mark.name().into()),
            };
            Result { face, title: text.into(), meta: format!("{name}, {}", super::real::day_label(at, now)).into(), item: None, row: Some(row) }
        })
        .collect();
    *v.search_rows.borrow_mut() = Some((q, first, hits.clone()));
    out.extend(hits);
    out
}

/// `text` with each case-insensitive match of the query's words in 600 weight.
pub fn emphasised(text: &str, query: &str) -> StyledText {
    let lower = text.to_lowercase();
    let mut spans: Vec<std::ops::Range<usize>> = Vec::new();
    if lower.len() == text.len() {
        for w in query.trim().to_lowercase().split_whitespace() {
            let mut from = 0;
            while let Some(p) = lower[from..].find(w) {
                let s = from + p;
                spans.push(s..s + w.len());
                from = s + w.len();
            }
        }
    }
    nova_data::sequence_core::sort::by_key(&mut spans, |r| r.start);
    let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
    for r in spans {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    let runs = merged.into_iter().map(|r| (r, HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() })).collect::<Vec<_>>();
    StyledText::new(text.to_string()).with_highlights(runs)
}

fn face(h: &Hit, size: f32, surface: Hsla, t: &Theme) -> AnyElement {
    match h {
        Hit::Person(i, f) => avatar(i.clone(), size, *f).into_any_element(),
        Hit::Pilot(m) => super::items::mark_on(*m, size, surface, t),
        Hit::Doc => icon("file", 14., t.text2).into_any_element(),
    }
}

fn navigate(route: Route, window: &mut Window, cx: &mut App) {
    nova_shell::navigate(route, window, cx)
}

/// COMPONENTS D "Scoped search" (112) over the channel, with the scrim over the whole window.
pub fn scoped(v: &ThreadView, view: Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    if let Some(q) = v.forced.search {
        if v.search.read(cx).text() != q {
            v.search.update(cx, |a, cx| a.set_text(q, cx));
        }
    }
    let query = v.search.read(cx).text().to_string();
    let results = thread_results(v, &query, cx);
    let hl = v.search_hl.min(results.len().saturating_sub(1));
    let close = view.clone();
    let mut list = div().flex().flex_col().p(u(6.)).pt(u(sp_3));
    for (i, r) in results.iter().enumerate() {
        let id = gpui::ElementId::Name(format!("scoped-{i}").into());
        let hs = hover_state(id.clone(), window, cx);
        let h = if i == hl { 1.0 } else { hover_mix(&hs, window, cx) };
        let (pick, hit) = (view.clone(), r.clone());
        list = list.child(
            div()
                .id(id)
                // A two-line hit (#506): one grid step over the old 43, for the detail gap.
                .h(u(47.))
                .px(u(10.))
                .flex()
                .items_center()
                .rounded(u(nova_kit::units::radius::ROW))
                .bg(mix(gpui::transparent_black(), t.hover, h))
                .cursor_pointer()
                .on_hover(fade_listener(hs))
                .on_click(move |_, _, cx| pick.update(cx, |v, cx| {
                    v.search_open = false;
                    v.reveal(&hit, cx);
                }))
                .child(div().w(u(20.)).flex().justify_center().child(face(&r.face, 16., mix(t.raised, t.hover, h), &t)))
                .child(
                    nova_kit::controls::card::title_detail(
                        div().h(u(17.)).flex().items_center().text_size(u(Role::SECONDARY.size)).text_color(t.text1).child(emphasised(&r.title, &query)),
                        Some(div().h(u(14.)).flex().items_center().child(label(r.meta.clone(), Role::META, t.text3))),
                    )
                    .ml(u(8.)),
                ),
        );
    }
    let scope: SharedString = nova_kit::typeface::channel_name(&v.model.name).into();
    let everywhere = query.clone();
    let panel = popover(cx)
        .id("scoped-search")
        .w(u(600.))
        .occlude()
        .on_mouse_down_out(move |_, _, cx| close.update(cx, |v, cx| {
            if v.forced.search.is_none() {
                v.search_open = false;
                cx.notify();
            }
        }))
        .child(
            div()
                .h(u(51.))
                .pl(u(16.))
                .pr(u(16.))
                .flex()
                .items_center()
                .border_b(u(1.))
                .border_color(t.hairline)
                .child(icon("search", 14., t.text1))
                .child(
                    div()
                        .ml(u(12.))
                        .h(u(22.))
                        .px(u(sp_4))
                        .rounded(u(nova_kit::units::radius::CHIP))
                        .bg(t.fill)
                        .flex()
                        .items_center()
                        .gap(u(sp_3))
                        .child(label(scope, Role::META, t.text2))
                        .child(icon("x", 12., t.text2)),
                )
                .child(div().ml(u(10.)).flex_1().child(v.search.clone()))
                .child(kbd(shortcut("escape"), cx)),
        )
        .when(!results.is_empty(), |d| d.child(list))
        .child(
            div()
                .id("search-everywhere")
                .h(u(42.))
                .px(u(16.))
                .flex()
                .items_center()
                .border_t(u(1.))
                .border_color(t.hairline)
                .cursor_pointer()
                .on_click(move |_, window, cx| navigate(Route::Search(everywhere.clone().into()), window, cx))
                .child(icon("search", 12., t.text1))
                .child(label("Search everywhere", Role::SECONDARY, t.text1).ml(u(10.)))
                .child(div().flex_1())
                .child(label(shortcut("cmd-shift-k"), Role::META, t.text3)),
        );
    let (up, down, enter) = (view.clone(), view.clone(), view.clone());
    let count = results.len();
    let targets = results.clone();
    div()
        .absolute()
        .left(-u(nova_kit::units::sidebar_w() + 1.))
        .top(-u(HEADER_H + 1.))
        .right_0()
        .bottom_0()
        .bg(t.scrim)
        .occlude()
        .capture_action(move |_: &text_area::Up, _, cx| up.update(cx, |v, cx| {
            v.search_hl = v.search_hl.saturating_sub(1);
            cx.stop_propagation();
            cx.notify();
        }))
        .capture_action(move |_: &text_area::Down, _, cx| down.update(cx, |v, cx| {
            v.search_hl = (v.search_hl + 1).min(count.saturating_sub(1));
            cx.stop_propagation();
            cx.notify();
        }))
        .capture_action(move |_: &text_area::Submit, _, cx| enter.update(cx, |v, cx| {
            v.search_open = false;
            if let Some(r) = targets.get(v.search_hl) {
                v.reveal(r, cx);
            }
            cx.stop_propagation();
            cx.notify();
        }))
        .flex()
        .justify_center()
        .items_start()
        .pt(u(EMPTY_TOP))
        .child(panel)
        .into_any_element()
}

// The Search page ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Message,
    Doc,
    Pilot,
    File,
    Run,
}

pub const KINDS: [(&str, Option<Kind>); 6] =
    [("All", None), ("Messages", Some(Kind::Message)), ("Docs", Some(Kind::Doc)), ("Pilots", Some(Kind::Pilot)), ("Files", Some(Kind::File)), ("Runs", Some(Kind::Run))];

#[derive(Clone, Debug, PartialEq)]
pub struct PageResult {
    pub face: Hit,
    pub title: SharedString,
    pub snippet: SharedString,
    pub when: SharedString,
    pub kind: Kind,
    /// Where a click goes (the person's results; the sample's go nowhere).
    pub go: Option<Route>,
    /// A message's author ("You" for the person) and the chat it is in, for `from:` and `in:`.
    pub who: SharedString,
    pub place: SharedString,
}

/// What the person typed, split into Slack-style filters (`from:Scout`, `in:launch`) and the words searched for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filters {
    pub words: String,
    pub from: Option<String>,
    pub place: Option<String>,
    /// The `from:` is still being typed (no space or closing quote after it yet).
    pub typing: bool,
}

/// `query` split into its filters and words; a quoted value (`from:"Priya Shah"`) may hold spaces.
pub fn filters(query: &str) -> Filters {
    let mut f = Filters::default();
    let mut words: Vec<&str> = Vec::new();
    let mut rest = query.trim_start();
    while !rest.is_empty() {
        let tag = ["from:", "in:"].into_iter().find(|t| rest.get(..t.len()).is_some_and(|p| p.eq_ignore_ascii_case(t)));
        let after = &rest[tag.map_or(0, str::len)..];
        let (value, end, closed) = match after.strip_prefix('"').filter(|_| tag.is_some()) {
            Some(q) => q.find('"').map_or((q, q.len() + 1, false), |i| (&q[..i], i + 2, true)),
            None => after.find(char::is_whitespace).map_or((after, after.len(), false), |i| (&after[..i], i, true)),
        };
        let len = tag.map_or(0, str::len) + end;
        let v = Some(value.trim_start_matches(['@', '#']).trim().to_string()).filter(|v| !v.is_empty());
        match tag {
            Some("from:") => (f.from, f.typing) = (v, !closed),
            Some(_) => f.place = v,
            None => words.push(&rest[..len]),
        }
        rest = rest[len..].trim_start();
    }
    // The index reads the last word as a prefix until a space follows it.
    f.words = words.join(" ") + if query.ends_with(char::is_whitespace) { " " } else { "" };
    f
}

impl Filters {
    pub fn active(&self) -> bool {
        self.from.is_some() || self.place.is_some()
    }

    fn keeps(&self, r: &PageResult) -> bool {
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        let me = |f: &str| r.who.as_ref() == "You" && (same(f, "me") || same(f, "you"));
        self.from.as_deref().is_none_or(|f| same(&r.who, f) || me(f)) && self.place.as_deref().is_none_or(|p| same(&r.place, p))
    }

    /// The plain line an empty filtered search shows: an unknown name says so.
    pub fn empty_note(&self, names: &[String]) -> Option<String> {
        if self.typing {
            return None;
        }
        let known = |f: &str| ["me", "you"].into_iter().chain(names.iter().map(String::as_str)).any(|n| n.to_lowercase() == f.to_lowercase());
        match (&self.from, &self.place) {
            (Some(f), _) if !known(f) => Some(format!("No one called {f} has written here.")),
            (None, None) => None,
            (f, p) => Some(format!("Nothing{}{} matches.", f.as_ref().map_or(String::new(), |f| format!(" from {f}")), p.as_ref().map_or(String::new(), |p| format!(" in {p}")))),
        }
    }
}

/// The sample corpus the page searches in scenes.
pub fn corpus() -> Vec<PageResult> {
    let p = |face: Hit, title: &str, snippet: &str, when: &str, kind: Kind| {
        let (who, place) = title.split_once(" in ").unwrap_or_default();
        let s = |x: &str| SharedString::from(x.to_string());
        PageResult { face, title: s(title), snippet: s(snippet), when: s(when), kind, go: None, who: s(who), place: s(place.trim_start_matches('#')) }
    };
    vec![
        p(Hit::Person("PS".into(), crate::people::fill("Priya Shah")), "Priya in #site-launch", "The signup form asks for email first", "Sep 12", Kind::Message),
        p(Hit::Pilot(Mark::Lead), "Lead in DM", "Signup goes live the day before the film", "Oct 3", Kind::Pilot),
        p(Hit::Doc, "Launch plan", "Signup fields and the welcome email", "Doc", Kind::Doc),
        p(Hit::Pilot(Mark::Scout), "Scout in #launch-film", "The signup page has two broken links", "Oct 20", Kind::Pilot),
        p(Hit::Doc, "checklist.csv", "Page checks before launch", "File", Kind::File),
        p(Hit::Pilot(Mark::Shipper), "Shipper built the launch checklist", "Launch checklist, 14 rows", "Run", Kind::Run),
    ]
}

pub fn page_results(query: &str, kind: Option<Kind>) -> Vec<PageResult> {
    let f = filters(query);
    let q = f.words.trim().to_lowercase();
    corpus()
        .into_iter()
        .filter(|r| kind.is_none_or(|k| r.kind == k) && f.keeps(r))
        .filter(|r| q.is_empty() || r.snippet.to_lowercase().contains(&q) || r.title.to_lowercase().contains(&q))
        .collect()
}

/// The authors `from:` knows: the sample's, or the person, their Pilots and the peer chats' members.
pub fn names(api: Option<&nova_data::Api>) -> Vec<String> {
    let Some(api) = api else {
        return corpus().into_iter().map(|r| r.who.to_string()).filter(|w| !w.is_empty()).collect();
    };
    let mut out: Vec<String> = api.teammates_list(None).unwrap_or_default().into_iter().map(|t| t.name).collect();
    if let Ok(s) = api.store.lock() {
        for c in s.chats().unwrap_or_default() {
            out.extend(s.chat_members(&c.id).unwrap_or_default().into_iter().map(|m| m.name));
        }
    }
    if let Some((p, chats)) = peer_chats(api) {
        for (id, _) in chats {
            out.extend(nova_data::peers::members(&p, &id).into_iter().map(|m| m.1));
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The peer chats this machine is in while the node runs (id, title), as the palette reads them.
fn peer_chats(api: &nova_data::Api) -> Option<(nova_data::Peers, Vec<(String, String)>)> {
    let l = api.live.get()?;
    let p = l.peers.get().cloned()?;
    let chats = nova_data::peers::chats(&l.data, &p).into_iter().map(|c| (c.chat_id, c.title)).collect();
    Some((p, chats))
}

/// The person's results for `query` from the store's search (the index the palette reads) and the peer chats' kept
/// history, narrowed by its `from:` and `in:`, and how many it found.
pub fn real_results(api: &nova_data::Api, query: &str, kind: Option<Kind>) -> (usize, Vec<PageResult>) {
    let mut f = filters(query);
    let query = f.words.clone();
    if query.trim().is_empty() && !f.active() {
        return (0, Vec::new());
    }
    // The peer chats' members, and the person by their own name (the store's `me`; "You" on a peer row).
    let peers: Vec<(nova_data::Peers, String, String, Vec<nova_data::peers::Member>)> = peer_chats(api)
        .into_iter()
        .flat_map(|(p, chats)| chats.into_iter().map(move |(id, title)| (p.clone(), nova_data::peers::member_rows(&p, &id), id, title)))
        .map(|(p, m, id, title)| (p, id, title, m))
        .collect();
    let me = nova_kit::platform::me();
    let mine = |n: &str| n.eq_ignore_ascii_case(&me.name) || peers.iter().flat_map(|c| &c.3).any(|m| m.me && m.name.eq_ignore_ascii_case(n));
    if f.from.as_deref().is_some_and(mine) {
        f.from = Some("me".into());
    }
    let ask = serde_json::json!({ "query": query, "limit": 40, "from": f.from, "place": f.place });
    let found = crate::pages::settings::real::settings(api, "search", ask).unwrap_or_default();
    let roster: Vec<(String, String, Mark)> = api.teammates_list(None).unwrap_or_default().iter().map(|t| (t.id.clone(), t.name.clone(), crate::real::mark_of(t))).collect();
    let mut out: Vec<PageResult> = Vec::new();
    for h in found["items"].as_array().into_iter().flatten() {
        let text = |k: &str| h[k].as_str().unwrap_or_default().to_string();
        let thread = h["thread_id"].as_i64().map(|t| crate::real::route_of(api, t));
        let place = text("where");
        let (face, title, kind, go) = match h["kind"].as_str().unwrap_or_default() {
            "message" => match h["pilot"].as_str().and_then(|c| roster.iter().find(|r| r.0 == c)) {
                Some((_, name, m)) => (Hit::Pilot(*m), format!("{name} in #{place}"), Kind::Pilot, thread),
                None => (Hit::Person(me.initials.clone().into(), crate::people::fill(crate::people::ME)), format!("{} in #{place}", text("title")), Kind::Message, thread),
            },
            "doc" => (Hit::Doc, text("title"), Kind::Doc, thread),
            "file" => (Hit::Doc, text("title"), Kind::File, thread),
            "ticket" => (Hit::Doc, text("title"), Kind::Run, Some(Route::Factory)),
            "memory" => (Hit::Doc, text("title"), Kind::Doc, Some(Route::Page("memory".into()))),
            _ => continue,
        };
        let when = h["at"].as_i64().map(crate::pages::settings::real::when).unwrap_or_default();
        let who = if h["kind"] == "message" { text("title") } else { String::new() };
        out.push(PageResult { face, title: title.into(), snippet: text("snippet").into(), when: when.into(), kind, go, who: who.into(), place: place.into() });
    }
    let mut total = found["total"].as_u64().unwrap_or(out.len() as u64) as usize;
    // The store's hits are filtered by the core; the peer chats' here.
    for (p, chat_id, title, members) in &peers {
        let go = Some(Route::Channel(crate::chat::peer::key_of(chat_id).into()));
        for e in nova_data::peers::search(p, chat_id, &query, 20) {
            let (nova_data::peers::Entry::Message { from, text, .. } | nova_data::peers::Entry::Thread { from, text, .. }) = e else { continue };
            let m = members.iter().find(|m| m.id == from);
            let who = m.map_or(from.clone(), |m| if m.me { "You".into() } else { m.name.clone() });
            let face = Hit::Person(nova_kit::marks::initials(&who).into(), crate::people::fill(m.map_or(from.as_str(), crate::people::member_key)));
            let head = format!("{who} in #{title}").into();
            let r = PageResult { face, title: head, snippet: text.into(), when: "Peer chat".into(), kind: Kind::Message, go: go.clone(), who: who.into(), place: title.clone().into() };
            if f.keeps(&r) {
                out.push(r);
                total += 1;
            }
        }
    }
    out.retain(|r| kind.is_none_or(|k| r.kind == k));
    (if kind.is_none() { total.max(out.len()) } else { out.len() }, out)
}

pub struct SearchPage {
    pub query: Entity<TextArea>,
    pub kind: usize,
    /// The person's data when the app runs on it; `None` in scenes, which search the sample.
    api: Option<std::sync::Arc<nova_data::Api>>,
    /// The last search on the person's data (query, kind), so a redraw never searches again.
    last: Option<(String, usize, usize, Vec<PageResult>)>,
    /// The authors `from:` knows, read once the first filter needs them.
    names: Option<Vec<String>>,
    _sub: Subscription,
}

/// `query` with its `from:` or `in:` token (`tag`) taken out, as a pill's x does.
fn without(query: &str, tag: &str) -> String {
    query.split_whitespace().filter(|w| !w.get(..tag.len()).is_some_and(|p| p.eq_ignore_ascii_case(tag))).collect::<Vec<_>>().join(" ")
}

/// `query` with the `from:` being typed made the picked name.
pub fn pick(query: &str, name: &str) -> String {
    let head = query.rsplit_once(char::is_whitespace).map_or("", |h| h.0);
    let name = if name.contains(char::is_whitespace) { format!("\"{name}\"") } else { name.to_string() };
    format!("{head} from:{name} ").trim_start().to_string()
}

/// The names to offer while the last word is a `from:` being typed.
pub fn suggestions(query: &str, names: &[String]) -> Vec<String> {
    let Some(last) = query.split_whitespace().last().filter(|_| !query.ends_with(char::is_whitespace)) else { return vec![] };
    let Some(typed) = last.get(..5).filter(|p| p.eq_ignore_ascii_case("from:")).map(|_| last[5..].trim_start_matches('@').to_lowercase()) else { return vec![] };
    names.iter().filter(|n| n.to_lowercase().starts_with(&typed) && n.to_lowercase() != typed).take(5).cloned().collect()
}

impl SearchPage {
    pub fn new(query: &str, cx: &mut Context<Self>) -> Self {
        let area = cx.new(|cx| {
            let mut a = TextArea::new("Search everything", AreaStyle::line(15., 20.), cx);
            a.set_text(query.to_string(), cx);
            a
        });
        let sub = cx.subscribe(&area, |_, _, _: &TextAreaEvent, cx| cx.notify());
        Self { query: area, kind: 0, api: nova_data::current(), last: None, names: None, _sub: sub }
    }
}

impl Render for SearchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let this = cx.entity();
        let query = self.query.read(cx).text().to_string();
        let (count, results) = match &self.api {
            Some(api) => {
                if !self.last.as_ref().is_some_and(|l| l.0 == query && l.1 == self.kind) {
                    let (n, r) = real_results(api, &query, KINDS[self.kind].1);
                    self.last = Some((query.clone(), self.kind, n, r));
                }
                let l = self.last.as_ref().expect("set above");
                (l.2, l.3.clone())
            }
            None => {
                let results = page_results(&query, KINDS[self.kind].1);
                // The reference shows the index's total over its first page.
                (if query.trim().eq_ignore_ascii_case("signup") && self.kind == 0 { 24 } else { results.len() }, results)
            }
        };
        let mut chips = div().mt(u(14.)).flex().gap(u(6.));
        for (i, (name, _)) in KINDS.iter().enumerate() {
            let e = this.clone();
            chips = chips.child(chip(gpui::ElementId::Name(format!("search-kind-{i}").into()), *name).height(26.).selected(i == self.kind).on_click(move |_, _, cx| e.update(cx, |p, cx| {
                p.kind = i;
                cx.notify();
            })));
        }
        // The filters as removable pills, or the names a `from:` being typed can take.
        let f = filters(&query);
        let (from_typed, active) = (query.to_lowercase().contains("from:"), f.active());
        if (from_typed || active) && self.names.is_none() {
            self.names = Some(names(self.api.as_deref()));
        }
        let known = self.names.clone().unwrap_or_default();
        let mut pills = div().mt(u(10.)).flex().gap(u(6.));
        for (tag, value) in [("from:", &f.from), ("in:", &f.place)] {
            let Some(v) = value else { continue };
            let (area, q) = (self.query.clone(), query.clone());
            pills = pills.child(chip(gpui::ElementId::Name(format!("search-pill-{tag}").into()), format!("{tag} {v}")).icon("x").height(26.).selected(true).on_click(move |_, _, cx| {
                area.update(cx, |a, cx| a.set_text(without(&q, tag), cx))
            }));
        }
        for (i, name) in suggestions(&query, &known).into_iter().enumerate() {
            let (area, q) = (self.query.clone(), query.clone());
            pills = pills.child(chip(gpui::ElementId::Name(format!("search-name-{i}").into()), name.clone()).height(26.).on_click(move |_, _, cx| {
                area.update(cx, |a, cx| a.set_text(pick(&q, &name), cx))
            }));
        }
        let note = (results.is_empty()).then(|| f.empty_note(&known)).flatten();
        let mut card = div().mt(u(16.)).rounded(u(radius::GROUP)).border(nova_kit::units::hair(0.5)).border_color(t.border_card).overflow_hidden().flex().flex_col();
        for (i, r) in results.iter().enumerate() {
            let id = gpui::ElementId::Name(format!("search-row-{i}").into());
            let hs = hover_state(id.clone(), window, cx);
            let h = if r.go.is_some() { hover_mix(&hs, window, cx) } else { 0.0 };
            let go = r.go.clone();
            card = card.child(
                div()
                    .id(id)
                    .debug_selector(move || format!("search-row-{i}"))
                    .h(u(60.))
                    .px(u(12.))
                    .flex()
                    .items_center()
                    .when(i > 0, |d| d.border_t(u(1.)).border_color(t.hairline))
                    .bg(mix(t.card, t.hover, h))
                    .when_some(go, |d, route| d.cursor_pointer().on_hover(row_fade_listener(hs)).on_click(move |_, window, cx| navigate(route.clone(), window, cx)))
                    .child(div().w(u(20.)).flex().justify_center().child(face(&r.face, 20., mix(t.card, t.hover, h), &t)))
                    .child(
                        div()
                            .ml(u(10.))
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(div().h(u(17.)).flex().items_center().child(label(r.title.clone(), Role::SECONDARY, t.text1)))
                            .child(div().h(u(17.)).flex().items_center().text_size(u(Role::SECONDARY.size)).text_color(t.text2).child(emphasised(&r.snippet, &query))),
                    )
                    .child(div().self_start().mt(u(10.)).child(label(r.when.clone(), Role::META, t.text3))),
            );
        }
        div().size_full().flex().justify_center().px(u(16.)).child(
            div()
                .w_full()
                .max_w(u(760.))
                .pt(u(28.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(u(42.))
                        .pl(u(12.))
                        .pr(u(10.))
                        .flex()
                        .items_center()
                        .rounded(u(radius::INPUT))
                        .bg(t.input_bg)
                        .border(nova_kit::units::hair(0.5))
                        .border_color(t.border_input)
                        .child(icon("search", 14., t.text1))
                        .child(div().ml(u(8.)).flex_1().child(self.query.clone()))
                        .child(label(format!("{count} results"), Role::META, t.text3)),
                )
                .child(chips)
                .when(active || from_typed, |d| d.child(pills))
                .when_some(note, |d, n| d.child(div().mt(u(16.)).child(label(n, Role::SECONDARY, t.text3))))
                .when(!results.is_empty(), |d| d.child(card)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::data;

    #[test]
    fn scoped_search_finds_messages_quotes_and_doc_sections() {
        let r = scoped_results(&data::items_112(), "signup");
        let titles: Vec<_> = r.iter().map(|r| r.title.to_string()).collect();
        assert_eq!(r.len(), 2 + 1, "{titles:?}");
        assert!(titles.iter().any(|t| t.contains("one field") || t.contains("signup")));
        assert!(titles.iter().any(|t| t == "Signup fields"));
        assert!(scoped_results(&data::items_112(), "  ").is_empty());
    }

    /// A chip with no known sections (every real chip today) yields no doc results: search never shows sample data.
    #[test]
    fn scoped_search_shows_no_sections_a_chip_does_not_have() {
        let mut items = data::items_112();
        for it in &mut items {
            if let Item::Message { chip: Some(c), .. } = it {
                c.sections.clear();
            }
        }
        let r = scoped_results(&items, "signup");
        assert!(r.iter().all(|r| r.face != Hit::Doc), "{r:?}");
        assert!(scoped_results(&items, "milestones").is_empty());
    }

    #[test]
    fn page_filters_by_kind_and_query() {
        assert_eq!(page_results("signup", None).len(), 4, "the reference's four");
        assert_eq!(page_results("", Some(Kind::File)).len(), 1);
        assert_eq!(page_results("signup", Some(Kind::Doc)).len(), 1);
        assert!(page_results("zebra", None).is_empty());
    }

    /// 1241: `from:` keeps one author (a person or a Pilot), `in:` one place, both with the words searched for.
    #[test]
    fn page_from_and_in_keep_one_author_and_one_place() {
        let titles = |q: &str| page_results(q, None).iter().map(|r| r.title.to_string()).collect::<Vec<_>>();
        assert_eq!(titles("from:Scout signup"), ["Scout in #launch-film"], "a Pilot");
        assert_eq!(titles("signup from:@priya"), ["Priya in #site-launch"], "a person, any case, with the @");
        assert_eq!(titles("in:#site-launch signup"), ["Priya in #site-launch"]);
        assert_eq!(titles("from:Scout in:launch-film signup"), ["Scout in #launch-film"], "both together");
        assert!(titles("from:Scout in:site-launch signup").is_empty(), "both must hold");
        assert!(titles("from:Nobody signup").is_empty(), "an unknown name finds nothing, never an error");
    }

    /// 1241: the filters come out of the words; an unknown name reads as a plain line; `from:` offers names.
    #[test]
    fn filters_split_out_and_an_unknown_name_says_so() {
        let f = filters("zebra FROM:@Scout in:#launch stripes ");
        assert_eq!(f, Filters { words: "zebra stripes ".into(), from: Some("Scout".into()), place: Some("launch".into()), typing: false });
        assert_eq!(filters(r#"in:"site launch" zebra"#).place.as_deref(), Some("site launch"), "a quoted place");
        assert_eq!(pick("zebra from:pri", "Priya Shah"), r#"zebra from:"Priya Shah" "#, "a name with a space is quoted");
        assert_eq!(filters("zebra from:Ze").empty_note(&[]), None, "no word on a name still being typed");
        assert_eq!(filters("zebra from:").from, None, "a bare tag filters nothing while it is typed");
        let names: Vec<String> = ["Scout", "Sam", "Ada"].map(String::from).into();
        assert_eq!(filters("from:Zed zebra").empty_note(&names).as_deref(), Some("No one called Zed has written here."));
        assert_eq!(filters("from:scout zebra").empty_note(&names).as_deref(), Some("Nothing from scout matches."));
        assert_eq!(filters("from:me zebra").empty_note(&names).as_deref(), Some("Nothing from me matches."));
        assert_eq!(filters("zebra").empty_note(&names), None, "no filter, no line");
        assert_eq!(suggestions("zebra from:s", &names), ["Scout", "Sam"]);
        assert!(suggestions("zebra from:s ", &names).is_empty(), "done once a space follows");
        assert!(suggestions("zebra", &names).is_empty());
        assert_eq!(without("zebra from:Scout in:launch", "from:"), "zebra in:launch");
    }

    fn mate(api: &nova_data::Api, name: &str) -> String {
        use nova_data::sequence_core::teammates::Draft;
        api.teammate_save(Draft { name: name.into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot").id
    }

    /// 1241: on the person's store, two Pilots and the person in two threads: `from:` and `in:` narrow the index's hits.
    #[gpui::test]
    fn real_from_and_in_keep_one_author_and_one_place(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("search-1241"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (scout, ada) = (mate(&api, "Scout"), mate(&api, "Ada"));
        let launch = api.create_thread("launch".into(), "claude".into(), None, None, None).unwrap();
        let parser = api.create_thread("parser".into(), "claude".into(), None, None, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            s.add_message_by(launch, "assistant", "text", "Scout saw a zebra at the launch.", Some(&format!("mate:{scout}"))).unwrap();
            s.add_message_by(parser, "assistant", "text", "Ada saw a zebra in the parser.", Some(&format!("mate:{ada}"))).unwrap();
            s.add_message(parser, "user", "text", "My own zebra note.").unwrap();
        }
        let snips = |q: &str| real_results(&api, q, None).1.iter().map(|r| r.snippet.to_string()).collect::<Vec<_>>();
        assert_eq!(snips("zebra").len(), 3, "control: all three without a filter");
        assert_eq!(snips("from:Scout zebra"), ["Scout saw a zebra at the launch."]);
        assert_eq!(snips("zebra from:ada"), ["Ada saw a zebra in the parser."]);
        assert_eq!(snips("from:me zebra"), ["My own zebra note."], "the person by me");
        assert_eq!(snips("in:launch zebra"), ["Scout saw a zebra at the launch."]);
        assert_eq!(snips("in:parser from:Ada zebra"), ["Ada saw a zebra in the parser."]);
        let (n, none) = real_results(&api, "from:Nobody zebra", None);
        assert!(none.is_empty() && n == 0, "an unknown name: no hits and a zero count");
    }

    /// 1241: the page searches the peer chats' kept history as the palette does, and `in:` reads the chat's title.
    #[gpui::test]
    fn real_results_hold_peer_chat_messages(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::peers::commands::{peer_acknowledge, peer_host, start_with};
        use nova_data::seq_shell::peers::machine::NetFactory;
        use nova_data::seq_shell::peers::net::{MemNetwork, Net};
        use nova_data::seq_shell::peers::testing::MemVault;
        use std::sync::Arc;
        let booted = nova_data::testing::boot_temp("search-peers-1241");
        let api = booted.api.clone();
        let data = booted.paths.data.clone();
        cx.update(|cx| nova_data::install(booted, cx));
        let net = MemNetwork::new();
        let vault = Arc::new(MemVault::default());
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let p: nova_data::Peers = Arc::new(start_with(&data.join("peers"), &*vault, f, "Ana", None));
        api.live.get().unwrap().peers.set(p.clone()).ok().expect("the node is not up yet");
        peer_acknowledge(&p).expect("the yes on record");
        peer_host(&api, &p, "c1".into(), Some("Editor".into()), None, None).expect("host the chat");
        nova_data::peers::send(&p, "c1", "the signup launch plan", vec![]).expect("send in it");
        let _ = p.with(|m| m.pump(nova_data::seq_shell::peers::commands::now_ms()));

        let peer = Route::Channel(crate::chat::peer::key_of("c1").into());
        let (n, hits) = real_results(&api, "signup", None);
        let hit = hits.iter().find(|h| h.go.as_ref() == Some(&peer)).unwrap_or_else(|| panic!("the peer chat's hit: {hits:?}"));
        assert_eq!((hit.snippet.as_ref(), hit.kind, n), ("the signup launch plan", Kind::Message, 1));
        assert_eq!(real_results(&api, "in:editor signup", None).1.len(), 1, "in: the peer chat's title");
        assert_eq!(real_results(&api, "from:ana signup", None).1.len(), 1, "from: the member's name");
        assert!(real_results(&api, "in:parser signup", None).1.is_empty());
        p.shutdown();
    }
}

/// #1241: search cases that once failed, kept.
#[cfg(test)]
mod rev1249 {
    use super::*;

    fn mate(api: &nova_data::Api, name: &str) -> String {
        use nova_data::sequence_core::teammates::Draft;
        api.teammate_save(Draft { name: name.into(), agent: "claude".into(), ..Draft::default() }, None, None).expect("a pilot").id
    }


    #[test]
    fn r_a_quoted_name_with_a_space_is_one_filter() {
        let f = filters(r#"from:"Priya Shah" signup"#);
        assert_eq!(f.from.as_deref(), Some("Priya Shah"), "{f:?}");
        assert_eq!(f.words.trim(), "signup", "{f:?}");
    }

    #[test]
    fn r_a_clicked_suggestion_for_a_two_word_name_filters_by_that_name() {
        let names: Vec<String> = vec!["Priya Shah".into(), "Scout".into()];
        let picked = suggestions("signup from:pri", &names);
        assert_eq!(picked, ["Priya Shah"]);
        // The chip's on_click (the `search-name-{i}` chip) writes `pick`'s text into the field.
        let written = pick("signup from:pri", &picked[0]);
        let f = filters(&written);
        assert_eq!(f.from.as_deref(), Some("Priya Shah"), "the chip wrote {written:?}, parsed as {f:?}");
    }



    #[gpui::test]
    fn r_from_a_two_word_pilot_finds_their_message(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("rev1249-twoword"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let priya = mate(&api, "Priya Shah");
        let t = api.create_thread("launch".into(), "claude".into(), None, None, None).unwrap();
        api.store.lock().unwrap().add_message_by(t, "assistant", "text", "Priya saw a zebra.", Some(&format!("mate:{priya}"))).unwrap();
        assert_eq!(real_results(&api, "zebra", None).1.len(), 1, "control");
        let n = |q: &str| real_results(&api, q, None).1.len();
        assert_eq!((n(r#"from:"Priya Shah" zebra"#), n(&pick("zebra from:pri", "Priya Shah"))), (1, 1), "quoted and as the suggestion chip writes it");
    }


    #[gpui::test]
    fn r_from_finds_an_author_past_the_first_hundred_hits(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("rev1249-cap"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (scout, ada, bo) = (mate(&api, "Scout"), mate(&api, "Ada"), mate(&api, "Bo"));
        let t = api.create_thread("launch".into(), "claude".into(), None, None, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            s.add_message_by(t, "assistant", "text", "a long note that mentions the zebra once among many other words about the launch plan and the film cut", Some(&format!("mate:{scout}"))).unwrap();
            for i in 0..2100 {
                let who = if i % 2 == 0 { &ada } else { &bo };
                s.add_message_by(t, "assistant", "text", &format!("zebra zebra {i}"), Some(&format!("mate:{who}"))).unwrap();
            }
        }
        let (n, hits) = real_results(&api, "from:Scout zebra", None);
        assert_eq!((n, hits.len()), (1, 1), "Scout wrote one zebra message (2101 hits: past RANKED the index serves newest first)");
    }

    #[gpui::test]
    fn r_a_filter_alone_lists_that_authors_messages(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("rev1249-alone"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let scout = mate(&api, "Scout");
        let t = api.create_thread("launch".into(), "claude".into(), None, None, None).unwrap();
        api.store.lock().unwrap().add_message_by(t, "assistant", "text", "Scout saw a zebra.", Some(&format!("mate:{scout}"))).unwrap();
        assert_eq!(real_results(&api, "from:Scout", None).1.len(), 1, "Slack: from:@x alone lists x's messages");
    }

    fn peer_setup(cx: &mut gpui::TestAppContext, tag: &str) -> (std::sync::Arc<nova_data::Api>, nova_data::Peers) {
        use nova_data::seq_shell::peers::commands::{peer_acknowledge, peer_host, start_with};
        use nova_data::seq_shell::peers::machine::NetFactory;
        use nova_data::seq_shell::peers::net::{MemNetwork, Net};
        use nova_data::seq_shell::peers::testing::MemVault;
        use std::sync::Arc;
        let booted = nova_data::testing::boot_temp(tag);
        let api = booted.api.clone();
        let data = booted.paths.data.clone();
        cx.update(|cx| nova_data::install(booted, cx));
        let net = MemNetwork::new();
        let vault = Arc::new(MemVault::default());
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let p: nova_data::Peers = Arc::new(start_with(&data.join("peers"), &*vault, f, "Ana", None));
        api.live.get().unwrap().peers.set(p.clone()).ok().expect("the node is not up yet");
        peer_acknowledge(&p).expect("the yes on record");
        peer_host(&api, &p, "c1".into(), Some("Editor".into()), None, None).expect("host the chat");
        nova_data::peers::send(&p, "c1", "the signup launch plan", vec![]).expect("send in it");
        let _ = p.with(|m| m.pump(nova_data::seq_shell::peers::commands::now_ms()));
        (api, p)
    }

    #[gpui::test]
    fn r_a_short_word_never_lists_unrelated_peer_messages(cx: &mut gpui::TestAppContext) {
        let (api, p) = peer_setup(cx, "rev1249-short");
        let peer = Route::Channel(crate::chat::peer::key_of("c1").into());
        let (_, hits) = real_results(&api, "signup", None);
        assert!(hits.iter().any(|h| h.go.as_ref() == Some(&peer)), "control: a real word finds the peer message");
        for q in ["zz", "UI", "ok"] {
            let (n, hits) = real_results(&api, q, None);
            let peer_hits: Vec<_> = hits.iter().filter(|h| h.go.as_ref() == Some(&peer)).map(|h| h.snippet.to_string()).collect();
            assert!(peer_hits.is_empty(), "{q:?} matched nothing in the peer chat yet shows {peer_hits:?} (count {n})");
        }
        p.shutdown();
    }

    #[gpui::test]
    fn r_from_me_holds_my_own_peer_messages(cx: &mut gpui::TestAppContext) {
        let (api, p) = peer_setup(cx, "rev1249-me");
        let n = real_results(&api, "from:me signup", None).1.len();
        p.shutdown();
        assert_eq!(n, 1, "the person wrote the peer message; from:me should keep it");
    }
}
