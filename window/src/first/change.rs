//! The program of an agent keeps one sign-in, and another one is to take its place: it signs out and in by itself, behind one
//! question that says how that ended. Its terminal is seen only by who wants to see it. Which programs are so, their drivers
//! say: they have no further account, and a command to sign out.

use std::rc::Rc;

use nova_desk::first::{did_not_sign_in, did_not_sign_out};
use nova_desk::{View, known};
use nova_model::{AgentInfo, DoAccount, ThingId};

use super::{AGAIN, ASKS, back, go, looks};
use crate::float::{Ask, Yes};
use crate::marks;
use crate::nova::Nova;
use crate::start::Icon;
use crate::{control, terminal};

const AT_WORK: &str = "A session works with this account. Stop it, or wait until it is done";
const OUT: &str = "The old account is signed out";

#[derive(Default)]
struct Changes(Option<Change>);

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
    /// Since when its command is over, and since when it asks something.
    over: Option<f64>,
    asks: Option<f64>,
    /// It has asked for a while, so the way there says so.
    code: bool,
    /// The person looks at the terminal, and the question has gone for that.
    seen: bool,
    /// This session goes on with the new one.
    then: Option<ThingId>,
}

fn info<'a>(nova: &'a Nova, at: usize, agent: &str) -> Option<&'a AgentInfo> {
    nova.desk.agents_at(at)?.iter().find(|it| it.name == agent)
}

/// Whether nobody works with it. Else the person hears why it stays.
fn may(nova: &mut Nova, at: usize, agent: &str) -> bool {
    let works = nova.desk.is_at_work(at, agent);
    if works {
        nova.no_way(marks::agent(agent), AT_WORK);
    }
    !works
}

pub fn signs_out(nova: &mut Nova, at: usize, agent: &str, command: &str) {
    if !may(nova, at, agent) {
        return;
    }
    nova.shut_over();
    nova.act(|d| d.do_account(at, DoAccount::SignsOut { agent: agent.into() }));
    go(nova, command);
}

/// `then`: the session for whose sake it is.
pub fn asks(nova: &mut Nova, at: usize, agent: &str, then: Option<ThingId>) {
    // One is on its way already.
    if let Some(it) = &nova.see::<Changes>().0 {
        let terminal = it.terminal;
        return shows(nova, terminal);
    }
    let Some(label) = info(nova, at, agent).map(|it| it.label.clone()) else { return };
    if !may(nova, at, agent) {
        return;
    }
    let agent = agent.to_owned();
    nova.yes_or_no(Ask {
        sign: marks::agent(&agent),
        title: format!("Change the account of {label}?"),
        line: "The new one takes the place of this one".into(),
        yes: "Change",
        does: Box::new(move |nova, yes| begins(nova, (at, agent, label), then, yes)),
        ..Ask::default()
    });
}

fn begins(nova: &mut Nova, (at, agent, label): (usize, String, String), then: Option<ThingId>, yes: Yes) {
    // It may have begun to work while the question stood there.
    if nova.desk.is_at_work(at, &agent) {
        return yes.ends(nova, Err(AT_WORK.into()));
    }
    let commands = info(nova, at, &agent).and_then(|it| Some((known::signs_out(it)?, known::signs_in(it))));
    let Some((out, into)) = commands else { return yes.ends(nova, Err(did_not_sign_out(&label, &[]))) };
    nova.act(|d| d.do_account(at, DoAccount::SignsOut { agent: agent.clone() }));
    // Its terminal is a tab that nobody has to see.
    let front = nova.desk.front();
    let terminal = terminal::under(nova, out, &label);
    nova.act(|d| d.under_all(|d| d.go(front)));
    let (over, asks) = (None, None);
    let it =
        Change { at, agent, label, into, yes, terminal, signs_in: false, over, asks, code: false, seen: false, then };
    nova.my::<Changes>().0 = Some(it);
    looks(nova);
}

fn shows(nova: &mut Nova, terminal: ThingId) {
    if let Some(it) = &mut nova.my::<Changes>().0 {
        it.seen = true;
    }
    nova.shut_over();
    nova.act(|d| d.go(View::Thing(terminal)));
    nova.focus_box();
}

pub fn runs(nova: &Nova) -> bool {
    nova.see::<Changes>().0.is_some()
}

/// The person typed in its terminal, so it runs in another one.
pub(super) fn moves(nova: &mut Nova, from: ThingId, to: ThingId) {
    if nova.see::<Changes>().0.as_ref().is_some_and(|it| it.terminal == from)
        && let Some(it) = &mut nova.my::<Changes>().0
    {
        it.terminal = to;
    }
}

/// Which program is to say how it stands now, with its terminal. While a command runs nobody asks it, and one that says that
/// nobody is there only in a talk could bring up its sign-in with that.
pub(super) fn looks_at(nova: &Nova) -> Option<(String, ThingId)> {
    let it = nova.see::<Changes>().0.as_ref()?;
    let asks = it.over.is_some() && (it.signs_in || known::says_nobody(&it.agent));
    asks.then(|| (it.agent.clone(), it.terminal))
}

/// Before each picture.
pub(super) fn turn(nova: &mut Nova) {
    let Some(it) = &nova.see::<Changes>().0 else { return };
    let (terminal, clock, signs_in) = (it.terminal, nova.clock, it.signs_in);
    let is = info(nova, it.at, &it.agent).and_then(|it| it.signed_in);
    let gone = nova.desk.thing(terminal).is_some_and(|it| it.settled) || !terminal::runs(nova, terminal);
    let over = (gone || terminal::rests(nova, terminal)).then(|| it.over.unwrap_or(clock));
    let late = over.is_some_and(|at| clock >= at + 2.0 * AGAIN);
    let left = !it.seen && !nova.asks_or_does(it.yes.id());
    let is_out = over.is_some() && (is == Some(false) || !known::says_nobody(&it.agent));
    if signs_in && over.is_some() && is == Some(true) {
        return ends(nova, None);
    }
    // They pressed Cancel. What signs out is not stopped in the middle, and nobody signs in.
    if left && (signs_in || is_out) {
        return stops(nova);
    }
    if !signs_in && is_out && !gone {
        return new_one(nova);
    }
    if late {
        let said = terminal::said(nova, terminal);
        let why = if signs_in {
            format!("{} did not sign in. {}", it.label, did_not_sign_in(&said))
        } else {
            did_not_sign_out(&it.label, &said)
        };
        return ends(nova, Some(why));
    }
    let asks = terminal::asks(nova, terminal).then(|| it.asks.unwrap_or(clock));
    let code = it.code || signs_in && asks.is_some_and(|at| clock >= at + ASKS);
    let (just, news) = (over.is_some() && it.over.is_none(), code && !it.code);
    if (it.over, it.asks, it.code) != (over, asks, code)
        && let Some(it) = &mut nova.my::<Changes>().0
    {
        (it.over, it.asks, it.code) = (over, asks, code);
    }
    if news {
        says(nova, "I have a code");
    }
    if just {
        looks(nova);
        back(nova);
    }
}

fn says(nova: &mut Nova, aside: &str) {
    let Some(it) = nova.my::<Changes>().0.take() else { return };
    let terminal = it.terminal;
    it.yes.says(nova, "Sign in in your browser", (aside, Rc::new(move |nova: &mut Nova| shows(nova, terminal))));
    nova.my::<Changes>().0 = Some(it);
}

fn new_one(nova: &mut Nova) {
    let Some(it) = &mut nova.my::<Changes>().0 else { return };
    (it.signs_in, it.over, it.asks) = (true, None, None);
    let (terminal, into) = (it.terminal, it.into.clone());
    looks(nova);
    terminal::then(nova, terminal, into);
    says(nova, "Show what it says");
}

/// Its command ends with its terminal, so nobody signs in later in a browser that is still open.
fn shuts(nova: &mut Nova, terminal: ThingId) {
    if !terminal::is_theirs(nova, terminal) {
        nova.act(|d| {
            d.under_all(|d| d.settle(terminal, true));
            d.delete(terminal);
        });
    }
}

fn stops(nova: &mut Nova) {
    let Some(it) = nova.my::<Changes>().0.take() else { return };
    shuts(nova, it.terminal);
    nova.act(nova_desk::Desk::look_again);
    nova.tell_with(OUT, "Sign in", move |nova| go(nova, &it.into));
}

fn ends(nova: &mut Nova, wrong: Option<String>) {
    let Some(it) = nova.my::<Changes>().0.take() else { return };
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
        if good {
            d.ask_plans();
        }
    });
    if let Some(thing) = it.then.filter(|_| good) {
        control::accounts::goes_on(nova, thing, &it.into);
    }
}
