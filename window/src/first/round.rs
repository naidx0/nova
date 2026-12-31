//! What is missing on this computer while the person has another one: each sign-in runs behind what they look at, and it finds
//! out by itself that it is done. One alone was pressed in its row. Of all of them each begins when the one before it is
//! done, with one line that says how far that is, from where one skips it or stops.
//!
//! Which sign-in that is, the maker or the service decides as ever. Here one only begins, is watched and ends.

use std::collections::VecDeque;

use nova_desk::connected::{Does, Row, Signs, here};
use nova_desk::first::did_not_sign_in;
use nova_desk::works::{self, Lack, Want};
use nova_desk::{Over, Strip, View, known};
use nova_model::health::Part;
use nova_model::{ServerId, ThingId};
use stencil_ui::{Document, NodeId, ui};

use super::{AGAIN, Minute, Runs, back, change, looks};
use crate::control::{self, connect};
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;
use crate::{alerts, signs, terminal};

/// So long one sees that it is done, in seconds, before the next one lies over that.
const SEEN: f64 = 1.6;
/// So long nobody may have typed before the next one begins: it can bring up a question, a terminal or the browser.
pub const WRITES: f64 = 3.0;
/// Nothing of a service goes on for so long: it was closed, or it said no.
const QUIET: f64 = 1.5;

/// One that somebody signs in to.
struct One {
    want: Want,
    title: String,
    /// Of an agent: where its command runs.
    terminal: Option<ThingId>,
    /// Since when that is over, or since when nothing of a service goes on.
    over: Option<f64>,
    /// Its terminal is in front, and what was there before.
    seen: Option<(Over, View)>,
    /// One of all.
    all: bool,
    /// It began at the end of the one before it, and nobody pressed for it.
    itself: bool,
}

#[derive(Default)]
pub struct Round {
    ones: Vec<One>,
    left: VecDeque<Want>,
    /// How many there are, and which of them it is.
    many: usize,
    at: usize,
    /// The one before is over, by its name if that was just done, and until when one sees it.
    done: Option<(Option<String>, f64)>,
    /// What did not come about, and why.
    missed: Vec<(String, String)>,
}

impl Round {
    fn of_all(&self) -> bool {
        self.many > 0
    }
}

/// What a sign-in begins with.
#[derive(Clone, Copy, PartialEq)]
enum By {
    /// The press in its row.
    Row,
    /// The press for all of them.
    All,
    /// The end of the one before it.
    Itself,
}

pub fn runs(nova: &Nova) -> bool {
    let it = nova.see::<Round>();
    !it.ones.is_empty() || it.of_all()
}

/// All of them are being signed in to.
pub fn of_all(nova: &Nova) -> bool {
    nova.see::<Round>().of_all()
}

/// Nobody pressed for the sign-in to this service.
pub fn began_itself(nova: &Nova, id: ServerId) -> bool {
    let is = |want: &Want| matches!(want, Want::Server(_)) && connect::is_ours(&nova.desk, want, id);
    nova.see::<Round>().ones.iter().any(|it| it.itself && is(&it.want))
}

/// The same of GitHub.
pub(super) fn github_itself(nova: &Nova) -> bool {
    nova.see::<Round>().ones.iter().any(|it| it.itself && it.want == Want::GitHub)
}

/// From when on something may come up by itself. What is typed in a web page no window hears, so while one has the keyboard it
/// counts when anybody last touched this computer.
pub fn rests_at(nova: &Nova) -> f64 {
    let touched = nova.desk.is_in_page().then(|| nova.clock - alerts::idle() as f64 / 1000.0);
    touched.map_or(nova.typed, |at| at.max(nova.typed)) + WRITES
}

/// The press in the row of an agent. False: it is none of these, and goes the way it always did.
pub fn takes(nova: &mut Nova, row: Row, does: &Does) -> bool {
    if !matches!(does, Does::Run(_)) || !matches!(row, Row::Agent(_) | Row::Theirs { .. }) {
        return false;
    }
    let Some(it) = control::sum(nova).and_then(|it| it.lacks.into_iter().find(|it| it.row == row)) else {
        return false;
    };
    if it.does != *does {
        return false;
    }
    begins(nova, &it, By::Row);
    true
}

/// The press for all that is missing, from the first to the last.
pub fn all(nova: &mut Nova) {
    if of_all(nova) {
        return;
    }
    let Some(sum) = control::sum(nova) else { return };
    let it = nova.my::<Round>();
    it.left = sum.lacks.into_iter().map(|it| it.want).collect();
    (it.many, it.at, it.done) = (it.left.len(), 0, None);
    it.missed.clear();
    next(nova, By::All);
}

fn next(nova: &mut Nova, by: By) {
    nova.my::<Round>().done = None;
    while let Some(want) = nova.my::<Round>().left.pop_front() {
        nova.my::<Round>().at += 1;
        // It may be done by now, or its computer went and nobody can say.
        let it = control::sum(nova).and_then(|sum| sum.lacks.into_iter().find(|it| it.want == want));
        if let Some(it) = it {
            return begins(nova, &it, by);
        }
        // Somebody pressed it in its row before.
        if let Some(it) = nova.my::<Round>().ones.iter_mut().find(|it| it.want == want) {
            it.all = true;
            return;
        }
    }
    ends(nova);
}

fn ends(nova: &mut Nova) {
    let it = nova.my::<Round>();
    (it.many, it.at, it.done) = (0, 0, None);
    let missed = std::mem::take(&mut it.missed);
    match &missed[..] {
        [] => {}
        [(title, why)] => nova.tell(format!("{title} did not sign in. {why}")),
        all => {
            let names = all.iter().map(|it| it.0.clone()).collect();
            nova.tell(format!("{} did not sign in", nova_desk::words::and(names)));
        }
    }
}

/// A terminal in a tab that nobody has to see. What is in front stays there.
pub(super) fn behind(nova: &mut Nova, command: String, name: &str) -> ThingId {
    let front = nova.desk.front();
    let terminal = terminal::under(nova, command, name);
    nova.act(|d| {
        d.under_all(|d| {
            d.go(front);
            // It took the place of an empty page.
            if d.front() == View::Thing(terminal) {
                d.new_tab(Strip::Agent);
            }
        })
    });
    terminal
}

fn begins(nova: &mut Nova, it: &Lack, by: By) {
    let all = by != By::Row;
    let itself = by == By::Itself;
    let one =
        One { want: it.want.clone(), title: it.title.clone(), terminal: None, over: None, seen: None, all, itself };
    let (Want::Agent(name), Does::Run(command)) = (&it.want, &it.does) else {
        nova.my::<Round>().ones.push(one);
        let does = |nova: &mut Nova| control::connected::act(nova, it.row, &it.does);
        return if itself { nova.asks_by_itself(does) } else { does(nova) };
    };
    // It changes its account at this moment, which is a sign-in too.
    if change::goes_already(nova, command, None) {
        return if all {
            next(nova, by)
        };
    }
    looks(nova);
    if it.comes {
        control::set_failed(nova, name, None);
        control::connected::is_wanted(nova, it.row, name);
    }
    let terminal = behind(nova, command.clone(), &it.title);
    nova.my::<Minute>().signs.push(Runs {
        terminal,
        command: command.clone(),
        brings: it.comes.then(|| name.clone()),
        over: None,
        then: None,
        asked: false,
    });
    nova.my::<Round>().ones.push(One { terminal: Some(terminal), ..one });
    control::signs(nova, name, Some(if it.comes { Signs::Comes } else { Signs::Browser }));
    // Its program asks in there. Who went somewhere else meanwhile stays there, and the line leads to it.
    if known::signs_in_itself(name) && !(itself && is_alone(nova)) {
        shows(nova, name);
        if itself {
            nova.no_keys();
        }
    }
}

/// The terminal of this one, for a code or for what it says.
pub fn shows(nova: &mut Nova, agent: &str) {
    let was = (nova.desk.over(), nova.desk.front());
    let is = |it: &&mut One| matches!(&it.want, Want::Agent(name) if name == agent);
    let Some(it) = nova.my::<Round>().ones.iter_mut().find(is) else { return };
    let Some(terminal) = it.terminal else { return };
    it.seen.get_or_insert(was);
    nova.shut_over();
    nova.act(|d| d.go(View::Thing(terminal)));
    nova.focus_box();
}

/// The person typed in this terminal, so its command runs in another one.
pub(super) fn moves(nova: &mut Nova, from: ThingId, to: ThingId) {
    let is = |it: &One| it.terminal == Some(from);
    if nova.see::<Round>().ones.iter().any(is) {
        nova.my::<Round>().ones.iter_mut().filter(|it| is(it)).for_each(|it| it.terminal = Some(to));
    }
}

/// Nobody waits for it any more.
fn gives_up(nova: &mut Nova, it: &One) {
    match (&it.want, it.terminal) {
        (Want::Agent(name), Some(terminal)) => {
            nova.my::<Minute>().signs.retain(|it| it.terminal != terminal);
            change::shuts(nova, terminal);
            control::signs(nova, name, None);
        }
        (Want::GitHub, _) => super::github_stops(nova),
        (want, _) => connect::gives_up(nova, want),
    }
    returns(nova, it);
}

/// Whoever still looks at its terminal is back where they pressed.
fn returns(nova: &mut Nova, it: &One) {
    let (Some((over, front)), Some(terminal)) = (it.seen, it.terminal) else { return };
    let looks = nova.desk.over() == Over::Nothing && nova.desk.front() == View::Thing(terminal);
    if !looks || terminal::is_theirs(nova, terminal) {
        return;
    }
    nova.act(|d| d.go(front));
    if over == Over::Settings {
        control::open(nova, control::List::Connected);
    }
}

pub fn skip(nova: &mut Nova) {
    let its = nova.my::<Round>();
    if let Some(at) = its.ones.iter().position(|it| it.all) {
        let it = its.ones.remove(at);
        gives_up(nova, &it);
    }
    next(nova, By::Itself);
}

pub fn stop(nova: &mut Nova) {
    let its = nova.my::<Round>();
    its.left.clear();
    its.missed.clear();
    skip(nova);
}

/// So long nothing may go on until it is over without an answer: an agent is asked again before.
fn long(want: &Want) -> f64 {
    if matches!(want, Want::Agent(_)) { 2.0 * AGAIN } else { QUIET }
}

/// How it ended with one of them.
enum Ended {
    In,
    /// Nobody signed in. With a reason when it was not the person who closed it.
    Not(Option<String>),
    /// Its installer did not bring it. Who began it hears that already.
    Said,
}

fn ended(nova: &mut Nova, at: usize) -> Option<Ended> {
    let it = nova.see::<Round>().ones.get(at)?;
    if works::is_in(&nova.desk, &it.want) {
        return Some(Ended::In);
    }
    let (want, clock, was) = (it.want.clone(), nova.clock, it.over);
    let (rests, asked, why) = match (&want, it.terminal) {
        (Want::Agent(name), Some(terminal)) => {
            let closed = nova.desk.thing(terminal).is_none_or(|it| it.settled);
            let run = nova.see::<Minute>().signs.iter().find(|it| it.terminal == terminal);
            let comes = match run {
                None if !closed => return Some(Ended::Said),
                // The person closed it.
                Some(_) if closed => return Some(Ended::Not(None)),
                run => run.is_some_and(|it| it.brings.is_some()),
            };
            if !comes {
                control::signs(nova, name, Some(Signs::Browser));
            }
            let at = here(&nova.desk);
            let asks = |at| nova.desk.checking(at, &Part::Agent(name.clone())) || nova.desk.asks_agents(at);
            let rests = closed || !terminal::runs(nova, terminal) || terminal::rests(nova, terminal);
            // How an installer ended is judged with it. A slow program has not failed while its answer is still to come.
            (
                rests && !comes,
                !at.is_some_and(asks),
                Some(did_not_sign_in(&terminal::said(nova, terminal))).filter(|_| !closed),
            )
        }
        (Want::GitHub, _) => (nova.see::<Minute>().github.is_none(), true, None),
        (want, _) => (!connect::goes_on(nova, want), true, connect::why(nova, want)),
    };
    let over = rests.then(|| was.unwrap_or(clock));
    let just = over.is_some() && was.is_none();
    if over != was {
        nova.my::<Round>().ones[at].over = over;
    }
    if just && matches!(want, Want::Agent(_)) {
        looks(nova);
        back(nova);
    }
    (asked && over.is_some_and(|at| clock >= at + long(&want))).then_some(Ended::Not(why))
}

/// Before each picture. Gives when it looks again.
pub(super) fn turn(nova: &mut Nova) -> Option<f64> {
    if !runs(nova) {
        return None;
    }
    let mut at = 0;
    while let Some(it) = nova.see::<Round>().ones.get(at) {
        let (want, all) = (it.want.clone(), it.all);
        let Some(how) = ended(nova, at) else {
            at += 1;
            continue;
        };
        let it = nova.my::<Round>().ones.remove(at);
        if let Want::Agent(name) = &want {
            control::signs(nova, name, None);
        }
        returns(nova, &it);
        match how {
            Ended::In => {
                control::is_in(nova, &want);
                if it.seen.is_none() {
                    // They are in their browser.
                    nova.system(|host| host.activate_app());
                }
                if all {
                    nova.my::<Round>().done = Some((Some(it.title), nova.clock + SEEN));
                }
            }
            Ended::Said => {}
            Ended::Not(why) => {
                let title = it.title.clone();
                gives_up(nova, &One { seen: None, ..it });
                match why {
                    Some(why) if all => nova.my::<Round>().missed.push((title, why)),
                    Some(why) => nova.tell(format!("{title} did not sign in. {why}")),
                    None => {}
                }
            }
        }
        if all && nova.see::<Round>().done.is_none() {
            nova.my::<Round>().done = Some((None, nova.clock));
        }
    }
    // Until then only what happens can change it, and that brings a picture of its own.
    let judged = |it: &One| Some(it.over? + long(&it.want)).filter(|at| *at > nova.clock);
    let again = nova.see::<Round>().ones.iter().filter_map(judged).reduce(f64::min);
    // After the last one nothing comes up, so nobody has to rest for it.
    let its = nova.see::<Round>();
    let rests = if its.left.is_empty() { f64::NEG_INFINITY } else { rests_at(nova) };
    match its.done.as_ref().map(|it| it.1.max(rests)) {
        Some(until) if nova.clock >= until => {
            next(nova, By::Itself);
            Some(nova.clock)
        }
        until => again.into_iter().chain(until).reduce(f64::min),
    }
}

/// What one does now, in one line.
fn says(nova: &Nova) -> String {
    let its = nova.see::<Round>();
    match &its.done {
        Some((Some(title), _)) => return format!("{title} works here now"),
        // Somebody writes, and it begins after that.
        Some((None, _)) => {
            let lacks = control::sum(nova).map(|it| it.lacks).unwrap_or_default();
            let next = lacks.into_iter().find(|it| its.left.front() == Some(&it.want));
            return next.map_or(String::new(), |it| format!("{} is next", it.title));
        }
        None => {}
    }
    let Some(it) = its.ones.iter().find(|it| it.all) else { return String::new() };
    let title = &it.title;
    let comes = nova.see::<Minute>().signs.iter().any(|run| Some(run.terminal) == it.terminal && run.brings.is_some());
    match &it.want {
        Want::Agent(_) if comes => format!("Installing {title}"),
        Want::Agent(name) if known::signs_in_itself(name) => format!("Sign in to {title} in its terminal"),
        Want::Agent(_) => format!("Sign in to {title} in your browser"),
        Want::Server(id) if nova.desk.server(*id).is_some_and(|it| it.reach.mailbox().is_some()) => {
            format!("Connect {title}")
        }
        Want::GitHub | Want::Server(_) => format!("Sign in to {title}"),
    }
}

/// How far that is with all of them, and the way to skip one or to stop.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let its = nova.see::<Round>();
    let now = its.ones.iter().find(|it| it.all);
    let shows_it = now.and_then(|it| match &it.want {
        Want::Agent(name) if it.seen.is_none() && it.terminal.is_some() => Some(Some(name.clone())),
        Want::GitHub if super::github_is_behind(nova) => Some(None),
        _ => None,
    });
    let (words, last) = (says(nova), its.at >= its.many);
    ui!(retain doc, at =>
        <div id="round" class="round" role="status">
            if matches!(its.done, Some((Some(_), _))) { <i class="round-done"><i:check/></i> } else { <span>{|doc: &mut Document, at| signs::waits(doc, at)}</span> }
            <span class="round-says">{&words}</span>
            <span class="round-many digits">{if its.many > 1 { format!("{} of {}", its.at, its.many) } else { String::new() }}</span>
            if let Some(agent) = shows_it { <button id="round-shows" class="act bare" on:click={press(move |n| match &agent {
                Some(name) => shows(n, name),
                None => super::shows_github(n),
            })}>"Show it"</button> }
            if !last && now.is_some() { <button id="round-skip" class="act bare" on:click={press(skip)}>"Skip"</button> }
            <button id="round-stop" class="act bare" on:click={press(stop)}>"Stop"</button>
        </div>
    )
}

/// Neither the list nor the card is there to say it.
pub fn is_alone(nova: &Nova) -> bool {
    of_all(nova) && !control::connected::in_front(nova) && !control::whole::in_sight(nova)
}
