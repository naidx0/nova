//! COMPONENTS D "Command palette" (006) and search (007): a 620 wide sheet 110 from the top over
//! the scrim. The input row (52) holds the search icon, the query with its caret and the x; groups
//! (label 28) hold rows 36 tall with an icon at 17, the label at 41 and meta 20 from the right.
//! Query matches draw in 600.
//!
//! Two modes from two doors: the palette (Ctrl+K / Cmd+K) lists commands and, once you type, the
//! search hits under them; search (the sidebar's search icon) lists only hits. On the person's data (`Index`) the
//! chats are their threads, pilots and peer chats, the automations theirs, the settings every Settings page, and
//! messages, docs, tickets and notes come from the store's search (`settingsapi` `search`, read once per query) —
//! a running peer node's chats join them (`peer_search` over each chat's kept history).

use gpui::{
    div, App, AppContext, Context, ElementId, Entity, FontWeight, HighlightStyle, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, SharedString, Styled, StyledText, Window,
};
use nova_kit::controls::dialog;
use nova_kit::overlays::input::{query_line, Query};
use nova_kit::overlays::menu::lead;
use nova_kit::overlays::{self, Lead, Overlay};
use nova_kit::typeface::{label, styled, Role};
use nova_kit::{u, ActiveTheme};

use super::data::{commands, corpus, Act};
use super::Actions;
use nova_shell::Route;
use std::cell::RefCell;
use std::sync::Arc;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const PALETTE_INPUT_H: f32 = 52.;
const PALETTE_PAD_B: f32 = 8.;
const PALETTE_LIST_PAD_X: f32 = 6.;
/// The input row holds the shell's x at its inset, centred: the row is the x and its inset above and below.
const _: () = assert!(PALETTE_INPUT_H == dialog::CLOSE + 2. * dialog::CLOSE_INSET);
const SEARCH_GLYPH: f32 = 16.;
/// The search glyph as far in from the left as the x's glyph from the right.
const SEARCH_X: f32 = dialog::CLOSE_INSET + (dialog::CLOSE - SEARCH_GLYPH) / 2.;
const QUERY_X: f32 = 56.;

// "No results" starts under a row's text.
const EMPTY_X: f32 = 41.;
pub const ID: &str = "palette";
pub const WIDTH: f32 = 620.0;
pub const TOP: f32 = 110.0;
/// Most rows a group shows while searching.
const PER_GROUP: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Commands,
    Search,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub group: &'static str,
    pub lead: Lead,
    pub text: SharedString,
    pub meta: Option<SharedString>,
    pub act: Act,
}

pub struct Palette {
    pub mode: Mode,
    pub query: Query,
    pub highlighted: Option<usize>,
    mac: bool,
    /// The person's data (the running app); `None` in scenes and tests, which search the sample.
    index: Option<Index>,
    /// The store's hits for the last query, so a redraw never searches again.
    hits: RefCell<(String, Vec<Row>)>,
}

/// What the palette searches on the person's data, read once when it opens.
pub struct Index {
    api: Arc<nova_data::Api>,
    /// The peer node, when it already runs (the same gate as the sidebar's "Peer chats" section), with its chats'
    /// `(id, title)` pairs — for the hits [`Index::search`] reads from their kept history.
    peers: Option<(nova_data::Peers, Vec<(String, String)>)>,
    pub chats: Vec<Row>,
    pub pilots: Vec<Row>,
    /// Search's rows before a key is typed: the top-level threads (archived and settled ones too) and the Pilots' DMs,
    /// newest activity first, [`RECENT`] of them.
    pub recent: Vec<Row>,
    pub automations: Vec<Row>,
    pub settings: Vec<Row>,
    /// Each pilot's id, name and mark, for the hits it wrote.
    roster: Vec<(String, String, nova_kit::icons::Mark)>,
}

/// A hit's text on one row: whitespace and line breaks as single spaces, cut to fit beside its meta.
fn one_line(s: &str, meta: Option<&SharedString>) -> SharedString {
    // About 70 characters fit the row; its meta takes its own length from them.
    let max = 70usize.saturating_sub(meta.map_or(0, |m| m.chars().count())).max(24);
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat.into();
    }
    let cut: String = flat.chars().take(max).collect();
    format!("{}...", cut.trim_end()).into()
}

fn row(group: &'static str, lead: Lead, text: impl Into<SharedString>, meta: Option<SharedString>, act: Act) -> Row {
    Row { group, lead, text: text.into(), meta, act }
}

/// How many places Search opens on (owner: "top 5 most recent things you've worked on").
pub const RECENT: usize = 5;

/// A thread's lead in Search, as its sidebar row draws it: a channel's hash, else the icon of where it runs.
fn kind_lead(kind: nova_shell::sidebar::Kind, place: &'static str) -> Lead {
    match kind {
        nova_shell::sidebar::Kind::Channel => Lead::Hash,
        _ => Lead::Icon(place),
    }
}

/// The sample's five latest places, threads and DMs mixed by last activity, as the person's data lists them.
fn sample_recent() -> Vec<Row> {
    use nova_kit::icons::Mark;
    use nova_shell::sidebar::Kind;
    let go = |key: &str| Act::Go(Route::Channel(key.to_string().into()));
    let dm = |key: &str| Act::Go(Route::Dm(key.to_string().into()));
    vec![
        row("Recent", kind_lead(Kind::Code, "laptop"), "Signup form", None, go("signup-form")),
        row("Recent", Lead::Mark(Mark::Lead), "Lead", None, dm("Lead")),
        row("Recent", kind_lead(Kind::Channel, "hashtag"), "site-launch", None, go("site-launch")),
        row("Recent", Lead::Avatar("PS".into(), crate::people::fill("Priya Shah")), "Priya Shah", None, dm("Priya Shah")),
        row("Recent", kind_lead(Kind::Chat, "monitor"), "Launch email", None, go("launch-email")),
    ]
}

impl Index {
    pub fn load(api: Arc<nova_data::Api>) -> Self {
        let threads = api.list_threads().unwrap_or_default();
        let places = crate::computers::Places::read(&api, threads.iter().map(|t| t.id));
        let mut chats: Vec<Row> = crate::real::listed(&api)
            .into_iter()
            .map(|t| row("Chats", kind_lead(crate::real::room_kind(&t), places.of(t.id)), t.title.clone(), None, Act::Go(Route::Channel(crate::real::thread_key(t.id).into()))))
            .collect();
        // The peer chats this machine is in, while the node runs — they open the peer thread (`peer:<id>`), exactly
        // as the sidebar's "Peer chats" rows do.
        let peers: Option<(nova_data::Peers, Vec<(String, String)>)> = api.live.get().and_then(|l| {
            l.peers.get().cloned().map(|p| {
                let chats = nova_data::peers::chats(&l.data, &p).into_iter().map(|c| (c.chat_id, c.title)).collect();
                (p, chats)
            })
        });
        if let Some((_, list)) = &peers {
            for (chat_id, title) in list {
                chats.push(row("Chats", Lead::Hash, title.clone(), Some("Peer".into()), Act::Go(Route::Channel(crate::chat::peer::key_of(chat_id).into()))));
            }
        }
        let team = api.teammates_list(None).unwrap_or_default();
        let roster: Vec<_> = team.iter().map(|t| (t.id.clone(), t.name.clone(), crate::real::mark_of(t))).collect();
        let pilots = roster
            .iter()
            .map(|(id, name, mark)| row("Chats", Lead::Mark(mark.clone()), name.clone(), Some("DM".into()), Act::Go(Route::Dm(id.clone().into()))))
            .collect();
        // Owner ("it should pop up with most recent work, top 5 most recent things you've worked on... most recent DMs,
        // most recent threads, either archived or settled, doesn't matter"): one list by last activity.
        let recent = {
            // Each Pilot's DM thread with its last activity, read as the sidebar reads them (the thread list leaves DMs out).
            let dms: Vec<(i64, i64, usize)> = {
                let s = api.store.lock().unwrap();
                roster
                    .iter()
                    .enumerate()
                    .filter_map(|(i, (id, _, _))| nova_data::seq_shell::dm::dm_thread(&s, id).and_then(|t| s.thread(t).ok().flatten()).map(|t| (t.id, t.updated_at, i)))
                    .collect()
            };
            let mut at: Vec<(i64, Row)> = dms
                .iter()
                .map(|(_, updated, i)| {
                    let (id, name, mark) = &roster[*i];
                    (*updated, row("Recent", Lead::Mark(mark.clone()), name.clone(), None, Act::Go(Route::Dm(id.clone().into()))))
                })
                .collect();
            at.extend(
                threads
                    .into_iter()
                    .filter(|t| t.parent_id.is_none() && matches!(t.kind.as_str(), "chat" | "project") && !dms.iter().any(|(id, _, _)| *id == t.id))
                    .map(|t| (t.updated_at, row("Recent", kind_lead(crate::real::room_kind(&t), places.of(t.id)), t.title.clone(), None, Act::Go(Route::Channel(crate::real::thread_key(t.id).into()))))),
            );
            nova_data::sequence_core::sort::by_key(&mut at, |(updated, _)| std::cmp::Reverse(*updated));
            at.into_iter().take(RECENT).map(|(_, r)| r).collect()
        };
        let mut projects: Vec<Option<String>> = api.projects_list().unwrap_or_default().into_iter().map(|p| Some(p.path)).collect();
        projects.push(None);
        let mut automations: Vec<Row> = Vec::new();
        for p in projects {
            for it in api.control_list("automation".into(), p).unwrap_or_default() {
                if !automations.iter().any(|a| matches!(&a.act, Act::Go(Route::Automation(x)) if x.as_ref() == format!("detail/{}", it.id))) {
                    automations.push(row("Routines", Lead::Icon("automation"), it.name, None, Act::Go(Route::Automation(format!("detail/{}", it.id).into()))));
                }
            }
        }
        let settings = crate::pages::settings::GROUPS
            .iter()
            .flat_map(|(_, items)| items.iter())
            // Sandboxes live inside Devices now (T74); found as Computers, the one word (Nov 23 2026).
            // Browser left the rail for Tools' sub-page, and is still found by name there.
            .chain([("sandboxes", "sandbox", "sandbox", "Computers"), (crate::pages::settings::browser::PAGE, "globe", "globe", "Browser")].iter())
            .map(|(slug, icon, stand_in, label)| row("Settings", Lead::Icon(crate::pages::settings::glyph(icon, stand_in)), *label, None, Act::Go(Route::SettingsPage((*slug).into()))))
            // The pages that left Settings (ui-w20) are still found by name, as the pages they are now, and Memory,
            // Home's view.
            .chain(nova_shell::sidebar::PAGES.iter().map(|(slug, icon, label)| row("Pages", Lead::Icon(icon), *label, None, Act::Go(Route::Page((*slug).into())))))
            .chain(std::iter::once(row("Pages", Lead::Icon("brain"), "Memory", None, Act::Go(nova_shell::sidebar::memory()))))
            .collect();
        Index { api, peers, chats, pilots, recent, automations, settings, roster }
    }

    /// The store's hits for `q`: messages, docs and files, tickets and notes; then each peer chat's hits on its
    /// kept history (`peer_search`), grouped with them.
    fn search(&self, q: &str) -> Vec<Row> {
        let found = crate::pages::settings::real::settings(&self.api, "search", serde_json::json!({ "query": q, "limit": 40 })).unwrap_or_default();
        let me = nova_kit::platform::me();
        let mut out: Vec<Row> = Vec::new();
        for h in found["items"].as_array().into_iter().flatten() {
            let thread = h["thread_id"].as_i64();
            let go_thread = thread.map_or(Act::Go(Route::Home), |t| Act::Go(crate::real::route_of(&self.api, t)));
            let snippet = h["snippet"].as_str().filter(|s| !s.is_empty()).or(h["title"].as_str()).unwrap_or_default();
            // A doc, file or ticket by its title, else (an untitled one) by what it says.
            let title = h["title"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or(snippet);
            let at = h["at"].as_i64().map(|ms| SharedString::from(crate::pages::settings::real::when(ms)));
            let place = h["where"].as_str().map(|s| SharedString::from(s.to_string()));
            let r = match h["kind"].as_str().unwrap_or_default() {
                "message" => {
                    let pilot = h["pilot"].as_str().and_then(|c| self.roster.iter().find(|r| r.0 == c));
                    let lead = match pilot {
                        Some((_, _, mark)) => Lead::Mark(mark.clone()),
                        None if h["title"] == "You" => Lead::Avatar(me.initials.clone().into(), crate::people::fill(crate::people::ME)),
                        None => Lead::Icon("message-square"),
                    };
                    row("Messages", lead, one_line(snippet, place.as_ref()), place, go_thread)
                }
                "doc" | "file" => row("Docs", Lead::Icon("file-text"), one_line(title, at.as_ref()), at, go_thread),
                "ticket" => row("Tickets", Lead::Icon("grid-2x2"), one_line(title, place.as_ref()), place, Act::Go(Route::Factory)),
                "memory" => row("Notes", Lead::Icon("brain"), one_line(snippet, place.as_ref()), place, Act::Go(Route::Page("memory".into()))),
                _ => continue,
            };
            out.push(r);
        }
        if let Some((p, chats)) = &self.peers {
            for (chat_id, title) in chats {
                let place = Some(SharedString::from(title.clone()));
                let go = Act::Go(Route::Channel(crate::chat::peer::key_of(chat_id).into()));
                for e in nova_data::peers::search(p, chat_id, q, PER_GROUP as i64) {
                    let r = match e {
                        nova_data::peers::Entry::Message { text, .. } | nova_data::peers::Entry::Thread { text, .. } => {
                            row("Messages", Lead::Icon("message-square"), one_line(&text, place.as_ref()), place.clone(), go.clone())
                        }
                        nova_data::peers::Entry::Artifact { name, .. } => {
                            row("Docs", Lead::Icon("file-text"), one_line(&name, place.as_ref()), place.clone(), go.clone())
                        }
                        nova_data::peers::Entry::Reaction { .. } => continue,
                    };
                    out.push(r);
                }
            }
        }
        // Hits that read the same and open the same place are one row (walk round 2: one reply listed four times).
        let mut seen: Vec<(&'static str, SharedString, Option<SharedString>, Act)> = Vec::new();
        out.retain(|r| {
            let k = (r.group, r.text.clone(), r.meta.clone(), r.act.clone());
            let new = !seen.contains(&k);
            if new {
                seen.push(k);
            }
            new
        });
        out
    }
}

/// What a key press did.
#[derive(Clone, Debug, PartialEq)]
pub enum PaletteKey {
    Typed,
    Moved,
    Pick(Act),
    Ignored,
}

fn matches(text: &str, q: &str) -> bool {
    text.to_lowercase().contains(&q.trim().to_lowercase())
}

impl Palette {
    /// The palette on the person's data when the app runs on it (`nova_data::current`), else on the sample.
    pub fn new(mode: Mode, query: &str, mac: bool) -> Self {
        let index = nova_data::current().map(Index::load);
        Self { mode, query: Query::new(query), highlighted: None, mac, index, hits: RefCell::default() }
    }

    /// The rows on the person's data: their chats and pilots, automations and settings pages by name, then what
    /// the store's search finds.
    fn real_rows(&self, ix: &Index) -> Vec<Row> {
        let q = self.query.text.trim();
        let mut out: Vec<Row> = Vec::new();
        let pick = |rows: &[Row], pinned: usize| -> Vec<Row> {
            if q.is_empty() {
                rows.iter().take(pinned).cloned().collect()
            } else {
                rows.iter().filter(|r| matches(&r.text, q)).take(PER_GROUP).cloned().collect()
            }
        };
        let cmds = commands(self.mac);
        let static_group = |group: &str| -> Vec<Row> {
            cmds.iter()
                .filter(|c| c.group == group && if q.is_empty() { c.pinned } else { matches(&c.text, q) })
                .take(PER_GROUP)
                .map(|c| Row { group: c.group, lead: c.lead.clone(), text: c.text.clone(), meta: c.meta.clone(), act: c.act.clone() })
                .collect()
        };
        if self.mode == Mode::Commands {
            out.extend(static_group("Actions"));
            let mut chats = pick(&ix.chats, 1);
            chats.extend(pick(&ix.pilots, 1));
            out.extend(chats.into_iter().take(if q.is_empty() { 2 } else { PER_GROUP }));
            let pinned: Vec<Row> = ix.settings.iter().filter(|r| matches!(r.text.as_ref(), "Computers" | "Providers")).cloned().collect();
            out.extend(if q.is_empty() { pinned } else { pick(&ix.settings, 0) });
            out.extend(static_group("Pages"));
        }
        if self.mode == Mode::Search && q.is_empty() {
            // Owner ("I just want to see something pop up initially instead of searching"): the five places with the
            // newest activity, threads and DMs in one list; the Pilots Recent does not hold; the actions.
            out.extend(ix.recent.iter().cloned());
            out.extend(ix.pilots.iter().filter(|p| !ix.recent.iter().any(|r| r.act == p.act)).take(PER_GROUP).map(|r| Row { group: "Pilots", meta: None, ..r.clone() }));
            out.extend(static_group("Actions"));
            return out;
        }
        if q.is_empty() {
            return out;
        }
        if self.mode == Mode::Search {
            let mut chats = pick(&ix.chats, 0);
            chats.extend(pick(&ix.pilots, 0));
            out.extend(chats.into_iter().take(PER_GROUP));
        }
        out.extend(pick(&ix.automations, 0));
        if self.mode == Mode::Search {
            out.extend(pick(&ix.settings, 0));
        }
        let mut cache = self.hits.borrow_mut();
        if cache.0 != q {
            *cache = (q.to_string(), ix.search(q));
        }
        for group in ["Messages", "Docs", "Tickets", "Notes"] {
            out.extend(cache.1.iter().filter(|r| r.group == group).take(PER_GROUP).cloned());
        }
        out
    }

    /// The rows on show, grouped, in display order.
    pub fn rows(&self) -> Vec<Row> {
        if let Some(ix) = &self.index {
            return self.real_rows(ix);
        }
        let q = self.query.text.trim();
        let mut out: Vec<Row> = Vec::new();
        if self.mode == Mode::Search && q.is_empty() {
            // Something shows before typing; on the sample its five latest places, the Pilots Recent does not hold and
            // the actions.
            let cmds = commands(self.mac);
            let recent = sample_recent();
            let row = |c: &super::data::Command, group: &'static str, meta: Option<SharedString>| Row { group, lead: c.lead.clone(), text: c.text.clone(), meta, act: c.act.clone() };
            let fresh = |c: &&super::data::Command| !recent.iter().any(|r| r.act == c.act);
            out.extend(recent.iter().cloned());
            out.extend(cmds.iter().filter(|c| c.group == "Chats" && matches!(c.lead, Lead::Mark(_))).filter(fresh).take(PER_GROUP).map(|c| row(c, "Pilots", None)));
            out.extend(cmds.iter().filter(|c| c.group == "Actions" && c.pinned).map(|c| row(c, "Actions", c.meta.clone())));
            return out;
        }
        if self.mode == Mode::Commands {
            let cmds = commands(self.mac);
            for group in ["Actions", "Chats", "Settings", "Pages"] {
                let rows = cmds
                    .iter()
                    .filter(|c| c.group == group && if q.is_empty() { c.pinned } else { matches(&c.text, q) })
                    .take(if q.is_empty() { usize::MAX } else { PER_GROUP })
                    .map(|c| Row { group: c.group, lead: c.lead.clone(), text: c.text.clone(), meta: c.meta.clone(), act: c.act.clone() });
                out.extend(rows);
            }
        }
        if !q.is_empty() {
            let hits = corpus();
            for group in ["Messages", "Docs", "Tickets"] {
                let rows = hits
                    .iter()
                    .filter(|h| h.group == group && matches(&h.text, q))
                    .take(PER_GROUP)
                    .map(|h| Row { group: h.group, lead: h.lead.clone(), text: h.text.clone(), meta: Some(h.meta.clone()), act: h.act.clone() });
                out.extend(rows);
            }
        }
        out
    }

    pub fn key(&mut self, ev: &KeyDownEvent, cx: &App) -> PaletteKey {
        let n = self.rows().len();
        match ev.keystroke.key.as_str() {
            "down" | "up" if n > 0 => {
                let by: i32 = if ev.keystroke.key == "down" { 1 } else { -1 };
                self.highlighted = Some(match self.highlighted {
                    None if by > 0 => 0,
                    None => n - 1,
                    Some(h) => (h as i32 + by).rem_euclid(n as i32) as usize,
                });
                PaletteKey::Moved
            }
            "enter" => {
                let rows = self.rows();
                match rows.get(self.highlighted.unwrap_or(0)) {
                    Some(r) => PaletteKey::Pick(r.act.clone()),
                    None => PaletteKey::Ignored,
                }
            }
            _ => {
                if self.query.apply(ev, cx) {
                    self.highlighted = None;
                    PaletteKey::Typed
                } else {
                    PaletteKey::Ignored
                }
            }
        }
    }

    /// Typed text (the overlay's text sink): the query grows and the highlight resets.
    pub fn text(&mut self, s: &str) -> PaletteKey {
        if self.query.insert(s) {
            self.highlighted = None;
            PaletteKey::Typed
        } else {
            PaletteKey::Ignored
        }
    }
}

/// Opens the palette (Commands) or search over the page.
pub fn open(mode: Mode, query: &str, actions: &Actions, window: &mut Window, cx: &mut App) {
    let state = cx.new(|_| Palette::new(mode, query, actions.mac));
    let view = cx.new(|_| PaletteView { state: state.clone(), actions: actions.clone() });
    let (keys, typed) = (state.clone(), state.clone());
    let acts = actions.clone();
    overlays::open(
        Overlay::sheet(ID, TOP, WIDTH, move |_, _| view.clone().into_any_element())
            .on_text(move |s, window, cx| {
                typed.update(cx, |p, cx| {
                    p.text(s);
                    cx.notify();
                });
                window.refresh();
            })
            .on_key(move |ev, window, cx| {
            let r = keys.update(cx, |p, cx| {
                let r = p.key(ev, cx);
                cx.notify();
                r
            });
            match r {
                PaletteKey::Pick(act) => {
                    overlays::close(window, cx);
                    (acts.run)(act, window, cx);
                    true
                }
                PaletteKey::Ignored => false,
                _ => true,
            }
        }),
        window,
        cx,
    );
}

pub struct PaletteView {
    state: Entity<Palette>,
    actions: Actions,
}

/// `text` with every case-insensitive occurrence of `q` in 600.
fn highlighted_text(text: &SharedString, q: &str, role: Role, color: gpui::Hsla) -> gpui::Div {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return label(text.clone(), role, color);
    }
    let lower = text.to_lowercase();
    let mut runs = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&q) {
        let s = from + at;
        runs.push((s..s + q.len(), HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() }));
        from = s + q.len();
    }
    // Lowercasing can change byte lengths outside ASCII; fall back to plain text then.
    if lower.len() != text.len() {
        return label(text.clone(), role, color);
    }
    styled(role, color).child(StyledText::new(text.clone()).with_highlights(runs))
}

impl Render for PaletteView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let p = self.state.read(cx);
        let (rows, q, highlighted) = (p.rows(), p.query.clone(), p.highlighted);
        // The one way out of every pop-up (the shell's x, as Escape and a click outside) where "esc" stood: centred
        // in the input row, the search glyph mirrored on the left.
        let input = div()
            .relative()
            .h(u(PALETTE_INPUT_H))
            .child(div().absolute().left(u(SEARCH_X)).top_0().h_full().flex().items_center().child(overlays::glyph("search", SEARCH_GLYPH, t.text1)))
            .child(div().absolute().left(u(QUERY_X)).right(u(dialog::CLOSE + dialog::CLOSE_INSET)).top_0().h_full().flex().items_center().overflow_hidden().child(query_line(&q, "", Role::MESSAGE, t.text1, t.text3, true)))
            .child(dialog::close("palette-close"));
        let mut col = div().w_full().flex().flex_col().pb(u(PALETTE_PAD_B)).child(input);
        let mut group = "";
        // Owner (Search "looks very spread apart"; the @ menu "should just mimic that very
        // well"): the @ list's rows and heads, the kit's menu row at the pick list's row and its section label.
        for (i, r) in rows.iter().enumerate() {
            if r.group != group {
                group = r.group;
                let head_sel = format!("palette-head-{group}");
                col = col.child(div().px(u(PALETTE_LIST_PAD_X)).child(nova_kit::controls::menu::menu_label(group, cx).debug_selector(move || head_sel.clone())));
            }
            let id = ElementId::Name(format!("palette-row-{i}").into());
            let actions = self.actions.clone();
            let act = r.act.clone();
            let hover_state = self.state.clone();
            let mut row = nova_kit::controls::menu::menu_row(id, r.text.clone(), cx)
                .text(highlighted_text(&r.text, &q.text, nova_kit::controls::menu::TEXT, t.text1))
                .face(lead(&r.lead, 14., t.text1, &t), nova_kit::controls::menu::GLYPH)
                .height(nova_kit::controls::pick_list::ROW)
                .highlighted(highlighted == Some(i))
                .on_enter(move |window, cx| {
                    hover_state.update(cx, |p, cx| {
                        p.highlighted = Some(i);
                        cx.notify();
                    });
                    window.refresh();
                })
                .on_click(move |_, window, cx| {
                    overlays::close(window, cx);
                    (actions.run)(act.clone(), window, cx);
                });
            if let Some(m) = r.meta.clone() {
                row = row.hint(label(m, Role::META, t.text3));
            }
            col = col.child(div().px(u(PALETTE_LIST_PAD_X)).mb(u(nova_kit::controls::pick_list::ROW_GAP)).debug_selector(move || format!("palette-row-{i}")).child(row));
        }
        if rows.is_empty() && !q.is_empty() {
            col = col.child(div().h(u(nova_kit::controls::pick_list::ROW)).pl(u(EMPTY_X)).flex().items_center().child(label("No results", Role::SECONDARY, t.text3)));
        }
        col
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Keystroke, TestAppContext};
    use nova_shell::Route;

    fn key(s: &'static str) -> KeyDownEvent {
        KeyDownEvent { keystroke: Keystroke::parse(s).unwrap().with_simulated_ime(), is_held: false, prefer_character_input: false }
    }

    fn texts(p: &Palette) -> Vec<String> {
        p.rows().iter().map(|r| format!("{}: {}", r.group, r.text)).collect()
    }

    /// Owner (Search "looks very spread apart"; the @ menu "it's kind of like the search
    /// system... it should just mimic that very well"): Search draws the @ list's rows and section heads, one row
    /// height for both, each head sitting right on its first row.
    #[gpui::test]
    fn search_draws_the_at_lists_rows_and_heads(cx: &mut TestAppContext) {
        use nova_kit::controls::pick_list::{LABEL_H, ROW, ROW_GAP};
        cx.update(|cx| nova_kit::theme::init(cx));
        let p = Palette::new(Mode::Search, "", true);
        let rows: Vec<&'static str> = p.rows().iter().map(|r| r.group).collect();
        let (_v, cx) = cx.add_window_view(|_, cx| PaletteView { state: cx.new(|_| p), actions: Actions { mac: true, run: std::rc::Rc::new(|_, _, _| {}) } });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let at = |cx: &mut gpui::VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} draws"));
        assert!(rows.len() >= 3, "{rows:?}");
        for (i, group) in rows.iter().enumerate() {
            let row = at(cx, format!("palette-row-{i}"));
            assert_eq!(f32::from(row.size.height), ROW, "row {i}: the @ list's row");
            if i == 0 || rows[i - 1] != *group {
                let head = at(cx, format!("palette-head-{group}"));
                assert_eq!(f32::from(head.size.height), LABEL_H, "{group}: the @ list's head");
                assert!((f32::from(row.top() - head.bottom())).abs() <= 0.5, "{group}: its head sits on its first row: {head:?} {row:?}");
            } else {
                let above = at(cx, format!("palette-row-{}", i - 1));
                assert!(f32::from(row.top() - above.bottom()) <= ROW_GAP + 0.5, "row {i}: rows sit together");
            }
        }
    }

    /// Owner, Nov 30, asked whether the section heads should be raised: "follow reason machines and go from there (i
    /// think sizing might also play factors here apart from just color)". Reason's Search heads its groups ("Sessions",
    /// "Reasons", 11-dark-search) at its sidebar's section name, 13 / 420 on 18: every group Search lists, read from
    /// the list itself, draws its head on the 13's line. Control: a 12-px head fails the check.
    #[gpui::test]
    fn search_heads_are_reasons_section_name(cx: &mut TestAppContext) {
        const REASON_SECTION_SIZE: f32 = 13.0;
        const REASON_SECTION_NAME: nova_kit::typeface::Role = nova_kit::typeface::Role { size: REASON_SECTION_SIZE, weight: nova_kit::typeface::UI_WEIGHT, mono: false };
        let check = |g: &str, b: gpui::Bounds<gpui::Pixels>, cx: &mut gpui::VisualTestContext| -> Result<(), String> {
            let line = nova_kit::typeface::line_px(REASON_SECTION_NAME);
            let (h, w) = (f32::from(b.size.height), f32::from(b.size.width));
            let want = cx.update(|win, _| nova_kit::typeface::text_width(g, REASON_SECTION_NAME, win));
            if (h - line).abs() > 0.5 {
                Err(format!("{g}: a {h} line, Reason's section name stands on {line}"))
            } else if (w - want).abs() >= 1.0 {
                Err(format!("{g}: {w} wide, Reason's section name sets it {want}"))
            } else {
                Ok(())
            }
        };
        cx.update(|cx| nova_kit::theme::init(cx));
        for (mode, q) in [(Mode::Search, ""), (Mode::Commands, "")] {
            let p = Palette::new(mode, q, true);
            let mut groups: Vec<&'static str> = p.rows().iter().map(|r| r.group).collect();
            groups.dedup();
            assert!(groups.len() >= 2, "{groups:?}");
            let (_v, vcx) = cx.add_window_view(|_, cx| PaletteView { state: cx.new(|_| p), actions: Actions { mac: true, run: std::rc::Rc::new(|_, _, _| {}) } });
            vcx.run_until_parked();
            vcx.update(|window, cx| window.draw(cx).clear(cx));
            for g in groups {
                let sel: &'static str = Box::leak(format!("menu-head:{g}").into_boxed_str());
                let head = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} draws"));
                check(g, head, vcx).unwrap_or_else(|e| panic!("{e}"));
            }
        }
        struct Plant;
        impl Render for Plant {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                div().child(nova_kit::typeface::label("Sessions", nova_kit::typeface::Role::CAPTION, cx.theme().text3).debug_selector(|| "plant-head".into()))
            }
        }
        let (_p, pcx) = cx.add_window_view(|_, _| Plant);
        pcx.update(|window, cx| window.draw(cx).clear(cx));
        let planted = pcx.debug_bounds("plant-head").expect("the plant");
        assert!(check("Sessions", planted, pcx).is_err(), "control: a 12-px head fails");
    }

    #[test]
    fn empty_query_lists_the_006_commands() {
        let p = Palette::new(Mode::Commands, "", true);
        assert_eq!(
            texts(&p),
            [
                "Actions: New chat",
                "Actions: New routine",
                "Actions: New ticket",
                "Chats: site-launch",
                "Chats: Lead",
                // Contract change, owner: "I feel like it shouldn't be called Models". The pinned page is Providers.
                "Settings: Computers",
                "Settings: Providers"
            ]
        );
        assert_eq!(p.rows()[0].meta.as_deref(), Some("\u{2318}N"));
        assert_eq!(Palette::new(Mode::Commands, "", false).rows()[0].meta.as_deref(), Some("Ctrl+N"));
    }

    /// 826: the palette's hit on a one-Pilot DM goes to that DM, never to its thread as a channel (which would offer
    /// reactions); control: a plain thread's hit goes to its channel.
    #[test]
    fn a_palette_hit_on_a_dm_goes_to_the_dm() {
        let api = nova_data::testing::boot_temp("palette-dm-826").api;
        let mate = api.teammate_save(nova_data::sequence_core::teammates::Draft { name: "Scout".into(), agent: "claude".into(), ..Default::default() }, None, None).expect("a pilot");
        let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().expect("its DM thread");
        let plain = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            s.add_message(dm, "user", "text", "Thanks, that is all zebrafish.").unwrap();
            s.add_message(plain, "user", "text", "More zebrafish in the parser.").unwrap();
        }
        let go: Vec<Act> = Index::load(api).search("zebrafish").into_iter().map(|r| r.act).collect();
        assert!(go.contains(&Act::Go(Route::Dm(mate.id.clone().into()))), "the DM's hit opens the DM: {go:?}");
        assert!(!go.contains(&Act::Go(Route::Channel(crate::real::thread_key(dm).into()))), "never as a channel: {go:?}");
        assert!(go.contains(&Act::Go(Route::Channel(crate::real::thread_key(plain).into()))), "control: {go:?}");
    }

    /// Walk round 2, finding 15: one row listed four times. Replies that read the same in the same chat are one hit
    /// there (they open the same place); the same words in another chat are still their own.
    #[test]
    fn the_same_words_in_one_chat_are_one_hit() {
        let api = nova_data::testing::boot_temp("palette-dedupe").api;
        let a = api.create_thread("After".into(), "claude".into(), None, None, None).unwrap();
        let b = api.create_thread("Before".into(), "claude".into(), None, None, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            for _ in 0..4 {
                s.add_message(a, "user", "text", "the zebrafish again").unwrap();
            }
            s.add_message(b, "user", "text", "the zebrafish again").unwrap();
        }
        let rows = Index::load(api).search("zebrafish");
        let hits: Vec<_> = rows.iter().map(|r| (r.text.to_string(), r.meta.clone())).collect();
        assert_eq!(hits.len(), 2, "one per chat: {hits:?}");
    }

    #[test]
    fn search_lists_the_007_hits() {
        let p = Palette::new(Mode::Search, "signup", true);
        assert_eq!(
            texts(&p),
            [
                "Messages: The signup form goes live Friday",
                "Messages: Shorten the signup copy",
                "Docs: Signup page brief",
                "Docs: Signup checklist",
                "Tickets: Signup form"
            ]
        );
    }

    /// Contract change (owner: "I just want to see something pop up initially instead of
    /// searching"): search opens on the recent threads, the Pilots and the actions, before a key is typed. It was empty.
    #[test]
    fn search_shows_recents_pilots_and_actions_before_typing() {
        let rows = texts(&Palette::new(Mode::Search, "", true));
        let groups: Vec<&str> = rows.iter().map(|r| r.split(':').next().unwrap()).fold(Vec::new(), |mut g, x| {
            if g.last() != Some(&x) {
                g.push(x);
            }
            g
        });
        assert_eq!(groups, ["Recent", "Pilots", "Actions"], "{rows:?}");
        // Owner ("most recent DMs, most recent threads"): Recent mixes threads and DMs, five of them, and
        // the Pilots under it are the ones Recent does not already hold.
        let recent: Vec<&str> = rows.iter().filter_map(|r| r.strip_prefix("Recent: ")).collect();
        assert_eq!(recent.len(), 5, "{rows:?}");
        assert!(recent.contains(&"Signup form") && recent.contains(&"Lead"), "a thread and a DM: {rows:?}");
        assert!(!rows.contains(&"Pilots: Lead".to_string()) && rows.contains(&"Pilots: Scout".to_string()), "{rows:?}");
        assert!(rows.contains(&"Actions: New chat".to_string()), "{rows:?}");
        assert!(!rows.iter().any(|r| r.starts_with("Messages") || r.starts_with("Docs")), "hits wait for a query: {rows:?}");
    }

    /// Contract change (owner: "it should pop up with most recent work, top 5 most recent things you've
    /// worked on... most recent DMs, most recent threads, either archived or settled, doesn't matter"; it led with the
    /// places opened last): on the person's data Search opens on the five places with the newest activity, threads
    /// (a settled one too) and Pilot DMs in one list; a sixth, older one waits for typing, even when it was opened last.
    #[test]
    fn search_opens_on_the_five_latest_threads_and_dms_settled_or_not() {
        use nova_data::sequence_core::threadstatus::ThreadStatus;
        let booted = nova_data::testing::boot_temp("palette-recent-settle");
        let api = booted.api.clone();
        std::env::set_var("SEQUENCE_DATA", &booted.paths.data);
        crate::pages::foundations::settings::enable_for_this_test();
        let ids: Vec<i64> = ["Oldest", "Parser", "Release notes", "Docs pass", "Login fix"].iter().map(|t| api.create_thread((*t).into(), "claude".into(), None, None, None).unwrap()).collect();
        api.teammate_save(nova_data::sequence_core::teammates::Draft { name: "Scout".into(), agent: "claude".into(), ..Default::default() }, None, None).expect("a pilot");
        let scout = api.teammates_list(None).unwrap().into_iter().find(|t| t.name == "Scout").expect("Scout").id;
        let dm = api.teammate_dm(scout, None).expect("Scout's DM")["thread_id"].as_i64().expect("its thread");
        {
            let s = api.store.lock().unwrap();
            // Last activity, oldest first; Release notes is then settled.
            for (id, at) in [(ids[0], 1_000), (ids[1], 2_000), (dm, 3_000), (ids[2], 4_000), (ids[3], 5_000), (ids[4], 6_000)] {
                s.set_thread_status(id, ThreadStatus::Done, at).unwrap();
            }
            s.set_thread_settled(ids[2], true, 7_000).unwrap();
        }
        crate::real::set_recent_opened(&[crate::real::thread_key(ids[0]).into()]);
        let p = Palette { mode: Mode::Search, query: Query::new(""), highlighted: None, mac: true, index: Some(Index::load(api)), hits: RefCell::default() };
        let rows = texts(&p);
        crate::pages::foundations::settings::isolate();
        let recent: Vec<&str> = rows.iter().filter_map(|r| r.strip_prefix("Recent: ")).collect();
        assert_eq!(recent, ["Login fix", "Docs pass", "Release notes", "Scout", "Parser"], "newest activity first, the settled one and the DM among them: {rows:?}");
        assert!(rows.contains(&"Actions: New chat".to_string()), "{rows:?}");
    }

    #[gpui::test]
    fn typing_filters_and_enter_picks(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let mut p = Palette::new(Mode::Commands, "", true);
            for k in ["f", "a", "c", "t"] {
                assert_eq!(p.key(&key(k), cx), PaletteKey::Ignored, "a printable key is left to the text sink");
                assert_eq!(p.text(k), PaletteKey::Typed);
            }
            let rows = texts(&p);
            assert_eq!(rows[0], "Chats: factory-rules", "{rows:?}");
            assert!(texts(&Palette::new(Mode::Commands, "mission", true)).contains(&"Pages: Mission Control".to_string()), "the renamed page is found by its name");
            assert_eq!(p.key(&key("enter"), cx), PaletteKey::Pick(Act::Go(Route::Channel("factory-rules".into()))), "enter takes the first row");
            assert_eq!(p.key(&key("down"), cx), PaletteKey::Moved);
            assert_eq!(p.key(&key("down"), cx), PaletteKey::Moved);
            assert_eq!(p.highlighted, Some(1 % rows.len()), "the second down, wrapping over a short list");
            assert_eq!(p.key(&key("backspace"), cx), PaletteKey::Typed);
            assert_eq!(p.highlighted, None, "typing resets the highlight");
            assert_eq!(p.query.text, "fac");
        });
    }

    #[test]
    fn nothing_matches_nothing_shows() {
        let p = Palette::new(Mode::Commands, "zzzz", true);
        assert!(p.rows().is_empty());
    }

    #[gpui::test]
    fn the_peer_chats_list_and_their_kept_history_searches(cx: &mut TestAppContext) {
        use nova_data::seq_shell::peers::commands::{peer_acknowledge, peer_host, start_with};
        use nova_data::seq_shell::peers::machine::NetFactory;
        use nova_data::seq_shell::peers::net::{MemNetwork, Net};
        use nova_data::seq_shell::peers::testing::MemVault;
        use nova_data::testing::boot_temp;

        // A node as a page's first read would have started it (an in-memory key and network, never the OS vault):
        // `live.peers` set without the pump a real start spawns, so the test adds no threads of its own.
        let booted = boot_temp("palette-peers");
        let api = booted.api.clone();
        let data = booted.paths.data.clone();
        cx.update(|cx| nova_data::install(booted, cx));
        let net = MemNetwork::new();
        let vault = Arc::new(MemVault::default());
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let p: nova_data::Peers = Arc::new(start_with(&data.join("peers"), &*vault, f, "Max", None));
        api.live.get().unwrap().peers.set(p.clone()).ok().expect("the node is not up yet");
        peer_acknowledge(&p).expect("the yes on record");
        peer_host(&api, &p, "c1".into(), Some("Editor".into()), None, None).expect("host the chat");
        nova_data::peers::send(&p, "c1", "the signup launch plan", vec![]).expect("send in it");
        // Sends land in the chat's kept history on the machine's next pump; a real node pumps on its own thread.
        let _ = p.with(|m| m.pump(nova_data::seq_shell::peers::commands::now_ms()));

        let chats = texts(&Palette::new(Mode::Commands, "editor", true));
        assert!(chats.contains(&"Chats: Editor".to_string()), "the peer chat lists beside the threads: {chats:?}");
        let hits = Palette::new(Mode::Search, "signup", true);
        let texts = texts(&hits);
        assert!(texts.iter().any(|t| t.contains("signup launch plan")), "the kept history searches: {texts:?}");
        assert!(hits.rows().iter().any(|r| r.act == Act::Go(Route::Channel("peer:c1".into()))), "a peer hit opens the peer thread");
        p.shutdown();
    }
}
