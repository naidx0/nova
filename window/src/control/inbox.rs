//! What asks in the Inbox, opened beside its line in the table (`table`): all there is to read, with the answer that is
//! likely already there. Several that are marked get one answer.

use nova_desk::notice::{self, About, Reply};
use nova_desk::through::{At, Then, Through, Writes};
use nova_desk::{Button, Card, Desk, Need, Press, Shows, Sign, View, sends, services};
use nova_model::{Answer, Checked, DecisionId, MAIL, SERVICES};
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::connect;
use super::row::{self, WORDS, just};
use super::{Page, answers, beside, change};
use crate::clock;
use crate::float::Under;
use crate::marks;
use crate::nova::Nova;
use crate::press::{hand, item, press, soon, taken, typing};
use crate::rove;
use crate::signs;
use crate::start::Icon;

/// More of a letter than this shows only when one asks for it.
const LONG: usize = 900;

/// The keys are for this one, and not for an agent further down.
fn is_here(page: &Page, at: At) -> bool {
    page.at.is_none() && page.through.at() == Some(at)
}

/// What asks: a letter, something on GitHub, or an agent, by how it stands.
fn picture(nova: &Nova, at: At) -> Result<Icon, Sign> {
    let id = match at {
        At::Need(Need::Decision(id)) | At::Away(Need::Decision(id)) | At::Many(id) => id,
        At::Need(Need::Typed(_) | Need::Waits(_)) | At::Away(Need::Typed(_) | Need::Waits(_)) => {
            return Ok(Icon::MessageSquare);
        }
        _ => return Err(Sign::NeedsYou),
    };
    match nova.desk.decision(id).map(|it| &*it.source) {
        Some(MAIL) => Ok(Icon::Inbox),
        Some("github") => Ok(Icon::ServiceGithub),
        Some(source) if SERVICES.contains(&source) => Ok(services::by_key(source).map_or(Icon::Inbox, connect::mark)),
        _ => Err(nova.desk.need_sign(Need::Decision(id))),
    }
}

/// How it went with an agent that does not only ask.
pub fn went(nova: &Nova, at: At) -> Option<Sign> {
    picture(nova, at).err().filter(|it| *it != Sign::NeedsYou)
}

/// Whose session asks that, by its provider. Nova has a face of its own.
pub fn asker(nova: &Nova, at: At) -> Option<&str> {
    let (At::Need(need) | At::Away(need)) = at else { return None };
    let id = nova.desk.session_of(need)?.id;
    Some(nova.desk.provider(id)).filter(|_| nova.desk.nova() != Some(id))
}

fn draws(doc: &mut Document, host: NodeId, nova: &Nova, at: At) -> NodeId {
    match picture(nova, at) {
        Err(sign) if let Some(agent) = asker(nova, at) => signs::helps(doc, host, agent, sign),
        Ok(icon) => ui!(retain doc, host => <span><i:{icon}/></span>),
        Err(sign) => marks::draw(doc, host, sign, Icon::Asks),
    }
}

/// Its name, and the rest of where it is from.
fn parts<'a>(nova: &Nova, at: At, from: &'a str) -> (&'a str, &'a str) {
    let session = if let At::Need(need) = at { nova.desk.session_of(need) } else { None };
    let name = session.map_or_else(|| from.find(", ").unwrap_or(from.len()), |it| it.name.len());
    from.split_at_checked(name).unwrap_or((from, ""))
}

pub fn answered(doc: &mut Document, at: NodeId, through: &Through, id: u64) -> NodeId {
    let Some(it) = through.just(id) else { return at };
    just(doc, at, &it.title, &it.chose, it.undo.then(|| press(move |n| super::undoes_one(n, id))))
}

pub fn id_of(at: At) -> String {
    match at {
        At::Need(Need::Decision(id)) => format!("need-{id}"),
        At::Need(Need::Asks(id) | Need::Typed(id) | Need::Waits(id)) => format!("need-{id}"),
        At::Need(Need::Errand(id)) => format!("need-{id}"),
        At::Away(need) => format!("away-{}", id_of(At::Need(need))),
        At::Many(id) => format!("many-{id}"),
    }
}

/// All of it, beside its line: who it is from, what it is about, why, and the answers.
pub fn one(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page, at: At) -> NodeId {
    let through = &page.through;
    let card = through.card(&nova.desk, at).unwrap_or_default();
    let heard = [&card.who, &card.what, &card.about, &card.place]
        .into_iter()
        .filter(|it| !it.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let (name, rest) = parts(nova, at, &card.from);
    ui!(retain doc, host =>
        <article id={id_of(at)} class="need need-large" class:here={is_here(page, at)} class:marked={through.is_marked(at)} aria-label={heard.clone()}>
            <div class="need-in">
                <p class="need-from">
                    <span>{|doc: &mut Document, host| mark(doc, host, nova, at, card.nova)}</span>
                    <span class="fades"><b>{name}</b>{rest}if let Some(then) = card.made { ", "{|doc: &mut Document, at| clock::ago(doc, at, then)} }</span>
                </p>
                <h2>if let Some(it) = card.opens.clone() {
                    <button class="need-opens" aria-label={format!("Open {}", card.title)} on:click={press(move |n| pressed(n, &it.does))}>{&card.title}<i:{Icon::ChevronRight12}/></button>
                } else { {&card.title} }</h2>
                <div>{|doc: &mut Document, host| more(doc, host, nova, page, at, &card)}</div>
            </div>
        </article>
    )
}

/// What asks.
fn mark(doc: &mut Document, host: NodeId, nova: &Nova, at: At, asks: bool) -> NodeId {
    ui!(retain doc, host =>
        <span class="need-mark">if asks { <span>{|doc: &mut Document, at| signs::nova(doc, at, nova, 16)}</span> } else { {|doc: &mut Document, host| draws(doc, host, nova, at)} }</span>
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
        Press::Changed(_, with) => {
            if *with {
                "changed"
            } else {
                "unchanged"
            }
        }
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
        notice::Act::Talk(id, does) => {
            let says = nova.desk.says_done_with(does, &it.words);
            nova.act(|d| d.do_talks(vec![*id], does.clone(), &says));
        }
        notice::Act::Open => opens(nova, of, leads),
        notice::Act::Goes => {}
    }
}

/// To where all of it stands.
pub fn opens(nova: &mut Nova, of: About, leads: View) {
    let there = nova.desk.front() == leads;
    nova.act_then_type(|d| d.visit(leads));
    let About::Talk(id) = of else { return };
    if there {
        super::came::comes_to(nova, id);
    } else {
        // The page that comes begins with everything, so this is done once it stands there.
        nova.later(move |doc, _| soon(doc, move |n| super::came::comes_to(n, id)));
    }
}

pub fn pressed(nova: &mut Nova, does: &Press) {
    goes(nova, does, |through, d| through.press(d, does));
}

fn goes(nova: &mut Nova, does: &Press, press: impl FnOnce(&mut Through, &mut Desk) -> Then) {
    if let Press::Write(id) = does
        && super::letter::begins_at_card(nova, *id)
    {
        return;
    }
    // An answer that is pressed in a letter leaves the keys at the letter.
    change(nova, |page, _| page.at = page.open.filter(|it| matches!(it, super::At::Talk(_))));
    answers(nova, press);
    if matches!(does, Press::Write(_)) {
        nova.focus_on(WORDS, None);
    } else {
        nova.later(beside::keeps_keys);
    }
}

/// Under the large words: what there is to read, and the answers.
pub fn more(doc: &mut Document, host: NodeId, nova: &Nova, page: &Page, at: At, card: &Card) -> NodeId {
    let through = &page.through;
    let reply = match through.writes() {
        Some(Writes::Reply(id)) if card.answers.iter().chain(&card.quiets).any(|it| it.does == Press::Write(id)) => {
            Some(id)
        }
        _ => None,
    };
    let late = matches!(at, At::Need(Need::Asks(thing)) if through.own_too_late(&nova.desk) == Some(thing));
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
            // Where the letter itself is read, they stand under that.
            if let (At::Need(Need::Decision(id)), false) = (at, matches!(page.open, Some(super::At::Talk(_)))) && super::attached::has(nova, id) { <div>{|doc: &mut Document, at| super::attached::of_card(doc, at, nova, id)}</div> }
            if let Some((head, lines)) = card.checked.split_first() {
                <div class="need-checked" role="status">
                    <p class="need-would">if reads { {|doc: &mut Document, at| signs::reads(doc, at)} }<span>{&head.1}</span></p>
                    for (i, (good, says)) in lines.iter().enumerate(), key = i {
                        <p class="need-said" class:need-good={*good == Some(true)}><i:{if *good == Some(true) { Icon::Check12 } else { Icon::X12 }}/><span>{says}</span></p>
                    }
                </div>
            }
            if !card.came.is_empty() { <p class="need-came">{&card.came}</p> }
            if card.busy { <p class="need-small">"On its way"</p> }
            if let Some(id) = reply {
                <div class="need-reply">{|doc: &mut Document, at| editor(doc, at, nova, through, id)}</div>
            }
            if reply.is_none() && !card.busy && !late {
                <div class="need-acts" class:tall={card.tall}>
                    <div class="need-answers" class:tall={card.tall} class:long={long} class:need-bare={card.allows} on:keydown={|doc: &mut Document, ev: &mut Event| goes_through(doc, ev)}>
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
            }
            // Each question has a field of its own, so that no words go to the next one.
            for own in card.own.clone().filter(|_| reply.is_none() && !card.busy), key = own_of(&own.does) {
                <div class="need-own">{|doc: &mut Document, at| {
                    let does = own.does.clone();
                    let says = move |n: &mut Nova, text: &str| answers(n, |through, d| { through.press(d, &does); through.written(d, text) });
                    row::begun(doc, at, page, ("own-words", &own.words, own_of(&own.does)), says)
                }}</div>
            }
            if late {
                <div class="need-answers">
                    <button class="act large need-answer" data-does="leave" on:click={press(leave)}>"Close"<kbd>"Esc"</kbd></button>
                    <p class="need-small need-over" role="status">{ELSEWHERE}</p>
                </div>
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

/// By this name the words are kept that one began to say to a question.
pub fn own_of(does: &Press) -> String {
    format!("{does:?}")
}

const ELSEWHERE: &str = "This was answered or cleared elsewhere.";

/// Escape: what is being written goes, and nothing has changed.
pub fn leave(nova: &mut Nova) {
    change(nova, |page, _| page.through.shut());
    nova.later(beside::keeps_keys);
}

/// Of more answers than have a number the others are reached with the arrows, or by their first letters.
fn goes_through(doc: &mut Document, ev: &mut Event) {
    let all = doc.query_all_in(ev.current, ".need-answer").unwrap_or_default();
    let on = doc.closest(ev.target, ".need-answer").is_some();
    if on && all.len() > rove::NUMBERED && rove::spelled(doc, ev, &all).is_none() {
        rove::along(doc, ev, ev.current, ".need-answer", [&[Key::Left, Key::Up], &[Key::Right, Key::Down]]);
    }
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
            if n < rove::NUMBERED && !card.allows { <kbd>{(n + 1).to_string()}</kbd> }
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
                    if !all.is_empty() { <p class="need-read">{|doc: &mut Document, at| super::came::linked(doc, at, &all)}</p> }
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
/// `likely`: it was taken from its line as it is, and as long as nobody changes a letter of it Enter alone sends it.
/// When the letter was answered elsewhere meanwhile the words stay here, and nothing sends them any more.
fn editor(doc: &mut Document, at: NodeId, nova: &Nova, through: &Through, id: DecisionId) -> NodeId {
    let late = through.too_late(&nova.desk) == Some(id);
    let (begins, likely) = (&*through.words(&nova.desk, id), through.is_likely(id) && !late);
    let card = nova.desk.decision(id);
    let sends = card.map(sends).unwrap_or_default();
    let name = if card.is_some_and(|it| it.source == MAIL) || sends.starts_with("Answer") {
        "Your answer"
    } else {
        "Your words there"
    };
    let fresh = row::stands(doc, at, WORDS).is_none();
    let mut field = NodeId::default();
    let send = move |n: &mut Nova| pressed(n, &Press::Send(id));
    let as_it_is = likely.then(|| begins.to_owned());
    let node = ui!(retain doc, at =>
        <div class="need-editor">
            <textarea ref={&mut field} id={WORDS} rows="3" placeholder={name} aria-label={name}
                on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| change(n, |page, d| page.through.typed(d, id, &text)))}
                on:keydown={move |doc: &mut Document, ev: &mut Event| {
                    // The one that led here may still be held.
                    let same = || !crate::keys::is_held(doc) && as_it_is.as_ref().is_some_and(|it| doc.focused().is_some_and(|at| doc.input_value(at) == it));
                    match ev.key {
                        _ if super::fills(ev) => return,
                        Some(Key::Enter) if ev.mods.primary || !ev.mods.shift && same() => hand(doc, send),
                        Some(Key::Escape) => hand(doc, leave),
                        _ => return,
                    }
                    taken(ev);
                }}></textarea>
            <div class="need-answers">
                if !late { <button class="act large need-answer main" data-does="send" on:click={press(send)}>{sends}<kbd>{if likely { "Enter".into() } else { crate::keys::here("Ctrl Enter") }}</kbd></button> }
                <button class="act large need-answer" data-does="leave" on:click={press(leave)}>{if late { "Close" } else { "Not now" }}<kbd>"Esc"</kbd></button>
                if late { <p class="need-small need-over" role="status">{ELSEWHERE}</p> }
            </div>
        </div>
    );
    if fresh {
        doc.sync_input_value(field, FieldIdentity::Stable, begins);
    }
    node
}
