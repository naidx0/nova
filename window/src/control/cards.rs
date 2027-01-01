//! "Set up": what is not set up yet, as cards. One stands large and is the next press. The others say how it is, and each has
//! the button that mends it. What stands here is asked of what is there (`nova_desk::steps`); nothing begins before a press.

use nova_desk::first::Could;
use nova_desk::steps::{ALL, How, Mark, Step, Steps};
use nova_desk::{Over, View, connected, known, services, works};
use nova_model::ThingId;
use stencil_ui::{Document, NodeId, ui};

use super::{List, Mine, connect, open};
use crate::news::News;
use crate::nova::Nova;
use crate::pages::{self, set_up};
use crate::press::press;
use crate::ribbon::Words;
use crate::start::Icon;
use crate::{devices, first, fresh, marks, over};

/// Seconds after the start until the disk and the system are asked, so that the first picture waits for neither.
const AFTER: f64 = 2.0;
/// And from one look to the next while the page is open.
const AGAIN: f64 = 1.0;

#[derive(Default)]
pub struct Cards {
    steps: Steps,
    chosen: Option<Step>,
    /// Another plan than the one of who is signed out.
    others: bool,
    /// Where a phone is sent to, in a build that has such a page.
    phone: Option<String>,
    /// What this computer does not allow yet, and whether it has anything to allow.
    allows: Option<bool>,
    begun: Option<f64>,
    looked: Option<f64>,
    seen: bool,
}

pub fn steps(nova: &Nova) -> &Steps {
    &nova.see::<Cards>().steps
}

/// The ribbon of the set up, as whole as it is: with each thing a strand comes to it.
pub(super) fn grows(doc: &mut Document, at: NodeId, words: Words, (some, all): (usize, usize)) -> NodeId {
    crate::ribbon::grows(doc, at, "start", words, some as f64 / all.max(1) as f64)
}

/// No start asks for it: it comes over its dark ground when all was looked at.
pub fn ribbon(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let far = nova.see::<Cards>().looked.map(|_| steps(nova).far());
    ui!(retain doc, at =>
        <div class="ribbon" aria-hidden="true">if let Some(far) = far { {|doc: &mut Document, at| grows(doc, at, Words::Beside, far)} }</div>
    )
}

/// Something of it that a new tab shows. For a session nothing is drawn.
pub fn changed(nova: &Nova, news: &News) -> bool {
    let new = |it: &nova_desk::Pane| matches!(it.view, View::New(_));
    news.own::<Cards>() && nova.desk.tab().is_some_and(|it| it.panes().iter().any(new))
}

/// The settings open here for who has begun nothing yet, and when something needs the person. Whoever works with Nova every
/// day finds a setting two presses away as before, and this page one press further with its number.
pub fn first(nova: &Nova) -> bool {
    match mark(nova) {
        Some(Mark::Calls) => true,
        Some(Mark::Open) => nova.desk.is_new(),
        None => false,
    }
}

pub fn mark(nova: &Nova) -> Option<Mark> {
    steps(nova).mark()
}

/// Before each picture.
pub(super) fn turn(nova: &mut Nova) -> Option<f64> {
    let seen = nova.desk.over() == Over::Settings && nova.see::<Mine>().0.borrow().list == List::SetUp;
    let (clock, it) = (nova.clock, nova.see::<Cards>());
    let due = match (it.begun, it.looked) {
        (None, _) => false,
        (_, None) => seen || it.begun.is_some_and(|at| clock - at >= AFTER),
        (_, Some(at)) => seen && (!it.seen || clock - at >= AGAIN),
    };
    if it.begun.is_none() {
        nova.my::<Cards>().begun = Some(clock);
    }
    if due {
        set_up::finds(nova);
        let phone = nova.see::<Mine>().0.borrow().connected.page().map(Into::into);
        let allows = over::rights::lacks(nova).map(|it| it.is_none());
        let it = nova.my::<Cards>();
        (it.phone, it.allows, it.looked) = (phone, allows, Some(clock));
    }
    if nova.see::<Cards>().seen != seen {
        let it = nova.my::<Cards>();
        (it.seen, it.chosen, it.others) = (seen, None, false);
    }
    if nova.desk.left_start() && agent(nova).0 == How::Done {
        nova.act(nova_desk::Desk::wants_agent);
    }
    // Whoever closed the line that offered it in an older Nova said "Not now".
    let mut kept = nova.desk.later_steps().clone();
    if works::answers_elsewhere(&nova.desk) {
        // Whoever works with the agents of another computer needs none here.
        kept.later(Step::Agent);
    }
    if pages::came(nova) == pages::Came::Asked {
        kept.later(Step::Bookmarks);
    }
    let steps = Steps::new(&kept, |step| how(nova, step));
    if nova.see::<Cards>().steps != steps {
        nova.my::<Cards>().steps = steps;
    }
    let it = nova.see::<Cards>();
    if seen { Some(clock + AGAIN) } else { it.looked.is_none().then(|| it.begun.unwrap_or(clock) + AFTER) }
}

fn agents(nova: &Nova) -> Option<&[nova_model::AgentInfo]> {
    nova.desk.agents_at(connected::here(&nova.desk)?)
}

/// Whose card it is: who can answer, else who could with a sign-in, else of whom nobody knows it.
fn agent(nova: &Nova) -> (How, Option<&nova_model::AgentInfo>) {
    use nova_model::health::Is;
    let Some(all) = agents(nova) else { return (How::Not, None) };
    let quiet = |it: &&nova_model::AgentInfo| it.signed_in.is_none() && known::says_who_in_a_talk(&it.name);
    let is = |is: Is| all.iter().filter(move |it| it.is() == is);
    if let Some(it) = is(Is::Good).find(|it| !quiet(it)) {
        return (How::Done, Some(it));
    }
    match first::comes(nova) {
        // It is here, and only its sign-in came to nothing.
        Some((name, true)) if first::did_not(nova).is_some() => {
            return (How::Calls, all.iter().find(|it| it.name == name));
        }
        Some((_, true)) => return (How::Calls, None),
        Some((name, false)) => return (How::Comes, all.iter().find(|it| it.name == name)),
        None => {}
    }
    if let Some(it) = is(Is::SignedOut).next() {
        return (How::Calls, Some(it));
    }
    match is(Is::Good).chain(is(Is::Wrong)).next() {
        Some(it) => (How::Unknown, Some(it)),
        None => (How::Open, None),
    }
}

fn how(nova: &Nova, step: Step) -> How {
    let d = &nova.desk;
    let done = |it: bool| if it { How::Done } else { How::Open };
    match step {
        Step::Agent => agent(nova).0,
        Step::Bookmarks => match pages::came(nova) {
            _ if set_up::reads(nova) => How::Comes,
            pages::Came::Yes => How::Done,
            _ if set_up::here(nova).next().is_none() => How::Not,
            _ => How::Open,
        },
        Step::Passwords if pages::signed::keeps_any(nova) => How::Done,
        Step::Passwords if set_up::has_passwords(nova) => How::Open,
        Step::Passwords => How::Not,
        Step::Services => done(d.fills().any(|it| it.1)),
        Step::Allows => nova.see::<Cards>().allows.map_or(How::Not, done),
        Step::Computer => done(d.own_computers().len() > 1),
        Step::Phone => {
            let here = connected::here(d).map(|at| d.devices_at(at)).unwrap_or_default();
            match here.iter().any(|it| it.name != "window") {
                true => How::Done,
                false if nova.see::<Cards>().phone.is_some() => How::Open,
                false => How::Not,
            }
        }
        // Who has begun one needs no card that says so.
        Step::Work => {
            if d.is_new() {
                How::Open
            } else {
                How::Not
            }
        }
    }
}

fn chooses(nova: &mut Nova, step: Step) {
    let it = nova.my::<Cards>();
    (it.chosen, it.others) = (Some(step), false);
    nova.later(|doc, _| {
        if let Some(it) = crate::press::drawn(doc, ".card-wide") {
            doc.scroll_into_view(it, stencil_ui::ScrollBlock::Nearest);
        }
    });
}

fn later(nova: &mut Nova, step: Step) {
    nova.act(|d| d.puts_off(step));
    nova.my::<Cards>().chosen = None;
    keeps_the_keys(nova);
}

/// The button that was pressed is gone. The next one that does something has the keys, and not nobody.
fn keeps_the_keys(nova: &mut Nova) {
    nova.later(|doc, _| {
        let first = ["#card-do", ".card-wide button", ".card-small button"];
        if let Some(it) = first.iter().find_map(|it| crate::press::drawn(doc, it)) {
            doc.focus(it);
        }
    });
}

/// The one press for it. `under`: the button, for what opens beside it.
fn does(nova: &mut Nova, step: Step, under: &str) {
    match step {
        Step::Agent => signs_in(nova),
        Step::Bookmarks => {
            set_up::takes_all(nova);
            keeps_the_keys(nova);
        }
        Step::Passwords => set_up::passwords_from(nova, under),
        Step::Services => connect::begin(nova),
        Step::Allows => {
            // The press asks for the first, and that page leads through the rest.
            if let Some(Some(what)) = over::rights::lacks(nova) {
                over::rights::asks(nova, what);
            }
            #[cfg(target_os = "macos")]
            open(nova, List::Computers);
        }
        Step::Computer => devices::offer(nova, None),
        Step::Phone => {
            let page = nova.see::<Cards>().phone.clone();
            devices::offer(nova, page);
        }
        Step::Work => chooses(nova, Step::Work),
    }
}

fn signs_in(nova: &mut Nova) {
    if first::comes(nova).is_some() && first::did_not(nova).is_none() {
        return first::goes_there(nova);
    }
    let name = agent(nova).1.map(|it| it.name.clone());
    match name.and_then(|name| nova.desk.plan_of(&name)) {
        Some(it) => first::begins(nova, it),
        None => chooses(nova, Step::Agent),
    }
}

/// Where what is done can be changed.
fn page_of(step: Step) -> List {
    match step {
        Step::Bookmarks | Step::Passwords => List::Browser,
        #[cfg(target_os = "macos")]
        Step::Allows => List::Computers,
        _ => List::Connected,
    }
}

fn name(nova: &Nova, step: Step) -> String {
    match step {
        Step::Agent => agent(nova).1.map_or_else(|| "Agent".into(), |it| it.label.clone()),
        Step::Bookmarks => "Bookmarks and sites".into(),
        Step::Passwords => "Passwords".into(),
        Step::Services => "Services".into(),
        Step::Allows => "What this Mac allows".into(),
        Step::Computer => "Computers".into(),
        Step::Phone => "Phone".into(),
        Step::Work => "First piece of work".into(),
    }
}

fn asks(nova: &Nova, step: Step) -> String {
    match step {
        Step::Agent => match agent(nova).1 {
            Some(it) if !nova.see::<Cards>().others => format!("Sign in to {}", it.label),
            _ if first::comes(nova).is_some_and(|it| it.1) => "It did not install".into(),
            _ => "Which plan do you have?".into(),
        },
        Step::Bookmarks => "Your bookmarks and sites".into(),
        Step::Passwords => "Your passwords".into(),
        Step::Services => "What you work with".into(),
        Step::Allows => "What this Mac allows".into(),
        Step::Computer => "Your other computer".into(),
        Step::Phone => "Your phone".into(),
        Step::Work => "What shall it do first?".into(),
    }
}

/// Of these nothing came, because something went wrong.
fn missing(nova: &Nova) -> Vec<&'static str> {
    set_up::here(nova).filter(|it| pages::misses_one(nova, it)).collect()
}

fn button(nova: &Nova, step: Step, how: How) -> &'static str {
    match step {
        Step::Bookmarks if !missing(nova).is_empty() => "Try again",
        Step::Agent if how == How::Open => "Choose",
        Step::Agent => "Sign in",
        Step::Bookmarks | Step::Passwords => "Bring over",
        Step::Services => "Connect",
        Step::Allows => "Allow",
        Step::Computer | Step::Phone => "Add",
        Step::Work => "Choose",
    }
}

/// What it is about, small: the agent, the browsers, the services, the computers.
fn signs(doc: &mut Document, at: NodeId, nova: &Nova, step: Step) -> NodeId {
    let d = &nova.desk;
    let of = |all: &[(&'static services::Service, bool)], on: bool| -> Vec<_> {
        all.iter().filter(|it| !on || it.1).take(4).map(|it| connect::mark(it.0)).collect()
    };
    let all: Vec<Icon> = match step {
        Step::Agent => match agent(nova).1 {
            Some(it) => vec![marks::agent(&it.name)],
            None => known::first_seven().take(3).map(|it| marks::agent(it.agent)).collect(),
        },
        Step::Bookmarks if set_up::has_signs(nova) => vec![],
        Step::Bookmarks => vec![Icon::Globe],
        Step::Passwords => vec![Icon::Key],
        Step::Services => {
            let all: Vec<_> = d.fills().collect();
            of(&all, all.iter().any(|it| it.1))
        }
        Step::Allows => vec![over::rights::SIGN],
        Step::Computer => d.own_computers().iter().take(4).map(|it| marks::computer(it.1.made)).collect(),
        Step::Phone => vec![Icon::Phone],
        Step::Work => vec![Icon::MessageSquare],
    };
    let browsers: Vec<_> = if all.is_empty() { set_up::here(nova).collect() } else { vec![] };
    ui!(retain doc, at =>
        <span class="card-signs">
            for (n, it) in all.into_iter().enumerate(), key = n { <i:{it}/> }
            for it in browsers, key = it { <i class="card-browser">{|doc: &mut Document, at| set_up::sign_at(doc, at, nova, it)}</i> }
        </span>
    )
}

/// On each new tab over the box, as long as something is left: how far it is, and the next thing with its one button. After
/// "Later", and where a window is low, a line says how much is left, and leads to all of it. Before all was looked at a Mac would
/// say "1 of 4" and then "2 of 5", so until then it says nothing.
pub fn on_tab(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let steps = steps(nova);
    let (some, all) = steps.far();
    // The box itself is where a first piece of work begins.
    let known = nova.see::<Cards>().looked.is_some();
    let next = steps.next(None).filter(|it| known && *it != Step::Work);
    let folded = nova.desk.set_up_is_folded();
    let id = format!("start-do-{thing}");
    ui!(retain doc, at =>
        <div class="start-place">
            for step in next.into_iter().filter(|_| !folded), key = "card" {
                <section class="start-card" aria-label="Set up">
                    {|doc: &mut Document, at| ribbon(doc, at, nova)}
                    <div class="start-words"><span class="start-far digits">{format!("Set up, {some} of {all}")}</span><h2 class="start-asks" role="status">{asks(nova, step)}</h2></div>
                    <div class="start-ways">
                        <button id={id.clone()} class="act main" on:click={press({ let id = id.clone(); move |n| goes(n, step, &id) })}>{button(nova, step, steps.how(step))}</button>
                        <button class="act bare start-later" on:click={press(|n| { n.act(nova_desk::Desk::folds_set_up); n.focus_box(); })}>"Later"</button>
                    </div>
                </section>
            }
            if next.is_some() {
                <button class="act bare start-line" on:click={press(|n| open(n, List::SetUp))}>{format!("Set up, {} left", all - some)}</button>
            }
        </div>
    )
}

/// From a new tab. What there is to choose among stands in the settings.
fn goes(nova: &mut Nova, step: Step, under: &str) {
    does(nova, step, under);
    if nova.see::<Cards>().chosen.is_some() {
        open(nova, List::SetUp);
    }
}

pub(super) fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let (steps, mine) = (steps(nova), nova.see::<Cards>());
    let next = steps.next(mine.chosen);
    // The plans stand there, and whoever has none of them finds the others in the list.
    let all = agent(nova).1.is_none() || mine.others;
    let small = ALL.into_iter().filter(|it| Some(*it) != next && steps.how(*it) != How::Not);
    ui!(retain doc, at =>
        <div class="cards">
            // Whoever does not see that another one stands there hears it.
            <p id="cards-next" class="heard" role="status">{next.map(|it| asks(nova, it)).unwrap_or_default()}</p>
            for step in next.into_iter(), key = step.key() {
                <section class="card-wide" aria-label={asks(nova, step)}>
                    <h3 class="card-head">{asks(nova, step)}</h3>
                    {|doc: &mut Document, at| wide(doc, at, nova, step)}
                    <div class="card-ends">
                        if step == Step::Agent && all { <button id="card-else" class="act bare" on:click={press(super::connected::all_agents)}>"Something else"</button> }
                        <button id="card-later" class="act bare" on:click={press(move |n| later(n, step))}>"Not now"</button>
                    </div>
                </section>
            }
            <div class="card-grid">
                for step in small, key = step.key() { <div class="card-place">{|doc: &mut Document, at| one(doc, at, nova, step, steps)}</div> }
            </div>
        </div>
    )
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, step: Step, steps: &Steps) -> NodeId {
    let (how, called) = (steps.how(step), name(nova, step));
    let lacks = matches!(how, How::Open | How::Calls);
    let all_done = steps.open() == 0;
    let says: String = match how {
        How::Comes if step == Step::Bookmarks => "Comes over".into(),
        How::Comes => "Comes".into(),
        How::Unknown => "Not known".into(),
        How::Calls if step == Step::Agent && first::did_not(nova).is_some() => "Not signed in yet".into(),
        How::Open if step == Step::Bookmarks => {
            missing(nova).first().map(|it| format!("{it} did not come")).unwrap_or_default()
        }
        _ => String::new(),
    };
    let word = button(nova, step, how);
    let id = format!("card-{}-do", step.key());
    let under = id.clone();
    ui!(retain doc, at =>
        <section id={format!("card-{}", step.key())} class="card-small" class:card-open={steps.is_open(step)}>
            <button class="card-whole" aria-label={called.clone()} on:click={press(move |n| if lacks { chooses(n, step) } else { open(n, page_of(step)) })}></button>
            {|doc: &mut Document, at| signs(doc, at, nova, step)}
            <span class="card-title fades">{&called}</span>
            <div class="card-line">
                <span class="card-says" role="status">{says}</span>
                if lacks || how == How::Unknown {
                    <button id={id} class="act" aria-label={format!("{word}, {called}")} on:click={press(move |n| does(n, step, &under))}>{word}</button>
                }
                if how == How::Done && all_done { <button class="act bare card-change" aria-label={format!("Change, {called}")} on:click={press(move |n| open(n, page_of(step)))}>"Change"</button> }
                if how == How::Done { <span class="card-tick" role="img" aria-label="Done"><i:check/></span> }
            </div>
        </section>
    )
}

/// A line of the wide one, with its button when it has one.
fn row(
    doc: &mut Document,
    at: NodeId,
    sign: impl Fn(&mut Document, NodeId) -> NodeId,
    name: &str,
    second: &str,
    word: Option<(Step, &'static str)>,
    ticks: bool,
) -> NodeId {
    ui!(retain doc, at =>
        <div class="card-row">
            <i class="card-row-sign">{|doc: &mut Document, at| sign(doc, at)}</i>
            <span class="card-row-words"><span class="card-row-name fades">{name}</span>if !second.is_empty() { <span class="card-row-second">{second}</span> }</span>
            if ticks { <span class="card-tick" role="img" aria-label="Done"><i:check/></span> }
            if let Some(it) = word { {|doc: &mut Document, at| white(doc, at, it)} }
        </div>
    )
}

fn white(doc: &mut Document, at: NodeId, (step, says): (Step, &'static str)) -> NodeId {
    ui!(retain doc, at => <button id="card-do" class="act main" on:click={press(move |n| does(n, step, "card-do"))}>{says}</button>)
}

fn icon(it: Icon) -> impl Fn(&mut Document, NodeId) -> NodeId {
    move |doc, at| ui!(retain doc, at => <i:{it}/>)
}

fn wide(doc: &mut Document, at: NodeId, nova: &Nova, step: Step) -> NodeId {
    let d = &nova.desk;
    let begins = Some((step, button(nova, step, How::Calls)));
    match step {
        Step::Agent => wide_agent(doc, at, nova),
        Step::Bookmarks => {
            let all: Vec<_> = set_up::here(nova).collect();
            // The button stands beside the one that it is about.
            let missing = missing(nova);
            let last = missing.first().or(all.last()).copied();
            ui!(retain doc, at => <div class="card-rows">
                for name in all.iter().copied(), key = name {
                    <div>{|doc: &mut Document, at| {
                        let (why, came) = match set_up::went(nova, name) {
                            set_up::Went::Wrong(why) => (why, false),
                            set_up::Went::Nothing if missing.contains(&name) => ("It did not come over", false),
                            it => ("", it == set_up::Went::Came),
                        };
                        let word = begins.filter(|_| last == Some(name));
                        row(doc, at, |doc, at| set_up::sign_at(doc, at, nova, name), name, why, word, came)
                    }}</div>
                }
            </div>)
        }
        Step::Passwords => {
            let from = set_up::here(nova).next().map(|it| format!("Opens {it}")).unwrap_or_default();
            row(doc, at, icon(Icon::Key), "Passwords", &from, begins, false)
        }
        Step::Services => {
            let all: Vec<_> = d.fills().map(|it| it.0.name.to_owned()).collect();
            row(doc, at, icon(Icon::Plug), "Mail, tasks and messages", &nova_desk::words::and(all), begins, false)
        }
        Step::Allows => {
            row(doc, at, icon(over::rights::SIGN), "See, press and listen", "Your Mac asks for each", begins, false)
        }
        Step::Computer => {
            let here = connected::here(d);
            let own = here.map(|at| {
                (d.nick(at), d.own_computers().iter().find(|it| it.0 == at).map(|it| marks::computer(it.1.made)))
            });
            ui!(retain doc, at => <div class="card-rows">
                if let Some((name, Some(sign))) = own { <div>{|doc: &mut Document, at| row(doc, at, icon(sign), &name, "This one", None, true)}</div> }
                <div>{|doc: &mut Document, at| row(doc, at, icon(marks::computer(Default::default())), "Your other computer", "", begins, false)}</div>
            </div>)
        }
        Step::Phone => row(doc, at, icon(Icon::Phone), "Your phone", "Its camera reads a picture here", begins, false),
        Step::Work => {
            ui!(retain doc, at => <div class="card-ideas">{|doc: &mut Document, at| fresh::ideas::draw(doc, at)}</div>)
        }
    }
}

/// The one that is here and signed out, else one press for each plan.
fn wide_agent(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let own = agent(nova).1.filter(|_| !nova.see::<Cards>().others);
    let stopped = own.is_none() && first::comes(nova).is_some_and(|it| it.1);
    let plans = nova.desk.plans_for_here();
    let second = |it: &nova_model::AgentInfo| match first::did_not(nova) {
        Some(_) => "Not signed in yet",
        None if known::signs_in_itself(&it.name) => "",
        None => "Opens your browser",
    };
    let free = &known::USES[known::USES.len() - 1];
    ui!(retain doc, at =>
        <div class="card-rows">
            if let Some(it) = own {
                <div class="card-row">
                    <i class="card-row-sign"><i:{marks::agent(&it.name)}/></i>
                    <span class="card-row-words"><span class="card-row-name fades">{&it.label}</span>if !second(it).is_empty() { <span class="card-row-second">{second(it)}</span> }</span>
                    <button id="card-other" class="act bare" on:click={press(|n| { n.my::<Cards>().others = true; keeps_the_keys(n); })}>"Another plan"</button>
                    {|doc: &mut Document, at| white(doc, at, (Step::Agent, "Sign in"))}
                </div>
            } else if stopped {
                <div class="card-row">
                    <span class="card-row-words"><span class="card-row-second">"The page where it began says why"</span></span>
                    <button id="card-do" class="act main" on:click={press(first::goes_there)}>"Show it"</button>
                </div>
            } else {
                <div class="card-plans">
                    for it in plans.iter(), key = it.agent.clone() { <div>{|doc: &mut Document, at| plan(doc, at, it, free)}</div> }
                </div>
                // Before the press, for afterwards it is too late to know.
                if plans.iter().any(Could::asks_what) { <p class="card-tells">{format!("With the free model, {}", free.says)}</p> }
                for it in plans.iter().filter(|it| known::has_free(&it.agent)), key = it.agent.clone() { <p class="card-tells">{format!("With {}, {}", it.name, first_small(known::learns(&it.agent)))}</p> }
            }
        </div>
    )
}

/// In the middle of a sentence.
fn first_small(says: &str) -> String {
    let mut all = says.chars();
    all.next().map_or_else(String::new, |it| it.to_lowercase().chain(all).collect())
}

fn plan(doc: &mut Document, at: NodeId, it: &Could, free: &'static known::Use) -> NodeId {
    let takes = it.asks_what();
    let one = if takes { it.clone().with(free) } else { it.clone() };
    // Without a plan of its own it goes by its name.
    let own = known::known(&it.agent).filter(|it| !known::has_free(it.agent)).map_or(&*it.name, |it| it.plan);
    ui!(retain doc, at =>
        <button id={format!("plan-{}", it.agent)} class="card-plan" on:click={press(move |n| first::begins(n, one.clone()))}>
            <i:{marks::agent(&it.agent)}/>
            <span class="card-plan-name">{if takes { "None yet" } else { own }}</span>
            if takes { <span class="card-row-second">"A free model, 400 MB"</span> }
            else if known::has_free(&it.agent) { <span class="card-row-second">{it.plan}</span> }
        </button>
    )
}
