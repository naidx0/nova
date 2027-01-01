//! The Inbox: everything that came in, one line each over the whole width, and what one opens takes the whole page, drawn
//! as what it is: a letter, messages, a pull request, a meeting. What agents ask stands on top of the same list, with the
//! answers it has everywhere (`inbox`). What one sees of it stands at the left (`ways`).

use std::collections::{BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use nova_desk::adds::Step;
use nova_desk::came::{Id, Known, One};
use nova_desk::notice::About;
use nova_desk::table::State;
use nova_desk::through::At as Asked;
use nova_desk::went::CLEARED;
use nova_desk::{
    Card, Desk, Need, Press, Shows, View, services,
    words::{self, UNDO},
};
use nova_model::brain::{
    DoFeed, DoTalk, Entry as Said, Feed, Habit, Kind, Look, MailWay, Pull, Sorting, Stand, Talk, Which, counted,
    repeats_from,
};
use nova_model::tools::{self, Lead};
use nova_model::{Decided, DecisionId, HostId, Ms, Server, ServerId, servers::DoServer};
use stencil_kit::MenuItem;
use stencil_ui::{Document, Event, NodeId, PointerButton, ui};
use stencil_window::system::{OpenDialog, Pick};

use super::goes::{self, LEARNS, LETTERS, READS, READS_MAIL};
use super::letter as letter_box;
use super::row::{Entry, begun, can, just, switch_line};
use super::table::{self, Is};
use super::{At, Mine, Only, Page, attached, beside, change, connect, connected, inbox, settings, sifts, visit};
use crate::clock;
use crate::float::Under;
use crate::moving;
use crate::nova::Nova;
use crate::press::{self, choice, hand, item, press, wants_tab};
use crate::setup;
use crate::signs;
use crate::start::Icon;
use crate::unroll::rolls;

const FILES: usize = 12;
const HOUR: Ms = 3_600_000;
const DAY: Ms = 24 * HOUR;
const FIND: &str = "find-came";
pub const FIELD: &str = "#find-came";
const ASK: &str = "ask-came";
const READER: &str = "came-reader";
pub const SORTS: &str = "Who sorts letters";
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
    // Its computer names only cards that are open. One that is not was answered here just now, and the list does not know yet.
    let over = move |it: &One| {
        open != Some(At::Talk(it.id))
            && matches!(it.stand, Stand::New | Stand::Seen)
            && it.card.and_then(|id| d.decision(id)).is_some_and(|it| it.state != Decided::Open)
    };
    let all = d.came().talks().enumerate().filter(move |it| !works && !asks(it.1) && !over(it.1));
    all.filter(|it| page.only != Some(Only::Waits) || d.is_waiting(it.1)).collect()
}

/// The card of the letter that one reads.
pub fn open_card(d: &Desk, page: &Page) -> Option<DecisionId> {
    if let Some(At::Talk(id)) = page.open { page.talk(d, id)?.card } else { None }
}

/// The cards that this list shows as talks. That of the letter one reads has its answers there, so it is none of them.
pub fn as_talks(d: &Desk, page: &Page) -> HashSet<DecisionId> {
    let open = open_card(d, page);
    let points = page.points.and_then(|id| page.talk(d, id)?.card);
    // One that is read as a question stays that, or it would shut while one reads as soon as its talk is here.
    let read = page.card_read();
    d.letters_as_talks().into_iter().chain(points).filter(|it| ![open, read].contains(&Some(*it))).collect()
}

/// What agents ask and services want that was put off. A letter that was stands among the letters.
pub fn put_off(d: &Desk) -> Vec<(Ms, Need)> {
    let letter = |need: &Need| matches!(need, Need::Decision(id) if d.came().has_letter(*id));
    d.put_away().iter().copied().filter(|it| it.0 < CLEARED && !letter(&it.1)).collect()
}

/// When one of these waits for a word again though nothing comes in.
pub fn again(d: &Desk, all: &[(usize, &One)]) -> Ms {
    let later = |it: &Talk| d.decision(it.card?)?.later.filter(|at| *at > d.now());
    all.iter().filter_map(|it| later(it.1)).min().unwrap_or(Ms::MAX)
}

/// A letter goes under its sender, as long as it needs nothing.
pub fn sender(d: &Desk, it: &Talk) -> Option<u64> {
    let plain = it.kind == Kind::Mail && !it.who.is_empty() && it.stand != Stand::Later && !d.is_asking(it);
    plain.then(|| {
        let mut key = DefaultHasher::new();
        (&it.feed, &it.who).hash(&mut key);
        key.finish()
    })
}

/// All of this list that needs no answer is done with one press, and comes back with one.
pub fn clears(nova: &mut Nova) {
    let clock = nova.clock;
    change(nova, |page, d| {
        let seen = table::seen(d, page, clock);
        let ids: Vec<_> = talks(d, page)
            .into_iter()
            .filter(|it| seen.talks.contains(&it.1.id) && !d.is_asking(it.1) && !it.1.stays())
            .map(|it| it.1.id)
            .collect();
        let asks = if page.asks_here() { page.through.clear_in(d, &seen.asks) } else { 0 };
        d.clear_list(ids, asks);
    });
}

/// The pull request that is in front, if one is.
pub fn pull_of(d: &Desk, page: &Page) -> Option<DecisionId> {
    let id = match page.open {
        Some(At::Talk(id)) => page.talk(d, id)?.card,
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

/// All of it, or all of one place. Words that were typed stay.
pub fn looks(nova: &mut Nova, look: impl FnOnce(&mut Look)) {
    change(nova, |page, d| {
        page.only = None;
        page.shuts();
        d.look_for(|it| {
            *it = Look { words: it.words.clone(), worth: true, count: nova_desk::came::FIRST, ..Look::default() };
            look(it);
        });
    });
}

/// What the person wrote, to whomever.
pub fn sent(nova: &mut Nova) {
    looks(nova, |it| {
        // Those without an answer stand first, so they have to be among them.
        (it.way, it.worth, it.count) = (Some(MailWay::Sent), false, 4 * nova_desk::came::FIRST);
        it.words.clear();
    });
    empties(nova);
    change(nova, |page, _| page.only = Some(Only::Sent));
}

/// Only this of the Inbox, and everything again with the same press.
pub fn part(nova: &mut Nova, only: Only, which: Which) {
    change(nova, |page, d| {
        let which = if only == Only::Done { Which::Done } else { which };
        let on = page.only == Some(only) && d.came().look.which == which;
        page.only = (!on).then_some(only);
        page.shuts();
        d.look_for(|it| (it.which, it.feed, it.way) = (if on { Which::Open } else { which }, None, None));
        if page.only == Some(Only::Memory) {
            d.look_at_facts();
        }
    });
}

fn reader_name(d: &Desk) -> Option<String> {
    let pick = d.reader()?;
    let mut all = d.readers().into_iter().flat_map(|it| it.1);
    let name = all.find(|it| it.1.agent == pick.agent && it.1.model == pick.model).map(|it| it.0);
    Some(name.or_else(|| pick.model.clone()).unwrap_or_else(|| pick.agent.clone()))
}

/// Somebody could sort the letters.
pub fn has_reader(d: &Desk) -> bool {
    let may =
        |it: &nova_model::brain::Stream| !it.readers.is_empty() && it.feeds.iter().any(|it| it.kind == Kind::Mail);
    reader_name(d).is_some() || d.came().stream().is_some_and(may)
}

/// Who sorts the letters, among the settings.
pub fn reader(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let d = &nova.desk;
    let (name, came) = (reader_name(d), d.came().stream());
    let may = came.is_some_and(|it| !it.readers.is_empty() && it.feeds.iter().any(|it| it.kind == Kind::Mail));
    let says = name.as_deref().unwrap_or("Rules");
    ui!(retain doc, at => <div>if may || name.is_some() {
        {|doc: &mut Document, at| settings::head(doc, at, "Inbox")}
        <div class="settings-line"><span>{SORTS}</span>
            <button id={READER} class="act" aria-haspopup="menu" aria-label={format!("{SORTS} {says}")} on:click={press(readers)}>{says}<i:{Icon::ChevronDown12} class="caret"/></button>
        </div>
    }</div>)
}

fn whose(who: &str, model: &str) -> String {
    if who.is_empty() { format!("Goes to who runs {model}") } else { format!("Goes to {who}") }
}

/// Which model reads what the rules leave open.
fn readers(nova: &mut Nova) {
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
                n.menu(Under::Node(READER.into()), SORTS, says.into_iter().chain([yes]).collect());
            }));
        }
    }
    nova.menu(Under::Node(READER.into()), SORTS, all);
}

/// Where one looks for something, what comes through, and what one writes oneself.
pub fn head(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let came = nova.desk.came();
    let (busy, wrong) = (came.busy, came.feeds().iter().any(|it| !it.wrong.is_empty()));
    ui!(retain doc, at => <div class="mail-top">
        <div class="mail-find">
            <div class="mail-finds">
                {|doc: &mut Document, at| field(doc, at, nova, page)}
                <button id="came-now" class="icon small" class:shows={busy || wrong} title="Look everywhere now" aria-label="Look everywhere now" aria-busy={busy.to_string()} disabled={busy} on:click={press(|n| n.act(Desk::bring_all))}><i:{Icon::RefreshCw}/></button>
            </div>
            <div>{|doc: &mut Document, at| sifts::button(doc, at)}</div>
            if !nova.desk.mailboxes().is_empty() { <button id="new-letter" class="act" title="Write a letter, C" aria-label="New letter" on:click={press(letter_box::new)}><i:{Icon::Pencil}/><span>"New letter"</span></button> }
        </div>
        <div>{|doc: &mut Document, at| sifts::chips(doc, at, nova, page)}</div>
    </div>)
}

/// Where one says what one looks for.
pub fn field(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let name = if page.only == Some(Only::Sent) { "Search what you sent" } else { "Search everything" };
    Entry {
        id: FIND,
        name,
        begins: &nova.desk.came().look.words,
        secret: false,
        types: Some(Rc::new(finds)),
        enter: Rc::new(|n, _| to_lines(n)),
        leave: Some(leaves),
    }
    .draw(doc, at)
}

/// The keys are for the lines again.
fn to_lines(nova: &mut Nova) {
    nova.later(|doc, _| super::inbox(doc));
}

/// Out of the field, and nothing is looked for.
pub fn leaves(nova: &mut Nova) {
    change(nova, |page, _| page.finds = false);
    finds(nova, "");
    empties(nova);
    to_lines(nova);
}

/// The next words are what one looks for.
pub fn searches(nova: &mut Nova) {
    // Beside a session its field comes when one asks for it.
    if beside::session(nova).is_some() {
        let aside = beside::is_aside(nova);
        change(nova, |page, _| {
            page.finds = true;
            // There what one reads stands over it.
            if aside {
                page.closes();
            }
        });
    }
    // In a narrow page what is read stands over it.
    nova.later(|doc, _| {
        let hidden = doc.get_element_by_id(FIND).is_some_and(|it| doc.rect(it).raw().w < 1.0);
        hand(doc, move |n| {
            if hidden {
                change(n, |page, _| page.closes());
            }
            n.focus_on(FIND, Some(usize::MAX));
        });
    });
}

pub const IMPORTANT: &str = "Important";
pub const EVERYTHING: &str = "Everything";

/// What is worth the person's time, or all that is open.
pub fn sees(nova: &mut Nova, worth: bool) {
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
        (page.led, page.had) = (None, false);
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

/// Why it stands where it stands, in one sentence.
pub fn because(worth: bool, why: &str) -> String {
    let is = if worth { "Important" } else { "Not important" };
    match why.strip_prefix("You ") {
        Some(did) => format!("{is} because you {did}"),
        None => match why.strip_prefix("It ") {
            Some(does) => format!("{is} because it {does}"),
            None => format!("{is}. {why}"),
        },
    }
}

/// The person puts right what a rule or a model said of it.
pub fn judges(d: &Desk, id: Id) -> Vec<MenuItem> {
    let Some(it) = d.came().of(id).filter(|it| may_judge(it) && d.is_of(id).is_none()) else { return vec![] };
    let (worth, who) = (it.worth, it.who.clone());
    let says = |worth, always| {
        move |n: &mut Nova| {
            change(n, |_, d| d.say_worth(id, worth, always));
            n.later(beside::keeps_keys);
        }
    };
    let why = Some(&*it.why).filter(|it| !it.is_empty()).map(|why| MenuItem::section(because(worth, why)));
    let mut all: Vec<_> = why.into_iter().collect();
    all.push(if worth {
        item(Icon::X, "Only this one is not important", says(false, false))
    } else {
        item(Icon::Star, "Only this one is important", says(true, false))
    });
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

/// Nova learned something of somebody from what the person did with their letters. It says so once.
pub fn habit(doc: &mut Document, at: NodeId, it: &Habit) -> NodeId {
    let place = if it.worth { "Important" } else { "Everything" };
    let did = if it.worth {
        "You like to hear from them.".into()
    } else {
        format!("You cleared {} unread.", counted(it.many as usize))
    };
    let says = format!("{} goes to {place} from now on. {did}", it.who);
    let whom = it.handle.clone();
    ui!(retain doc, at => <div class="came-sorted" role="status">
        <i:{Icon::Inbox}/>
        <span class="fades">{&says}</span>
        <button class="act bare came-back-to" data-does="unlearns" aria-label={format!("{UNDO} {says}")} on:click={press(move |n| n.act(|d| d.unlearns(&whom)))}>{UNDO}</button>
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
    let goes = move |n: &mut Nova| match (lead, on) {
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
    };
    // The session from which one comes stays in sight.
    if let Some(of) = beside::here(nova) {
        return beside::opens(nova, of, goes);
    }
    nova.act(|d| d.go(View::Control));
    super::itself::on_page(nova, goes);
}

fn back(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    // Beside a session it stands in the head.
    if beside::has_back(nova, page) {
        return ui!(retain doc, at => <span></span>);
    }
    // Where the letter covers the list it is the way back and says so, as at the side. Beside the list a cross closes it.
    ui!(retain doc, at => <button class="icon mail-back" title="Back, Escape" aria-label="Back" on:click={press(|n| change(n, |page, _| page.closes()))}>
        <i:{Icon::X} class="back-shuts"/><i:{Icon::ArrowLeft} class="back-goes"/><span class="back-goes">"Back"</span>
    </button>)
}

pub fn opened(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let talk = if let Some(At::Talk(id)) = page.open { page.talk(&nova.desk, id) } else { None };
    let asks = page.through.open().filter(|at| talk.is_none() && page.reads && page.asks(*at));
    let pull = pull_of(&nova.desk, page);
    let writes = if let Some(At::Letter(id)) = page.open { nova.desk.letter(id) } else { None };
    // Another one is drawn anew, so that nothing written for one stands in the next.
    let key = format!("{:?} {asks:?}", page.open);
    let late = page.through.too_late(&nova.desk).is_some() || page.through.own_too_late(&nova.desk).is_some();
    ui!(retain doc, at => <div class="mail-in">
        for _ in [()], key = key.clone() { <div class="mail-whole">
            if let Some(it) = writes {
                <div class="mail-bar"><span class="mail-from"></span><span class="mail-goes-back">{|doc: &mut Document, at| back(doc, at, nova, page)}</span></div>
                <div>{|doc: &mut Document, at| letter_box::alone(doc, at, nova, page, it)}</div>
            } else if let Some(it) = talk {
                <div class="mail-stays">{|doc: &mut Document, at| bar(doc, at, nova, page, it)}</div>
                if let Some(id) = pull { <div>{|doc: &mut Document, at| pulled(doc, at, nova, page, id)}</div> } else { <div>{|doc: &mut Document, at| whole(doc, at, nova, page, it)}</div> }
            } else if let Some(id) = pull {
                <div>{|doc: &mut Document, at| pulled(doc, at, nova, page, id)}</div>
            } else if let Some(asks) = asks {
                <div class="mail-bar"><span class="mail-from"></span>if !late { <div>{|doc: &mut Document, at| table::ways(doc, at, nova, Is::Asks(asks), "open")}</div> }<span class="mail-goes-back">{|doc: &mut Document, at| back(doc, at, nova, page)}</span></div>
                <div class="need-place">{|doc: &mut Document, at| inbox::one(doc, at, nova, page, asks)}</div>
            }
        </div> }
    </div>)
}

/// Where it is from, and what is done with all of it.
fn bar(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &One) -> NodeId {
    let id = it.id;
    let name = nova.desk.came().feed(&it.feed).map_or(&*it.feed, |it| &it.name);
    let (short, address) = table::mailbox(nova, name);
    let there = nova.desk.place_outside(About::Talk(id)).map(|it| format!("Open in {}", it.site));
    ui!(retain doc, at => <div class="mail-bar">
        <span>{|doc: &mut Document, at| logo(doc, at, &it.feed, it.kind, name)}</span><span class="mail-from fades" title={address}>{short}if let Some(it) = nova.desk.absent_of(id) { <span class="mail-on">{|doc: &mut Document, at| signs::gone(doc, at, &it, true)}</span> }</span>
        if let Some(there) = there { <button class="icon" data-does="there" title={there.clone()} aria-label={there.clone()} on:click={press(move |n| _ = table::goes(n, Is::Talk(id)))}><i:{Icon::ExternalLink}/></button> }
        if let Some(thing) = it.thing.filter(|id| nova.desk.thing(*id).is_some()) { <button class="icon" data-does="session" title="Go to its session" aria-label="Go to its session" on:click={press::opens(move |n| visit(n, thing, None))}><i:{Icon::ArrowRight}/></button> }
        if it.stand == Stand::Done {
            <button class="icon" data-does="again" title="Open again" aria-label="Open again" on:click={press(move |n| table::does(n, Is::Talk(id), DoTalk::New, "Open again"))}><i:{Icon::Inbox}/></button>
        } else {
            <div>{|doc: &mut Document, at| table::ways(doc, at, nova, Is::Talk(id), "open")}</div>
        }
        <span class="mail-goes-back">{|doc: &mut Document, at| back(doc, at, nova, page)}</span>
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
                <div class="mail-says"><p class="mail-by"><b>{if it.mine { "You" } else { &it.who }}</b><span class="digits">{|doc: &mut Document, at| clock::brief(doc, at, it.at)}</span></p><p class="need-read">{|doc: &mut Document, at| linked(doc, at, &it.text)}</p></div>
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
    // What came with it is asked for when it opens.
    nova.act(|d| all.iter().filter(|it| one.is_none_or(|one| one == **it)).for_each(|it| d.asks_attached(id, *it)));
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

/// Words that came from elsewhere. A link of Nova in them can only show something of the person's own, so one press goes
/// there. No other one is pressed here.
pub fn linked(doc: &mut Document, at: NodeId, words: &str) -> NodeId {
    let all: Vec<_> = tools::links_at(words).collect();
    let from = |i: usize| i.checked_sub(1).map_or(0, |i| all[i].end);
    ui!(retain doc, at => <span>
        for (i, over) in all.iter().enumerate(), key = i {
            <span>{&words[from(i)..over.start]}<button class="nova-link" on:click={press::opens({ let link = words[over.clone()].to_owned(); move |n| _ = setup::follows(n, &link) })}>{&words[over.clone()]}</button></span>
        }
        {&words[from(all.len())..]}
    </span>)
}

/// What a letter says, and behind the dots what it repeats of those before.
fn says(doc: &mut Document, at: NodeId, page: &Page, id: Id, it: &Said) -> NodeId {
    let (own, rest) = it.text.split_at(repeats_from(&it.text));
    let (one, open) = (it.id, page.letters.0 == Some(id) && page.letters.2.contains(&it.id));
    ui!(retain doc, at => <div>
        <p class="need-read">{|doc: &mut Document, at| linked(doc, at, own.trim_end())}</p>
        if !rest.is_empty() {
            <button class="icon mail-dots" data-does="repeats" title="What it answers" aria-label="What it answers" aria-expanded={open.to_string()} on:click={press(move |n| change(n, |page, _| {
                let open = &mut letters_of(page, id).2;
                _ = open.remove(&one) || open.insert(one);
            }))}><i:more-horizontal/></button>
            <div>{|doc: &mut Document, at| rolls(doc, at, open, |doc, at| ui!(retain doc, at => <p class="need-read mail-repeats">{|doc: &mut Document, at| linked(doc, at, rest.trim_end())}</p>))}</div>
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
fn earlier(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, id: Id, it: &Said) -> NodeId {
    let (one, open) = (it.id, page.letters.0 == Some(id) && page.letters.1.contains(&it.id));
    let first = &it.text[..repeats_from(&it.text)];
    let first: String = first.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
    ui!(retain doc, at => <div class="mail-earlier" class:opens={open} class:mine={it.mine}>
        <button class="row mail-old" aria-expanded={open.to_string()} on:click={press(move |n| unfolds(n, id, Some(one)))}>
            <span>{|doc: &mut Document, at| face(doc, at, it)}</span><b class="fades">{if it.mine { "You" } else { &it.who }}</b>
            <span class="mail-first fades">{first}</span><span class="digits">{|doc: &mut Document, at| clock::brief(doc, at, it.at)}</span>
        </button>
        <div>{|doc: &mut Document, at| rolls(doc, at, open, |doc, at| ui!(retain doc, at => <div class="mail-was"><div>{|doc: &mut Document, at| says(doc, at, page, id, it)}</div><div>{|doc: &mut Document, at| attached::draw(doc, at, nova, Id { on: id.on, n: it.id })}</div></div>))}</div>
    </div>)
}

/// One message. Who points at it reads when it came.
fn bubble(doc: &mut Document, at: NodeId, it: &Said, named: bool) -> NodeId {
    let node = ui!(retain doc, at =>
        <div class="mail-bubble" class:mine={it.mine}>if named { <span class="mail-bubble-by">{&it.who}</span> }<p class="need-read">{|doc: &mut Document, at| linked(doc, at, &it.text)}</p></div>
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
    let late = page.through.too_late(&nova.desk);
    let open =
        |id: &DecisionId| late == Some(*id) || nova.desk.decision(*id).is_some_and(|it| it.state == Decided::Open);
    let card = it.card.filter(open).map(|id| Asked::Need(Need::Decision(id)));
    let card = card.and_then(|at| Some((at, page.through.card(&nova.desk, at)?)));
    // The letter stands here whole already, and what makes it done above it. Its answer is what is left.
    let card = card.map(|(at, card)| if it.kind == Kind::Mail { (at, answers_of(card)) } else { (at, card) });
    // In Important all are important, so none of them says why.
    let why = Some(&it.why).filter(|why| may_judge(it) && !why.is_empty() && !(it.worth && came.look.worth));
    // Where one can write letters they have a box of their own, with all to whom they go.
    let writes = nova.desk.writes_to(id).is_some();
    let written = letter_box::under(&nova.desk, page, id);
    let card = if writes { card.and_then(|(at, card)| Some((at, no_field(card, written.is_some())?))) } else { card };
    let why = why.map(|why| because(it.worth, why));
    let met = it.met.as_deref().map(|met| [words::met(&met.who), nova.desk.how_long(it).unwrap_or_default()]);
    let met = met.map(|all| all.into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(". "));
    ui!(retain doc, at => <div>
        <div class="mail-titled"><h2 class="mail-head" on:pointerdown={move |doc: &mut Document, ev: &mut Event| if ev.button == PointerButton::Primary { moving::gives(doc, ev, move |_| vec![About::Talk(id)]) }} on:click={move |doc: &mut Document, _: &mut Event| if wants_tab(doc) { hand(doc, move |n| _ = table::goes(n, Is::Talk(id))) }}>{titled(it).0}</h2>
            if before.len() > 1 { <button class="act" data-does="all" on:click={press(move |n| unfolds(n, id, None))}>{if page.letters.1.len() < before.len() || page.letters.0 != Some(id) { format!("Show all {}", entries.len()) } else { "Show the newest".into() }}</button> }
        </div>
        if let Some(met) = met { <p class="mail-why mail-met">{met}</p> }
        if let Some(why) = why { <p class="mail-why">{why}</p> }
        for fact in facts.iter(), key = fact.id { <p class="mail-known" title="What Nova learned of it"><i:{Icon::Spark}/><span>{&fact.text}</span></p> }
        if it.kind == Kind::Message {
            <div class="mail-bubbles">
                for one in entries.iter(), key = one.id {
                    <div class="mail-place">{|doc: &mut Document, at| bubble(doc, at, one, !one.mine && one.who != it.title)}</div>
                }
            </div>
        } else if it.kind == Kind::Mail {
            if let Some(newest) = entries.last() { <div class="mail-said"><div>{|doc: &mut Document, at| letter(doc, at, page, id, newest)}</div><div class="came-under">{|doc: &mut Document, at| attached::draw(doc, at, nova, Id { on: id.on, n: newest.id })}</div></div> }
        } else { <div>{|doc: &mut Document, at| said(doc, at, entries)}</div> }
        if let Some(on) = nova.desk.is_rest_of(id) {
            if entries.is_empty() && !it.line.is_empty() { <p class="need-read mail-line">{&it.line}</p> }
            <p class="mail-rest" role="status">{|doc: &mut Document, at| signs::gone(doc, at, &on, true)}<span>{format!("This is not all of {}", what(it.kind))}</span></p>
        }
        if let Some(made) = nova.desk.made_of(About::Talk(id)) {
            <div>{|doc: &mut Document, at| made_by_agent(doc, at, made, (writes && !it.deaf).then_some(id))}</div>
        }
        if let Some(written) = written {
            <div>{|doc: &mut Document, at| letter_box::draw(doc, at, nova, page, written)}</div>
        } else if writes && !it.deaf {
            <div>{|doc: &mut Document, at| letter_box::ways(doc, at, it)}</div>
        }
        if let Some((asks, card)) = card.as_ref() { <div>{|doc: &mut Document, at| inbox::more(doc, at, nova, page, *asks, card)}</div> }
        if may && !away && nova.desk.nova_with(id).is_some() {
            <div class="mail-ask">{|doc: &mut Document, at| begun(doc, at, page, (ASK, "Ask Nova about it", id.to_string()), move |n, text| asks_nova(n, id, text))}</div>
        // Only where an agent has the letter and can read no further.
        } else if !may && !away && nova.desk.stands_with(About::Talk(id)).is_some() && (it.feed != "slack" || nova.desk.servers().iter().any(|it| it.reach.is_slack())) {
            <div class="centre-ways">{|doc: &mut Document, at| { let key = it.feed.clone(); can(doc, at, "let-read", &format!("Let agents read {name}"), move |n| { let key = key.clone(); looks(n, |it| it.feed = Some(key)); }) }}</div>
        }
        // Under everything else: they come after the letter that one reads, and nothing of it moves for them.
        if !before.is_empty() { <div class="mail-before">
            for one in before.iter().rev(), key = one.id { <div>{|doc: &mut Document, at| earlier(doc, at, nova, page, id, one)}</div> }
        </div> }
    </div>)
}

/// What the agent said last that was given this letter. `answers`: it can become the answer to it, which the person sends.
fn made_by_agent(doc: &mut Document, at: NodeId, words: &str, answers: Option<Id>) -> NodeId {
    ui!(retain doc, at => <div class="mail-agent" role="group" aria-label="What the agent made of it">
        <p class="mail-by"><b>{State::AgentDone.says()}</b></p>
        <p class="need-read">{|doc: &mut Document, at| linked(doc, at, words)}</p>
        if let Some(of) = answers { <button class="act" data-does="answer-with" title="Into the box of your answer. You send it" on:click={press(move |n| letter_box::answers_with(n, of))}>"Answer with this"</button> }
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

/// What is left of a card when its answer has a box of its own. `begun`: that is there, with the words of Nova in it.
fn no_field(card: Card, begun: bool) -> Option<Card> {
    let shows = if begun { Shows::Nothing } else { card.shows };
    let here = |it: &nova_desk::Button| !matches!(it.does, Press::Write(_) | Press::Send(_));
    let [answers, quiets] = [card.answers, card.quiets].map(|all| all.into_iter().filter(here).collect::<Vec<_>>());
    let some = !answers.is_empty() || !quiets.is_empty() || !matches!(shows, Shows::Nothing);
    some.then_some(Card { shows, answers, quiets, ..card })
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
    let late = page.through.too_late(&nova.desk) == Some(id);
    let answers = page.through.card(&nova.desk, asks).filter(|_| late || card.state == Decided::Open);
    // How much it changes stands above, file by file.
    let answers = answers.map(|card| if it.is_some() { Card { lines: None, ..card } } else { card });
    ui!(retain doc, at => <div>
        if !matches!(page.open, Some(At::Talk(_))) {
            <div class="mail-bar">
                <span class="mail-goes-back">{|doc: &mut Document, at| back(doc, at, nova, page)}</span>
                <span>{|doc: &mut Document, at| logo(doc, at, "github", Kind::Service, "")}</span><span class="mail-from fades">{&card.from}</span>
                <span>{|doc: &mut Document, at| { can(doc, at, "there", "Open in GitHub", move |n| _ = table::goes_to(n, About::Need(Need::Decision(id)))) }}</span>
            </div>
        }
        if let Some(it) = it { <div>{|doc: &mut Document, at| request(doc, at, it)}</div> } else {
            <h2 class="mail-head">{&card.title}</h2>
        }
        if let Some(answers) = answers.as_ref() { <div>{|doc: &mut Document, at| inbox::more(doc, at, nova, page, asks, answers)}</div> }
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

/// Everything that would bring something in, under the line that says so.
pub fn adds(nova: &mut Nova) {
    let mut all = vec![item(Icon::Inbox, "A mailbox", |n| connected::show(n, Step::Mailbox))];
    if cfg!(target_os = "macos") && !has(nova, "messages") {
        all.push(item(Icon::MessageSquare, "Messages on this Mac", adds_messages));
    }
    let words = if has(nova, "meetings") { "Another folder of meetings" } else { "A folder of meetings" };
    all.push(item(Icon::Mic, words, adds_meetings));
    for (it, _) in nova.desk.fills().filter(|it| !it.1 && it.0.way != services::Way::Mailbox) {
        all.push(item(connect::mark(it), it.name, move |n| connect::go(n, it)));
    }
    nova.menu(Under::Node("came-add".into()), "Add source", all);
}

/// Whether the Inbox has this source already.
pub fn has(nova: &Nova, key: &str) -> bool {
    nova.desk.came().feed(key).is_some()
}

pub fn adds_messages(nova: &mut Nova) {
    nova.act(|d| d.do_feed("messages", DoFeed::Messages));
}

pub fn adds_meetings(nova: &mut Nova) {
    let dialog = OpenDialog { pick: Pick::Directories, ..OpenDialog::default() };
    nova.choose(dialog, |n, all| {
        if let Some(path) = all.first() {
            n.act(|d| d.do_feed("meetings", DoFeed::Meetings(path.to_string_lossy().into())));
        }
    });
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
    ui!(retain doc, at => <div class="glass clear floats centre-picked">{|doc: &mut Document, at| just(doc, at, "", &it.words, Some(press(|n| n.desk.undoes_came().into_iter().for_each(|at| super::undoes(n, at)))))}</div>)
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
