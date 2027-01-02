//! The first minute: what stands in the way of the first answer, and the one press that takes it out of the way. What that
//! is, `nova_desk` knows (`first.rs`).

use nova_desk::connected::{Gets, Row, asked};
use nova_desk::first::{
    Could, Wrong, did_not_install, did_not_sign_in, did_not_sign_out, is_kept, is_offline, went_wrong,
};
use nova_desk::known::{self, Use};
use nova_desk::steps::Step;
use nova_desk::works;
use nova_desk::{Over, Shape, Strip, View};
use nova_model::health::{Is, Part};
use nova_model::{AgentInfo, Ms, Pick, ThingId};
use stencil_ui::{Document, Event, Key, NodeId, Sheet, sheet, ui};

use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn, in_groups, item, press};
use crate::start::Icon;
use crate::{clock, control, devices, fresh, marks, pages, signs, talk, terminal};

pub mod change;
pub mod round;
#[cfg(test)]
pub mod round_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod walk_tests;

pub const SHEET: Sheet = sheet!("first.css");

/// So often, in seconds, it is looked whether the command that runs beside has done its work, and so long.
pub const AGAIN: f64 = 4.0;
const LONG: f64 = 15.0 * 60.0;

/// So long a question stands in the terminal before that is shown.
const ASKS: f64 = 3.0;

/// When it is looked again, and when no more.
#[derive(Default)]
struct Looks(Option<(f64, f64)>);

/// What one pressed, until somebody can answer.
#[derive(Default)]
struct Minute {
    brings: Option<Brings>,
    /// Not the one that is here: they have another plan.
    other: bool,
    /// They pressed the one that takes the plans of others, and it is here.
    chooses: bool,
    /// What stands in the box of these pages goes as soon as somebody can answer, and whether it is one of the ideas.
    sends: Vec<(ThingId, bool)>,
    /// The person left the first questions, and has them again on this page.
    opened: Option<ThingId>,
    /// The question while one comes, until it is answered.
    asks: Option<Next>,
    /// It was answered here, so what comes of it is said here.
    brought: bool,
    signs: Vec<Runs>,
    github: Option<GitHub>,
    /// What the note says that stands in the list of Connections as well.
    told: Option<String>,
}

/// Where the next question stands, and who comes meanwhile.
struct Next {
    page: ThingId,
    agent: String,
    name: String,
}

/// The program of GitHub comes and signs in, behind the list of Connections until it needs the person.
struct GitHub {
    terminal: ThingId,
    shown: bool,
    /// Since when its command is over, and since when it asks something.
    over: Option<f64>,
    asks: Option<f64>,
}

/// A terminal in which somebody signs in, or brings an agent here from Connections.
struct Runs {
    terminal: ThingId,
    command: String,
    /// This one comes, and its sign-in is next.
    brings: Option<String>,
    /// Since when that is over and it is not here.
    over: Option<f64>,
    /// This session goes on once somebody is signed in there.
    then: Option<ThingId>,
    /// It is over, and its agent is asked in a talk who is in.
    asked: bool,
}

struct Brings {
    agent: String,
    /// Where it was pressed, and where the command runs.
    page: ThingId,
    terminal: ThingId,
    since: Ms,
    /// It is on this computer, and its sign-in runs.
    signs: bool,
    /// When its command was over.
    over: Option<f64>,
    /// It was, and nothing came of it: why. That stays until the next press, also when the shell writes its prompt anew.
    failed: Option<String>,
    /// Since when it waits for an answer in its terminal.
    asks: Option<f64>,
    details: bool,
    /// What it is to use, as far as one said it while it comes.
    uses: Option<&'static Use>,
    /// Its sign-in is not to wait for the answer to the question that stands there.
    wants: bool,
}

pub fn changed(news: &News) -> bool {
    news.own::<Minute>() || news.own::<round::Round>() || news.own::<crate::pages::crossing::Crossing>()
}

/// From now on it is looked again and again whether what was begun has come about.
pub fn looks(nova: &mut Nova) {
    nova.my::<Looks>().0 = Some((nova.clock + AGAIN, nova.clock + LONG));
}

/// The vendor's own command, in a terminal beside this talk, or in a tab of its own. From then on it is looked at again
/// until somebody can answer.
pub fn go(nova: &mut Nova, command: &str) {
    goes(nova, command, None);
}

/// The same for the installer of this agent.
pub fn goes(nova: &mut Nova, command: &str, brings: Option<String>) {
    goes_with(nova, command, brings, None);
}

/// `then`: the session for whose sake it is.
fn goes_with(nova: &mut Nova, command: &str, brings: Option<String>, then: Option<ThingId>) {
    // Two sign-ins would wait for the same browser.
    if change::goes_already(nova, command, then) {
        return;
    }
    looks(nova);
    if let Some(name) = &brings {
        control::set_failed(nova, name, None);
    }
    let it = goes_already(nova, command).unwrap_or_else(|| terminal::beside(nova, command.to_owned(), None));
    nova.my::<Minute>().signs.push(Runs {
        terminal: it,
        command: command.into(),
        brings,
        over: None,
        then,
        asked: false,
    });
}

/// Pressed twice it is one: its terminal is shown, and where that is over it runs there once more.
fn goes_already(nova: &mut Nova, command: &str) -> Option<ThingId> {
    let is = |it: &Runs| {
        let open = nova.desk.thing(it.terminal).is_some_and(|it| !it.settled) && terminal::runs(nova, it.terminal);
        it.command == command && open && !terminal::is_theirs(nova, it.terminal)
    };
    let it = nova.see::<Minute>().signs.iter().find(|it| is(it))?.terminal;
    nova.my::<Minute>().signs.retain(|runs| runs.terminal != it);
    if terminal::rests(nova, it) {
        terminal::then(nova, it, command.to_owned());
    }
    nova.act(|d| d.go(nova_desk::View::Thing(it)));
    nova.focus_box();
    Some(it)
}

/// A sign-in for the sake of this session, whose account has no plan. With what it brings the session goes on.
pub fn goes_for(nova: &mut Nova, command: &str, thing: ThingId) {
    goes_with(nova, command, None, Some(thing));
}

/// Its program and its sign-in in one go. One stays in Connections as long as there is nothing to do in the terminal.
pub fn github(nova: &mut Nova, command: &str) {
    const NAME: &str = "GitHub";
    looks(nova);
    let before = nova.my::<Minute>().github.take().map(|it| it.terminal);
    if let Some(id) = before.filter(|id| terminal::rests(nova, *id) && !terminal::is_theirs(nova, *id)) {
        nova.my::<Minute>().signs.retain(|it| it.terminal != id);
        nova.act(|d| d.under_all(|d| d.settle(id, true)));
    }
    let shown = command == known::GITHUB_SIGNS_IN || !control::connected::in_front(nova);
    // Whoever went somewhere else meanwhile stays there, and the line leads to it.
    let alone = round::is_alone(nova);
    let shown = shown && !alone;
    let terminal = if shown {
        terminal::beside(nova, command.into(), Some(NAME))
    } else {
        round::behind(nova, command.into(), NAME)
    };
    let mine = nova.my::<Minute>();
    mine.signs.push(Runs { terminal, command: command.into(), brings: None, over: None, then: None, asked: false });
    mine.github = Some(GitHub { terminal, shown, over: None, asks: None });
    gets(nova, Gets::Runs);
}

fn gets(nova: &mut Nova, it: Gets) {
    if control::gets(nova) != it {
        control::set_gets(nova, it);
    }
}

/// Its terminal runs and nobody has seen it.
fn github_is_behind(nova: &Nova) -> bool {
    nova.see::<Minute>().github.as_ref().is_some_and(|it| !it.shown)
}

pub fn shows_github(nova: &mut Nova) {
    let Some(it) = &mut nova.my::<Minute>().github else { return };
    it.shown = true;
    let view = nova_desk::View::Thing(it.terminal);
    nova.act(|d| d.go(view));
    nova.focus_box();
}

/// Nobody waits for it any more.
fn github_stops(nova: &mut Nova) {
    let Some(it) = nova.my::<Minute>().github.take() else { return };
    nova.my::<Minute>().signs.retain(|runs| runs.terminal != it.terminal);
    change::shuts(nova, it.terminal);
    gets(nova, Gets::No);
}

/// Before each picture, while that runs.
fn github_goes_on(nova: &mut Nova) {
    let Some(it) = &nova.see::<Minute>().github else { return };
    let (id, clock) = (it.terminal, nova.clock);
    let is = asked(&nova.desk, Row::GitHub).map(|(_, it)| it.is);
    let over = terminal::rests(nova, id).then(|| it.over.unwrap_or(clock));
    let asks = terminal::asks(nova, id).then(|| it.asks.unwrap_or(clock));
    let needs = is == Some(Is::SignedOut) || asks.is_some_and(|at| clock >= at + ASKS);
    let shows = needs && !it.shown && over.is_none() && clock >= round::rests_at(nova) && !round::is_alone(nova);
    let closed = nova.desk.thing(id).is_some_and(|it| it.settled);
    let said = terminal::said(nova, id);
    // It was looked at again since, and it is as it was.
    let ended = over.is_some_and(|at| clock >= at + 2.0 * AGAIN || is_offline(&said));
    if closed || ended || is == Some(Is::Good) {
        nova.my::<Minute>().github = None;
        let failed = ended && is == Some(Is::Missing);
        if is == Some(Is::Good) {
            control::is_in(nova, &works::Want::GitHub);
        }
        let why = did_not_install("GitHub", &said);
        if failed && !control::connected::in_front(nova) {
            tells(nova, id, None, format!("Couldn't install GitHub. {why}"));
        }
        return gets(nova, if failed { Gets::Failed(why) } else { Gets::No });
    }
    if (it.over, it.asks) != (over, asks)
        && let Some(it) = nova.my::<Minute>().github.as_mut()
    {
        (it.over, it.asks) = (over, asks);
    }
    if shows {
        shows_github(nova);
        if round::github_itself(nova) {
            nova.no_keys();
        }
    }
}

/// The person typed in this terminal, so what was to run there runs in another one.
pub fn moves(nova: &mut Nova, from: ThingId, to: ThingId) {
    change::moves(nova, from, to);
    round::moves(nova, from, to);
    let it = nova.my::<Minute>();
    let all = it.signs.iter_mut().map(|it| &mut it.terminal);
    let all =
        all.chain(it.brings.as_mut().map(|it| &mut it.terminal)).chain(it.github.as_mut().map(|it| &mut it.terminal));
    all.filter(|it| **it == from).for_each(|it| *it = to);
}

/// Something that was begun with a press did not come about. Who looks at it sees that, and who is elsewhere hears it.
fn tells(nova: &mut Nova, terminal: ThingId, page: Option<ThingId>, words: String) {
    if page.is_none() {
        if control::connected::in_front(nova) {
            return;
        }
        nova.my::<Minute>().told = Some(words.clone());
    }
    let sees = |it: &nova_desk::View| it.thing().is_some_and(|it| it == terminal || Some(it) == page);
    let over = nova.desk.over() != nova_desk::Over::Nothing;
    if !over && nova.desk.tab().is_some_and(|tab| tab.views().iter().any(sees)) {
        return;
    }
    nova.tell_with(words, "Show", move |nova| {
        nova.act(|d| d.go(nova_desk::View::Thing(terminal)));
        nova.focus_box();
    });
}

/// Whoever opened Connections reads it there, and the note would say it twice.
fn read_there(nova: &mut Nova) {
    if nova.see::<Minute>().told.is_none() || !control::connected::in_front(nova) {
        return;
    }
    let told = nova.my::<Minute>().told.take();
    if nova.note() == told.as_deref() {
        nova.untell();
    }
}

/// An agent that was to come from the list of Connections and did not, once its installer is over and it was looked again.
fn not_installed(nova: &mut Nova) {
    let clock = nova.clock;
    let here = nova_desk::connected::here(&nova.desk);
    let Some(agents) = here.and_then(|at| nova.desk.agents_at(at)) else { return };
    let missing = |name: &str| agents.iter().find(|it| it.name == name).is_none_or(|it| it.is() == Is::Missing);
    let over = |it: &Runs| {
        let closed = nova.desk.thing(it.terminal).is_none_or(|it| it.settled);
        let waits = it.brings.as_deref().is_some_and(missing) && !closed;
        (waits && terminal::rests(nova, it.terminal)).then(|| it.over.unwrap_or(clock))
    };
    let all: Vec<_> = nova.see::<Minute>().signs.iter().map(|it| (over(it), it.over)).collect();
    let Some(at) = all.iter().position(|(now, was)| now != was || now.is_some_and(|at| clock >= at + 2.0 * AGAIN))
    else {
        return;
    };
    let (now, was) = all[at];
    let it = &nova.see::<Minute>().signs[at];
    let (terminal, name) = (it.terminal, it.brings.clone().unwrap_or_default());
    let said = terminal::said(nova, terminal);
    if !now.is_some_and(|at| clock >= at + 2.0 * AGAIN || is_offline(&said)) {
        nova.my::<Minute>().signs[at].over = now;
        if was.is_none() {
            looks(nova);
            is_over(nova);
        }
        return;
    }
    nova.my::<Minute>().signs.remove(at);
    let label = known::known(&name).map_or(&*name, |it| it.label).to_owned();
    let why = did_not_install(&label, &said);
    control::set_failed(nova, &name, Some(why.clone()));
    tells(nova, terminal, None, format!("Couldn't install {label}. {why}"));
}

/// Whether what this command does to one of several accounts has come about. Nothing: it is about none of them.
fn of_account(it: &AgentInfo, command: &str) -> Option<bool> {
    let account = it.accounts.as_ref()?.all.iter().find(|it| it.sign_in == command || it.sign_out == command)?;
    let signing_in = account.sign_in == command;
    Some(account.signed_in == Some(signing_in))
}

/// This command signs out of the only account there.
fn leaves(it: &AgentInfo, command: &str) -> bool {
    it.accounts.is_none() && known::signs_out(it).is_some_and(|it| it == command)
}

/// Somebody signs in to one account or out of it while another one can answer, so nothing else would look again.
fn signing(nova: &Nova) -> bool {
    let agents = nova_desk::connected::here(&nova.desk).and_then(|at| nova.desk.agents_at(at)).unwrap_or_default();
    let waits = |of: &AgentInfo, command: &str| {
        of_account(of, command) == Some(false)
            || of.sign_in == command && of.signed_in == Some(false)
            || known::is_so(of, command) == Some(false)
            || leaves(of, command) && of.signed_in != Some(false) && known::says_nobody(&of.name)
    };
    let open = |it: ThingId| nova.desk.thing(it).is_some_and(|it| !it.settled);
    nova.see::<Minute>()
        .signs
        .iter()
        .any(|it| open(it.terminal) && (it.brings.is_some() || agents.iter().any(|of| waits(of, &it.command))))
}

/// What was begun in Connections goes on by itself as the first minute does: an agent that came here is signed in to. Of
/// one that takes the plans of others the person says there which one.
fn installed(nova: &mut Nova) {
    let here = |nova: &Nova, it: &Runs| -> Option<(String, String)> {
        let name = it.brings.as_ref()?;
        let agents = nova.desk.agents_at(nova_desk::connected::here(&nova.desk)?)?;
        let agent = agents.iter().find(|it| it.name == *name && it.is() == Is::SignedOut)?;
        (!terminal::is_theirs(nova, it.terminal)).then(|| (agent.name.clone(), known::signs_in(agent)))
    };
    let all = &nova.see::<Minute>().signs;
    let Some((at, (agent, command))) = all.iter().enumerate().find_map(|(i, it)| Some((i, here(nova, it)?))) else {
        return;
    };
    let it = &all[at];
    let terminal = it.terminal;
    // What is typed before that would answer the questions of its installer.
    if !terminal::rests(nova, terminal) {
        return;
    }
    if known::takes_others(&agent) {
        let in_front = nova.here() == Some(terminal);
        nova.my::<Minute>().signs.remove(at);
        nova.act(|d| d.under_all(|d| d.settle(terminal, true)));
        if in_front {
            return control::connected::asks_what(nova, &agent);
        }
        let words = format!("{} needs an account or model", known::known(&agent).map_or(&*agent, |it| it.label));
        return nova.tell_with(words, "Choose", move |n| control::connected::asks_what(n, &agent));
    }
    let it = &mut nova.my::<Minute>().signs[at];
    (it.brings, it.command) = (None, command.clone());
    looks(nova);
    terminal::then(nova, terminal, command);
}

/// What a talk said that was opened when this sign-out was over.
#[derive(Clone, Copy, PartialEq)]
enum Heard {
    Waits,
    In,
    Out,
    /// It said nothing about that.
    Nothing,
}

/// Of some only a talk says who is in, and a command that says nothing proves nothing.
fn heard(nova: &Nova, at: usize, it: &Runs, of: &AgentInfo) -> Heard {
    let part = Part::Agent(of.name.clone());
    if !it.asked || nova.desk.checking(at, &part) {
        return Heard::Waits;
    }
    match nova.desk.health(at, &part).map(|(_, it)| it.is) {
        Some(Is::SignedOut) => Heard::Out,
        // It answers. Whether somebody is in stands in the list, which is asked after that.
        Some(Is::Good) if nova.desk.asks_agents(at) => Heard::Waits,
        Some(Is::Good) if of.signed_in == Some(true) => Heard::In,
        _ => Heard::Nothing,
    }
}

/// A sign-out that did not work. Its terminal stays, with what it said, and the row says how it is.
fn not_signed_out(nova: &mut Nova) {
    let Some(at) = nova_desk::connected::here(&nova.desk) else { return };
    let ended = |it: &Runs| {
        let of = nova.desk.agents_at(at)?.iter().find(|of| leaves(of, &it.command))?;
        let gone = nova.desk.thing(it.terminal).is_none_or(|it| it.settled) || !terminal::runs(nova, it.terminal);
        if !gone && !terminal::rests(nova, it.terminal) {
            return None;
        }
        let said = terminal::said(nova, it.terminal);
        let is = if known::says_nobody(&of.name) { None } else { Some(heard(nova, at, it, of)) };
        let wrong = match is {
            None => of.signed_in == Some(true) && went_wrong(&said),
            Some(is) => is == Heard::In || went_wrong(&said),
        };
        let why = match is {
            _ if wrong || is_kept(&said) => Some(did_not_sign_out(&of.label, &said)),
            Some(Heard::Nothing) => Some(format!("Couldn't confirm that {} signed out", of.label)),
            Some(Heard::Waits) if !it.asked => None,
            Some(Heard::Out) if gone => None,
            _ => return None,
        };
        Some((it.terminal, gone, of.name.clone(), it.asked, why))
    };
    let Some((terminal, gone, agent, asked, why)) = nova.see::<Minute>().signs.iter().find_map(ended) else { return };
    let part = Part::Agent(agent.clone());
    if why.is_none() && !asked {
        // What was heard before says nothing about this.
        nova.act(|d| {
            d.has_gone(at, &agent);
            d.check(at, part.clone());
        });
        let asked = nova.desk.checking(at, &part);
        nova.my::<Minute>().signs.iter_mut().filter(|it| it.terminal == terminal).for_each(|it| it.asked = asked);
        return;
    }
    nova.my::<Minute>().signs.retain(|it| it.terminal != terminal);
    let Some(why) = why else { return };
    if !asked {
        nova.act(|d| d.check(at, part));
    }
    if gone {
        return nova.tell(why);
    }
    nova.tell_with(why, "Show", move |nova| {
        nova.act(|d| d.go(nova_desk::View::Thing(terminal)));
        nova.focus_box();
    });
}

/// One goes away once its agent is signed in, but not where somebody has gone on typing.
fn signed(nova: &mut Nova) {
    let here = nova_desk::connected::here(&nova.desk);
    let Some((it, goes, list)) = nova.see::<Minute>().signs.iter().find_map(|runs| {
        let Runs { terminal: id, command, brings, then, .. } = runs;
        let at = here?;
        let agents = nova.desk.agents_at(at)?;
        let done = agents.iter().any(|it| {
            let its = it.sign_in == *command || brings.as_ref() == Some(&it.name);
            let out = match known::says_nobody(&it.name) {
                true => it.signed_in == Some(false),
                false => heard(nova, at, runs, it) == Heard::Out,
            };
            its && it.signed_in == Some(true)
                || of_account(it, command) == Some(true)
                || known::is_so(it, command) == Some(true)
                || leaves(it, command) && out
        }) || known::is_github(command)
            && asked(&nova.desk, Row::GitHub).is_some_and(|(_, it)| it.is == Is::Good);
        let closed = nova.desk.thing(*id).is_none_or(|it| it.settled);
        let goes = then.filter(|_| !closed).map(|thing| (thing, command.clone()));
        let list = agents.iter().find(|it| known::takes_others(&it.name) && it.sign_in == *command);
        let list = list.map(|it| it.name.clone());
        (done && terminal::rests(nova, *id) && !terminal::is_theirs(nova, *id)).then_some((*id, goes, list))
    }) else {
        return;
    };
    nova.my::<Minute>().signs.retain(|runs| runs.terminal != it);
    let active = nova.here() == Some(it);
    nova.act(|d| d.under_all(|d| d.settle(it, true)));
    // What somebody chose in its own list, only the agent itself can tell.
    if let Some((agent, at)) = list.zip(here) {
        nova.act(|d| d.check(at, Part::Agent(agent)));
    }
    if let Some((thing, command)) = goes {
        control::accounts::goes_on(nova, thing, &command);
    }
    if active {
        nova.focus_box();
    }
}

/// It is asked for its models once more.
fn asks_again(nova: &mut Nova, page: ThingId, agent: String) {
    let at = nova.desk.host_for(page);
    nova.act(|d| d.check(at, Part::Agent(agent)));
}

/// The one press: the agent comes to this computer, then its sign-in begins by itself, and when it can answer the terminal
/// goes and the box has the keyboard.
fn bring(nova: &mut Nova, page: ThingId, it: Could) {
    if it.only_retry() {
        return asks_again(nova, page, it.agent);
    }
    if it.here && it.asks_what() {
        nova.my::<Minute>().chooses = true;
        return;
    }
    looks(nova);
    nova.act(nova_desk::Desk::wants_agent);
    if !it.here && nova.desk.is_new() {
        // Which browsers are here is known a moment later when nobody has looked yet.
        pages::set_up::finds(nova);
        nova.my::<Minute>().asks = Some(Next { page, agent: it.agent.clone(), name: it.name.clone() });
    }
    // It may have been taken out of Nova before.
    if let Some(here) = nova_desk::connected::here(&nova.desk).filter(|_| !it.here) {
        nova.act(|d| {
            d.take_in(&it.agent);
            d.choose_program(here, &it.agent, None);
        });
    }
    let before = nova.see::<Minute>().brings.as_ref().filter(|was| was.agent == it.agent);
    let before = before.filter(|was| was.failed.is_some() || terminal::rests(nova, was.terminal));
    let terminal = match before.map(|was| was.terminal).filter(|id| terminal::runs(nova, *id)) {
        Some(id) => {
            terminal::then(nova, id, it.command);
            id
        }
        None => terminal::beside(nova, it.command, Some(&it.name)),
    };
    let (since, shows) = (crate::nova::now(), it.talks && question(nova).is_none());
    let brings = Brings {
        agent: it.agent,
        page,
        terminal,
        since,
        signs: it.here,
        details: shows,
        over: None,
        failed: None,
        asks: None,
        uses: it.uses,
        wants: false,
    };
    let was = nova.my::<Minute>();
    (was.brings, was.other, was.chooses, was.opened) = (Some(brings), false, false, None);
    if pair(nova, page, terminal) && !shows {
        nova.act(|d| d.go(nova_desk::View::New(page)));
    }
}

fn pair(nova: &Nova, page: ThingId, terminal: ThingId) -> bool {
    nova.desk.tab().is_some_and(|tab| {
        let views = tab.views();
        views.len() == 2
            && views.contains(&nova_desk::View::New(page))
            && views.contains(&nova_desk::View::Thing(terminal))
    })
}

/// Keep the terminal sized and running even when the person only sees the progress line.
pub fn folded(nova: &Nova) -> Option<(ThingId, ThingId)> {
    let it = nova.see::<Minute>().brings.as_ref()?;
    (!it.details && pair(nova, it.page, it.terminal) && nova.desk.front() == nova_desk::View::New(it.page))
        .then_some((it.page, it.terminal))
}

fn details(nova: &mut Nova) {
    let Some(it) = &mut nova.my::<Minute>().brings else { return };
    it.details = !it.details;
    let view = if it.details { nova_desk::View::Thing(it.terminal) } else { nova_desk::View::New(it.page) };
    nova.act(|d| d.go(view));
    nova.focus_box();
}

/// Whether this browser question stands somewhere. Whoever writes there meanwhile, or has something that is to go, is not
/// asked over that.
fn question(nova: &Nova) -> Option<&Next> {
    let mine = nova.see::<Minute>();
    let rests = |it: &&Next| {
        nova.desk.paper(it.page).text.trim().is_empty() && !mine.sends.iter().any(|(page, _)| *page == it.page)
    };
    mine.asks.as_ref().filter(rests).filter(|_| control::cards::steps(nova).is_open(Step::Bookmarks))
}

/// What waited for the answer goes on by itself.
fn answered(nova: &mut Nova) {
    if nova.my::<Minute>().asks.take().is_none() {
        return;
    }
    let brings = nova.see::<Minute>().brings.as_ref().filter(|it| !it.details && it.failed.is_none());
    if brings.and_then(|it| nova.desk.brings(it.page, &it.agent)).is_some_and(|it| it.talks) {
        details(nova);
    }
}

/// `only`: from this browser alone.
fn bookmarks(nova: &mut Nova, only: Option<&'static str>) {
    nova.my::<Minute>().brought = true;
    match only {
        Some(name) => pages::set_up::takes(nova, name),
        None => pages::set_up::takes_all(nova),
    }
    answered(nova);
}

/// Under the question: its sign-in now, or once more what went wrong.
fn at_once(nova: &mut Nova) {
    let Some(it) = &nova.see::<Minute>().brings else { return };
    let (page, agent, uses, failed) = (it.page, it.agent.clone(), it.uses, it.failed.is_some());
    let next = nova.desk.brings(page, &agent);
    if !failed && !next.as_ref().is_some_and(Could::only_retry) {
        nova.my::<Minute>().brings.as_mut().into_iter().for_each(|it| it.wants = true);
        return;
    }
    if let Some(next) = next {
        bring(nova, page, if let Some(uses) = uses { next.with(uses) } else { next });
    }
}

/// The person has left the first questions, and not come back to them here.
fn left(nova: &Nova, thing: ThingId) -> bool {
    nova.desk.left_start() && nova.see::<Minute>().opened != Some(thing)
}

/// Escape: the box is there, and what is open stands in the settings.
fn goes_away(nova: &mut Nova) {
    nova.act(nova_desk::Desk::leaves_start);
    let mine = nova.my::<Minute>();
    (mine.asks, mine.opened, mine.other, mine.chooses) = (None, None, false, false);
    nova.focus_box();
}

/// Who is on its way to this computer, and whether that came to nothing.
pub fn comes(nova: &Nova) -> Option<(&str, bool)> {
    nova.see::<Minute>().brings.as_ref().map(|it| (&*it.agent, it.failed.is_some()))
}

/// Somebody broke off the sign-in to this one, or it came to nothing.
pub fn did_not(nova: &Nova) -> Option<&str> {
    nova.see::<Minute>().brings.as_ref().filter(|it| it.signs && it.failed.is_some()).map(|it| &*it.agent)
}

/// To the page where one sees how it goes on.
pub fn goes_there(nova: &mut Nova) {
    let Some(page) = nova.see::<Minute>().brings.as_ref().map(|it| it.page) else { return };
    nova.shut();
    nova.act_then_type(|d| d.go(nova_desk::View::New(page)));
}

/// An empty page in front, out of the settings. One with something in its box stays as it is.
pub fn page(nova: &mut Nova) -> ThingId {
    if nova.desk.over() == Over::Settings {
        nova.shut();
    }
    let empty = |it: ThingId| {
        let paper = nova.desk.paper(it);
        let bare = paper.text.trim().is_empty() && paper.files.is_empty() && nova.desk.gives(it).next().is_none();
        bare && !pages::begins(nova, it)
    };
    match nova.desk.front() {
        View::New(it) if empty(it) => {
            // One press does something else there now, so the question is over.
            if nova.see::<Minute>().asks.as_ref().is_some_and(|asks| asks.page == it) {
                answered(nova);
            }
            it
        }
        _ => nova.act(|d| d.new_tab(Strip::Agent)),
    }
}

/// The same press from the page "Set up", always for this computer. What happens then is seen where the first question stands.
pub fn begins(nova: &mut Nova, it: Could) {
    let page = page(nova);
    nova.act(|d| d.stays_here(page));
    // Nobody knows whether somebody is in there. So nothing says that it is over but the terminal itself, and that stays.
    if it.here && !it.asks_what() && nova.desk.brings(page, &it.agent).is_none() {
        return go(nova, &it.command);
    }
    bring(nova, page, it);
}

/// They have another plan. What runs is not stopped in the middle, it only leaves the tab.
fn another(nova: &mut Nova) {
    let was = nova.my::<Minute>();
    match &mut was.brings {
        // It comes all the same, and is asked for another one of those that it takes.
        Some(it) if it.uses.is_some() && !it.signs && it.failed.is_none() => return it.uses = None,
        it => was.chooses = it.as_ref().is_some_and(|it| it.uses.is_some() && it.signs),
    }
    was.other = !was.chooses;
    if let Some(it) = was.brings.take() {
        nova.act(|d| d.settle(it.terminal, true));
    }
}

/// One says what it is to use, perhaps before it is here.
fn chooses(nova: &mut Nova, page: ThingId, next: Could, it: &'static Use) {
    match &mut nova.my::<Minute>().brings {
        Some(was) if was.agent == next.agent && !was.signs => was.uses = Some(it),
        _ => bring(nova, page, next.with(it)),
    }
}

/// The same in a menu, where one sees whether it has something already: in Connections, on the page of usage, and over the
/// box of a session.
pub fn offers(nova: &mut Nova, agent: &str, under: Under) {
    let agents = nova_desk::connected::here(&nova.desk).and_then(|at| nova.desk.agents_at(at)).unwrap_or_default();
    let Some(of) = agents.iter().find(|it| it.name == agent) else { return };
    let asks = known::signs_in(of);
    let line = |it: &'static Use| {
        let command = it.signs_in(&asks);
        let says = if known::has_signed_in(of, it.id) { "Signed in" } else { it.pays };
        let line = item(marks::service(it.id), it.name(), move |n| {
            n.shut_over();
            go(n, &command);
            // The first page has it beside the sign-in.
            if !it.says.is_empty() {
                n.tell(it.says);
            }
        });
        Some(if says.is_empty() { line } else { line.detail(says) })
    };
    let command = known::ELSE.signs_in(&asks);
    let more = item(Icon::List, "Other", move |n| {
        n.shut_over();
        go(n, &command);
    });
    let own = item(Icon::Plug, "Use its own app", |n| {
        n.shut_over();
        control::connected::all_agents(n);
    });
    nova.menu(under, "Plan or model", in_groups([known::USES.iter().map(line).collect(), vec![Some(more), Some(own)]]));
}

/// Under the box, before the first session: this one can answer. One can have another plan too, in OMP or in the program of
/// its maker.
pub fn adds(doc: &mut Document, at: NodeId, agent: String) -> NodeId {
    const ADDS: &str = "adds-plan";
    let menu = known::takes_others(&agent);
    ui!(retain doc, at =>
        <div class="bring-first">
            <button id={ADDS} class="act bare need-quiet" aria-haspopup={menu.then_some("menu")} on:click={press(move |n| match menu {
                true => offers(n, &agent, Under::Node(ADDS.into())),
                false => control::connected::all_agents(n),
            })}><i:plus/>"Add plan"</button>
        </div>
    )
}

/// The one that came is here, and nobody has said yet what it is to use.
fn asks_what(nova: &Nova) -> bool {
    let it = nova.see::<Minute>().brings.as_ref().filter(|it| !it.signs && it.uses.is_none());
    it.and_then(|it| nova.desk.brings(it.page, &it.agent)).is_some_and(|next| next.here && next.asks_what())
}

/// Before each picture, while one is brought.
fn goes_on(nova: &mut Nova) {
    let Some(it) = &nova.see::<Minute>().brings else { return };
    let (page, terminal, clock) = (it.page, it.terminal, nova.clock);
    if nova.desk.agents(page).is_none() {
        return;
    }
    let (agent, open) = (it.agent.clone(), question(nova).is_some());
    let Some(next) = nova.desk.brings(page, &agent) else {
        // It can answer. The terminal has done its work, unless somebody has gone on typing there.
        nova.my::<Minute>().brings = None;
        // Its installer can be done before one has read that.
        if !known::learns(&agent).is_empty() {
            nova.tell(known::learns(&agent));
        }
        if known::signs_in_itself(&agent) && !terminal::rests(nova, terminal) {
            // It has more to ask, and nobody waits for that. It goes when it is done.
            let command = known::known(&agent).map(known::Known::installs).unwrap_or_default();
            nova.my::<Minute>().signs.push(Runs {
                terminal,
                command,
                brings: Some(agent),
                over: None,
                then: None,
                asked: false,
            });
        } else if !terminal::is_theirs(nova, terminal) {
            nova.act(|d| {
                d.settle(terminal, true);
                d.delete(terminal);
            });
        }
        if terminal::is_theirs(nova, terminal) {
            return;
        }
        if nova.desk.tab().is_some_and(|t| t.panes().iter().any(|p| p.view.thing() == Some(page))) {
            nova.focus_box();
        }
        return;
    };
    let next = if let Some(uses) = it.uses { next.with(uses) } else { next };
    let gone = left(nova, page);
    if asks_what(nova) && !gone {
        return;
    }
    let over =
        if it.failed.is_some() { it.over } else { terminal::rests(nova, terminal).then(|| it.over.unwrap_or(clock)) };
    if next.here && !it.signs && over.is_some() && gone {
        // After Escape nothing opens by itself. What is next stands over the box.
        nova.my::<Minute>().brings = None;
        return nova.act(|d| d.under_all(|d| d.settle(terminal, true)));
    }
    if next.retry && !(next.both() && (it.signs || it.wants)) {
        // Keep any waiting words and the installer until the retry succeeds.
        if it.over != over
            && let Some(it) = &mut nova.my::<Minute>().brings
        {
            it.over = over;
        }
        return;
    }
    // What is typed before that would answer the questions of its installer.
    if next.here && !it.signs && over.is_some() {
        if open && !it.wants {
            return;
        }
        let brings = nova.my::<Minute>().brings.as_mut();
        brings
            .into_iter()
            .for_each(|it| (it.signs, it.over, it.failed, it.details) = (true, None, None, it.details || next.talks));
        looks(nova);
        return terminal::then(nova, terminal, next.command);
    }
    let just = over.is_some() && it.over.is_none();
    // It was looked at again since, and it is as it was. Without a net there is nothing to wait for.
    let failed = it.failed.clone().or_else(|| {
        let said = terminal::said(nova, terminal);
        let over = over.is_some_and(|at| clock >= at + 2.0 * AGAIN || is_offline(&said));
        over.then(|| if it.signs { did_not_sign_in(&said) } else { did_not_install(&next.name, &said) })
    });
    let news = failed.as_ref().filter(|_| it.failed.is_none());
    let news =
        news.map(|why| format!("Couldn't {1} {0}. {why}", next.name, if it.signs { "sign in to" } else { "install" }));
    let asks = terminal::asks(nova, terminal).then(|| it.asks.unwrap_or(clock));
    // What brings it goes on only when somebody has answered. In a sign-in the browser is the usual way.
    let shows = !it.signs && !it.details && !open && asks.is_some_and(|at| clock >= at + ASKS);
    if (it.over, &it.failed, it.asks) != (over, &failed, asks) || shows {
        if let Some(it) = &mut nova.my::<Minute>().brings {
            (it.over, it.failed, it.asks) = (over, failed, asks);
        }
        if shows {
            details(nova);
        }
        if just {
            is_over(nova);
        }
    }
    if let Some(words) = news {
        tells(nova, terminal, Some(page), words);
    }
}

/// What one writes while the agent is on its way is sent once it is there. True: it waits for that.
pub fn holds(nova: &mut Nova, page: ThingId) -> bool {
    let new = nova.desk.thing(page).is_none() && !pages::begins(nova, page);
    let nobody = new && nova.desk.could(page).is_some();
    if nobody {
        waits(nova, page, false);
    }
    nobody
}

/// The same for an idea. It also waits for one that the person chose and that cannot answer now, whoever else could.
pub fn holds_idea(nova: &mut Nova, page: ThingId) -> bool {
    let d = &nova.desk;
    let is_held = d.could(page).is_some() || d.wrong(page).is_some() || d.looks_for_agents(page);
    if is_held {
        waits(nova, page, true);
    }
    is_held
}

fn waits(nova: &mut Nova, page: ThingId, idea: bool) {
    let mine = nova.my::<Minute>();
    mine.sends.retain(|it| it.0 != page);
    mine.sends.push((page, idea));
    // Whoever left the first question is asked again when something is to go and nobody is on the way.
    if mine.brings.is_none() {
        mine.opened = Some(page);
    }
}

/// Each goes from the page in which it was pressed. One whose words were taken away or whose tab was closed waits no more.
fn sends(nova: &mut Nova) {
    for (page, idea) in nova.see::<Minute>().sends.clone() {
        let d = &nova.desk;
        let gone =
            d.thing(page).is_some() || d.paper(page).text.trim().is_empty() || !d.in_tabs().contains(&View::New(page));
        let can = d.agents(page).is_some() && !d.nobody(page) && !d.looks_for_agents(page) && d.wrong(page).is_none();
        if !gone && !can {
            continue;
        }
        nova.my::<Minute>().sends.retain(|it| it.0 != page);
        if !gone {
            if idea {
                fresh::ideas::asks_an_agent(nova, page);
            }
            talk::send(nova, page, None);
        }
    }
}

/// For whom the words in this box wait.
pub fn waits_for(nova: &Nova, page: ThingId) -> Option<String> {
    nova.see::<Minute>().sends.iter().find(|it| it.0 == page)?;
    let comes = minute(nova, page).and_then(|it| Some(it.next()?.name.clone()));
    let name = comes.or_else(|| Some(nova.desk.wrong(page)?.next?.name))?;
    Some(format!("Sends when {name} is ready"))
}

/// Somebody in the tab in front has no agent that can answer.
fn stuck(nova: &Nova) -> bool {
    let all = nova.desk.tab().into_iter().flat_map(|t| t.panes()).filter(|p| terminal::of(nova, p.view).is_none());
    let mut all = all.filter_map(|p| p.view.thing());
    all.any(|thing| nova.desk.nobody(thing) || nova.desk.wrong(thing).is_some())
}

/// The window is in front again, perhaps from a sign-in in the browser or in a terminal.
pub fn back(nova: &mut Nova) {
    asks(nova, nova_desk::Desk::check);
}

/// What was begun is over. An answer that is still to come was asked for before that.
fn is_over(nova: &mut Nova) {
    asks(nova, nova_desk::Desk::check_now);
}

fn asks(nova: &mut Nova, how: fn(&mut nova_desk::Desk, usize, Part)) {
    if let Some(all) = begun(nova) {
        let Some(at) = nova_desk::connected::here(&nova.desk) else { return };
        nova.act(|d| all.into_iter().for_each(|it| how(d, at, Part::Agent(it))));
    } else if stuck(nova) || signing(nova) {
        nova.act(nova_desk::Desk::look_again);
    }
}

/// Those that come or are signed in to right now: only they can have changed, so nobody asks the others every few seconds.
/// Nothing: there is none, or it is about an account that only the list of all tells of.
fn begun(nova: &Nova) -> Option<Vec<String>> {
    let minute = nova.see::<Minute>();
    let agents = nova.desk.agents_at(nova_desk::connected::here(&nova.desk)?)?;
    let open = |it: &&Runs| nova.desk.thing(it.terminal).is_some_and(|it| !it.settled);
    let of = |it: &Runs| {
        let is = |of: &&AgentInfo| {
            [&of.sign_in, &of.renew].contains(&&it.command)
                || known::is_so(of, &it.command).is_some()
                || leaves(of, &it.command) && known::says_nobody(&of.name)
        };
        let own = || agents.iter().find(is).map(|of| of.name.clone());
        Some((it.brings.clone().or_else(own)?, it.terminal))
    };
    let mut all = minute.signs.iter().filter(open).map(of).collect::<Option<Vec<_>>>()?;
    all.extend(minute.brings.as_ref().map(|it| (it.agent.clone(), it.terminal)));
    all.extend(change::looks_at(nova));
    if all.is_empty() {
        return None;
    }
    // One that is asked in a talk could bring up its sign-in once more while the first one runs.
    all.retain(|(agent, terminal)| !known::says_who_in_a_talk(agent) || terminal::rests(nova, *terminal));
    Some(all.into_iter().map(|it| it.0).collect())
}

/// Before each picture. Gives when it looks again.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    goes_on(nova);
    sends(nova);
    installed(nova);
    not_installed(nova);
    read_there(nova);
    github_goes_on(nova);
    not_signed_out(nova);
    control::whole::turn(nova);
    let round = round::turn(nova);
    signed(nova);
    change::turn(nova);
    round.into_iter().chain(looks_again(nova)).reduce(f64::min)
}

fn looks_again(nova: &mut Nova) -> Option<f64> {
    let (due, end) = nova.see::<Looks>().0?;
    let clock = nova.clock;
    // Nothing comes about while it is the person who is asked.
    let waits = stuck(nova) && !asks_what(nova)
        || signing(nova)
        || change::runs(nova)
        || control::waits(nova)
        || round::runs(nova);
    if clock >= end || !waits {
        nova.my::<Looks>().0 = None;
        return None;
    }
    if clock < due {
        return Some(due);
    }
    back(nova);
    control::back(nova);
    nova.my::<Looks>().0 = Some((clock + AGAIN, end));
    Some(clock + AGAIN)
}

/// Over the box, when the agent that would answer cannot: why, and what to press.
pub fn wrong(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let new = nova.desk.thing(thing).is_none() && !pages::begins(nova, thing);
    // Whoever left the first question finds the way back to it here.
    let back = new && left(nova, thing) && nova.desk.could(thing).is_some() && minute(nova, thing).is_none();
    let told = nova.desk.thing(thing).is_some() || new && !nova.desk.nobody(thing) || back;
    // Nobody chose the one that Nova's own talk would take, so while none is here the question is which.
    let which = |it: &Wrong| {
        (back || nova.desk.nova() == Some(thing))
            && nova.desk.could(thing).is_some()
            && !it.next.as_ref().is_some_and(|it| it.here)
    };
    let mut it = nova.desk.wrong(thing).filter(|_| told);
    let asks = it.as_ref().is_some_and(which);
    if let Some(it) = it.as_mut().filter(|_| asks) {
        (it.says, it.press, it.next) = ("No agents on this computer yet".into(), "Choose agent", None);
    }
    ui!(retain doc, at =>
        <div class="wrong-place">
            if let Some(it) = &it {
                <div class="cannot" role="group" aria-label={it.says.clone()}>
                    <i class="needs"><i:asks/></i>
                    <span class="fades cannot-says">{&it.says}</span>
                    <button id={format!("cannot-press-{thing}")} class="act main cannot-press" on:click={press({
                        let next = it.next.clone();
                        move |n| match next.clone() {
                            Some(next) if next.here && next.asks_what() => {
                                offers(n, &next.agent, Under::Node(format!("cannot-press-{thing}")))
                            }
                            Some(next) => bring(n, thing, next),
                            None if back => n.my::<Minute>().opened = Some(thing),
                            None if asks => control::connected::all_agents(n),
                            None => talk::choose_model(n, thing),
                        }
                    })}>{it.press}</button>
                    if let Some(agent) = it.next.as_ref().filter(|it| it.both()).map(|it| it.agent.clone()) {
                        <button class="act bare cannot-again" on:click={press(move |n| asks_again(n, thing, agent.clone()))}>"Try again"</button>
                    }
                </div>
            }
        </div>
    )
}

/// How it stands with the one that comes, small under a question about something else.
pub enum Line {
    /// Since then it is installed.
    Comes(Ms),
    /// It is here, and its sign-in waits for the answer.
    Waits,
    Signs(String),
    /// Why, and what one presses then.
    Failed(String, &'static str),
    Ready,
}

/// What stands on an empty page while nobody can answer.
pub enum Stands {
    /// Whose bookmarks and sites are to come over? It stays until it is answered, also when somebody can answer by then.
    Bookmarks { from: Vec<&'static str>, agent: String, name: String, line: Line },
    /// Which plan do they have? One press on it.
    Asks(Vec<Could>),
    /// This one takes several, so which is it to use? `since`: it comes meanwhile.
    Uses { next: Could, since: Option<Ms> },
    /// It is on its way. `since`: nobody has to do anything, so one sees how long that takes.
    Comes { next: Could, says: String, since: Option<Ms>, open: bool, asks: bool },
    /// One press for the only one that it can be.
    Press { next: Could, says: String, press: &'static str, details: Option<bool>, why: Option<String> },
}

impl Stands {
    fn next(&self) -> Option<&Could> {
        match self {
            Self::Asks(_) | Self::Bookmarks { .. } => None,
            Self::Uses { next, .. } | Self::Comes { next, .. } | Self::Press { next, .. } => Some(next),
        }
    }

    /// Somebody will answer, so one can write already.
    pub fn writes(&self) -> bool {
        matches!(self, Self::Comes { .. } | Self::Press { details: Some(_), .. })
    }

    /// Here one signs in already, or is asked to.
    pub fn signs(&self) -> bool {
        matches!(self, Self::Comes { .. } | Self::Press { press: "Sign in", .. })
    }
}

pub fn minute(nova: &Nova, thing: ThingId) -> Option<Stands> {
    // Nobody has to answer for an address.
    if nova.desk.thing(thing).is_some() || pages::begins(nova, thing) {
        return None;
    }
    let mine = nova.see::<Minute>();
    let (all, gone) = (nova.desk.could(thing), left(nova, thing));
    let what = |it: &Brings| !gone && it.uses.is_none() && known::takes_others(&it.agent);
    if let Some(it) = question(nova).filter(|it| it.page == thing && !mine.brings.as_ref().is_some_and(what)) {
        let from = pages::set_up::here(nova).collect();
        return Some(Stands::Bookmarks { from, agent: it.agent.clone(), name: it.name.clone(), line: line(nova, it) });
    }
    let all = all?;
    let brings = mine.brings.as_ref().and_then(|it| {
        let next = all.iter().find(|one| one.agent == it.agent)?.clone();
        Some((it, if let Some(uses) = it.uses { next.with(uses) } else { next }))
    });
    let steps = |next: &Could, details, why| Stands::Press {
        details,
        why,
        says: if next.retry { format!("{} {}", next.name, next.lacks) } else { format!("Sign in to {}", next.to()) },
        press: if next.only_retry() { "Try again" } else { "Sign in" },
        next: next.clone(),
    };
    Some(match brings {
        // Whoever has to answer its installer sees that first.
        Some((it, next)) if !gone && next.asks_what() && (next.here || !it.details && it.failed.is_none()) => {
            Stands::Uses { since: (!next.here).then_some(it.since), next }
        }
        Some((it, next)) if next.retry && it.over.is_some() && !(it.signs && next.both()) => {
            steps(&next, Some(it.details), None)
        }
        Some((it, next)) if it.failed.is_some() && next.here => steps(&next, Some(it.details), it.failed.clone()),
        Some((it, next)) if it.failed.is_some() => Stands::Press {
            details: Some(it.details),
            why: it.failed.clone(),
            says: format!("Couldn't install {}", next.name),
            press: "Try again",
            next,
        },
        Some((it, next)) => {
            let says = if it.signs && next.talks {
                format!("Sign in to {} next to this", next.to())
            } else if it.signs {
                format!("Sign in to {} in your browser", next.to())
            } else {
                format!("Installing {}", next.name)
            };
            Stands::Comes {
                next,
                says,
                since: (!it.signs).then_some(it.since),
                open: it.details,
                asks: it.asks.is_some(),
            }
        }
        None if gone => return None,
        None => {
            let mut here = all.iter().filter(|it| it.here && if mine.chooses { it.asks_what() } else { !mine.other });
            match (here.next(), here.next()) {
                (Some(next), None) if next.asks_what() => Stands::Uses { next: next.clone(), since: None },
                (Some(next), None) => steps(next, None, None),
                _ => Stands::Asks(all),
            }
        }
    })
}

fn line(nova: &Nova, asks: &Next) -> Line {
    let brings = nova.see::<Minute>().brings.as_ref().filter(|it| it.agent == asks.agent);
    let Some((it, next)) = brings.and_then(|it| Some((it, nova.desk.brings(it.page, &it.agent)?))) else {
        return Line::Ready;
    };
    let to = if let Some(uses) = it.uses { next.clone().with(uses).to() } else { next.to() };
    match &it.failed {
        Some(why) => Line::Failed(why.clone(), if it.signs { "Sign in" } else { "Try again" }),
        None if it.signs => {
            Line::Signs(format!("Sign in to {to} {}", if next.talks { "next to this" } else { "in your browser" }))
        }
        None if next.retry && terminal::rests(nova, it.terminal) => Line::Failed(
            format!("{} {}", next.name, next.lacks),
            if next.only_retry() { "Try again" } else { "Sign in" },
        ),
        None if next.here && terminal::rests(nova, it.terminal) => Line::Waits,
        None => Line::Comes(it.since),
    }
}

fn mark(doc: &mut Document, at: NodeId, icon: Icon) -> NodeId {
    ui!(retain doc, at => <i class="minute-mark"><i:{icon}/></i>)
}

/// Where one signs in, else the agent.
fn sign_of(next: &Could) -> Icon {
    next.uses.filter(|_| next.here).map_or_else(|| marks::agent(&next.agent), |it| marks::service(it.id))
}

/// The key that takes an answer, where one sees it. There are no more than nine.
fn takes(doc: &mut Document, at: NodeId, key: &str) -> NodeId {
    ui!(retain doc, at => <span class="minute-key" aria-hidden="true">{key}</span>)
}

fn number(n: usize) -> Option<String> {
    (n <= 9).then(|| n.to_string())
}

/// A question is there and no box: a number is the answer that has it, Enter the one button and Escape the way back.
pub fn key(doc: &mut Document, ev: &mut Event, held: bool) -> bool {
    const ASKS: &str = ".pane.on .no-agent:not(.writes-on) .minute";
    let mods = ev.mods;
    if mods.primary || mods.secondary || mods.alt || doc.top_layer().is_some() {
        return false;
    }
    if !matches!(ev.key, Some(Key::Char('1'..='9') | Key::Enter | Key::Escape)) {
        return false;
    }
    let Some(asks) = drawn(doc, ASKS) else { return false };
    let has = doc.focused();
    // The box of this pane is not drawn and may have the keyboard all the same.
    let writes = has.is_some_and(|it| doc.matches(it, "textarea, input") && doc.closest(it, ".no-agent").is_none());
    if writes {
        return false;
    }
    let one = |doc: &Document, what: &str| doc.query_all_in(asks, what).ok()?.first().copied();
    let takes = match ev.key {
        Some(Key::Char(it @ '1'..='9')) => {
            let all = doc.query_all_in(asks, ".minute-key").unwrap_or_default();
            all.into_iter().find(|key| doc.text_content(*key) == it.to_string())
        }
        // Whoever went to a button with the keys means that one.
        Some(Key::Enter) if !has.is_some_and(|it| doc.matches(it, "button")) => one(doc, ".minute-press, .minute-lit"),
        Some(Key::Escape) => one(doc, ".minute-later"),
        _ => None,
    };
    let Some(button) = takes.and_then(|it| doc.closest(it, "button")) else { return false };
    ev.prevent();
    if !held {
        doc.click(button);
    }
    true
}

/// Out of the first questions at any moment.
fn later(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at =>
        <button class="act bare minute-later" aria-keyshortcuts="Escape" on:click={press(goes_away)}>"Later"
            {|doc: &mut Document, at| takes(doc, at, "Esc")}</button>
    )
}

/// What comes over from other browsers, with one press for all of them, for each, and for none.
fn bookmarks_from(doc: &mut Document, at: NodeId, nova: &Nova, from: &[&'static str]) -> NodeId {
    let all = match from {
        [one] => format!("Import from {one}"),
        [_, _] => "Import both".into(),
        _ => "Import all".into(),
    };
    let mut rows = vec![("next-all".to_owned(), all, from.to_vec(), Some(None))];
    if from.len() > 1 {
        rows.extend(
            from.iter()
                .map(|it| (format!("next-{}", it.to_lowercase()), format!("Only {it}"), vec![*it], Some(Some(*it)))),
        );
    }
    rows.push(("next-later".into(), "Not now".into(), vec![], None));
    // Without the sign of any of them all words begin at one edge.
    let signed = pages::set_up::has_signs(nova);
    ui!(retain doc, at =>
        <div class="minute-rows">
            for (n, (id, says, signs, only)) in rows.into_iter().enumerate(), key = id.clone() {
                <button id={id} class="minute-plan minute-all minute-row" class:minute-lit={n == 0} aria-keyshortcuts={number(n + 1)} on:click={press(move |nova| match only {
                    Some(from) => bookmarks(nova, from),
                    None => {
                        nova.act(|d| d.puts_off(Step::Bookmarks));
                        answered(nova);
                    }
                })}>
                    if signed && signs.is_empty() { <i class="minute-from"><i:arrow-right/></i> }
                    for it in signs.into_iter().filter(|_| signed), key = it { <i class="minute-from">{|doc: &mut Document, at| pages::set_up::sign_at(doc, at, nova, it)}</i> }
                    <span class="minute-name">{says}</span>
                    if let Some(key) = number(n + 1) { {|doc: &mut Document, at| takes(doc, at, &key)} }
                </button>
            }
        </div>
    )
}

/// Under the question: the one that comes, and its sign-in for who wants it at once.
fn below(doc: &mut Document, at: NodeId, agent: &str, name: &str, line: &Line) -> NodeId {
    let (says, does) = match line {
        Line::Comes(_) => (format!("Installing {name}"), None),
        Line::Waits => (name.to_owned(), Some("Sign in")),
        Line::Signs(says) => (says.clone(), None),
        Line::Failed(why, does) => (why.clone(), Some(*does)),
        Line::Ready => (name.to_owned(), None),
    };
    let since = if let Line::Comes(since) = line { Some(*since) } else { None };
    ui!(retain doc, at =>
        <div class="minute-line" role="status">
            {|doc: &mut Document, at| mark(doc, at, marks::agent(agent))}
            <span class="minute-line-says">{says}</span>
            if let Some(since) = since { <span>{|doc: &mut Document, at| clock::draw(doc, at, since)}</span> }
            if matches!(line, Line::Ready) { <span class="minute-tick" role="img" aria-label="Ready"><i:check/></span> }
            if let Some(does) = does { <button id="minute-signs" class="act" on:click={press(at_once)}>{does}</button> }
        </div>
    )
}

/// How much is on its way, else what its maker says about its free models or about this sign-in.
fn about(next: &Could, comes: bool) -> Option<&'static str> {
    let it = match comes {
        true => [known::loads(&next.agent), known::learns(&next.agent)],
        false => [next.uses.filter(|_| next.here)?.says, ""],
    };
    it.into_iter().find(|it| !it.is_empty())
}

/// So many of them stand on a first page. All are in Connections.
const LENDS: usize = 3;

/// Another computer has somebody who can answer, so nothing has to be brought here first.
fn lends(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let all = works::lends(&nova.desk);
    ui!(retain doc, at =>
        <div class="minute-lends">
            for (key, it) in (1..).map(number).zip(all.iter().take(LENDS)), key = it.agent.clone() {
                <button id={format!("lends-{}", it.agent)} class="minute-plan minute-all" aria-keyshortcuts={key.clone()} on:click={press({
                    let it = it.clone();
                    move |n| n.act_then_type(|d| {
                        d.choose_computer(thing, it.computer);
                        d.pick(thing, Pick { agent: it.agent.clone(), model: None, effort: None });
                    })
                })}>
                    {|doc: &mut Document, at| mark(doc, at, marks::agent(&it.agent))}
                    <span class="minute-name">{&it.label}<span class="minute-pays">{format!("Works while {} is online", nova.desk.nick(it.computer))}</span></span>
                    <span class="minute-best">"Use"</span>
                    if let Some(key) = &key { {|doc: &mut Document, at| takes(doc, at, key)} }
                </button>
            }
            if !all.is_empty() {
                <button id="lends-all" class="act bare minute-else" on:click={press(|n| control::open(n, control::List::Connected))}>"See everything connected"</button>
            }
        </div>
    )
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, it: &Stands) -> NodeId {
    // As one reads them: who can answer on another computer, the one that takes every plan, the makers' own, something else.
    let (lent, all) =
        (works::lends(&nova.desk).len().min(LENDS), if let Stands::Asks(all) = it { &all[..] } else { &[] });
    let over = lent + all.iter().filter(|it| it.asks_what()).take(1).count();
    let own = all.iter().filter(|it| !it.asks_what()).count();
    // Whoever has connected one is not asked for it.
    let alone = nova.desk.own_computers().len() < 2;
    let has = over + own + 1;
    let other = has + usize::from(alone);
    let brought = pages::set_up::sum(nova).filter(|_| nova.see::<Minute>().brought);
    match it {
        Stands::Bookmarks { from, agent, name, line } => ui!(retain doc, at =>
            <div class="minute-in">
                <h1 class="fresh-asks">"Import your bookmarks and browsing history?"</h1>
                {|doc: &mut Document, at| bookmarks_from(doc, at, nova, from)}
                {|doc: &mut Document, at| below(doc, at, agent, name, line)}
                <div class="minute-ways">{|doc: &mut Document, at| later(doc, at)}</div>
            </div>
        ),
        Stands::Asks(all) => ui!(retain doc, at =>
            <div class="minute-in">
                {|doc: &mut Document, at| lends(doc, at, nova, thing)}
                <h1 class="fresh-asks">"Which plan do you have?"</h1>
                if let Some(it) = all.iter().find(|it| it.asks_what()) {
                    <button id={format!("could-{}", it.agent)} class="minute-plan minute-all" aria-keyshortcuts={number(over)} on:click={press({
                        let it = it.clone();
                        move |n| bring(n, thing, it.clone())
                    })}>
                        {|doc: &mut Document, at| mark(doc, at, marks::agent(&it.agent))}
                        <span class="minute-name">{&it.name}<span class="minute-pays">"Use any of your plans, or a free model"</span></span>
                        <span class="minute-best">"Recommended"</span>
                        if let Some(key) = number(over) { {|doc: &mut Document, at| takes(doc, at, &key)} }
                    </button>
                    <p class="minute-own">"Or use an agent directly"</p>
                }
                <div class="minute-plans">
                    for (key, it) in (over + 1..).map(number).zip(all.iter().filter(|it| !it.asks_what())), key = it.agent.clone() {
                        <button id={format!("could-{}", it.agent)} class="minute-plan" aria-keyshortcuts={key.clone()} on:click={press({
                            let it = it.clone();
                            move |n| bring(n, thing, it.clone())
                        })}>
                            {|doc: &mut Document, at| mark(doc, at, marks::agent(&it.agent))}
                            <span class="minute-name">{&it.name}if !it.plan.is_empty() { <span class="minute-pays">{it.plan}</span> }</span>
                            if let Some(key) = &key { {|doc: &mut Document, at| takes(doc, at, key)} }
                        </button>
                    }
                </div>
                if alone {
                    <button id="has-nova" class="minute-plan minute-all minute-has" aria-keyshortcuts={number(has)} on:click={press(devices::join)}>
                        {|doc: &mut Document, at| mark(doc, at, marks::computer(Default::default()))}
                        <span class="minute-name">"I already use Nova on another computer"</span>
                        if let Some(key) = number(has) { {|doc: &mut Document, at| takes(doc, at, &key)} }
                    </button>
                }
                <div class="minute-ways">
                    <button class="act bare minute-else" aria-keyshortcuts={number(other)} on:click={press(control::connected::all_agents)}>"Something else"
                        if let Some(key) = number(other) { {|doc: &mut Document, at| takes(doc, at, &key)} }</button>
                    <button id={format!("setup-start-{thing}")} class="act bare" aria-haspopup="menu" on:click={press(move |n| pages::first_setup(n, thing))}>"Set up this computer"</button>
                    {|doc: &mut Document, at| later(doc, at)}
                </div>
            </div>
        ),
        Stands::Uses { next, since } => ui!(retain doc, at =>
            <div class="minute-in">
                <h1 class="fresh-asks">{format!("What should {} use?", next.name)}</h1>
                <div class="minute-plans minute-uses">
                    for (key, it) in (1..).map(number).zip(known::USES.iter()), key = it.id {
                        <button id={format!("uses-{}", it.id)} class="minute-plan" aria-keyshortcuts={key.clone()} on:click={press({
                            let next = next.clone();
                            move |n| chooses(n, thing, next.clone(), it)
                        })}>
                            {|doc: &mut Document, at| mark(doc, at, marks::service(it.id))}
                            <span class="minute-name">{it.name()}if !it.pays.is_empty() { <span class="minute-pays">{it.pays}</span> }</span>
                            if let Some(key) = &key { {|doc: &mut Document, at| takes(doc, at, key)} }
                        </button>
                    }
                </div>
                if let Some(since) = since {
                    <p class="minute-own minute-does" role="status">
                        <span>{|doc: &mut Document, at| signs::now(doc, at, Shape::Run)}</span>
                        <span>{format!("Installing {}", next.name)}</span>
                        <span>{|doc: &mut Document, at| clock::draw(doc, at, *since)}</span>
                    </p>
                }
                <div class="minute-ways">
                    <button id="uses-else" class="act bare minute-details" on:click={press({
                        let next = next.clone();
                        move |n| chooses(n, thing, next.clone(), &known::ELSE)
                    })}>"Other"
                        if let Some(key) = number(known::USES.len() + 1) { {|doc: &mut Document, at| takes(doc, at, &key)} }</button>
                    <button class="act bare minute-other" on:click={press(another)}>"Back"</button>
                    {|doc: &mut Document, at| later(doc, at)}
                </div>
            </div>
        ),
        Stands::Comes { next, says, since, open, asks } => ui!(retain doc, at =>
            <div class="minute-in one" role="status">
                {|doc: &mut Document, at| mark(doc, at, sign_of(next))}
                <h1 class="fresh-asks">{says}</h1>
                if let Some(it) = about(next, since.is_some()) { <p class="minute-why">{it}</p> }
                <div class="minute-does">
                    if let Some(since) = since {
                        <span>{|doc: &mut Document, at| signs::now(doc, at, Shape::Run)}</span>
                        <span>{|doc: &mut Document, at| clock::draw(doc, at, *since)}</span>
                    } else {
                        <span>{|doc: &mut Document, at| signs::waits(doc, at)}</span>
                    }
                </div>
                <div class="minute-ways">
                    <button class="act bare minute-details" on:click={press(details)}>{if *open { "Hide details" } else if *asks { "I have a code" } else { "Show details" }}</button>
                    <button class="act bare minute-other" on:click={press(another)}>"Choose another plan"</button>
                </div>
                if let Some(it) = brought { <p class="minute-own" role="status">{it}</p> }
            </div>
        ),
        Stands::Press { next, says, press: does, details: open, why } => ui!(retain doc, at =>
            <div class="minute-in one">
                if open.is_none() { {|doc: &mut Document, at| lends(doc, at, nova, thing)} }
                {|doc: &mut Document, at| mark(doc, at, sign_of(next))}
                <h1 class="fresh-asks">{says}</h1>
                if let Some(why) = why { <p class="minute-why" role="alert">{why}</p> }
                <div class="minute-both">
                    <button id={format!("could-{}", next.agent)} class="act main large minute-press" on:click={press({
                        let next = next.clone();
                        move |n| bring(n, thing, next.clone())
                    })}>{*does}</button>
                    if next.both() { <button class="act bare minute-press minute-again" on:click={press({
                        let agent = next.agent.clone();
                        move |n| asks_again(n, thing, agent.clone())
                    })}>"Try again"</button> }
                </div>
                <div class="minute-ways">
                    if let Some(open) = open {
                        <button class="act bare minute-details" on:click={press(details)}>{if *open { "Hide details" } else { "Show details" }}</button>
                    } else {
                        <button id={format!("setup-start-{thing}")} class="act bare" aria-haspopup="menu" on:click={press(move |n| pages::first_setup(n, thing))}>"Set up this computer"</button>
                    }
                    <button class="act bare minute-other" on:click={press(another)}>"Choose another plan"</button>
                    if open.is_none() { {|doc: &mut Document, at| later(doc, at)} }
                </div>
            </div>
        ),
    }
}
