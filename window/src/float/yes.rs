//! The one small question in the middle of the window, for whatever is brought in or connected: what it is, yes or no. After
//! yes a tick, and it goes by itself. What went wrong is said in its place.

use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;

use nova_desk::Over;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::{Open, Top, Under};
use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, press, soon};
use crate::start::Icon;

pub(super) const NAME: &str = "Yes or no";
/// So long the tick stands there.
const TICK: f64 = 0.9;

pub struct Ask {
    /// Of what it comes from.
    pub sign: Icon,
    pub title: String,
    /// What it is, in one line. No sentence.
    pub line: String,
    /// What goes along with the yes. It is ticked, and one can take the tick away.
    pub along: Option<&'static str>,
    pub yes: &'static str,
    pub does: Box<dyn FnOnce(&mut Nova, Yes)>,
}

/// The person said yes. Whoever has it does what was asked and then says how it ended.
pub struct Yes {
    id: u64,
    pub along: bool,
}

impl Yes {
    pub fn ends(self, nova: &mut Nova, how: Result<(), String>) {
        let till = nova.clock + TICK;
        match (nova.my::<Asked>().all.iter_mut().find(|it| it.id == self.id), how) {
            (Some(it), Ok(())) => it.stands = Stands::Done(till),
            (Some(it), Err(why)) => it.stands = Stands::Wrong(why),
            // Closed while it was done.
            (None, Err(why)) => nova.tell(why),
            (None, Ok(())) => {}
        }
    }
}

enum Stands {
    Asks,
    Works,
    Done(f64),
    Wrong(String),
}

struct One {
    id: u64,
    ask: Ask,
    along: bool,
    stands: Stands,
}

/// Those that wait for the person, the one that is seen first.
#[derive(Default)]
pub(super) struct Asked {
    all: VecDeque<One>,
    last: u64,
    /// Where the keyboard was.
    from: Rc<Cell<Option<NodeId>>>,
}

impl Nova {
    pub fn yes_or_no(&mut self, ask: Ask) {
        asks(self, ask, Stands::Asks);
    }

    /// What was to come and cannot, in one sentence.
    pub fn no_way(&mut self, sign: Icon, why: impl Into<String>) {
        let ask =
            Ask { sign, title: String::new(), line: String::new(), along: None, yes: "", does: Box::new(|_, _| {}) };
        asks(self, ask, Stands::Wrong(why.into()));
    }
}

fn asks(nova: &mut Nova, ask: Ask, stands: Stands) {
    let its = nova.my::<Asked>();
    its.last += 1;
    its.all.push_back(One { id: its.last, along: ask.along.is_some(), ask, stands });
    shows(nova);
}

fn shows(nova: &mut Nova) {
    if !nova.see::<Top>().0.as_ref().is_some_and(|open| open.name == NAME) {
        let make = |doc: &mut Document, at, nova: &Nova| -> Box<dyn Area> { Box::new(Glass::new(doc, at, nova)) };
        nova.my::<Top>().0 = Some(Open { name: NAME, under: Under::Window, make: Rc::new(make) });
    }
}

/// It closed, however. The next one comes, or the keyboard is where it was.
pub(super) fn gone(nova: &mut Nova) {
    let its = nova.my::<Asked>();
    its.all.pop_front();
    let more = !its.all.is_empty();
    let from = if more { None } else { its.from.take() };
    nova.later(move |doc, _| {
        if more {
            soon(doc, shows);
        } else if let Some(from) = from.filter(|it| doc.contains(*it)) {
            doc.focus(from);
        }
    });
}

fn yes(nova: &mut Nova) {
    let Some(it) = nova.my::<Asked>().all.front_mut().filter(|it| matches!(it.stands, Stands::Asks)) else { return };
    it.stands = Stands::Works;
    let word = Yes { id: it.id, along: it.along };
    let does = std::mem::replace(&mut it.ask.does, Box::new(|_, _| {}));
    does(nova, word);
}

struct Glass {
    at: NodeId,
    /// What has the keyboard since it stands as it does.
    keyed: &'static str,
    goes: bool,
}

impl Glass {
    fn new(doc: &mut Document, at: NodeId, nova: &Nova) -> Self {
        doc.set_attr(at, "role", "alertdialog");
        doc.set_attr(at, "tabindex", "-1");
        // What was only pressed gives it to the box, as ever.
        let settings = nova.desk.over() != Over::Nothing;
        let from = doc.focused().filter(|it| settings || doc.matches(*it, ":focus-visible, input, textarea"));
        // The one after it comes while nothing has the keyboard.
        let was = &nova.see::<Asked>().from;
        was.set(was.get().or(from));
        Self { at, keyed: "", goes: false }
    }
}

impl Area for Glass {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.own::<Asked>() {
            return;
        }
        let Some(it) = nova.see::<Asked>().all.front() else { return };
        let (ask, works) = (&it.ask, matches!(it.stands, Stands::Works));
        let (done, wrong) = match &it.stands {
            Stands::Done(_) => (true, None),
            Stands::Wrong(why) => (false, Some(why)),
            _ => (false, None),
        };
        doc.set_attr(self.at, "aria-label", wrong.unwrap_or(&ask.title).clone());
        ui!(retain doc, self.at =>
            <div class="yes-all" class:is-done={done} on:keydown={|doc: &mut Document, ev: &mut Event| {
                // Enter is yes, also from the tick.
                if ev.key == Some(Key::Enter) && doc.matches(ev.target, "#yes-along, #yes-along *") {
                    ev.prevent();
                    ev.stop();
                    hand(doc, yes);
                }
                // A letter is not the start of what one wants to say while this waits for an answer.
                if matches!(ev.key, Some(Key::Char(_))) && !ev.mods.primary && !ev.mods.secondary {
                    ev.stop();
                }
            }}>
                <div class="yes-in">
                    <i class="yes-sign" aria-hidden="true"><i:{ask.sign}/></i>
                    if let Some(why) = wrong {
                        <p class="yes-title" role="alert">{why}</p>
                        <div class="yes-ways"><button id="yes-close" class="act large" on:click={press(Nova::shut_over)}>"Close"</button></div>
                    } else {
                        <h2 class="yes-title">{&ask.title}</h2>
                        if !ask.line.is_empty() { <p class="yes-line">{&ask.line}</p> }
                        if let Some(words) = ask.along {
                            <button id="yes-along" class="yes-along" role="checkbox" aria-checked={it.along.to_string()} disabled={works || done} on:click={press(|n| {
                                if let Some(it) = n.my::<Asked>().all.front_mut() { it.along = !it.along; }
                            })}><i class="yes-box">if it.along { <i:check/> }</i><span>{words}</span></button>
                        }
                        <div class="yes-ways">
                            <button id="yes" class="act large main" aria-busy={works.to_string()} disabled={works || done} on:click={press(yes)}>{ask.yes}</button>
                            <button id="yes-no" class="act large" disabled={done} on:click={press(Nova::shut_over)}>"Cancel"</button>
                        </div>
                    }
                </div>
                if done { <p class="yes-done" role="status"><i:done/><span>"Done"</span></p> }
            </div>
        );
        let keyed = match &it.stands {
            Stands::Asks => "#yes",
            Stands::Wrong(_) => "#yes-close",
            Stands::Works | Stands::Done(_) => ".yes-all",
        };
        if std::mem::replace(&mut self.keyed, keyed) != keyed {
            let node = doc.query_all_in(self.at, keyed).ok().and_then(|it| it.first().copied());
            doc.focus(node.filter(|_| keyed != ".yes-all").unwrap_or(self.at));
        }
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        let Some(One { stands: Stands::Done(till), .. }) = nova.see::<Asked>().all.front() else { return None };
        if nova.clock < *till {
            return Some(*till);
        }
        if !std::mem::replace(&mut self.goes, true) {
            soon(doc, Nova::shut_over);
        }
        None
    }
}
