//! What a Mac has to allow before Nova can see, press and listen, and the keys that bring it: one of the lists of the
//! settings. Nobody meets it before they want something that lacks one of these. All of it can be left out.

use nova_model::ThingId;
use nova_pages::May;
use nova_windows::Right;
use stencil_ui::{Document, NodeId, ui};

use super::{both, keep, keys, large, then};
use crate::control::{self, List};
use crate::news::News;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

/// So often, in seconds, it is looked whether the person has said yes in the settings of the system.
const LOOK: f64 = 1.0;
/// Who is back from there so long without a yes that holds may have met an answer that was given to an older Nova.
const STALE: f64 = 5.0;

/// Of all of them together.
pub const SIGN: Icon = ALL[0].2;

/// The last one stands there only when a page met it.
const ALL: [(Right, &str, Icon, &str, &str); 4] = [
    (Right::See, "see", Icon::Monitor, "See the screen", "To answer about what's there"),
    (Right::Press, "press", Icon::Pointer, "Press for me", "To do things in programs"),
    (Right::Listen, "listen", Icon::Mic, "Listen", "To write what you say"),
    (Right::Camera, "camera", Icon::Looks, "Camera", "For pages that you let use it"),
];

/// How it stands with one of them. None of these is silent.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Allow,
    /// Nobody can ask, and why.
    Cannot(String),
    Asked,
    /// The system says yes, but only to a Nova that starts now.
    OpensAgain,
    /// Asked, and back from the settings, and still no.
    Stale,
    Has,
}

/// Since the person pressed Allow.
#[derive(Clone, Copy, Default)]
struct Asked {
    /// They went to the settings of the system, and when they came back.
    left: bool,
    back: Option<f64>,
    anew: bool,
}

#[derive(Default)]
pub struct Page {
    here: bool,
    states: [State; 4],
    since: [Option<Asked>; 4],
    /// Somebody looks whether a Nova that starts now would have it.
    looks: bool,
    /// The person wants Nova to open again.
    pub opens_again: bool,
    /// Who could not go on without one of them.
    wants: Vec<(ThingId, Right)>,
    /// The keys were pressed while this stood there.
    pub(super) tried: bool,
    #[cfg(test)]
    pub pretend: [bool; 4],
    #[cfg(test)]
    pub pretend_shut: Vec<Right>,
    #[cfg(test)]
    pub pretend_anew: bool,
    #[cfg(test)]
    pub pretend_cannot: bool,
    #[cfg(test)]
    pub asked: Vec<Right>,
    #[cfg(test)]
    pub again: Vec<Right>,
    #[cfg(test)]
    pub opened: Vec<Right>,
}

pub fn has(nova: &Nova, what: Right) -> bool {
    #[cfg(test)]
    return nova.see::<Page>().pretend[what as usize];
    #[cfg(not(test))]
    {
        let _ = nova;
        nova_windows::allowed(what)
    }
}

/// The system has it shut, so that a page gets a no and nobody is asked.
fn shut(nova: &Nova, what: Right) -> bool {
    #[cfg(test)]
    return nova.see::<Page>().pretend_shut.contains(&what);
    #[cfg(not(test))]
    {
        let _ = nova;
        nova_windows::shut(what)
    }
}

pub fn shut_for_pages(nova: &Nova, what: May) -> bool {
    match what {
        May::Hear => shut(nova, Right::Listen),
        May::See => shut(nova, Right::Camera),
        _ => false,
    }
}

/// What comes next of the three that Nova wants of a Mac. None: this computer asks for none of them.
#[allow(clippy::option_option)]
pub fn lacks(nova: &Nova) -> Option<Option<Right>> {
    cfg!(target_os = "macos").then(|| [Right::See, Right::Press, Right::Listen].into_iter().find(|it| !has(nova, *it)))
}

/// From a page that was refused: to the line of what it wanted.
pub fn leads(nova: &mut Nova, what: May) {
    control::open(nova, List::Computers);
    nova.focus_on(format!("right-do-{}", if what == May::See { "camera" } else { "listen" }), None);
}

/// Only a press of the person comes here. A window that a program drives asks a Mac nothing.
pub fn asks(nova: &mut Nova, what: Right) {
    #[cfg(test)]
    nova.my::<Page>().asked.push(what);
    #[cfg(not(test))]
    if super::may("asks") {
        nova_windows::asks_for(what);
    }
    nova.my::<Page>().since[what as usize].get_or_insert_default();
    if nova.see::<Page>().here {
        both(|b| b.set.allows = true);
        keep();
    }
    states(nova);
}

/// The page of the system for another program than Nova. The person says yes there.
pub fn opens(nova: &mut Nova, what: Right) {
    #[cfg(test)]
    nova.my::<Page>().opened.push(what);
    #[cfg(not(test))]
    {
        let _ = nova;
        if super::may("asks") {
            nova_windows::opens_page(what);
        }
    }
}

/// The person pressed, because a yes in the settings does not hold.
fn asks_again(nova: &mut Nova, what: Right) {
    nova.my::<Page>().since[what as usize] = Some(Asked::default());
    #[cfg(test)]
    nova.my::<Page>().again.push(what);
    #[cfg(not(test))]
    if super::may("asks")
        && let Err(why) = nova_windows::asks_again(what)
    {
        nova.tell(why);
    }
    states(nova);
}

fn cannot(nova: &Nova, what: Right) -> Option<String> {
    #[cfg(test)]
    return (nova.see::<Page>().pretend_cannot && what == Right::Listen)
        .then(|| "Made without the words to ask.".into());
    #[cfg(not(test))]
    {
        let _ = nova;
        nova_windows::cannot_ask(what).map(Into::into)
    }
}

fn state(nova: &Nova, what: Right) -> State {
    if has(nova, what) {
        return State::Has;
    }
    if let Some(why) = cannot(nova, what) {
        return State::Cannot(why);
    }
    match nova.see::<Page>().since[what as usize] {
        // They were asked before, by whichever Nova it was.
        None if shut(nova, what) => State::Asked,
        None => State::Allow,
        Some(it) if it.anew => State::OpensAgain,
        Some(it) if it.back.is_some_and(|at| nova.clock - at >= STALE) => State::Stale,
        Some(_) => State::Asked,
    }
}

fn states(nova: &mut Nova) {
    let states = ALL.map(|it| state(nova, it.0));
    if nova.see::<Page>().states != states {
        nova.my::<Page>().states = states;
    }
}

/// The large window has the keyboard, or lost it, as when the settings of the system open.
pub fn focus(nova: &mut Nova, on: bool) {
    if nova.see::<Page>().since.iter().all(Option::is_none) {
        return;
    }
    let clock = nova.clock;
    for it in nova.my::<Page>().since.iter_mut().flatten() {
        if !on {
            (it.left, it.back) = (true, None);
        } else if it.left {
            it.back.get_or_insert(clock);
        }
    }
}

/// Asked of a new Nova, because this one would hear of it only when it starts again.
fn anew(nova: &mut Nova) {
    let page = nova.see::<Page>();
    if page.looks || page.states[0] == State::Has || page.since[0].is_none_or(|it| it.anew) {
        return;
    }
    #[cfg(test)]
    if page.pretend_anew {
        nova.my::<Page>().since[0].iter_mut().for_each(|it| it.anew = true);
    }
    #[cfg(not(test))]
    if super::may("asks") {
        nova.my::<Page>().looks = true;
        let post = nova.post();
        std::thread::spawn(move || {
            let yes = nova_windows::allowed_anew(Right::See);
            post.send(move |n| {
                let page = n.my::<Page>();
                page.looks = false;
                page.since[0].iter_mut().for_each(|it| it.anew = yes);
            });
        });
    }
}

/// An agent could not go on because this Mac does not allow it: its talk says so, with the way to this page.
pub fn wants(nova: &mut Nova, thing: ThingId, what: Right) {
    if !has(nova, what) && !nova.see::<Page>().wants.contains(&(thing, what)) {
        nova.my::<Page>().wants.push((thing, what));
    }
}

pub fn changed(news: &News) -> bool {
    news.own::<Page>()
}

/// To the first line there that asks for something.
pub fn to_what_lacks(nova: &mut Nova) {
    control::to_row(nova, List::Computers, false, ".right-line button".into());
}

/// Over the box of that talk.
pub fn line(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let what = nova.see::<Page>().wants.iter().find(|it| it.0 == thing && !has(nova, it.1)).map(|it| it.1);
    ui!(retain doc, at =>
        <div class="lacks-place">
            if let Some(what) = what {
                <div class="lacks" role="status"><i:{if what == Right::See { Icon::Monitor } else { Icon::Pointer }}/>
                    <span class="fades lacks-says right-says">{if what == Right::See { "This Mac does not show Nova the screen yet" } else { "This Mac does not let Nova press in programs yet" }}</span>
                    <div class="lacks-acts">
                        <button class="act main right-shows" on:click={press(to_what_lacks)}>"Allow it"</button>
                        <button class="act bare" on:click={press(move |n| n.my::<Page>().wants.retain(|it| it.0 != thing))}>"Not now"</button>
                    </div>
                </div>
            }
        </div>
    )
}

/// Nova starts. A Mac opens it anew for a yes, and whoever was at that finds the page again.
pub fn again(nova: &mut Nova) {
    if cfg!(target_os = "macos") && both(|b| b.set.allows) {
        to_what_lacks(nova);
    }
}

/// From the small window, when something is missing.
pub fn shows(nova: &mut Nova) {
    then(nova, |_, host| large(host, to_what_lacks));
}

/// The page is in front of the person, so the keys are tried there.
pub(super) fn tries(nova: &mut Nova) {
    if nova.see::<Page>().here {
        nova.my::<Page>().tried = true;
    }
}

/// Before each picture. A yes in the system is seen without a press.
pub fn turn(nova: &mut Nova, here: bool) -> Option<f64> {
    if here {
        if !nova.see::<Page>().here {
            nova.my::<Page>().here = true;
        }
        anew(nova);
        states(nova);
        both(|b| b.tries = true);
        return Some(nova.clock + LOOK);
    }
    if nova.see::<Page>().here {
        (nova.my::<Page>().here, nova.my::<Page>().tried) = (false, false);
        both(|b| (b.tries, b.set.allows) = (false, false));
        keep();
    }
    None
}

/// The one press that leads on from there.
fn says(state: &State) -> Option<&'static str> {
    match state {
        State::Has | State::Cannot(_) => None,
        State::Allow => Some("Allow"),
        State::Asked => Some("Open System Settings"),
        State::OpensAgain => Some("Open Nova again"),
        State::Stale => Some("Ask the Mac again"),
    }
}

pub const ALLOWS: &str = "What Nova may do";

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let Page { states, tried, .. } = nova.see::<Page>();
    let on = both(|b| b.set.on);
    ui!(retain doc, at =>
        <div>
            <h3 class="head centre-head">{ALLOWS}</h3>
            for (i, (what, key, icon, name, about)) in ALL.into_iter().enumerate().filter(|(i, it)| it.0 != Right::Camera || states[*i] != State::Allow), key = key {
                <div id={format!("right-{key}")} class="settings-line settings-told right-line" class:has={states[i] == State::Has}>
                    <i:{icon} class="right-sign"/>
                    <span class="right-name">{name}<span class="settings-about" role="status">{match &states[i] {
                        State::Allow | State::Has => about,
                        State::Cannot(why) => why,
                        State::Asked => "Asked. Switch it on in System Settings",
                        State::OpensAgain => "On, but this Nova has to open again",
                        State::Stale => "Still no. Your Mac may remember an older Nova",
                    }}</span></span>
                    if states[i] == State::Has { <span class="right-tick" role="img" aria-label="Allowed"><i:check/></span> }
                    if let Some(says) = says(&states[i]) {
                        <button id={format!("right-do-{key}")} class="act" class:main={states[i] == State::OpensAgain} aria-label={format!("{says}: {name}")} on:click={press(move |n| match state(n, what) {
                            State::OpensAgain => n.my::<Page>().opens_again = true,
                            State::Stale => asks_again(n, what),
                            _ => asks(n, what),
                        })}>{says}</button>
                    }
                </div>
            }
            <h3 class="head centre-head">"From any program"</h3>
            <div>{|doc: &mut Document, at| keys::line(doc, at, nova)}</div>
            if on {
                <div id="right-try" class="settings-line right-line settings-is" class:has={*tried}><span>{if *tried { "That was it" } else { "Press them once to try" }}</span>
                    if *tried { <span class="right-tick" role="img" aria-label="Done"><i:check/></span> }
                </div>
            }
        </div>
    )
}
