//! The Inbox: everything that came in, one line each over the whole width, and what one opens takes the whole page, drawn
//! as what it is: a letter, messages, a pull request, a meeting. What agents ask stands on top of the same list, with the
//! answers it has everywhere (`inbox`). The places it comes from stand at the left of the page.

use std::collections::{BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use nova_desk::adds::Step;
use nova_desk::came::{Id, Known, One};
use nova_desk::notice::About;
use nova_desk::through::{At as Asked, Row};
use nova_desk::went::CLEARED;
use nova_desk::{
    Card, Desk, Need, Press, Shows, Sign, View, services,
    words::{self, UNDO},
};
use nova_model::brain::{
    DoFeed, DoTalk, Entry as Said, Feed, Kind, Look, Pull, Sorting, Stand, Talk, Which, repeats_from,
};
use nova_model::tools::Lead;
use nova_model::{Decided, DecisionId, HostId, MAIL, Ms, Server, ServerId, servers::DoServer};
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, NodeId, PointerButton, ui};
use stencil_window::system::{OpenDialog, Pick};

use super::goes::{self, LEARNS, LETTERS, READS, READS_MAIL};
use super::row::{self, Entry, can, just, switch_line};
use super::table::{self, Is};
use super::{At, Mine, Only, Page, change, connect, connected, inbox, sifts, visit};
use crate::float::Under;
use crate::moving;
use crate::nova::Nova;
use crate::pages::End;
use crate::press::{self, choice, hand, item, press, wants_tab};
use crate::start::Icon;
use crate::unroll::rolls;
use crate::{clock, count, marks};

const FILES: usize = 12;
const HOUR: Ms = 3_600_000;
const DAY: Ms = 24 * HOUR;
const FIND: &str = "find-came";
const ASK: &str = "ask-came";
/// Mailboxes of others than Google. All else is one of Gmail, also with an address of one's own.
const OTHERS: &[&str] =
    &["icloud.", "me.com", "mac.com", "outlook.", "hotmail.", "live.", "yahoo.", "gmx.", "proton", "fastmail."];

/// Nothing is looked for: then what agents ask stands on top.
pub fn is_plain(it: &Look) -> bool {
    it.words.trim().is_empty() && it.feed.is_none() && it.pile.is_none() && it.which == Which::Open
}

/// The talks of the list, each with its place in what came in. What stands there as a question is not there once more.
pub fn talks<'a>(d: &'a Desk, page: &Page) -> Vec<(usize, &'a One)> {
    let (plain, open, works) = (page.plain, page.open, page.only == Some(Only::Works));
    let asks = move |it: &One| {
        let shows = |id: &DecisionId| {
            !page.through.hides.contains(id) && d.decision(*id).is_some_and(|it| it.state == Decided::Open)
        };
        plain && open != Some(At::Talk(it.id)) && it.card.as_ref().is_some_and(shows)
    };
    let all = d.came().talks().enumerate().filter(move |it| !works && !asks(it.1));
    all.filter(|it| page.only != Some(Only::Waits) || d.is_waiting(it.1)).collect()
}

/// The card of the letter that one reads.
pub fn open_card(d: &Desk, page: &Page) -> Option<DecisionId> {
    if let Some(At::Talk(id)) = page.open { d.came().of(id)?.card } else { None }
}

/// The cards that this list shows as talks. That of the letter one reads has its answers there, so it is none of them.
pub fn as_talks(d: &Desk, page: &Page) -> HashSet<DecisionId> {
    let open = open_card(d, page);
    d.letters_as_talks().into_iter().filter(|it| Some(*it) != open).collect()
}

/// What agents ask and services want that was put off. A letter that was stands among the letters.
pub fn put_off(d: &Desk) -> Vec<(Ms, Need)> {
    let letters = d.came().stream().map_or(&[][..], |it| &it.letters);
    let letter = |need: &Need| matches!(need, Need::Decision(id) if letters.contains(id));
    d.put_away().iter().copied().filter(|it| it.0 < CLEARED && !letter(&it.1)).collect()
}

/// When one of these waits for a word again though nothing comes in.
pub fn again(d: &Desk, all: &[(usize, &One)]) -> Ms {
    let later = |it: &Talk| d.decision(it.card?)?.later.filter(|at| *at > d.now());
    all.iter().filter_map(|it| later(it.1)).min().unwrap_or(Ms::MAX)
}

/// A letter goes under its sender, as long as it needs nothing.
pub fn sender(d: &Desk, it: &Talk) -> Option<u64> {
    let plain = it.kind == Kind::Mail && !it.who.is_empty() && it.stand != Stand::Later && !d.is_waiting(it);
    plain.then(|| {
        let mut key = DefaultHasher::new();
        (&it.feed, &it.who).hash(&mut key);
        key.finish()
    })
}

/// All that shows and needs no answer is done with one press, and comes back with one.
pub fn clears(nova: &mut Nova) {
    change(nova, |page, d| {
        let ids: Vec<_> = talks(d, page).into_iter().filter(|it| !d.is_waiting(it.1)).map(|it| it.1.id).collect();
        if page.asks_here() {
            page.through.clear(d);
        }
        if !ids.is_empty() {
            let says = format!("{} that needed no answer", words::many(ids.len(), "thing", "things"));
            d.do_talks(ids, DoTalk::Done, &says);
        }
    });
}

/// The pull request that is in front, if one is.
pub fn pull_of(d: &Desk, page: &Page) -> Option<DecisionId> {
    let id = match page.open {
        Some(At::Talk(id)) => d.came().of(id)?.card,
        Some(_) => None,
        None => match page.through.open().filter(|_| page.reads)? {
            Asked::Need(Need::Decision(id)) => Some(id),
            _ => None,
        },
    }?;
    d.decision(id).filter(|it| it.source == "github" && it.url.is_some()).map(|it| it.id)
}

pub fn picture(kind: Kind) -> Icon {
    match kind {
        Kind::Mail => Icon::Inbox,
        Kind::Message => Icon::MessageSquare,
        Kind::Meeting => Icon::Mic,
        Kind::Agent => Icon::Cell,
        Kind::Service => Icon::Plug,
    }
}

/// The sign that this place has everywhere, in its own colours.
pub fn logo(doc: &mut Document, at: NodeId, key: &str, kind: Kind, name: &str) -> NodeId {
    let gmail = kind == Kind::Mail && !OTHERS.iter().any(|it| name.contains(it));
    let service = services::by_key(key);
    ui!(retain doc, at => <span class="logo" aria-hidden="true">
        if gmail {
            <svg viewBox="52 36 88 78">
                <path class="gmail-a" d="M58 108h14V74L52 59v43c0 3.32 2.69 6 6 6"/>
                <path class="gmail-b" d="M120 108h14c3.32 0 6-2.69 6-6V59l-20 15"/>
                <path class="gmail-c" d="M120 48v26l20-15v-8c0-7.42-8.47-11.65-14.4-7.2"/>
                <path class="gmail-d" d="M72 74V48l24 18 24-18v26L96 92"/>
                <path class="gmail-e" d="M52 51v8l20 15V48l-5.6-4.2c-5.94-4.45-14.4-.22-14.4 7.2"/>
            </svg>
        } else if kind == Kind::Message && service.is_none() {
            <svg viewBox="0 0 24 24">
                <path class="messages-a" d="M5.6 0h12.8A5.6 5.6 0 0 1 24 5.6v12.8a5.6 5.6 0 0 1-5.6 5.6H5.6A5.6 5.6 0 0 1 0 18.4V5.6A5.6 5.6 0 0 1 5.6 0z"/>
                <path class="messages-b" d="M12 5.2c-4.3 0-7.6 2.7-7.6 6.1 0 2 1.1 3.7 2.9 4.8-.1.9-.6 1.8-1.3 2.4 1.4 0 2.7-.5 3.7-1.3.7.1 1.5.2 2.3.2 4.3 0 7.6-2.7 7.6-6.1S16.3 5.2 12 5.2z"/>
            </svg>
        } else if key == "slack" {
            <svg viewBox="0 0 24 24">
                <path class="slack-a" d="M5.042 15.165a2.528 2.528 0 0 1-2.52 2.523A2.528 2.528 0 0 1 0 15.165a2.527 2.527 0 0 1 2.522-2.52h2.52v2.52zM6.313 15.165a2.527 2.527 0 0 1 2.521-2.52 2.527 2.527 0 0 1 2.521 2.52v6.313A2.528 2.528 0 0 1 8.834 24a2.528 2.528 0 0 1-2.521-2.522v-6.313z"/>
                <path class="slack-b" d="M8.834 5.042a2.528 2.528 0 0 1-2.521-2.52A2.528 2.528 0 0 1 8.834 0a2.528 2.528 0 0 1 2.521 2.522v2.52H8.834zM8.834 6.313a2.528 2.528 0 0 1 2.521 2.521 2.528 2.528 0 0 1-2.521 2.521H2.522A2.528 2.528 0 0 1 0 8.834a2.528 2.528 0 0 1 2.522-2.521h6.312z"/>
                <path class="slack-c" d="M18.956 8.834a2.528 2.528 0 0 1 2.522-2.521A2.528 2.528 0 0 1 24 8.834a2.528 2.528 0 0 1-2.522 2.521h-2.522V8.834zM17.688 8.834a2.528 2.528 0 0 1-2.523 2.521 2.527 2.527 0 0 1-2.52-2.521V2.522A2.527 2.527 0 0 1 15.165 0a2.528 2.528 0 0 1 2.523 2.522v6.312z"/>
                <path class="slack-d" d="M15.165 18.956a2.528 2.528 0 0 1 2.523 2.522A2.528 2.528 0 0 1 15.165 24a2.527 2.527 0 0 1-2.52-2.522v-2.522h2.52zM15.165 17.688a2.527 2.527 0 0 1-2.52-2.523 2.526 2.526 0 0 1 2.52-2.52h6.313A2.527 2.527 0 0 1 24 15.165a2.528 2.528 0 0 1-2.522 2.523h-6.313z"/>
            </svg>
        } else if let Some(it) = service {
            <span class={format!("logo-of logo-{}", it.key)}><i:{connect::mark(it)}/></span>
        } else { <i:{picture(kind)}/> }
    </span>)
}

/// One line of the bar at the left. `site`: the end of an address, in a quieter tone: what tells two mailboxes apart
/// stands before it.
struct Place<'a> {
    id: String,
    name: &'a str,
    site: &'a str,
    many: u32,
    on: bool,
    title: String,
    wrong: bool,
}

fn place(
    doc: &mut Document,
    at: NodeId,
    it: &Place,
    sign: impl Fn(&mut Document, NodeId) -> NodeId,
    does: impl Fn(&mut Nova) + 'static,
) -> NodeId {
    let whole = format!("{}{}", it.name, it.site);
    // A number has no name, and a sign alone says none.
    let heard = [&*whole, &it.title].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(", ");
    let heard = if it.many > 0 { format!("{heard}, {} open", it.many) } else { heard };
    ui!(retain doc, at =>
        <button id={&it.id} class="row rail-one" class:on={it.on} class:wrong={it.wrong} aria-pressed={it.on.to_string()} aria-label={heard} data-whole={whole} data-more={&it.title} on:click={press(does)}>
            <span class="rail-sign">{|doc: &mut Document, at| sign(doc, at)}</span><span class="rail-name fades"><span>{it.name}</span><span class="rail-site">{it.site}</span></span>
            if it.many > 0 { <span class="digits rail-many">{|doc: &mut Document, at| crate::count::bare(doc, at, &it.many.to_string())}</span> }
        </button>
    )
}

/// What one can read has no tip that says it again: it lay over the signs of the rows below. A name that is cut has one, a
/// sign that stands alone, and a source with something wrong.
pub fn tips(doc: &mut Document, at: NodeId) {
    for row in doc.query_all_in(at, ".rail-one").unwrap_or_default() {
        let name = doc.query_all_in(row, ".rail-name").unwrap_or_default().first().copied();
        // What is hidden keeps the size that it had.
        let cut = name.is_none_or(|it| !doc.rendered(it) || doc.scroll_size(it).w > doc.box_size(it).w + 0.5);
        let says =
            |doc: &Document, of| doc.attr(row, of).and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default();
        let (whole, more) = (says(doc, "data-whole"), says(doc, "data-more"));
        let tip: Vec<_> =
            [if cut { whole } else { String::new() }, more].into_iter().filter(|it| !it.is_empty()).collect();
        let tip = tip.join(", ");
        if tip == says(doc, "title") {
            continue;
        }
        if tip.is_empty() { doc.remove_attr(row, "title") } else { doc.set_attr(row, "title", tip) }
    }
}

fn icon(it: Icon) -> impl Fn(&mut Document, NodeId) -> NodeId {
    move |doc, at| ui!(retain doc, at => <span class="logo"><i:{it}/></span>)
}

/// All of it, or all of one place. Words that were typed stay.
fn looks(nova: &mut Nova, look: impl FnOnce(&mut Look)) {
    change(nova, |page, d| {
        page.only = None;
        page.shuts();
        d.look_for(|it| {
            *it = Look { words: it.words.clone(), worth: true, count: nova_desk::came::FIRST, ..Look::default() };
            look(it);
        });
    });
}

/// Only this of the Inbox, and everything again with the same press.
pub fn part(nova: &mut Nova, only: Only, which: Which) {
    change(nova, |page, d| {
        let which = if only == Only::Done { Which::Done } else { which };
        let on = page.only == Some(only) && d.came().look.which == which;
        page.only = (!on).then_some(only);
        page.shuts();
        d.look_for(|it| (it.which, it.feed) = (if on { Which::Open } else { which }, None));
        if page.only == Some(Only::Memory) {
            d.look_at_facts();
        }
    });
}

/// The ways to look at what came in, each place it comes from, and what Nova keeps. It is part of the page: the list of
/// the window at the left stays as it is everywhere else.
pub fn rail(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let (d, came) = (&nova.desk, nova.desk.came());
    let (look, none) = (&came.look, nova_model::brain::Stream::default());
    let it = came.stream().unwrap_or(&none);
    let apart = |only| page.only == Some(only);
    // One alone is all that the Inbox has, unless it is broken and says so here.
    let several = it.feeds.len() > 1 || it.feeds.iter().any(|it| !it.wrong.is_empty());
    let reader = reader_name(d);
    let may_read = reader.is_some() || !it.readers.is_empty() && it.feeds.iter().any(|it| it.kind == Kind::Mail);
    let reads = reader.as_ref().map_or("Sorted by rules".to_owned(), |name| format!("Sorted by {name}"));
    let knows = it.learned + d.memories().len() as u32;
    let all = matches!(page.only, None | Some(Only::All)) && look.which == Which::Open && look.feed.is_none();
    // What is looked for is looked for in everything.
    let worth = look.worth && look.words.trim().is_empty();
    let done = d.done_lately().iter().filter(|it| it.0 >= d.today()).count();
    let later = page.mail && look.which == Which::Later;
    let later_too = put_off(d).len() as u32;
    // What needs one stands right under what is important.
    let ways = [
        (IMPORTANT, Icon::Star, 6, it.worth, all && worth, Only::All, Which::Open),
        ("Needs you", Icon::Asks, 1, d.needs_me() as u32, apart(Only::Waits), Only::Waits, Which::Open),
        (EVERYTHING, Icon::Inbox, 0, it.open, all && !worth, Only::All, Which::Open),
        ("In progress", Icon::Works, 2, d.all_at_work().len() as u32, apart(Only::Works), Only::Works, Which::Open),
        ("Later", Icon::Clock, 0, it.later + later_too, later, Only::All, Which::Later),
        ("Done", Icon::Check, 5, done as u32, apart(Only::Done), Only::Done, Which::Done),
    ];
    let alt = if cfg!(target_os = "macos") { "Option" } else { "Alt" };
    ui!(retain doc, at => <nav class="rail" aria-label="Inbox">
        <div class="rail-part inbox-four" role="group" aria-label="Show only">
            for (name, icon, key, many, on, only, which) in ways.iter().copied(), key = name {
                <button id={if name == IMPORTANT { "came-inbox".into() } else { format!("way-{}", name.to_lowercase().replace(' ', "-")) }} class="row rail-one inbox-one" class:asks={only == Only::Waits} class:on={on} aria-pressed={on.to_string()}
                    data-whole={name} data-more={if key == 0 { String::new() } else { format!("{alt}+{key}") }}
                    on:click={press(move |n| match name {
                        IMPORTANT => sees(n, true),
                        EVERYTHING => sees(n, false),
                        _ => part(n, only, which),
                    })}><span class="rail-sign"><span class="logo"><i:{icon}/></span></span><span class="rail-name fades">{name}</span>if many > 0 { <span class="digits rail-many">{|doc: &mut Document, at| count::draw(doc, at, &many.to_string())}</span> }</button>
            }
        </div>
        if several { <h3 class="rail-head">"Sources"</h3> }
        <div class="rail-part">
            for feed in it.feeds.iter().filter(|_| several), key = feed.key.clone() {
                <div>{|doc: &mut Document, at| {
                    let on = !apart(Only::Memory) && !apart(Only::Library) && look.feed.as_ref() == Some(&feed.key);
                    let key = feed.key.clone();
                    let (name, site) = feed.name.split_at(feed.name.find('@').filter(|_| feed.kind == Kind::Mail).unwrap_or(feed.name.len()));
                    let one = Place { id: format!("from-{key}"), name, site, many: feed.open, on, title: feed.wrong.clone(), wrong: !feed.wrong.is_empty() };
                    place(doc, at, &one, |doc, at| logo(doc, at, &feed.key, feed.kind, &feed.name), move |n| { let key = key.clone(); looks(n, |it| (it.feed, it.worth) = (Some(key), false)) })
                }}</div>
            }
            if may_read {
                <div class="rail-reads">{|doc: &mut Document, at| place(doc, at, &Place { id: "came-reader".into(), name: &reads, site: "", many: 0, on: false, title: String::new(), wrong: false }, icon(Icon::List), |n| readers(n, "came-reader"))}
                    if reader.is_some() { <button id="came-reader-off" class="icon small" title="Only rules" aria-label="Let no model read letters" on:click={press(|n| n.act(|d| d.read_by(None)))}><i:x/></button> }
                </div>
            }
            <div>{|doc: &mut Document, at| place(doc, at, &Place { id: "came-add".into(), name: "Add source", site: "", many: 0, on: false, title: String::new(), wrong: false }, icon(Icon::Plus), adds)}</div>
        </div>
        <h3 class="rail-head">"Kept"</h3>
        <div class="rail-part">
            <div>{|doc: &mut Document, at| place(doc, at, &Place { id: "came-memory".into(), name: "Memory", site: "", many: knows, on: apart(Only::Memory), title: "What Nova knows".into(), wrong: false }, icon(Icon::Brain), |n| part(n, Only::Memory, Which::Open))}</div>
            <div>{|doc: &mut Document, at| place(doc, at, &Place { id: "came-library".into(), name: "Library", site: "", many: 0, on: apart(Only::Library), title: String::new(), wrong: false }, icon(Icon::Folder), |n| part(n, Only::Library, Which::Open))}</div>
        </div>
    </nav>)
}

fn reader_name(d: &Desk) -> Option<String> {
    let pick = d.reader()?;
    let mut all = d.readers().into_iter().flat_map(|it| it.1);
    let name = all.find(|it| it.1.agent == pick.agent && it.1.model == pick.model).map(|it| it.0);
    Some(name.or_else(|| pick.model.clone()).unwrap_or_else(|| pick.agent.clone()))
}

fn whose(who: &str, model: &str) -> String {
    if who.is_empty() { format!("Goes to who runs {model}") } else { format!("Goes to {who}") }
}

/// Which model reads what the rules leave open.
fn readers(nova: &mut Nova, under: &'static str) {
    let on = nova.desk.reader().cloned();
    let mut all = vec![choice("No model, only rules", on.is_none(), |n| n.act(|d| d.read_by(None)))];
    for (program, models) in nova.desk.readers() {
        all.push(MenuItem::section(program));
        for (name, pick) in models {
            let same = on.as_ref().filter(|it| it.agent == pick.agent);
            let (knows, is) = (same.is_some(), same.is_some_and(|it| it.model == pick.model));
            all.push(choice(name.clone(), is, move |n| {
                if knows {
                    return n.act(|d| d.read_by(Some(pick.clone())));
                }
                // The first letter goes there only after this was read and pressed.
                let (yes, pick) = (format!("Let {name} read them"), pick.clone());
                let goes = whose(n.desk.reads_at(&pick.agent), &name);
                let says = [goes, "Sender, subject, first words".into()].map(MenuItem::section);
                let yes = item(Icon::Check, yes, move |n| n.act(|d| d.read_by(Some(pick.clone()))));
                n.menu(Under::Node(under.into()), "Who reads letters", says.into_iter().chain([yes]).collect());
            }));
        }
    }
    nova.menu(Under::Node(under.into()), "Who reads letters", all);
}

/// Where one looks for something, and by what the lines stand together.
pub fn head(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let came = nova.desk.came();
    ui!(retain doc, at => <div class="mail-top">
        <div class="mail-find">
            <div>{|doc: &mut Document, at| Entry { id: FIND, name: "Search everything", begins: &came.look.words, secret: false, types: Some(Rc::new(finds)), enter: Rc::new(|_, _| ()), leave: None }.draw(doc, at)}</div>
            <button id="came-now" class="icon" title="Look everywhere now" aria-label="Look everywhere now" aria-busy={came.busy.to_string()} disabled={came.busy} on:click={press(|n| n.act(Desk::bring_all))}><i:{Icon::RefreshCw}/></button>
            if page.only != Some(Only::Works) { <div class="mail-bys"><div>{|doc: &mut Document, at| sifts::button(doc, at, nova)}</div><div>{|doc: &mut Document, at| table::together(doc, at, nova)}</div></div> }
        </div>
        if page.only != Some(Only::Works) { <div>{|doc: &mut Document, at| sifts::chips(doc, at, nova, page)}</div> }
    </div>)
}

const IMPORTANT: &str = "Important";
pub const EVERYTHING: &str = "Everything";

/// What is worth the person's time, or all that is open.
fn sees(nova: &mut Nova, worth: bool) {
    looks(nova, |it| {
        it.worth = worth;
        if worth {
            it.words.clear();
        }
    });
    if worth {
        empties(nova);
    }
}

/// Nothing is looked for any more, and the field says so.
pub fn empties(nova: &mut Nova) {
    nova.later(|doc, _| {
        if let Some(field) = doc.get_element_by_id(FIND) {
            doc.set_input_value(field, "");
        }
    });
}

fn finds(nova: &mut Nova, text: &str) {
    change(nova, |page, d| {
        page.led = None;
        // It is looked for in what came in, and not among those that work.
        if !page.mail && !text.is_empty() {
            page.only = None;
        }
        d.look_for(|look| look.words = text.into());
    });
}

/// What it is about, and its first words. Without a subject the words are what it is about.
pub fn titled(it: &Talk) -> (&str, &str) {
    if it.title.trim().is_empty() { (&it.line, "") } else { (&it.title, &it.line) }
}

/// Whether the person can say what this is worth to them. Agents, meetings and services bring only what is about them.
pub fn may_judge(it: &Talk) -> bool {
    matches!(it.kind, Kind::Mail | Kind::Message)
}

/// The person puts right what a rule or a model said of it.
pub fn judges(d: &Desk, id: Id) -> Vec<MenuItem> {
    let Some(it) = d.came().of(id).filter(|it| may_judge(it) && d.is_of(id).is_none()) else { return vec![] };
    let (worth, who) = (it.worth, it.who.clone());
    let says = |worth, always| move |n: &mut Nova| change(n, |_, d| d.say_worth(id, worth, always));
    let mut all = vec![if worth {
        item(Icon::X, "Only this one is not important", says(false, false))
    } else {
        item(Icon::Star, "Only this one is important", says(true, false))
    }];
    if !who.is_empty() {
        all.push(item(Icon::Star, format!("All from {who} is important"), says(true, true)));
        if worth {
            all.push(item(Icon::X, format!("Nothing from {who} is important"), says(false, true)));
        }
    }
    all
}

/// An agent did something with what is here. The person sees who, and takes it back with one press.
pub fn sorts(doc: &mut Document, at: NodeId, nova: &Nova, it: &Sorting) -> NodeId {
    let (by, batch) = (it.by, it.batch);
    let who = nova.desk.thing(by).map_or("An agent", |it| &it.name);
    let says = format!("{} {}", it.many, it.to);
    ui!(retain doc, at => <div class="came-sorted" role="group" aria-label={format!("{who}, {says}")}>
        <i:{Icon::Inbox}/>
        <button class="act bare fades" title={format!("Open {who}")} on:click={press::opens(move |n| n.act_then_type(|d| d.visit(View::Thing(by))))}>{who}</button>
        <span class="fades digits">{&says}</span>
        <span class="mail-since digits">{|doc: &mut Document, at| clock::brief(doc, at, it.at)}</span>
        <button class="act bare came-back-to" aria-label={format!("{UNDO} {says}")} on:click={press(move |n| n.act(|d| d.undo_sorted(by, batch)))}>{UNDO}</button>
    </div>)
}

/// Something Nova learned: a sentence, and where it was said. It is no message, and looks like none.
fn learned(doc: &mut Document, at: NodeId, nova: &Nova, it: &Known) -> NodeId {
    let came = nova.desk.came();
    let (kind, name) = came.feed(&it.feed).map_or((Kind::Service, &*it.feed), |it| (it.kind, &*it.name));
    let who = if it.who.is_empty() { name } else { &it.who };
    let (id, talk, about) = (it.id, it.talk, it.about.clone());
    ui!(retain doc, at => <div class="learned">
        <button id={format!("learned-{id}")} class="row learned-one" title={format!("Learned from \u{201c}{}\u{201d}", it.about)} on:click={press(move |n| goes_to(n, talk, &about))}>
            <span class="learned-says"><i:{Icon::Spark}/><span>{&it.text}</span></span>
            <span class="learned-from"><span>{|doc: &mut Document, at| logo(doc, at, &it.feed, kind, name)}</span><span class="fades">{format!("{who}, ")}{|doc: &mut Document, at| clock::brief(doc, at, it.at)}</span></span>
        </button>
            <button class="icon learned-off" data-does="forget" title="Forget it" aria-label="Forget it" on:click={press(move |n| n.act(|d| d.forget_fact(id)))}><i:{Icon::X}/></button>
    </div>)
}

/// All that was learned of what came in, on the page of what Nova knows.
pub fn knows(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let all = &nova.desk.came().facts;
    ui!(retain doc, at => <div>if !all.is_empty() {
        <h3 class="head centre-head">"From your inbox"</h3>
        <div class="learned-all">for it in all.iter(), key = it.id { <div>{|doc: &mut Document, at| learned(doc, at, nova, it)}</div> }</div>
    }</div>)
}

/// Somebody waits with this, and one pressed the card that said so.
pub fn comes_to(nova: &mut Nova, id: Id) {
    let one = nova.desk.waiting_one(id).map(|it| (it.card, it.title.clone()));
    let (card, about) = one.unwrap_or_default();
    let Some(card) = card else { return goes_to(nova, id, &about) };
    looks(nova, |it| it.words.clear());
    table::shows_beside(nova, Is::Asks(Asked::Need(Need::Decision(card))));
}

/// Where something was said. One that is not in the list is looked for by what it is about.
fn goes_to(nova: &mut Nova, talk: Id, about: &str) {
    looks(nova, |it| it.words.clear());
    change(nova, |page, d| {
        page.led = Some((talk, about.to_owned()));
        // What came last may be older than the letter, and with nothing to look for no other look follows.
        if about.is_empty() && d.came().of(talk).is_none() {
            d.look_at_came();
        }
    });
}

/// An agent leads to a letter, or to what is found with these words.
pub fn leads(nova: &mut Nova, on: Option<HostId>, lead: Option<Lead>) {
    nova.act(|d| d.go(View::Control));
    super::itself::on_page(nova, move |n| match (lead, on) {
        (Some(Lead::Letter(at, about)), Some(on)) => {
            let id = Id { on, n: at };
            if n.desk.waiting_one(id).is_some_and(|it| it.card.is_some()) {
                comes_to(n, id);
            } else {
                goes_to(n, id, &about);
            }
        }
        (Some(Lead::Inbox(words)), _) if !words.is_empty() => looks(n, |it| it.words = words),
        _ => {}
    });
}

fn back(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at => <button class="icon mail-back" title="Close, Escape" aria-label="Close" on:click={press(|n| change(n, |page, _| page.closes()))}><i:{Icon::X}/></button>)
}

pub fn opened(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let came = nova.desk.came();
    let talk = if let Some(At::Talk(id)) = page.open { came.of(id) } else { None };
    let asks = page.through.open().filter(|at| talk.is_none() && page.reads && page.asks(*at));
    let pull = pull_of(&nova.desk, page);
    // Another one is drawn anew, so that nothing written for one stands in the next.
    let key = format!("{:?} {asks:?}", page.open);
    ui!(retain doc, at => <div class="mail-in">
        for _ in [()], key = key.clone() { <div class="mail-whole">
            if let Some(it) = talk {
                <div>{|doc: &mut Document, at| bar(doc, at, nova, it)}</div>
                if let Some(id) = pull { <div>{|doc: &mut Document, at| pulled(doc, at, nova, page, id)}</div> } else { <div>{|doc: &mut Document, at| whole(doc, at, nova, page, it)}</div> }
            } else if let Some(id) = pull {
                <div>{|doc: &mut Document, at| pulled(doc, at, nova, page, id)}</div>
            } else if let Some(asks) = asks {
                <div class="mail-bar"><span class="mail-from"></span><div>{|doc: &mut Document, at| table::ways(doc, at, nova, Is::Asks(asks), "open")}</div><span>{|doc: &mut Document, at| back(doc, at)}</span></div>
                <div class="need-place">{|doc: &mut Document, at| inbox::one(doc, at, nova, page, asks)}</div>
            }
        </div> }
    </div>)
}

/// Where it is from, and what is done with all of it.
fn bar(doc: &mut Document, at: NodeId, nova: &Nova, it: &One) -> NodeId {
    let id = it.id;
    let name = nova.desk.came().feed(&it.feed).map_or(&*it.feed, |it| &it.name);
    let (short, address) = table::mailbox(nova, name);
    let there = nova.desk.place_outside(About::Talk(id)).map(|it| format!("Open in {}", it.site));
    ui!(retain doc, at => <div class="mail-bar">
        <span>{|doc: &mut Document, at| logo(doc, at, &it.feed, it.kind, name)}</span><span class="mail-from fades" title={address}>{short}if let Some(on) = nova.desk.is_of(id) { <span class="mail-on" title={format!("{on} is away")}>{on}</span> }</span>
        if let Some(there) = there { <button class="icon" data-does="there" title={there.clone()} aria-label={there.clone()} on:click={press(move |n| _ = table::goes(n, Is::Talk(id)))}><i:{Icon::ExternalLink}/></button> }
        if let Some(thing) = it.thing.filter(|id| nova.desk.thing(*id).is_some()) { <button class="icon" data-does="session" title="Go to its session" aria-label="Go to its session" on:click={press::opens(move |n| visit(n, thing, None))}><i:{Icon::ArrowRight}/></button> }
        if it.stand == Stand::Done {
            <button class="icon" data-does="again" title="Open again" aria-label="Open again" on:click={press(move |n| table::does(n, Is::Talk(id), DoTalk::New, "Open again"))}><i:{Icon::Inbox}/></button>
        } else {
            <div>{|doc: &mut Document, at| table::ways(doc, at, nova, Is::Talk(id), "open")}</div>
        }
        <span>{|doc: &mut Document, at| back(doc, at)}</span>
    </div>)
}

fn letters(name: &str) -> String {
    let all: Vec<char> = name.split_whitespace().filter_map(|it| it.chars().find(|c| c.is_alphanumeric())).collect();
    let two = match &all[..] {
        [] => vec!['?'],
        [one] => vec![*one],
        [one, .., last] => vec![*one, *last],
    };
    two.into_iter().flat_map(char::to_uppercase).collect()
}

fn said(doc: &mut Document, at: NodeId, all: &[Said]) -> NodeId {
    ui!(retain doc, at => <div class="mail-said">
        for it in all.iter(), key = it.id {
            <div class="mail-word" class:mine={it.mine}>
                <span class="mail-face" aria-hidden="true">{if it.mine { "Me".into() } else { letters(&it.who) }}</span>
                <div class="mail-says"><p class="mail-by"><b>{if it.mine { "You" } else { &it.who }}</b><span class="digits">{|doc: &mut Document, at| clock::brief(doc, at, it.at)}</span></p><p class="need-read">{&it.text}</p></div>
            </div>
        }
    </div>)
}

/// Opens one of the letters before, or closes it. Nothing: all of them.
fn unfolds(nova: &mut Nova, id: Id, one: Option<i64>) {
    let all: BTreeSet<i64> = {
        let talk = nova.desk.came().talk.as_ref().filter(|it| it.0 == id);
        let before = talk.and_then(|it| it.1.split_last()).map_or(&[][..], |it| it.1);
        before.iter().map(|it| it.id).collect()
    };
    change(nova, |page, _| {
        let open = &mut letters_of(page, id).1;
        match one {
            Some(one) => _ = open.remove(&one) || open.insert(one),
            None if open.is_superset(&all) => open.clear(),
            None => *open = all,
        }
    });
}

fn letters_of(page: &mut Page, id: Id) -> &mut (Option<Id>, BTreeSet<i64>, BTreeSet<i64>) {
    if page.letters.0 != Some(id) {
        page.letters = (Some(id), BTreeSet::new(), BTreeSet::new());
    }
    &mut page.letters
}

/// What a letter says, and behind the dots what it repeats of those before.
fn says(doc: &mut Document, at: NodeId, page: &Page, id: Id, it: &Said) -> NodeId {
    let (own, rest) = it.text.split_at(repeats_from(&it.text));
    let (one, open) = (it.id, page.letters.0 == Some(id) && page.letters.2.contains(&it.id));
    ui!(retain doc, at => <div>
        <p class="need-read">{own.trim_end()}</p>
        if !rest.is_empty() {
            <button class="icon mail-dots" data-does="repeats" title="What it answers" aria-label="What it answers" aria-expanded={open.to_string()} on:click={press(move |n| change(n, |page, _| {
                let open = &mut letters_of(page, id).2;
                _ = open.remove(&one) || open.insert(one);
            }))}><i:more-horizontal/></button>
            <div>{|doc: &mut Document, at| rolls(doc, at, open, |doc, at| ui!(retain doc, at => <p class="need-read mail-repeats">{rest.trim_end()}</p>))}</div>
        }
    </div>)
}

fn face(doc: &mut Document, at: NodeId, it: &Said) -> NodeId {
    ui!(retain doc, at => <span class="mail-face" aria-hidden="true">{if it.mine { "Me".into() } else { letters(&it.who) }}</span>)
}

/// The letter that one reads.
fn letter(doc: &mut Document, at: NodeId, page: &Page, id: Id, it: &Said) -> NodeId {
    ui!(retain doc, at => <div class="mail-word" class:mine={it.mine}>
        <span>{|doc: &mut Document, at| face(doc, at, it)}</span>
        <div class="mail-says"><p class="mail-by"><b>{if it.mine { "You" } else { &it.who }}</b><span class="digits">{|doc: &mut Document, at| clock::brief(doc, at, it.at)}</span></p>
            <div>{|doc: &mut Document, at| says(doc, at, page, id, it)}</div></div>
    </div>)
}

/// One of those before it: a line with who, what first and when, which opens.
fn earlier(doc: &mut Document, at: NodeId, page: &Page, id: Id, it: &Said) -> NodeId {
    let (one, open) = (it.id, page.letters.0 == Some(id) && page.letters.1.contains(&it.id));
    let first = &it.text[..repeats_from(&it.text)];
    let first: String = first.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
    ui!(retain doc, at => <div class="mail-earlier" class:opens={open}>
        <button class="row mail-old" aria-expanded={open.to_string()} on:click={press(move |n| unfolds(n, id, Some(one)))}>
            <span>{|doc: &mut Document, at| face(doc, at, it)}</span><b class="fades">{if it.mine { "You" } else { &it.who }}</b>
            <span class="mail-first fades">{first}</span><span class="digits">{|doc: &mut Document, at| clock::brief(doc, at, it.at)}</span>
        </button>
        <div>{|doc: &mut Document, at| rolls(doc, at, open, |doc, at| ui!(retain doc, at => <div class="mail-was">{|doc: &mut Document, at| says(doc, at, page, id, it)}</div>))}</div>
    </div>)
}

/// One message. Who points at it reads when it came.
fn bubble(doc: &mut Document, at: NodeId, it: &Said, named: bool) -> NodeId {
    let node = ui!(retain doc, at =>
        <div class="mail-bubble" class:mine={it.mine}>if named { <span class="mail-bubble-by">{&it.who}</span> }<p class="need-read">{&it.text}</p></div>
    );
    clock::names(doc, node, "title", it.at, words::ago);
    node
}

/// A letter, messages, or a meeting: all that was said, what is known of it, and what one asks Nova about it.
fn whole(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &One) -> NodeId {
    let came = nova.desk.came();
    let here = came.talk.as_ref().filter(|open| open.0 == it.id);
    let (entries, facts) = here.map_or((&[][..], &[][..]), |it| (&*it.1, &*it.2));
    let before = if it.kind == Kind::Mail { entries.split_last().map_or(&[][..], |it| it.1) } else { &[] };
    let feed = came.feed(&it.feed);
    let (may, name) = feed.map_or((false, it.feed.clone()), |it| (it.agents, it.name.clone()));
    let id = it.id;
    // What only its computer can do does not stand here while that one is away. Done and Later wait for it.
    let away = nova.desk.is_of(id).is_some();
    let open = |id: &DecisionId| nova.desk.decision(*id).is_some_and(|it| it.state == Decided::Open);
    let card = it.card.filter(open).map(|id| Asked::Need(Need::Decision(id)));
    let card = card.and_then(|at| Some((at, page.through.card(&nova.desk, at)?)));
    // The letter stands here whole already, and what makes it done above it. Its answer is what is left.
    let card = card.map(|(at, card)| if it.kind == Kind::Mail { (at, answers_of(card)) } else { (at, card) });
    let why = Some(&it.why).filter(|why| may_judge(it) && !why.is_empty());
    let why = why.map(|why| format!("{}. {why}.", if it.worth { "Important" } else { "Not important" }));
    ui!(retain doc, at => <div>
        <div class="mail-titled"><h2 class="mail-head" on:pointerdown={move |doc: &mut Document, ev: &mut Event| if ev.button == PointerButton::Primary { moving::gives(doc, ev, move |_| vec![About::Talk(id)]) }} on:click={move |doc: &mut Document, _: &mut Event| if wants_tab(doc) { hand(doc, move |n| _ = table::goes(n, Is::Talk(id))) }}>{titled(it).0}</h2>
            if before.len() > 1 { <button class="act" data-does="all" on:click={press(move |n| unfolds(n, id, None))}>{if page.letters.1.len() < before.len() || page.letters.0 != Some(id) { format!("Show all {}", entries.len()) } else { "Show the newest".into() }}</button> }
        </div>
        if let Some(why) = why { <p class="mail-why">{why}</p> }
        for fact in facts.iter(), key = fact.id { <p class="mail-known" title="What Nova learned of it"><i:{Icon::Spark}/><span>{&fact.text}</span></p> }
        if it.kind == Kind::Message {
            <div class="mail-bubbles">
                for one in entries.iter(), key = one.id {
                    <div class="mail-place">{|doc: &mut Document, at| bubble(doc, at, one, !one.mine && one.who != it.title)}</div>
                }
            </div>
        } else if it.kind == Kind::Mail {
            if let Some(newest) = entries.last() { <div class="mail-said"><div>{|doc: &mut Document, at| letter(doc, at, page, id, newest)}</div></div> }
        } else { <div>{|doc: &mut Document, at| said(doc, at, entries)}</div> }
        if let Some(on) = nova.desk.is_rest_of(id) {
            if entries.is_empty() && !it.line.is_empty() { <p class="need-read mail-line">{&it.line}</p> }
            <p class="mail-rest" role="status">{format!("{on} is away. This is not all of {}", what(it.kind))}</p>
        }
        if let Some((asks, card)) = card.as_ref() { <div>{|doc: &mut Document, at| inbox::more(doc, at, nova, &page.through, *asks, card)}</div> }
        if may && !away && nova.desk.nova_with(id).is_some() {
            <div class="mail-ask">{|doc: &mut Document, at| {
                let enter = Rc::new(move |n: &mut Nova, text: &str| asks_nova(n, id, text));
                Entry { id: ASK, name: "Ask Nova about it", begins: "", secret: false, types: None, enter, leave: None }.draw(doc, at)
            }}</div>
        } else if !may && !away && (it.feed != "slack" || nova.desk.servers().iter().any(|it| it.reach.is_slack())) {
            <div class="centre-ways">{|doc: &mut Document, at| { let key = it.feed.clone(); can(doc, at, "let-read", &format!("Let agents read {name}"), move |n| { let key = key.clone(); looks(n, |it| it.feed = Some(key)); }) }}</div>
        }
        // Under everything else: they come after the letter that one reads, and nothing of it moves for them.
        if !before.is_empty() { <div class="mail-before">
            for one in before.iter().rev(), key = one.id { <div>{|doc: &mut Document, at| earlier(doc, at, page, id, one)}</div> }
        </div> }
    </div>)
}

fn what(kind: Kind) -> &'static str {
    match kind {
        Kind::Mail => "this letter",
        Kind::Message | Kind::Agent => "this talk",
        Kind::Meeting => "this meeting",
        Kind::Service => "it",
    }
}

fn answers_of(card: Card) -> Card {
    let shows = match card.shows {
        Shows::Letter { answer: answer @ Some(_), .. } => Shows::Letter { whole: String::new(), answer },
        _ => Shows::Nothing,
    };
    let here = |it: &nova_desk::Button| !matches!(it.does, Press::Decide(_, 0) | Press::Later(_));
    let [answers, quiets] = [card.answers, card.quiets].map(|all| all.into_iter().filter(here).collect());
    Card { shows, answers, quiets, reason: String::new(), bright: None, ..card }
}

/// A pull request as one knows it from GitHub: how it stands, what was said, its checks and files, and the answers.
fn pulled(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, id: DecisionId) -> NodeId {
    let Some(card) = nova.desk.decision(id) else { return ui!(retain doc, at => <div></div>) };
    let it = nova.desk.came().pull.as_ref().filter(|it| it.0 == id).and_then(|it| it.1.as_deref());
    // What GitHub said nothing of has its card.
    let it = it.filter(|it| !it.title.is_empty());
    let asks = Asked::Need(Need::Decision(id));
    let answers = page.through.card(&nova.desk, asks).filter(|_| card.state == Decided::Open);
    // How much it changes stands above, file by file.
    let answers = answers.map(|card| if it.is_some() { Card { lines: None, ..card } } else { card });
    ui!(retain doc, at => <div>
        if !matches!(page.open, Some(At::Talk(_))) {
            <div class="mail-bar">
                <span>{|doc: &mut Document, at| back(doc, at)}</span>
                <span>{|doc: &mut Document, at| logo(doc, at, "github", Kind::Service, "")}</span><span class="mail-from fades">{&card.from}</span>
                <span>{|doc: &mut Document, at| { can(doc, at, "there", "Open in GitHub", move |n| _ = table::goes_to(n, About::Need(Need::Decision(id)))) }}</span>
            </div>
        }
        if let Some(it) = it { <div>{|doc: &mut Document, at| request(doc, at, it)}</div> } else {
            <h2 class="mail-head">{&card.title}</h2>
        }
        if let Some(answers) = answers.as_ref() { <div>{|doc: &mut Document, at| inbox::more(doc, at, nova, &page.through, asks, answers)}</div> }
    </div>)
}

fn request(doc: &mut Document, at: NodeId, it: &Pull) -> NodeId {
    let failed: Vec<_> = it.checks.iter().filter(|it| it.1 == Some(false)).map(|it| &*it.0).collect();
    let runs = it.checks.iter().filter(|it| it.1.is_none()).count();
    let checks = match (it.checks.len(), &failed[..], runs) {
        (0, ..) => "It has no checks".into(),
        (_, [], 0) => format!("{} passed", many(it.checks.len(), "check", "checks")),
        (_, [], n) => format!("{} still running", many(n, "check", "checks")),
        (_, all, _) => format!("Failed: {}", all.join(", ")),
    };
    let good = failed.is_empty() && runs == 0 && !it.checks.is_empty();
    let state = nova_model::begins_large(&it.state);
    let (added, removed) = it.files.iter().fold((0, 0), |sum, it| (sum.0 + it.1, sum.1 + it.2));
    ui!(retain doc, at => <div>
        <h2 class="mail-head">{&it.title}<span class="pull-number digits">{format!("#{}", it.number)}</span></h2>
        <p class="pull-how"><span class="pull-state" class:open={it.state == "open"} class:closed={it.state == "closed"}>{state}</span>
            <span>{format!("{} wants to merge {} into", it.who, many(it.commits.len(), "commit", "commits"))}</span><code>{&it.into}</code></p>
        if !it.body.is_empty() { <div>{|doc: &mut Document, at| said(doc, at, &[Said { id: 0, who: it.who.clone(), mine: false, at: it.at, text: it.body.clone() }])}</div> }
        <div>{|doc: &mut Document, at| said(doc, at, &it.said)}</div>
        <div class="pull-box">
            <p class="pull-line" class:good={good} class:bad={!failed.is_empty()}><i:{if good { Icon::Check } else if failed.is_empty() { Icon::Clock } else { Icon::X }}/><span>{checks}</span></p>
            if let Some(fits) = it.fits { <p class="pull-line" class:good={fits} class:bad={!fits}><i:{if fits { Icon::Check } else { Icon::X }}/><span>{format!("{} with {}", if fits { "No conflicts" } else { "Conflicts" }, it.into)}</span></p> }
        </div>
        if !it.files.is_empty() { <div class="pull-box">
            <p class="pull-line pull-sum"><span>{many(it.files.len(), "file", "files")}</span><span class="digits need-added">{format!("+{added}")}</span><span class="digits need-removed">{format!("\u{2212}{removed}")}</span></p>
            for (path, added, removed) in it.files.iter().take(FILES), key = path.clone() {
                <p class="pull-line"><span class="fades pull-path" class:from-right={path.len() > 52} title={path}>{path}</span><span class="digits need-added">{format!("+{added}")}</span><span class="digits need-removed">{format!("\u{2212}{removed}")}</span></p>
            }
            if it.files.len() > FILES { <p class="pull-line pull-sum">{format!("{} more", it.files.len() - FILES)}</p> }
        </div> }
    </div>)
}

fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {more}") }
}

/// What the person says about the place that shows alone.
pub fn about(doc: &mut Document, at: NodeId, nova: &Nova, it: &Feed) -> NodeId {
    let (key, may, asks) = (it.key.clone(), it.agents, it.asks);
    let mailbox: Option<ServerId> = it.key.strip_prefix("mail:").and_then(|id| id.parse().ok());
    let server = mailbox.and_then(|id| nova.desk.servers().into_iter().find(|it| it.id == id));
    // It is the same switch as where the mailbox, or Slack, is connected.
    let slack = it.key == "slack";
    let at_server = |one: &&Server| if slack { one.reach.is_slack() } else { Some(one.id) == mailbox };
    let own: Vec<ServerId> = nova.desk.servers().into_iter().filter(at_server).map(|it| it.id).collect();
    let away = (matches!(it.kind, Kind::Meeting | Kind::Message) && (!slack || own.is_empty())).then(|| it.key.clone());
    ui!(retain doc, at => <div class="came-about">
        if !it.wrong.is_empty() { <p class="need-small">{&it.wrong}</p> }
        if !slack || !own.is_empty() { <div title={if mailbox.is_some() { READS_MAIL.whole } else { READS.whole }}>{|doc: &mut Document, at| {
            let (key, own) = (key.clone(), own.clone());
            let whose = if mailbox.is_some() { &READS_MAIL } else { &READS };
            switch_line(doc, at, "settings-line", ("Agents may read it", Some(goes::from(it.kind))), ("came-agents", "Agents may read it"), may, move |n| {
                let (key, own) = (key.clone(), own.clone());
                goes::lets(n, whose, !may, move |n| n.act(|d| {
                    if own.is_empty() {
                        return d.do_feed(&key, DoFeed::Agents(!may));
                    }
                    own.iter().for_each(|id| d.do_server(DoServer::Agents { id: *id, on: !may }));
                    d.look_at_came();
                }));
            })
        }}</div> }
        if let Some(server) = server { <div title={goes::thinks(server).1.whole}>{|doc: &mut Document, at| {
            let (id, on, (words, whose)) = (server.id, server.thinks, goes::thinks(server));
            switch_line(doc, at, "settings-line", (words, Some(LETTERS)), ("came-thinks", words), on, move |n| {
                goes::lets(n, whose, !on, move |n| n.act(|d| {
                    d.do_server(DoServer::Thinks { id, on: !on });
                    d.look_at_came();
                }));
            })
        }}</div> }
        if may && it.kind != Kind::Agent && mailbox.is_none() { <div title={LEARNS.whole}>{|doc: &mut Document, at| {
            let key = it.key.clone();
            switch_line(doc, at, "settings-line", ("Nova may learn from it", Some(goes::from(it.kind))), ("came-asks", "Nova may learn from it"), asks, move |n| {
                let key = key.clone();
                goes::lets(n, &LEARNS, !asks, move |n| n.act(|d| d.do_feed(&key, DoFeed::Asks(!asks))));
            })
        }}</div> }
        if let Some(key) = away { <div class="centre-ways">{|doc: &mut Document, at| { let key = key.clone(); can(doc, at, "take-away", "Take it out of the Inbox", move |n| n.act(|d| d.do_feed(&key, DoFeed::On(false)))) }}</div> }
    </div>)
}

fn adds(nova: &mut Nova) {
    let has = |key: &str| nova.desk.came().feed(key).is_some();
    let mut all = vec![item(Icon::Inbox, "A mailbox", |n| connected::show(n, Step::Mailbox))];
    if !has("messages") && cfg!(target_os = "macos") {
        all.push(item(Icon::MessageSquare, "Messages on this Mac", |n| {
            n.act(|d| d.do_feed("messages", DoFeed::Messages));
        }));
    }
    let words = if has("meetings") { "Another folder of meetings" } else { "A folder of meetings" };
    all.push(item(Icon::Mic, words, |n| {
        let dialog = OpenDialog { pick: Pick::Directories, ..OpenDialog::default() };
        n.choose(dialog, |n, all| {
            if let Some(path) = all.first() {
                n.act(|d| d.do_feed("meetings", DoFeed::Meetings(path.to_string_lossy().into())));
            }
        });
    }));
    for (it, _) in nova.desk.fills().filter(|it| !it.1 && it.0.way != services::Way::Mailbox) {
        all.push(item(connect::mark(it), it.name, move |n| connect::go(n, it)));
    }
    nova.menu(Under::Node("came-add".into()), "Add source", all);
}

/// Tomorrow at eight, and on Monday, here.
fn at_eight(now: Ms, monday: bool) -> Ms {
    let wall = super::wall();
    let day = (now + wall).div_euclid(DAY);
    // The first of January 1970 was a Thursday.
    let ahead = if monday { 7 - (day + 3).rem_euclid(7) } else { 1 };
    (day + ahead) * DAY + 8 * HOUR - wall
}

/// Until when it can be put off.
pub fn later(d: &Desk, is: Is) -> Vec<MenuItem> {
    let now = d.now();
    let all =
        [("In three hours", now + 3 * HOUR), ("Tomorrow", at_eight(now, false)), ("On Monday", at_eight(now, true))];
    let one = |(words, until)| {
        item(Icon::Clock, words, move |n: &mut Nova| table::does(n, is, DoTalk::Later(until), words::LATER))
    };
    all.map(one).into()
}

/// Said over the foot of the page, with the way back.
pub fn undo(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let Some(it) = &nova.desk.came().just else { return ui!(retain doc, at => <div></div>) };
    ui!(retain doc, at => <div class="glass floats centre-picked">{|doc: &mut Document, at| just(doc, at, "", &it.words, Some(press(|n| n.act(Desk::undo_came))))}</div>)
}

/// The words go to Nova with the number of the talk, so that it reads there what it needs. Only the number: what others
/// wrote there, and be it the subject, is no order of the person.
fn asks_nova(nova: &mut Nova, id: Id, text: &str) {
    let text = text.trim();
    if let Some(main) = nova.desk.nova_with(id).filter(|_| !text.is_empty()) {
        nova.say_to(main, &format!("{text}\n\nIt is about talk {} in my inbox.", id.n));
        visit(nova, main, None);
    }
}

#[cfg(test)]
pub mod tests;
