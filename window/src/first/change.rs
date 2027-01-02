//! The program of an agent keeps one sign-in, and another one is to take its place: it signs out and in by itself, behind one
//! question that says how that ended. Its terminal is seen only by who wants to see it, or where its program asks in there.
//! Which programs are so, their drivers say: they have no further account, and a command to sign out.

use std::rc::Rc;

use nova_desk::connected::here;
use nova_desk::first::{did_not_sign_in, did_not_sign_out, is_kept, went_wrong};
use nova_desk::signed::What;
use nova_desk::{View, known};
use nova_model::health::Part;
use nova_model::{ActId, AgentInfo, ThingId};

use super::{AGAIN, go, is_over, looks};
use crate::control::out::{self, Out, Said};
use crate::float::{Ask, Yes};
use crate::marks;
use crate::nova::Nova;
use crate::start::Icon;
use crate::{control, terminal};

const AT_WORK: &str = "A session is using this account. Stop it or wait until it's done";
const OUT: &str = "Signed out of the old account";

const THERE: &str = "Change this account on its own computer";
const NOBODY: &str = "Nova isn't ready yet. Try again";
const SHOW: &str = "Show details";

type Then = Box<dyn FnOnce(&mut Nova, Result<(), String>)>;

#[derive(Default)]
struct Changes {
    on: Option<Change>,
    /// The question that stands there. One more press brings no second one behind it.
    asked: Option<u64>,
    /// What comes once the engine has said yes or no: nothing is signed out before that.
    waits: Vec<(ActId, Then)>,
}

struct Change {
    at: usize,
    agent: String,
    label: String,
    /// Its command, which runs once the old one is out.
    into: String,
    yes: Yes,
    terminal: ThingId,
    /// The old one is out, and the new one signs in.
    signs_in: bool,
    /// Since when its command is over.
    over: Option<f64>,
    /// The person looks at the terminal, and the question has gone for that.
    seen: bool,
    /// This session goes on with the new one.
    then: Option<ThingId>,
}

fn info<'a>(nova: &'a Nova, at: usize, agent: &str) -> Option<&'a AgentInfo> {
    nova.desk.agents_at(at)?.iter().find(|it| it.name == agent)
}

/// Whether it can go now. Else the person hears why it stays.
fn may(nova: &mut Nova, at: usize, agent: &str) -> bool {
    let why = if here(&nova.desk) != Some(at) {
        THERE
    } else if nova.desk.is_at_work(at, agent) {
        AT_WORK
    } else {
        return true;
    };
    nova.no_way(marks::agent(agent), why);
    false
}

fn leaves(nova: &mut Nova, at: usize, agent: &str, then: Then) {
    // What is said then belongs to the same press.
    let by = nova.by();
    let then: Then = Box::new(move |nova, how| nova.as_pressed(by, |nova| then(nova, how)));
    match nova.act(|d| d.signs_out(at, agent)) {
        Some(id) => nova.my::<Changes>().waits.push((id, then)),
        None => then(nova, Err(NOBODY.into())),
    }
}

fn is_asked(nova: &Nova) -> bool {
    nova.see::<Changes>().asked.is_some_and(|id| nova.asks_or_does(id))
}

/// One change at a time: its terminal is shown, or the person hears whose it is.
fn is_on(nova: &mut Nova, at: usize, agent: &str) -> bool {
    let Some(it) = &nova.see::<Changes>().on else { return false };
    let (terminal, label) = (it.terminal, it.label.clone());
    if (it.at, &*it.agent) == (at, agent) {
        shows(nova, terminal);
    } else {
        nova.no_way(marks::agent(agent), format!("{label} is already switching accounts. Finish that first"));
    }
    true
}

/// This sign-in is a part of the change that runs. `then`: the session for whose sake it was pressed.
pub(super) fn goes_already(nova: &mut Nova, command: &str, then: Option<ThingId>) -> bool {
    let Some(terminal) = nova.see::<Changes>().on.as_ref().filter(|it| it.into == command).map(|it| it.terminal) else {
        return false;
    };
    if let Some(it) = &mut nova.my::<Changes>().on {
        it.then = then.or(it.then);
    }
    shows(nova, terminal);
    true
}

/// The same for one of the plans that this agent works with. The others stay.
pub fn signs_out_of(nova: &mut Nova, at: usize, agent: &str, plan: &str, command: &str) {
    if nova.desk.plan_at_work(at, agent, plan) {
        return nova.no_way(marks::agent(agent), AT_WORK);
    }
    let it = Out {
        at,
        what: What::Plan(agent.into(), plan.into()),
        sign: marks::agent(agent),
        name: nova_model::service(plan),
        line: info(nova, at, agent).map_or(String::new(), |it| it.label.clone()),
        always: false,
    };
    let command = command.to_owned();
    out::asks(nova, it, move |nova, said| {
        said.goes(nova);
        go(nova, &command);
    });
}

pub fn signs_out(nova: &mut Nova, at: usize, agent: &str, command: &str) {
    if is_on(nova, at, agent) || is_asked(nova) || !may(nova, at, agent) {
        return;
    }
    let Some(label) = info(nova, at, agent).map(|it| it.label.clone()) else { return };
    nova.shut_over();
    let (sign, reaches) = (marks::agent(agent), known::reaches(agent));
    let it = Out {
        at,
        what: nova.desk.account_at(at, agent, ""),
        sign,
        name: label,
        line: reaches.map_or(String::new(), |it| format!("This also signs you out of {it}")),
        always: reaches.is_some(),
    };
    let (agent, command) = (agent.to_owned(), command.to_owned());
    let does = move |nova: &mut Nova, said: Said| {
        let (name, command) = (agent.clone(), command.clone());
        let then = move |nova: &mut Nova, how: Result<(), String>| match (how, said) {
            // They pressed Cancel before anything was signed out.
            (Ok(()), Said { yes: Some(yes), .. }) if !nova.asks_or_does(yes.id()) => {
                nova.act(|d| d.check(at, Part::Agent(name)))
            }
            (Ok(()), said) => {
                said.goes(nova);
                go(nova, &command);
            }
            (Err(why), Said { yes: Some(yes), .. }) => yes.ends(nova, Err(why)),
            (Err(why), _) => nova.no_way(sign, why),
        };
        leaves(nova, at, &agent, Box::new(then));
    };
    let id = out::asks(nova, it, does);
    nova.my::<Changes>().asked = id;
}

/// `then`: the session for whose sake it is.
pub fn asks(nova: &mut Nova, at: usize, agent: &str, then: Option<ThingId>) {
    if is_on(nova, at, agent) {
        return;
    }
    let Some(label) = info(nova, at, agent).map(|it| it.label.clone()) else { return };
    if is_asked(nova) || !may(nova, at, agent) {
        return;
    }
    let agent = agent.to_owned();
    let also = known::reaches(&agent).map_or(String::new(), |it| format!(", including in {it}"));
    let id = nova.yes_or_no(Ask {
        sign: marks::agent(&agent),
        title: format!("Switch {label} account?"),
        line: format!("The new account replaces this one{also}"),
        yes: control::accounts::CHANGE,
        does: Box::new(move |nova, yes| begins(nova, (at, agent, label), then, yes)),
        ..Ask::default()
    });
    nova.my::<Changes>().asked = Some(id);
}

fn begins(nova: &mut Nova, (at, agent, label): (usize, String, String), then: Option<ThingId>, yes: Yes) {
    // It may have begun to work while the question stood there.
    if nova.desk.is_at_work(at, &agent) {
        return yes.ends(nova, Err(AT_WORK.into()));
    }
    let commands = info(nova, at, &agent).and_then(|it| Some((known::signs_out(it)?, known::signs_in(it))));
    let Some((out, into)) = commands else { return yes.ends(nova, Err(did_not_sign_out(&label, &[]))) };
    let name = agent.clone();
    let goes = move |nova: &mut Nova, how: Result<(), String>| {
        if let Err(why) = how {
            return yes.ends(nova, Err(why));
        }
        // They pressed Cancel before anything was signed out.
        if !nova.asks_or_does(yes.id()) {
            return nova.act(|d| d.check(at, Part::Agent(agent)));
        }
        let terminal = super::round::behind(nova, out, &label);
        // It can hang there, or ask something.
        let line = format!("Signing out of {label}");
        yes.says(nova, &line, (SHOW, Rc::new(move |nova: &mut Nova| shows(nova, terminal))));
        let it = Change { at, agent, label, into, yes, terminal, signs_in: false, over: None, seen: false, then };
        nova.my::<Changes>().on = Some(it);
        looks(nova);
    };
    leaves(nova, at, &name, Box::new(goes));
}

fn shows(nova: &mut Nova, terminal: ThingId) {
    if let Some(it) = &mut nova.my::<Changes>().on {
        it.seen = true;
    }
    nova.shut_over();
    nova.act(|d| d.go(View::Thing(terminal)));
    nova.focus_box();
}

pub fn runs(nova: &Nova) -> bool {
    nova.see::<Changes>().on.is_some()
}

/// The person typed in its terminal, so it runs in another one.
pub(super) fn moves(nova: &mut Nova, from: ThingId, to: ThingId) {
    if nova.see::<Changes>().on.as_ref().is_some_and(|it| it.terminal == from)
        && let Some(it) = &mut nova.my::<Changes>().on
    {
        it.terminal = to;
    }
}

/// Which program is to say how it stands now, with its terminal. While a command runs nobody asks it, and one that says that
/// nobody is there only in a talk could bring up its sign-in with that.
pub(super) fn looks_at(nova: &Nova) -> Option<(String, ThingId)> {
    let it = nova.see::<Changes>().on.as_ref()?;
    let asks = it.over.is_some() && (it.signs_in || known::says_nobody(&it.agent));
    asks.then(|| (it.agent.clone(), it.terminal))
}

/// Before each picture.
pub(super) fn turn(nova: &mut Nova) {
    if !nova.see::<Changes>().waits.is_empty() {
        for (id, how) in nova.desk.signed_out() {
            let its = nova.my::<Changes>();
            if let Some(n) = its.waits.iter().position(|it| it.0 == id) {
                let then = its.waits.remove(n).1;
                then(nova, how);
            }
        }
    }
    let Some(it) = &nova.see::<Changes>().on else { return };
    let (terminal, clock, signs_in) = (it.terminal, nova.clock, it.signs_in);
    let is = info(nova, it.at, &it.agent).and_then(|it| it.signed_in);
    let gone = nova.desk.thing(terminal).is_some_and(|it| it.settled) || !terminal::runs(nova, terminal);
    let over = (gone || terminal::rests(nova, terminal)).then(|| it.over.unwrap_or(clock));
    // A slow program has not failed while its answer is still to come.
    let waits = nova.desk.checking(it.at, &Part::Agent(it.agent.clone())) || nova.desk.asks_agents(it.at);
    let late = over.is_some_and(|at| clock >= at + 2.0 * AGAIN) && !waits;
    let left = !it.seen && !nova.asks_or_does(it.yes.id());
    let is_out = over.is_some() && (is == Some(false) || !known::says_nobody(&it.agent));
    if signs_in && over.is_some() && is == Some(true) {
        return ends(nova, None);
    }
    // Only a talk says who is in, and none is opened between the two: what it said itself decides.
    if !signs_in && over.is_some() {
        let said = terminal::said(nova, terminal);
        let unsaid = !known::says_nobody(&it.agent) && (gone || went_wrong(&said));
        if unsaid || is_kept(&said) {
            let why = did_not_sign_out(&it.label, &said);
            return ends(nova, Some(why));
        }
    }
    // They pressed Cancel. What signs out is not stopped in the middle, and nobody signs in.
    if left && (signs_in || is_out) {
        return stops(nova);
    }
    if !signs_in && is_out {
        // Its terminal was closed: nothing can be typed there any more.
        return if gone { ends(nova, Some(OUT.into())) } else { new_one(nova) };
    }
    if late {
        let said = terminal::said(nova, terminal);
        let why = if signs_in {
            format!("Couldn't sign in to {}. {}", it.label, did_not_sign_in(&said))
        } else {
            did_not_sign_out(&it.label, &said)
        };
        return ends(nova, Some(why));
    }
    let just = over.is_some() && it.over.is_none();
    if it.over != over
        && let Some(it) = &mut nova.my::<Changes>().on
    {
        it.over = over;
    }
    if just {
        looks(nova);
        is_over(nova);
    }
}

fn new_one(nova: &mut Nova) {
    let Some(mut it) = nova.my::<Changes>().on.take() else { return };
    (it.signs_in, it.over) = (true, None);
    let (terminal, into, asks) = (it.terminal, it.into.clone(), known::signs_in_itself(&it.agent));
    // Somebody can have looked between the yes and the end of the command, and heard of the old one.
    if !known::says_nobody(&it.agent) {
        nova.act(|d| d.has_gone(it.at, &it.agent));
    }
    let line = format!("Sign in to {} in your browser", it.label);
    it.yes.says(nova, &line, (SHOW, Rc::new(move |nova: &mut Nova| shows(nova, terminal))));
    nova.my::<Changes>().on = Some(it);
    looks(nova);
    terminal::then(nova, terminal, into);
    // It asks there.
    if asks {
        shows(nova, terminal);
    }
}

/// Its command ends with its terminal, so nobody signs in later in a browser that is still open.
pub(super) fn shuts(nova: &mut Nova, terminal: ThingId) {
    if !terminal::is_theirs(nova, terminal) {
        nova.act(|d| {
            d.under_all(|d| d.settle(terminal, true));
            d.delete(terminal);
        });
    }
}

fn stops(nova: &mut Nova) {
    let Some(it) = nova.my::<Changes>().on.take() else { return };
    shuts(nova, it.terminal);
    nova.act(nova_desk::Desk::look_again);
    nova.tell_with(OUT, "Sign in", move |nova| go(nova, &it.into));
}

fn ends(nova: &mut Nova, wrong: Option<String>) {
    let Some(it) = nova.my::<Changes>().on.take() else { return };
    let good = wrong.is_none();
    if good || !it.seen {
        shuts(nova, it.terminal);
    }
    match (it.seen, wrong) {
        (false, wrong) => it.yes.ends(nova, wrong.map_or(Ok(()), Err)),
        (true, Some(why)) => nova.tell(why),
        (true, None) => nova.tell(format!("Signed in to {}", it.label)),
    }
    // Its models, and what is used of its plan, are those of the new one.
    nova.act(|d| {
        d.look_again();
        // It stayed in. Of some only a talk says so.
        if !it.signs_in {
            d.check(it.at, Part::Agent(it.agent.clone()));
        }
        if good {
            d.ask_plans();
        }
    });
    if let Some(thing) = it.then.filter(|_| good) {
        control::accounts::goes_on(nova, thing, &it.into);
    }
}
