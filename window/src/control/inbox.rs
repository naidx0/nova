//! The Inbox, for somebody who comes back and wants to be through. One question is large, with the answer that is likely
//! already there; the rest are quiet lines under it, and each takes its likely answer where it stands. Several that are
//! marked get one answer. At the end stands what goes on without the person (`agents`).

use std::hash::{DefaultHasher, Hash, Hasher};

use nova_desk::adds::Step;
use nova_desk::notice::{self, About, Reply};
use nova_desk::services::Way;
use nova_desk::through::{At, Go, Row, Then, Through, Writes};
use nova_desk::{Button, Card, Desk, Need, Press, Shape, Shows, Sign, View, sends, services};
use nova_model::{Answer, Checked, DecisionId, MAIL, SERVICES};
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, ExitTransition, ItemSelection, Key, NodeId, Tag, ui};

use super::connect;
use super::row::{self, Act, Entry, WORDS, just};
use super::{FIVE, Only, Page, agents, answers, change, connected, itself, library};
use crate::clock;
use crate::float::Under;
use crate::marks;
use crate::nova::Nova;
use crate::pages::End;
use crate::press::{hand, item, press, soon, taken, typing};
use crate::signs;
use crate::start::Icon;

/// More of a letter than this shows only when one asks for it.
const LONG: usize = 900;
/// So many connections are offered where nothing is.
const OFFERS: usize = 3;

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let list = page.only;
    let none = FIVE.iter().find(|it| list == Some(it.0)).map(|it| it.2);
    let none = none.filter(|it| !it.is_empty() && page.groups(&nova.desk).iter().all(|it| it.1.is_empty()));
    ui!(retain doc, at =>
        <div class="needs-all" class:alone={list.is_some()}>
            for (which, draws) in [
                (Only::Waits, waits as fn(&mut Document, NodeId, &Nova, &Page) -> NodeId),
                (Only::Works, agents::draw),
                (Only::Memory, itself::about),
                (Only::Library, library::draw),
                (Only::Done, agents::draw_done),
            ].into_iter().filter(|it| list.map_or(matches!(it.0, Only::Waits | Only::Works), |only| only == it.0)), key = format!("{which:?}") {
                <div>{|doc: &mut Document, at| draws(doc, at, nova, page)}</div>
            }
            if let Some(words) = none { <p class="centre-none">{words}</p> }
        </div>
    )
}

fn waits(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let through = &page.through;
    let (rows, away) = (through.rows(&nova.desk), through.away(&nova.desk));
    let none = !rows.iter().any(|row| matches!(row, Row::At(_)));
    let (there, not): (Vec<_>, Vec<_>) = nova.desk.fills().partition(|it| it.1);
    let goes = if none { nova.desk.goes_on_without() } else { vec![] };
    // Who has something to do is only asked for the mail, which is the most of it.
    let offers: Vec<_> = not.into_iter().take(OFFERS).filter(|it| none || it.0.way == Way::Mailbox).collect();
    ui!(retain doc, at =>
        <div class:marking={!through.marks().is_empty()}>
            // Nothing moves away from under the pointer.
            <div on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| change(n, |_, d| d.hold_needs(true)))}
                on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| change(n, |_, d| d.hold_needs(false)))}>
                if rows.len() > 32 {
                    <div>{|doc: &mut Document, host| list(doc, host, nova, page, &rows)}</div>
                } else {
                    for row in rows.iter().copied(), key = format!("{row:?}") {
                        <div class="need-place" exit={ExitTransition::class("need-goes")}>
                            {|doc: &mut Document, host| draw_row(doc, host, nova, page, row)}
                        </div>
                    }
                }
                if !away.is_empty() {
                    <section>
                        <h3 class="head centre-head">"Later"</h3>
                        for (_, need) in away.iter().copied(), key = format!("{need:?}") {
                            <div>{|doc: &mut Document, host| one(doc, host, nova, page, At::Away(need))}</div>
                        }
                    </section>
                }
            </div>
            if none {
                <div class="through">
                    <p class="through-says">"Nothing needs you."</p>
                    if !goes.is_empty() { <p class="through-goes">for (i, it) in goes.iter().enumerate(), key = i {
                        <span>if i > 0 { " " }{|doc: &mut Document, at| { let it = it.clone(); clock::tells(doc, at, it.time.unwrap_or(0), move |ms| it.says(ms)) }}</span>
                    }</p> }
                </div>
            }
            if !there.is_empty() {
                <p class="comes-in"><span>"Comes in from"</span>
                    for (it, _) in there, key = it.key {
                        <button class="act bare need-quiet" title="Connections" on:click={press(|n| super::open(n, super::List::Connected))}><i:{if it.way == Way::Mailbox { Icon::Inbox } else { connect::mark(it) }}/>{if it.way == Way::Mailbox { "Mail" } else { it.name }}</button>
                    }
                </p>
            }
            for (it, _) in offers, key = it.key {
                <p class="comes-in">if it.way == Way::Mailbox {
                    <button id="connect-mail" class="act bare need-quiet" on:click={press(|n| connected::show(n, Step::Mailbox))}><i:{Icon::Inbox}/>"Connect a mailbox"</button>
                } else {
                    <button id={format!("connect-{}", it.key)} class="act bare need-quiet" on:click={press(move |n| connect::go(n, it))}><i:{connect::mark(it)}/>{format!("Connect {}", it.name)}</button>
                }</p>
            }
        </div>
    )
}

fn draw_row(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page, row: Row) -> NodeId {
    match row {
        Row::At(At::Kind(kind)) => head(doc, host, nova, page, kind),
        Row::At(at) => one(doc, host, nova, page, at),
        Row::Just(id) => answered(doc, host, &page.through, id),
    }
}

fn list(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page, rows: &[Row]) -> NodeId {
    let list = ui!(retain doc, host => <div class="need-list"></div>);
    let open = page.through.open().map(Row::At);
    let keys = rows.iter().map(|row| {
        let mut key = DefaultHasher::new();
        row.hash(&mut key);
        (key.finish(), u64::from(Some(*row) == open))
    });
    doc.sync_items(list, ItemSelection::Widget, keys, |i, _| if Some(rows[i]) == open { 200.0 } else { 36.0 });
    doc.set_item_overscan(list, 2);
    let here = page.through.at().and_then(|at| rows.iter().position(|row| *row == Row::At(at)));
    doc.pin_item(list, here);
    bind(doc, list, nova, page, rows);
    list
}

pub(super) fn bind(doc: &mut Document, list: NodeId, nova: &Nova, page: &Page, rows: &[Row]) {
    doc.bind_item_rows(list, |doc, i, _, old| {
        let host = old.unwrap_or_else(|| doc.create(Tag::Div));
        doc.toggle_class(host, "need-place", true);
        draw_row(doc, host, nova, page, rows[i]);
        host
    });
}

/// All of one kind: how many, and a press folds them.
pub fn head(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page, kind: &'static str) -> NodeId {
    let (at, folded) = (At::Kind(kind), page.through.is_folded(kind));
    ui!(retain doc, host =>
        <button id={id_of(at)} class="head need-kind" class:here={is_here(page, at)} class:folded={folded} aria-expanded={(!folded).to_string()}
            on:click={press(move |n| change(n, |page, _| page.turns(at)))}>
            {kind}<span class="digits">{|doc: &mut Document, parent| crate::count::draw(doc, parent, &page.through.needs(&nova.desk, at).len().to_string())}</span><i:{Icon::ChevronDown12}/>
        </button>
    )
}

/// What all that are marked can be told at once. Nothing here is for good.
pub fn marked(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let all = page.through.together(&nova.desk);
    let acts = |doc: &mut Document, at: NodeId| {
        ui!(retain doc, at =>
            <div class="centre-ways">
                for it in all.iter(), key = it.words.clone() {
                    <button class="act" class:main={it.words == all[0].words} data-does={key_of(&it.does, 0)} on:click={{
                        let does = it.does.clone();
                        press(move |n| pressed(n, &does))
                    }}>{&it.words}if !it.note.is_empty() { <span class="need-note">{&it.note}</span> }</button>
                }
            </div>
        )
    };
    let none = press(|n| change(n, |page, d| _ = page.through.key(d, Go::Unmark)));
    row::chosen(doc, at, page.through.marks().len(), acts, none)
}

/// The keys are for this one, and not for an agent further down.
fn is_here(page: &Page, at: At) -> bool {
    page.at.is_none() && page.through.at() == Some(at)
}

/// What asks: a letter, something on GitHub, or an agent, which has the sign that it has in the list.
fn picture(nova: &Nova, at: At) -> Result<Icon, Sign> {
    let id = match at {
        At::Need(Need::Decision(id)) | At::Away(Need::Decision(id)) | At::Many(id) => id,
        At::Need(Need::Typed(_)) | At::Away(Need::Typed(_)) => return Ok(Icon::MessageSquare),
        _ => return Err(Sign::NeedsYou),
    };
    match nova.desk.decision(id).map(|it| &*it.source) {
        Some(MAIL) => Ok(Icon::Inbox),
        Some("github") => Ok(Icon::GitBranch),
        Some(source) if SERVICES.contains(&source) => Ok(services::by_key(source).map_or(Icon::Inbox, connect::mark)),
        _ => Err(nova.desk.need_sign(Need::Decision(id))),
    }
}

fn draws(doc: &mut Document, host: NodeId, it: Result<Icon, Sign>) -> NodeId {
    match it {
        Ok(icon) => ui!(retain doc, host => <span><i:{icon}/></span>),
        Err(sign) => marks::draw(doc, host, sign, Icon::Asks),
    }
}

/// What stands at the end of its line.
pub fn when(card: &Card) -> End<'static> {
    if card.busy { End::says("On its way") } else { card.made.map_or(End::says(""), End::Ago) }
}

/// Its name, and the rest of where it is from.
fn parts<'a>(nova: &Nova, at: At, from: &'a str) -> (&'a str, &'a str) {
    let session = if let At::Need(need) = at { nova.desk.session_of(need) } else { None };
    let name = session.map_or_else(|| from.find(", ").unwrap_or(from.len()), |it| it.name.len());
    from.split_at_checked(name).unwrap_or((from, ""))
}

pub fn answered(doc: &mut Document, at: NodeId, through: &Through, id: u64) -> NodeId {
    let Some(it) = through.just(id) else { return at };
    just(doc, at, &it.title, &it.chose, it.undo.then(|| press(move |n| change(n, |page, d| page.through.undo(d, id)))))
}

pub fn id_of(at: At) -> String {
    match at {
        At::Need(Need::Decision(id)) => format!("need-{id}"),
        At::Need(Need::Asks(id) | Need::Typed(id)) => format!("need-{id}"),
        At::Need(Need::Errand(id)) => format!("need-{id}"),
        At::Away(need) => format!("away-{}", id_of(At::Need(need))),
        At::Many(id) => format!("many-{id}"),
        At::Kind(kind) => format!("kind-{}", kind.to_lowercase().replace(' ', "-")),
    }
}

/// Large when the keys are for it: who it is from, what it is about, why, and the answers. Else one quiet line.
pub fn one(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page, at: At) -> NodeId {
    let through = &page.through;
    let card = through.card(&nova.desk, at).unwrap_or_default();
    let open = through.open() == Some(at);
    let heard = [&card.who, &card.what, &card.about, &card.place]
        .into_iter()
        .filter(|it| !it.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let act = |it: &Button| -> Act {
        let button = it.clone();
        (
            key_of(&it.does, 0),
            it.words.clone(),
            format!("{}: {}", it.words, card.what),
            press(move |n| presses(n, &button)),
        )
    };
    let acts: Vec<Act> = nova.desk.short(&card).into_iter().map(act).collect();
    let (name, rest) = parts(nova, at, &card.from);
    ui!(retain doc, host =>
        <article id={id_of(at)} class="need" class:need-large={open} class:here={is_here(page, at)} class:marked={through.is_marked(at)} aria-label={heard.clone()}>
            if open {
                <div class="need-in">
                    <p class="need-from">
                        <span>{|doc: &mut Document, host| mark(doc, host, nova, page, at, card.nova)}</span>
                        <span class="fades"><b>{name}</b>{rest}if let Some(then) = card.made { ", "{|doc: &mut Document, at| clock::ago(doc, at, then)} }</span>
                    </p>
                    <h2>if let Some(it) = card.opens.clone() {
                        <button class="need-opens" aria-label={format!("Open {}", card.title)} on:click={press(move |n| pressed(n, &it.does))}>{&card.title}<i:{Icon::ChevronRight12}/></button>
                    } else { {&card.title} }</h2>
                    <div>{|doc: &mut Document, host| more(doc, host, nova, through, at, &card)}</div>
                </div>
            } else {
                <div class="need-line">
                    <span>{|doc: &mut Document, host| mark(doc, host, nova, page, at, false)}</span>
                    <button class="need-words" aria-expanded="false" aria-label={heard} on:click={press(move |n| change(n, |page, _| page.turns(at)))}>
                        <span class="need-who fades">{&card.who}</span>
                        <span class="need-says">
                            <span class="need-title fades" class:runs={matches!(card.shows, Shows::Command(_))}>{&card.what}</span>
                            if !card.about.is_empty() { <span class="need-about fades">{&card.about}</span> }
                        </span>
                        if !card.place.is_empty() { <span class="need-where fades">{&card.place}</span> }
                    </button>
                    <span>{|doc: &mut Document, host| row::end(doc, host, |doc, at| ui!(retain doc, at => <span class="need-since">{|doc: &mut Document, at| when(&card).draw(doc, at)}</span>), &acts)}</span>
                </div>
            }
        </article>
    )
}

/// What asks, and under the pointer a box that marks it. With Shift it marks all from the last one to here.
fn mark(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page, at: At, asks: bool) -> NodeId {
    if let At::Away(_) = at {
        return ui!(retain doc, host => <span class="need-mark">{|doc: &mut Document, host| draws(doc, host, picture(nova, at))}</span>);
    }
    let on = page.through.is_marked(at);
    ui!(retain doc, host =>
        <button class="need-mark" role="checkbox" tabindex="-1" title="Choose, X" aria-label="Choose" aria-checked={on.to_string()}
            on:click={move |doc: &mut Document, ev: &mut Event| {
                let up_to = ev.mods.shift;
                hand(doc, move |n| change(n, |page, d| page.through.mark(d, at, up_to)));
            }}>
            if asks { <span>{|doc: &mut Document, at| signs::nova(doc, at, nova, 16)}</span> } else { {|doc: &mut Document, host| draws(doc, host, picture(nova, at))} }
            <span class="need-box">if on { <i:check/> }</span>
        </button>
    )
}

/// What a button is called among the others of its card.
pub fn key_of(does: &Press, nth: usize) -> String {
    match does {
        Press::Answer(_, _, Answer::Allow) => "allow",
        Press::Answer(_, _, Answer::Deny) => "deny",
        Press::Answer(_, _, Answer::AllowAlways) => "always",
        Press::All(_) => "all-of-them",
        Press::Apart(_) => "one-by-one",
        Press::Send(_) => "send",
        Press::Write(_) => "reply",
        Press::Allow(..) => "allow-there",
        Press::NotNow(_) | Press::Shut => "not-now",
        Press::Own(..) => "own",
        Press::Later(_) | Press::Marked(None) => "later",
        Press::Back(_) => "back",
        Press::Look(_) => "look",
        Press::Open(_) => "open",
        Press::Give(_) => "give",
        Press::Check(_) => "check",
        Press::Nova(_) => "answer",
        Press::Rescue(_) => "rescue",
        Press::ThrowAway(_) => "throw",
        Press::Answer(..) | Press::Tick(..) => return format!("choice-{nth}"),
        Press::Decide(_, n) => return format!("choice-{n}"),
        Press::LookIn(_, to) => return format!("in-{to}"),
        Press::Marked(Some(label)) => return format!("all-{}", label.to_lowercase().replace(' ', "-")),
    }
    .into()
}

/// One that is drawn.
pub fn presses(nova: &mut Nova, it: &Button) {
    goes(nova, &it.does, |through, d| through.press_on(d, it));
}

/// An answer of a notice, wherever that was drawn.
pub fn replies(nova: &mut Nova, of: About, leads: View, it: &Reply) {
    match &it.does {
        notice::Act::Press(does) => {
            if matches!(does, Press::Write(_)) {
                nova.act(|d| d.go(View::Control));
            }
            presses(nova, &Button { words: it.words.clone(), note: String::new(), main: it.main, does: does.clone() });
        }
        notice::Act::Talk(id, does) => nova.act(|d| d.do_talks(vec![*id], does.clone(), &it.words)),
        notice::Act::Open => opens(nova, of, leads),
        notice::Act::Goes => {}
    }
}

/// To where all of it stands.
pub fn opens(nova: &mut Nova, of: About, leads: View) {
    nova.act_then_type(|d| d.go(leads));
    if let About::Talk(id) = of {
        super::came::comes_to(nova, id);
    }
}

/// These words are the answer to the letter. False: something has to be said there first.
pub fn sends_words(nova: &mut Nova, id: DecisionId, words: &str) -> bool {
    change(nova, |page, d| page.through.typed(d, id, words));
    pressed(nova, &Press::Send(id));
    nova.desk.decision(id).is_none_or(|it| it.busy || it.state != nova_model::Decided::Open)
}

/// The words that an answer to it begins with, and what the button under them is called.
pub fn begins(nova: &Nova, id: DecisionId) -> (String, String) {
    let page = nova.see::<super::Mine>().0.borrow();
    (page.through.words(&nova.desk, id), nova.desk.decision(id).map(sends).unwrap_or_default())
}

pub fn pressed(nova: &mut Nova, does: &Press) {
    goes(nova, does, |through, d| through.press(d, does));
}

fn goes(nova: &mut Nova, does: &Press, press: impl FnOnce(&mut Through, &mut Desk) -> Then) {
    // An answer that is pressed in a letter leaves the keys at the letter.
    change(nova, |page, _| page.at = page.open.filter(|it| matches!(it, super::At::Talk(_))));
    answers(nova, press);
    if matches!(does, Press::Write(_)) {
        nova.focus_on(WORDS, None);
    }
}

/// Under the large words: what there is to read, and the answers.
pub fn more(doc: &mut Document, host: NodeId, nova: &Nova, through: &Through, at: At, card: &Card) -> NodeId {
    let reply = match through.writes() {
        Some(Writes::Reply(id)) if card.answers.iter().chain(&card.quiets).any(|it| it.does == Press::Write(id)) => {
            Some(id)
        }
        _ => None,
    };
    let ticked = match card.answers.first().map(|it| &it.does) {
        Some(Press::Tick(ask, _)) if card.many => Some((*ask, through.ticks(*ask))),
        _ => None,
    };
    let reads = matches!(at, At::Need(Need::Decision(id)) if nova.desk.decision(id).is_some_and(|it| it.checked == Some(Checked::Reads)));
    // More words than a narrow pane has room for beside each other.
    let long = card.answers.iter().map(|it| it.words.chars().count()).sum::<usize>() > 36;
    let more = format!("more-{}", id_of(at));
    // Before, what would be taken, and what comes after it.
    let bright = card.bright.clone().unwrap_or(0..0);
    let parts = [&card.reason[..bright.start], &card.reason[bright.clone()], &card.reason[bright.end..]];
    ui!(retain doc, host =>
        <div class="need-more">
            if !card.reason.is_empty() { <p class="need-why">{parts[0]}<span class="need-bright">{parts[1]}</span>{parts[2]}</p> }
            if let Some((added, removed)) = card.lines {
                <p class="need-lines digits">
                    if added > 0 { <span class="need-added">{|doc: &mut Document, at| crate::count::draw(doc, at, &format!("+{added}"))}</span> }
                    if removed > 0 { <span class="need-removed">{|doc: &mut Document, at| crate::count::draw(doc, at, &format!("\u{2212}{removed}"))}</span> }
                </p>
            }
            for (i, words) in card.speaks.iter().enumerate(), key = i { <p class="need-why">{words}</p> }
            <div class="need-shows">{|doc: &mut Document, host| shows(doc, host, nova, through, at, card, reply.is_some())}</div>
            if let Some((head, lines)) = card.checked.split_first() {
                <div class="need-checked" role="status">
                    <p class="need-would">if reads { {|doc: &mut Document, at| signs::work(doc, at, Shape::Read)} }<span>{&head.1}</span></p>
                    for (i, (good, says)) in lines.iter().enumerate(), key = i {
                        <p class="need-said" class:need-good={*good == Some(true)}><i:{if *good == Some(true) { Icon::Check12 } else { Icon::X12 }}/><span>{says}</span></p>
                    }
                </div>
            }
            if !card.came.is_empty() { <p class="need-came">{&card.came}</p> }
            if card.busy { <p class="need-small">"On its way"</p> }
            if let Some(id) = reply {
                <div class="need-reply">{|doc: &mut Document, at| editor(doc, at, nova, &through.words(&nova.desk, id), id)}</div>
            }
            if reply.is_none() && !card.busy {
                <div class="need-acts" class:tall={card.tall}>
                    <div class="need-answers" class:tall={card.tall} class:long={long}>
                        for (n, it) in card.answers.iter().enumerate(), key = key_of(&it.does, n) {
                            <div>{|doc: &mut Document, at| answer(doc, at, card, n, it, ticked.map(|it| it.1.contains(&(n as u32))))}</div>
                        }
                        if let (Some((ask, ticks)), At::Need(Need::Asks(thing))) = (ticked, at) && !ticks.is_empty() {
                            <button class="act large need-answer main" data-does="answer" on:click={press(move |n| answers(n, |through, d| through.answer_ticked(d, thing, ask)))}>"Answer"</button>
                        }
                    </div>
                    if !card.quiets.is_empty() {
                        <button id={more.clone()} class="icon need-dots" title="More" aria-label="More" aria-haspopup="menu" on:click={{
                            let all = card.quiets.clone();
                            press(move |n| others(n, more.clone(), &all))
                        }}><i:more-horizontal/></button>
                    }
                </div>
                if let Some(own) = card.own.clone() {
                    <div class="need-own">{|doc: &mut Document, at| {
                        let does = own.does.clone();
                        let enter = std::rc::Rc::new(move |n: &mut Nova, text: &str| answers(n, |through, d| { through.press(d, &does); through.written(d, text) }));
                        let leave = |n: &mut Nova| n.later(|doc, _| super::inbox(doc));
                        let types = |n: &mut Nova, _: &str| change(n, |page, _| page.writes());
                        Entry { id: "own-words", name: &own.words, begins: "", secret: false, types: Some(types), enter, leave: Some(leave) }.draw(doc, at)
                    }}</div>
                }
            }
        </div>
    )
}

fn picture_of(does: &Press) -> Icon {
    match does {
        Press::Later(_) => Icon::Clock,
        Press::Write(_) => Icon::Pencil,
        Press::Answer(..) => Icon::Check,
        Press::Give(_) => Icon::MessageSquare,
        Press::Check(_) => Icon::RefreshCw,
        Press::ThrowAway(_) => Icon::Trash,
        _ => Icon::Settle,
    }
}

/// Behind the three dots: what else there is, and what each of it does.
fn others(nova: &mut Nova, under: String, all: &[Button]) {
    let one = |it: Button| {
        let key = matches!(it.does, Press::Later(_));
        let line = item(picture_of(&it.does), it.words.clone(), {
            let it = it.clone();
            move |n| presses(n, &it)
        });
        if key { line.detail(it.note.clone()).keys("E") } else { line }
    };
    nova.menu(Under::Node(under), "More", all.iter().cloned().map(one).collect());
}

/// Escape: what is being written goes, and nothing has changed.
fn leave(nova: &mut Nova) {
    change(nova, |page, _| page.through.shut());
}

/// An answer, as large as what it answers. The likely one is lighter, and its number is white.
fn answer(doc: &mut Document, at: NodeId, card: &Card, n: usize, it: &Button, ticked: Option<bool>) -> NodeId {
    let (button, likely) = (it.clone(), ticked.unwrap_or(it.main));
    let key = key_of(&it.does, n);
    let heard = if key == "back" { format!("{}: {}", it.words, card.title) } else { it.words.clone() };
    ui!(retain doc, at =>
        <button class="act large need-answer" class:main={likely} class:likely={likely} data-does={key} aria-label={heard}
            role={if ticked.is_some() { "checkbox" } else { "button" }} aria-checked={ticked.map(|it| it.to_string())}
            on:click={press(move |n| presses(n, &button))}>
            <span class="need-answer-words"><span>{&it.words}</span>if !it.note.is_empty() { <span class="need-note">{&it.note}</span> }</span>
            if n < 9 { <kbd>{(n + 1).to_string()}</kbd> }
        </button>
    )
}

/// What is shown whole, between the reason and the answers.
fn shows(
    doc: &mut Document,
    host: NodeId,
    nova: &Nova,
    through: &Through,
    at: At,
    card: &Card,
    writes: bool,
) -> NodeId {
    match &card.shows {
        Shows::Nothing => ui!(retain doc, host => <div hidden="true"></div>),
        Shows::Command(whole) => ui!(retain doc, host => <pre class="need-command">{whole}</pre>),
        Shows::Words(words) => ui!(retain doc, host =>
            <div><p class="need-small">{nova_desk::words::TYPED_BEFORE_IT_WENT}</p><p class="need-why need-draft">{words}</p></div>
        ),
        Shows::Letter { whole, answer } => {
            let id = if let At::Need(Need::Decision(id)) = at { Some(id) } else { None };
            let cut = whole
                .char_indices()
                .nth(LONG)
                .filter(|_| !id.is_some_and(|id| through.whole == Some(id)))
                .map(|(at, _)| at);
            let all = cut.map_or(whole.clone(), |at| format!("{}...", whole[..at].trim_end()));
            ui!(retain doc, host =>
                <div class="need-letter">
                    if !all.is_empty() { <p class="need-read">{all}</p> }
                    if let (Some(id), true) = (id, cut.is_some()) {
                        <button class="act bare need-quiet" on:click={press(move |n| change(n, |page, _| page.through.whole = Some(id)))}>"All of it"</button>
                    }
                    if let Some((by, words)) = answer.as_ref().filter(|_| !writes) {
                        <p class="need-by">{*by}</p>
                        <p class="need-paper need-answer-says">{words}</p>
                    }
                </div>
            )
        }
        Shows::Many(all) => ui!(retain doc, host =>
            <div class="need-many">for it in all.iter().filter_map(|id| nova.desk.decision(*id)), key = it.id.to_string() {
                <button class="need-part" disabled={it.url.is_none()} on:click={{ let id = it.id; press(move |n| pressed(n, &Press::Look(id))) }}>
                    <span class="fades">{&it.from}</span><span class="need-about fades">{&it.title}</span>
                </button>
            }</div>
        ),
    }
}

/// A letter being written. Enter makes a new line, as in every letter: it goes with the button, or with the big key.
fn editor(doc: &mut Document, at: NodeId, nova: &Nova, begins: &str, id: DecisionId) -> NodeId {
    let card = nova.desk.decision(id);
    let sends = card.map(sends).unwrap_or_default();
    let name = if card.is_some_and(|it| it.source == MAIL) || sends.starts_with("Answer") {
        "Your answer"
    } else {
        "Your words there"
    };
    let fresh = doc.get_element_by_id(WORDS).is_none();
    let mut field = NodeId::default();
    let send = move |n: &mut Nova| pressed(n, &Press::Send(id));
    let node = ui!(retain doc, at =>
        <div class="need-editor">
            <textarea ref={&mut field} id={WORDS} rows="3" placeholder={name} aria-label={name}
                on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| change(n, |page, d| page.through.typed(d, id, &text)))}
                on:keydown={move |doc: &mut Document, ev: &mut Event| {
                    match ev.key {
                        Some(Key::Enter) if ev.mods.primary => hand(doc, send),
                        Some(Key::Escape) => hand(doc, leave),
                        _ => return,
                    }
                    taken(ev);
                }}></textarea>
            <div class="need-answers">
                <button class="act large need-answer main" data-does="send" on:click={press(send)}>{sends}<kbd>{crate::keys::here("Ctrl Enter")}</kbd></button>
                <button class="act large need-answer" data-does="leave" on:click={press(leave)}>"Not now"<kbd>"Esc"</kbd></button>
            </div>
        </div>
    );
    if fresh {
        doc.sync_input_value(field, FieldIdentity::Stable, begins);
    }
    node
}
