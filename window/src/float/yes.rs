//! The one small question, for whatever is brought in, connected or given away: what it is, yes or no. It stands at what was
//! pressed for it, and in the middle of the window when nobody pressed. After yes a tick, and it goes by itself. What went wrong
//! is said in its place.

use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;

use nova_desk::Over;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::by::By;
use super::picks::{self, Picks};
use super::{Open, Top, Under};
use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, press, soon, taken, typing};
use crate::start::Icon;

pub(super) const NAME: &str = "Confirm";
/// So long the tick stands there.
const TICK: f64 = 0.9;

pub struct Ask {
    /// Of what it comes from.
    pub sign: Icon,
    pub title: String,
    /// What it is, in one line. No sentence.
    pub line: String,
    /// The line says what was wrong with the last answer.
    pub bad: bool,
    /// What starts on this computer, all of it.
    pub code: Option<String>,
    /// Yes needs these words.
    pub writes: Option<Writes>,
    /// Where one finds what is to be written.
    pub aside: Option<(String, Rc<dyn Fn(&mut Nova)>)>,
    /// What goes along with the yes. It is ticked, and one can take the tick away.
    pub along: Option<&'static str>,
    /// Several things, of which one can leave some out. Yes says how many go, and none is no yes.
    pub picks: Option<Picks>,
    pub yes: &'static str,
    /// A no that means something of its own, and what is done then. Closed without an answer is none.
    pub no: Option<(&'static str, Rc<dyn Fn(&mut Nova)>)>,
    /// It comes without a press, so the keyboard stands on none of its answers: an Enter that was meant for something else is no
    /// yes and no no.
    pub by_itself: bool,
    /// Yes deletes for good, costs something, gives rights or hands something out. The keyboard stands on the no, so that a quick
    /// Enter does none of it.
    pub grave: bool,
    pub does: Box<dyn FnOnce(&mut Nova, Yes)>,
}

impl Default for Ask {
    fn default() -> Self {
        Self {
            sign: Icon::Globe,
            title: String::new(),
            line: String::new(),
            bad: false,
            code: None,
            writes: None,
            aside: None,
            along: None,
            picks: None,
            yes: "",
            no: None,
            by_itself: false,
            grave: false,
            does: Box::new(|_, _| {}),
        }
    }
}

pub struct Writes {
    pub name: &'static str,
    /// Nobody reads it from the screen.
    pub secret: bool,
}

/// The person said yes. Whoever has it does what was asked and then says how it ended.
pub struct Yes {
    id: u64,
    pub along: bool,
    /// What was written there, if something was to be.
    pub words: String,
    /// What there was to leave out, as it stood when they said it.
    pub picks: Picks,
}

impl Yes {
    pub fn id(&self) -> u64 {
        self.id
    }

    /// One more question in the same place.
    pub fn asks(self, nova: &mut Nova, ask: Ask) {
        if let Some(it) = nova.my::<Asked>().all.iter_mut().find(|it| it.id == self.id) {
            (it.along, it.ask, it.stands, it.typed) = (ask.along.is_some(), ask, Stands::Asks, false);
            it.turn += 1;
        }
    }

    /// The same question, for the answer was wrong. What they wrote stands there still.
    pub fn asks_again(self, nova: &mut Nova, ask: Ask) {
        if let Some(it) = nova.my::<Asked>().all.iter_mut().find(|it| it.id == self.id) {
            (it.ask, it.stands) = (ask, Stands::Asks);
        }
    }

    /// What the person does meanwhile, and where they see more of it. It goes on.
    pub fn says(&self, nova: &mut Nova, line: &str, aside: (&str, Rc<dyn Fn(&mut Nova)>)) {
        if let Some(it) = nova.my::<Asked>().all.iter_mut().find(|it| it.id == self.id) {
            it.ask.line = line.into();
            it.ask.aside = Some((aside.0.into(), aside.1));
            it.stands = Stands::Goes;
        }
    }

    /// It goes on somewhere else, which this would cover.
    pub fn leaves(self, nova: &mut Nova) {
        if nova.see::<Asked>().all.front().is_some_and(|it| it.id == self.id) {
            nova.shut_over();
        }
    }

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
    /// The same, and what stands beside it can be pressed.
    Goes,
    Done(f64),
    Wrong(String),
}

struct One {
    id: u64,
    ask: Ask,
    /// What was pressed for it.
    by: Option<By>,
    along: bool,
    stands: Stands,
    /// Something stands in its field.
    typed: bool,
    /// Counts the questions in this place.
    turn: u32,
}

/// Those that wait for the person, the one that is seen first.
#[derive(Default)]
pub(super) struct Asked {
    all: VecDeque<One>,
    last: u64,
    /// Where the keyboard was.
    from: Rc<Cell<Option<NodeId>>>,
    /// The one before was for this, and it closed by a press beside it: the keyboard is where that was.
    beside: bool,
}

impl Asked {
    pub(super) fn picks(&mut self) -> Option<&mut Picks> {
        self.all.front_mut()?.ask.picks.as_mut()
    }
}

impl Nova {
    /// Its number is for whoever takes the question back or wants to know whether it still stands.
    pub fn yes_or_no(&mut self, ask: Ask) -> u64 {
        asks(self, ask, Stands::Asks)
    }

    /// What is asked in there comes without a press.
    pub fn asks_by_itself(&mut self, does: impl FnOnce(&mut Self)) {
        let last = self.see::<Asked>().last;
        does(self);
        if self.see::<Asked>().last > last {
            self.my::<Asked>().all.iter_mut().filter(|it| it.id > last).for_each(|it| it.ask.by_itself = true);
        }
    }

    /// Nobody said yes or no to it so far.
    pub fn still_asks(&self, id: u64) -> bool {
        self.see::<Asked>().all.iter().any(|it| it.id == id && matches!(it.stands, Stands::Asks))
    }

    /// Some question stands there.
    pub fn asks_something(&self) -> bool {
        !self.see::<Asked>().all.is_empty()
    }

    /// It is there, also while what was said yes to is done.
    pub fn asks_or_does(&self, id: u64) -> bool {
        self.see::<Asked>().all.iter().any(|it| it.id == id)
    }

    /// Whoever wanted something gave up, so there is nothing to answer.
    pub fn asks_no_more(&mut self, id: u64) {
        match self.see::<Asked>().all.iter().position(|it| it.id == id) {
            Some(0) => self.shut_over(),
            Some(at) => _ = self.my::<Asked>().all.remove(at),
            None => {}
        }
    }

    /// What was to come and cannot, in one sentence.
    pub fn no_way(&mut self, sign: Icon, why: impl Into<String>) {
        asks(self, Ask { sign, ..Ask::default() }, Stands::Wrong(why.into()));
    }
}

fn asks(nova: &mut Nova, ask: Ask, stands: Stands) -> u64 {
    let by = nova.by();
    let its = nova.my::<Asked>();
    its.last += 1;
    let id = its.last;
    its.all.push_back(One { id, along: ask.along.is_some(), ask, by, stands, typed: false, turn: 0 });
    shows(nova);
    id
}

fn shows(nova: &mut Nova) {
    if !nova.see::<Top>().0.as_ref().is_some_and(|open| open.name == NAME) {
        let make = |doc: &mut Document, at, nova: &Nova| -> Box<dyn Area> { Box::new(Glass::new(doc, at, nova)) };
        let by = nova.see::<Asked>().all.front().and_then(|it| it.by.clone());
        nova.my::<Top>().0 =
            Some(Open { name: NAME, under: by.map_or(Under::Window, Under::Pressed), make: Rc::new(make) });
    }
}

/// It closed, however. The next one comes, or the keyboard is at what was pressed, or else where it was.
pub(super) fn gone(nova: &mut Nova) {
    let its = nova.my::<Asked>();
    let by = its.all.pop_front().and_then(|it| it.by);
    let (more, beside) = (!its.all.is_empty(), std::mem::take(&mut its.beside));
    let from = if more { None } else { its.from.take() };
    nova.later(move |doc, _| {
        if more {
            return soon(doc, shows);
        }
        if beside {
            return;
        }
        let pressed = by.and_then(|it| it.stands(doc));
        pressed.into_iter().for_each(|it| doc.focus(it));
        if pressed.is_none() || doc.focused() != pressed {
            from.filter(|it| doc.contains(*it)).into_iter().for_each(|it| doc.focus(it));
        }
    });
}

/// A press beside it is a no, and that press says where the keyboard is from now on.
pub(super) fn beside(nova: &mut Nova) {
    if nova.see::<Top>().0.as_ref().is_some_and(|open| open.name == NAME) {
        nova.quiet::<Asked>().beside = true;
    }
}

/// It stays although what it stood at is gone: it was answered, or something is written in it.
pub(super) fn stays(nova: &Nova) -> bool {
    nova.see::<Asked>().all.front().is_some_and(|it| it.typed || !matches!(it.stands, Stands::Asks))
}

/// A yes on the sheet that is here, with what stands in its field.
fn says(doc: &mut Document, at: NodeId) {
    let field = doc.query_all_in(at, "#yes-field").ok().and_then(|it| it.first().copied());
    let words = field.map(|it| doc.input_value(it).trim().to_owned()).unwrap_or_default();
    hand(doc, move |n| yes(n, words));
}

fn yes(nova: &mut Nova, words: String) {
    let Some(it) = nova.my::<Asked>().all.front_mut().filter(|it| matches!(it.stands, Stands::Asks)) else { return };
    let picks = it.ask.picks.clone();
    if it.ask.writes.is_some() && words.is_empty() || picks.as_ref().is_some_and(|it| it.on().is_empty()) {
        return;
    }
    it.stands = Stands::Works;
    let word = Yes { id: it.id, along: it.along, words, picks: picks.unwrap_or_default() };
    let does = std::mem::replace(&mut it.ask.does, Box::new(|_, _| {}));
    does(nova, word);
}

struct Glass {
    at: NodeId,
    /// What has the keyboard since it stands as it does.
    keyed: (&'static str, u32),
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
        Self { at, keyed: ("", 0), goes: false }
    }
}

impl Area for Glass {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.own::<Asked>() {
            return;
        }
        let Some(it) = nova.see::<Asked>().all.front() else { return };
        let at = self.at;
        let (ask, works) = (&it.ask, matches!(it.stands, Stands::Works | Stands::Goes));
        let still = matches!(it.stands, Stands::Works | Stands::Done(_));
        let none = ask.picks.as_ref().is_some_and(|it| it.on().is_empty());
        let many = ask.picks.as_ref().map(|it| it.change());
        let (empty, turn) = (ask.writes.is_some() && !it.typed || none, it.turn);
        let goes = many.filter(|it| *it > 0).map_or_else(|| ask.yes.into(), |many| format!("{} {many}", ask.yes));
        let (done, wrong) = match &it.stands {
            Stands::Done(_) => (true, None),
            Stands::Wrong(why) => (false, Some(why)),
            _ => (false, None),
        };
        doc.set_attr(self.at, "aria-label", wrong.unwrap_or(&ask.title).clone());
        ui!(retain doc, self.at =>
            <div class="yes-all" class:is-done={done} on:keydown={move |doc: &mut Document, ev: &mut Event| {
                // Enter is yes, also from the tick.
                if ev.key == Some(Key::Enter) && doc.matches(ev.target, "#yes-field, #yes-along, #yes-along *") {
                    taken(ev);
                    says(doc, at);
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
                        if !ask.line.is_empty() { <p class="yes-line" class:wrong={ask.bad} role={ask.bad.then_some("alert")}>{&ask.line}</p> }
                        if let Some(code) = &ask.code { <code class="yes-code scrolls soft-end">{code}</code> }
                        if let Some(it) = &ask.writes {
                            for name in [it.name], key = turn {
                                <input id="yes-field" class="types" type={if it.secret { "password" } else { "text" }} autocomplete="off" placeholder={name} aria-label={name} disabled={works || done}
                                    on:input={|doc: &mut Document, ev: &mut Event| typing(doc, ev, |n, text| {
                                        if let Some(it) = n.my::<Asked>().all.front_mut() { it.typed = !text.trim().is_empty(); }
                                    })}/>
                            }
                        }
                        if let Some((words, does)) = &ask.aside {
                            <button id="yes-aside" class="act bare" disabled={still} on:click={press({ let does = Rc::clone(does); move |n| does(n) })}>{words}</button>
                        }
                        if let Some(words) = ask.along {
                            <button id="yes-along" class="yes-along" role="checkbox" aria-checked={it.along.to_string()} disabled={works || done} on:click={press(|n| {
                                if let Some(it) = n.my::<Asked>().all.front_mut() { it.along = !it.along; }
                            })}><i class="yes-box">if it.along { <i:check/> }</i><span>{words}</span></button>
                        }
                        if let Some(picks) = &ask.picks { {|doc: &mut Document, at| picks::draw(doc, at, picks, works || done)} }
                        <div class="yes-ways">
                            <button id="yes" class="act large main" aria-busy={works.to_string()} disabled={works || done || empty} on:click={move |doc: &mut Document, ev: &mut Event| {
                                // The second press of two at once is for the question before this one.
                                if ev.clicks < 2 { says(doc, at) }
                            }}>{&goes}</button>
                            <button id="yes-no" class="act large" disabled={done} on:click={press({
                                let does = ask.no.as_ref().map(|it| Rc::clone(&it.1));
                                move |n| {
                                    does.iter().for_each(|does| does(n));
                                    n.shut_over();
                                }
                            })}>{ask.no.as_ref().map_or("Cancel", |it| it.0)}</button>
                        </div>
                    }
                </div>
                if done { <p class="yes-done" role="status"><i:done/><span>"Done"</span></p> }
            </div>
        );
        let keyed = match &it.stands {
            // None of its answers is to be given by an Enter that was meant for something else.
            Stands::Asks if ask.by_itself => ".yes-all",
            Stands::Asks if ask.writes.is_some() => "#yes-field",
            Stands::Asks if ask.grave => "#yes-no",
            Stands::Asks => "#yes",
            Stands::Wrong(_) => "#yes-close",
            Stands::Works | Stands::Goes | Stands::Done(_) => ".yes-all",
        };
        if std::mem::replace(&mut self.keyed, (keyed, turn)) != (keyed, turn) {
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
