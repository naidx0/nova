//! Two quiet lines. At the bottom the ways to the settings, to the connections and to the page Usage, and at the right each plan
//! with what is used of it, and how busy the computer is. Under the box of each session where that one is: its computer, its
//! folder, the branch there and how full its context is. The pointer on
//! one says what it is made of, a press opens more of it, and a right press on the line chooses what it shows.

mod card;
mod ground;
mod list;
mod more;
mod sheet;
pub(crate) use sheet::{NAME as ACTIVITY, anchor};
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::thread;

use nova_desk::{Absent, Command, Fact, Number, Over, Reach, Show, View, load_words, percent, size, speed, words};
use nova_host::load::Clock;
use nova_model::{ThingId, Up, changes::AskChanges, health::Load};
use stencil_ui::{Document, Event, Key, NodeId, Sheet, sheet, ui};

use crate::areas::Area;
use crate::chart::{Line, Part, Plot, Read};
use crate::control::{self, connected};
use crate::float::{self, Under};
use crate::news::News;
use crate::nova::{HERE, Nova};
use crate::press::{choice, hand, press, soon, taken};
use crate::start::Icon;
use crate::talk::projects;
use crate::{changes, marks, setup, signs};

pub const SHEET: Sheet = sheet!("foot.css");

/// Seconds from one look at the computer to the next, while the sheet is open.
const EVERY: f64 = 2.0;
/// Looks without a number that are made again soon.
const TRIES: u8 = 8;
/// Narrower than this only what the person pays for has room.
pub const ROOMY: f32 = 760.0;
/// So many seconds a number of another computer may be old when one comes back to it, until the next one is there.
const FRESH: f64 = 10.0;
const MINUTE: f64 = 60.0;
/// So many seconds a drawing goes back.
const PAST: f64 = 5.0 * MINUTE;
/// Looks further apart than this have a hole between them. The slowest come every 20 s.
const APART: f64 = 30.0;
/// Nova itself, its pages, and all that its agents run.
const OURS: &str = "Nova and its agents";
const ASKED: [Fact; 4] = [Fact::Processor, Fact::Memory, Fact::Disk, Fact::Network];

/// How busy each computer was, by its road, and when that was said. This one is looked at here; another one says it as
/// long as somebody sees it.
#[derive(Default)]
pub struct Busy {
    pub all: HashMap<String, (f64, Load)>,
    /// The road to the one that says it now.
    from: Option<String>,
    /// The last minutes of the one in front. Noted with each look and drawn only in a card, so it is no news.
    past: RefCell<(String, VecDeque<Sample>)>,
    /// How often one did.
    #[cfg(test)]
    pub came: usize,
}

impl Busy {
    pub fn of(&self, road: &str) -> Option<&Load> {
        self.all.get(road).map(|(_, it)| it)
    }

    fn note(&self, road: &str, now: f64, load: Load, ours: Option<[f32; 2]>) {
        let (of, all) = &mut *self.past.borrow_mut();
        if of != road {
            (*of, *all) = (road.into(), VecDeque::new());
        }
        while all.front().is_some_and(|it| now - it.at > PAST) {
            all.pop_front();
        }
        all.push_back(Sample { at: now, load, ours });
    }

    /// Bytes that came in and went out in the last minute. Nothing before a whole one was seen.
    fn minute(&self, road: &str) -> Option<[f32; 2]> {
        let (of, all) = &*self.past.borrow();
        let last = all.back().filter(|_| of == road)?.at;
        let from = last - MINUTE;
        (all.front()?.at <= from).then(|| {
            let spans = all.iter().zip(all.iter().skip(1)).filter(|it| it.1.at > from);
            spans.fold([0.0; 2], |sum, (a, b)| {
                let time = (b.at - a.at.max(from)) as f32;
                [sum[0] + b.load.net[0] * time, sum[1] + b.load.net[1] * time]
            })
        })
    }

    /// The last minutes as a drawing: how much of the computer was in use, and of that what Nova took, as far as somebody
    /// asked. Nothing for a number that has none. After one look its place is there, so that a card does not grow under
    /// the pointer.
    fn plot(&self, road: &str, fact: Fact, whole: bool) -> Option<Plot> {
        let (of, all) = &*self.past.borrow();
        let last = *all.back().filter(|_| of == road)?;
        let says = match fact {
            Fact::Processor => percent,
            Fact::Memory => size,
            Fact::Network => speed,
            _ => return None,
        };
        let value = move |it: &Load| match fact {
            Fact::Processor => it.busy,
            Fact::Memory => it.used,
            _ => it.net[0] + it.net[1],
        };
        let mut samples: Vec<Option<Sample>> = vec![];
        for it in all.iter().filter(|it| last.at - it.at <= PAST) {
            // While the window was away nobody looked, and a line across that time would be made up.
            if samples.last().copied().flatten().is_some_and(|was| it.at - was.at > APART) {
                samples.push(None);
            }
            samples.push(Some(*it));
        }
        let peak = samples.iter().flatten().map(|it| value(&it.load)).fold(0.0, f32::max);
        let top = match fact {
            Fact::Processor => 1.0,
            Fact::Memory => last.load.all.max(0.1),
            _ => peak.max(1e5),
        };
        let mut before = 0.0;
        let at = samples
            .iter()
            .map(|it| {
                before = it.map_or(before, |it| 1.0 - (last.at - it.at) / PAST);
                before
            })
            .collect();
        let main = samples.iter().map(|it| Some(f64::from(value(&it.as_ref()?.load)))).collect();
        let ours = move |it: &Sample| match fact {
            Fact::Processor => Some(it.ours?[0].min(it.load.busy)),
            Fact::Memory => Some(it.ours?[1].min(it.load.used)),
            _ => None,
        };
        let part: Vec<_> = samples.iter().map(|it| Some(f64::from(ours(it.as_ref()?)?))).collect();
        let mut lines = vec![Line { values: main, ..Line::default() }];
        if part.iter().any(Option::is_some) {
            lines.push(Line { values: part, part: true, ..Line::default() });
        }
        let reads = move |n: usize| {
            let Some(it) = samples[n] else { return Read::default() };
            let ago = (last.at - it.at).round();
            Read {
                when: match ago {
                    0.0 => "Now".into(),
                    it if it < MINUTE => format!("{it:.0} s ago"),
                    it => format!("{:.0} min {:02.0} s ago", (it / MINUTE).floor(), it % MINUTE),
                },
                says: says(value(&it.load)),
                parts: ours(&it)
                    .map(|it| Part { icon: None, ink: "", name: OURS.into(), says: says(it) })
                    .into_iter()
                    .collect(),
                ..Read::default()
            }
        };
        let line = |v: f32| (f64::from(v), says(v));
        Some(Plot {
            name: format!("The last {:.0} minutes", PAST / MINUTE),
            high: if whole { 116 } else { 38 },
            of: format!("{road} {fact:?}"),
            long: PAST,
            now: last.at,
            at,
            lines,
            top: f64::from(top),
            grid: match fact {
                _ if !whole => vec![],
                Fact::Network => vec![line(top)],
                _ => vec![line(top / 2.0), line(top)],
            },
            names: if whole { vec![(0.0, "5 min ago".into()), (1.0, "Now".into())] } else { vec![] },
            reads: whole.then(|| Rc::new(reads) as Rc<dyn Fn(usize) -> Read>),
        })
    }

    /// The most in these minutes.
    fn peak(&self, road: &str, fact: Fact) -> Option<String> {
        let (of, all) = &*self.past.borrow();
        let all = all.iter().filter(|_| of == road);
        match fact {
            Fact::Processor => all.map(|it| it.load.busy).reduce(f32::max).map(percent),
            Fact::Memory => all.map(|it| it.load.used).reduce(f32::max).map(size),
            _ => None,
        }
    }
}

/// One look: when, how busy it was, and what of that was Nova's, if somebody asked for it just then.
#[derive(Clone, Copy)]
struct Sample {
    at: f64,
    load: Load,
    ours: Option<[f32; 2]>,
}

type Look = Box<dyn FnMut() -> Option<Load>>;

pub struct Foot {
    at: NodeId,
    look: Look,
    next: f64,
    /// When it looked last, and when it last said something else.
    looked: f64,
    told: f64,
    /// How often it asked in vain how busy the computer is.
    tries: u8,
    roomy: bool,
    /// The connections are in front.
    plug: bool,
    /// The number whose tab is open.
    open: Option<Fact>,
    /// Whether the disk is asked about, and when again.
    takes: Option<(bool, f64)>,
}

impl Foot {
    pub fn new(at: NodeId) -> Self {
        Self {
            at,
            look: looks(),
            next: 0.0,
            looked: 0.0,
            told: f64::NEG_INFINITY,
            tries: 0,
            roomy: true,
            plug: false,
            open: None,
            takes: None,
        }
    }
}

/// Looks at this computer from now on. That of a test is always as busy: what really runs beside it changes nothing.
fn looks() -> Look {
    let steady = Load { busy: 0.2, cores: 8, used: 8.0, all: 16.0, net: [0.0; 2], disk: Some([212.0, 494.0]) };
    if cfg!(test) { Box::new(move || Some(steady)) } else { looks_with(Clock::since_last) }
}

/// The first look loads parts of Windows, and that waits for whoever else loads something: up to a second in the first
/// picture ever, while the driver of the card starts and ends its threads. So nobody who draws makes it.
fn looks_with(look: fn(&mut Clock) -> Option<Load>) -> Look {
    let (mut first, mut clock) = (None, None);
    Box::new(move || {
        if clock.is_none() {
            let began = first.take().unwrap_or_else(|| {
                thread::spawn(move || {
                    let mut clock = Clock::default();
                    look(&mut clock);
                    clock
                })
            });
            if !began.is_finished() {
                first = Some(began);
                return None;
            }
            clock = began.join().ok();
        }
        look(clock.as_mut()?)
    })
}

/// The road to the computer that the session in front is on.
fn front(nova: &Nova) -> &str {
    nova.desk.front().thing().and_then(|it| nova.desk.road_of(it)).unwrap_or(HERE)
}

/// The number that a card or a sheet at the bottom is about.
fn looked(nova: &Nova) -> Option<Fact> {
    card::fact(nova).or_else(|| sheet::fact(nova))
}

/// Somebody looks at how busy the computer is.
fn open(nova: &Nova) -> bool {
    looked(nova).is_some_and(|it| it != Fact::Plans) || nova.is_open(more::name(Fact::Computers))
}

/// The road to another computer whose numbers somebody can see now.
fn seen(nova: &Nova) -> Option<&str> {
    let road = front(nova);
    let shows = open(nova) || nova.roomy && ASKED.into_iter().any(|fact| nova.desk.says(fact));
    let it = nova.desk.computer_at(road).filter(|_| shows && !nova.unseen && road != HERE)?;
    (it.reach == Reach::Here && !it.room).then_some(road)
}

/// Asks the computer that is seen, and lets the one before it be. After everything that can change which one that is.
pub fn turn(nova: &mut Nova) {
    let (now, was) = (seen(nova).map(str::to_owned), nova.see::<Busy>().from.clone());
    if now == was {
        return;
    }
    let clock = nova.clock;
    let gone =
        was.as_ref().filter(|road| nova.desk.computer_at(road).is_none_or(|it| it.reach != Reach::Here)).cloned();
    let busy = nova.my::<Busy>();
    let old = now.as_ref().filter(|road| busy.all.get(*road).is_some_and(|(at, _)| clock - at > FRESH));
    old.into_iter().chain(&gone).for_each(|road| _ = busy.all.remove(road));
    busy.from.clone_from(&now);
    was.into_iter().for_each(|road| nova.ask_road(&road, Up::Busy(false)));
    now.into_iter().for_each(|road| nova.ask_road(&road, Up::Busy(true)));
}

/// Another computer said it.
pub fn heard(nova: &mut Nova, road: &str, load: Load) {
    let (clock, ours) = (nova.clock, nova.desk.ours(road));
    let busy = nova.my::<Busy>();
    #[cfg(test)]
    {
        busy.came += 1;
    }
    // One that was on its way when the person went somewhere else is for nobody.
    if busy.from.as_deref() == Some(road) {
        busy.note(road, clock, load, ours);
        busy.all.insert(road.into(), (clock, load));
    }
}

/// One that cannot be reached is always said: with its sign, or in words when there is something to do about it. Only on this
/// computer there is an engine to speak of.
fn away(nova: &Nova) -> Vec<(String, Result<Absent, String>)> {
    let all = nova.desk.computers().into_iter().filter(|c| c.reach == Reach::Away && !c.words.is_empty());
    all.map(|c| {
        let silent = [nova_model::AWAY, words::AWAY].contains(&&*c.words) && c.road != Some(HERE);
        let sign = c.road.filter(|_| silent).and_then(|road| nova.desk.absent_at(road));
        let says = if c.road == Some(HERE) { c.words } else { format!("{}: {}", c.name, c.words) };
        (c.road.unwrap_or(c.name).to_owned(), sign.ok_or(says))
    })
    .collect()
}

impl Area for Foot {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let (roomy, plug, open) = (nova.roomy, connected::in_front(nova), sheet::fact(nova));
        if news.any(|show| matches!(show, Show::Computers | Show::Takes | Show::Tabs))
            || news.own::<Busy>()
            || news.own::<card::Rests>()
        {
            card::draw(doc, self.at, nova);
        }
        let about = |show: &Show| matches!(show, Show::Computers | Show::Tabs | Show::List | Show::Control);
        if (self.roomy, self.plug, self.open) == (roomy, plug, open)
            && !news.any(about)
            && !news.own::<Busy>()
            && !news.own::<sheet::Shown>()
            && !news.own::<setup::Said>()
        {
            return;
        }
        (self.roomy, self.plug, self.open) = (roomy, plug, open);
        let over = nova.desk.over() == Over::Settings;
        let (settings, usage) = (over && !plug, nova.desk.front() == View::Usage && !over);
        let road = front(nova);
        let mut numbers = nova.desk.numbers(nova.see::<Busy>().of(road));
        numbers.retain(|it| roomy || !ASKED.contains(&it.fact));
        ui!(retain doc, self.at =>
            <footer id="foot" class="foot digits" aria-label="Your plans, and how busy it is"
                on:pointerdown={|doc: &mut Document, ev: &mut Event| { soon(doc, card::away); float::asks(doc, ev, list::show); }}
                on:keydown={|doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::F(10)) && ev.mods.shift {
                    taken(ev);
                    let at = doc.rect(ev.target).raw();
                    hand(doc, move |n| list::show(n, Under::Point(at.x, at.y)));
                }}>
                <div id="foot-ways" class="foot-yours" class:longer={setup::says(nova)}>
                <button id="settings" class="icon mid" class:on={settings} title="Settings" aria-label="Settings"
                    aria-pressed={settings.to_string()} on:click={press(|n| control::come(n, false))}>
                    <i:settings/>
                </button>
                <button id="connections" class="icon mid" class:on={plug} title="Connections" aria-label="Connections"
                    aria-pressed={plug.to_string()} on:click={press(|n| control::come(n, true))}>
                    <i:plug/>
                </button>
                <button id="usage" class="icon mid" class:on={usage} title={words::USAGE} aria-label={words::USAGE}
                    aria-pressed={usage.to_string()} on:click={press(|n| n.act(|d| d.run(Command::Usage)))}>
                    <i:usage/>
                </button>
                if setup::says(nova) { {|doc: &mut Document, at| setup::lines(doc, at, nova)} }
                </div>
                <span class="foot-space"></span>
                for (road, it) in away(nova), key = road {
                    <span class="foot-away" class:fades={it.is_err()}>{|doc: &mut Document, at| match &it {
                        Ok(it) => signs::gone(doc, at, it, true),
                        Err(words) => ui!(retain doc, at => <span>{words}</span>),
                    }}</span>
                }
                <div id="foot-says" class="foot-numbers" retain="fragment" role="group" aria-label="Your plans, and how busy it is">
                    for it in numbers.iter(), key = it.key.clone() {
                        <div>{|doc: &mut Document, at| number(doc, at, nova, it, None)}</div>
                    }
                </div>
            </footer>
        );
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        #[cfg(feature = "harness")]
        if crate::scene::still().is_some() {
            return None;
        }
        if nova.unseen || doc.occluded() {
            // Drop the previous interval so the first sample on return
            // doesn't include minutes in the background.
            if self.next != 0.0 {
                (self.look, self.next, self.tries) = (looks(), 0.0, 0);
            }
            self.takes = None;
            return None;
        }
        [card::beat(doc, nova), self.asks(doc, nova), self.looks(doc, nova)].into_iter().flatten().reduce(f64::min)
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        card::fit(doc, nova);
    }
}

impl Foot {
    /// Which programs take the computer, or which folders its disk: only while somebody looks at that.
    fn asks(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        let disk = match looked(nova).filter(|_| !nova.unseen) {
            Some(Fact::Processor | Fact::Memory) => false,
            Some(Fact::Disk) => true,
            // The card comes in a moment, and the next one at once: what they say is on its way before.
            _ if card::nears(nova) && !nova.unseen => {
                if self.takes.is_none() {
                    self.takes = Some((false, nova.clock));
                    soon(doc, |n| {
                        let road = front(n).to_owned();
                        n.act(|d| [false, true].into_iter().for_each(|disk| d.ask_takes(&road, disk)));
                    });
                }
                return None;
            }
            _ => {
                self.takes = None;
                return None;
            }
        };
        let next = self.takes.filter(|it| it.0 == disk).map_or(nova.clock, |it| it.1);
        if nova.clock + 0.001 >= next {
            // Folders do not grow while one looks.
            self.takes = Some((disk, nova.clock + if disk { f64::INFINITY } else { EVERY }));
            soon(doc, move |n| {
                let road = front(n).to_owned();
                n.act(|d| d.ask_takes(&road, disk));
            });
        }
        self.takes.map(|it| it.1).filter(|it| it.is_finite())
    }

    /// How busy this computer is, only while the line or its sheet says so.
    fn looks(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        let open = open(nova);
        if front(nova) != HERE || !open && (!nova.roomy || !ASKED.into_iter().any(|fact| nova.desk.says(fact))) {
            // What happens until it is asked again is not how busy it is then.
            if self.next != 0.0 {
                (self.look, self.next, self.tries) = (looks(), 0.0, 0);
            }
            return None;
        }
        // Whoever has it open looks at it. Behind another program, or left alone, it only must not be wrong for long.
        let every = match () {
            () if open => EVERY,
            () if nova.desk.focused() && !crate::pace::rests(doc) => EVERY * 2.0,
            () => EVERY * 10.0,
        };
        self.next = self.next.min(nova.clock + every);
        let rests = !open && crate::pace::rests(doc);
        // A moment early is due as well: seconds and milliseconds round differently, and one that is woken at the very moment
        // and finds that it is not there yet would be woken for it for ever.
        let due = nova.clock + 0.001 >= self.next;
        // What else wakes the window at rest draws nothing most of the time.
        let along = rests && crate::clock::changes(doc);
        if due || along || !rests && nova.clock >= self.looked + every {
            self.looked = nova.clock;
            let was = nova.see::<Busy>().of(HERE).copied();
            let came = (self.look)();
            if let Some(load) = came {
                nova.see::<Busy>().note(HERE, nova.clock, load, nova.desk.ours(HERE));
            }
            // The first look only asks where the clocks stand, and one that falls into the same step of the system's clock
            // has no number either. So it looks again soon, but not for ever: some systems never say one.
            let again = came.is_none() && self.tries < TRIES;
            self.tries = if came.is_some() { 0 } else { self.tries + u8::from(again) };
            self.next = nova.clock + if again { EVERY / 8.0 } else { every };
            let now = came.or(was);
            // A picture for these numbers alone takes 90 MB for a moment. Where nobody touched the window for a while they go
            // along with the times in it, or have their own each minute. A disk that is full is news.
            let full = |it: &Option<Load>| it.as_ref().and_then(|it| it.disk).is_some_and(nova_desk::is_full);
            let waits = rests && !along && nova.clock + 0.001 - self.told < MINUTE && full(&now) == full(&was);
            if (open && came.is_some()) || !waits && now.as_ref().map(load_words) != was.as_ref().map(load_words) {
                let at = nova.clock;
                self.told = at;
                soon(doc, move |n| n.my::<Busy>().all.extend(now.map(|now| (HERE.to_owned(), (at, now)))));
            }
        }
        Some(self.next)
    }
}

/// The line under the box of this session.
pub fn under(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let numbers = nova.desk.numbers_of(thing);
    let folder = numbers.iter().any(|it| it.fact == Fact::Folder);
    ui!(retain doc, at =>
        <div id={format!("under-{thing}")} class="foot-numbers foot-under-box digits" retain="fragment" role="group" aria-label="Where this session is">
            for it in numbers.iter(), key = it.key.clone() {
                <div class:in-folder={folder && it.fact == Fact::Branch}>{|doc: &mut Document, at| number(doc, at, nova, it, Some(thing))}</div>
            }
        </div>
    )
}

/// What the line under the box shows, there where somebody presses who may have switched all of it off.
pub fn chooses(nova: &mut Nova, at: Under) {
    let one = |(fact, _, name): (Fact, _, &'static str)| {
        choice(format!("Show {}", name.to_lowercase()), nova.desk.says(fact), move |n| n.act(|d| d.say_or_not(fact)))
    };
    let all = Fact::UNDER.map(one).into();
    nova.menu(at, "Under the box", all);
}

/// The branches of the folder that this session works in. A press on its name asked for them.
pub fn branches(nova: &mut Nova, thing: ThingId, all: Vec<String>) {
    let Some(now) = nova.desk.thing(thing).map(|it| it.branch.clone()) else { return };
    let one = |name: String| {
        choice(name.clone(), now.as_ref() == Some(&name), move |n| n.act(|d| d.switch_branch(thing, name.clone())))
    };
    nova.menu(Under::Node(format!("says-branch-{thing}")), "Branch", all.into_iter().map(one).collect());
}

fn pressed(nova: &mut Nova, fact: Fact, of: Option<ThingId>, agent: &str, key: &str) {
    let own =
        of.filter(|it| nova.desk.road_of(*it).and_then(|road| nova.desk.computer_at(road)).is_some_and(|it| !it.room));
    // This computer has no numbers of the one on which a helper works.
    if let Some(name) = own.filter(|_| fact == Fact::Computers).and_then(|it| elsewhere(nova, it)) {
        return nova.tell(format!("It works on {name}"));
    }
    match (fact, own) {
        (Fact::Folder, Some(it)) => projects::choose(nova, it, format!("says-folder-{it}")),
        (Fact::Branch, Some(it)) => changes::ask(nova, it, AskChanges::Branches { thing: it }),
        _ if of.is_none() => sheet::show(nova, fact, agent, key),
        _ => more::show(nova, fact, of),
    }
}

/// The other computer on which it works, when what stands here is a copy.
fn elsewhere(nova: &Nova, thing: ThingId) -> Option<String> {
    nova.desk.thing(thing)?.on.as_ref()?;
    Some(nova.desk.computer_for(thing)?.name.to_owned())
}

/// `of`: the session under whose box it stands.
fn number(doc: &mut Document, at: NodeId, nova: &Nova, it: &Number, of: Option<ThingId>) -> NodeId {
    let fact = it.fact;
    let road = of.and_then(|it| nova.desk.road_of(it)).unwrap_or(HERE);
    let sign = match fact {
        Fact::Processor => Some(Icon::Processor),
        Fact::Memory => Some(Icon::Memory),
        Fact::Disk => Some(Icon::Disk),
        Fact::Network => Some(Icon::Network),
<<<<<<< the-base
        Fact::Computers => {
            let far = of.filter(|it| elsewhere(nova, *it).is_some()).and_then(|it| nova.desk.computer_for(it));
            let at = far.or_else(|| nova.desk.computer_at(road));
            Some(marks::computer(at.map(|it| it.made).unwrap_or_default()))
        }
||||||| b5c282f18e
        Fact::Computers => Some(marks::computer(nova.desk.computer_at(road).is_some_and(|it| it.laptop))),
=======
        Fact::Computers => Some(marks::computer(nova.desk.computer_at(road).map(|it| it.made).unwrap_or_default())),
>>>>>>> as-it-was
        Fact::Folder => Some(Icon::Folder),
        Fact::Branch => Some(Icon::GitBranch),
        Fact::Talk => None,
        Fact::Plans => Some(marks::agent(&it.agent)),
    };
    // The card says more than a name beside it would, and says it to whoever hears it, too.
    let foot = of.is_none();
    let agent = it.agent.clone();
    let (on, gone) = ((fact, it.agent.clone(), it.key.clone()), it.key.clone());
    let left = gone.clone();
    let by_key = on.clone();
    let key = it.key.clone();
    // Under the box the computer of a session that is away has the sign for that.
    let far = of.filter(|_| fact == Fact::Computers).and_then(|it| nova.desk.absent_from(it)).filter(|it| !it.engine);
    let node = ui!(retain doc, at =>
        <button id={of.map_or(format!("says-{}", it.key), |of| format!("says-{}-{of}", it.key))} class={format!("foot-number says-{}", it.key)} class:nearly={it.nearly} aria-haspopup="dialog" title={of.map(|_| &*it.heard)} aria-describedby={foot.then_some("foot-card")}
            on:pointerenter={move |doc: &mut Document, _: &mut Event| if foot {
                // One typed until now, and what goes by key does not move. This is a hand.
                doc.toggle_class(doc.root(), "by-key", false);
                let on = on.clone();
                soon(doc, move |n| card::over(n, on))
            }}
            on:pointerleave={move |doc: &mut Document, _: &mut Event| if foot { let key = gone.clone(); soon(doc, move |n| card::out(n, &key)) }}
            on:focus={move |doc: &mut Document, ev: &mut Event| if foot && doc.matches(ev.current, ":focus-visible") { let on = by_key.clone(); soon(doc, move |n| card::over(n, on)) }}
            on:blur={move |doc: &mut Document, _: &mut Event| if foot { let key = left.clone(); soon(doc, move |n| card::out(n, &key)) }}
            aria-expanded={if foot { sheet::selected(nova, fact, &agent) } else { more::is(nova, fact, of) }.to_string()} on:click={press(move |n| pressed(n, fact, of, &agent, &key))}>
            if let Some(it) = &far { {|doc: &mut Document, at| signs::gone(doc, at, it, true)} } else if let Some(sign) = sign { <i:{sign}/> } else if !it.name.is_empty() { <span>{&it.name}</span> }
            // Those two are names, and a number in a name does not change.
            if far.is_some() {} else if !matches!(fact, Fact::Folder | Fact::Branch) && !it.words.is_empty() {
                <span class="fades">{|doc: &mut Document, at| crate::count::awake(doc, at, &it.words)}</span>
            } else if !it.words.is_empty() { <span class="fades">{&it.words}</span> }
            for (n, (name, says)) in it.parts.iter().enumerate(), key = (n, name.clone()) { <span class="foot-part">{name}<em>{|doc: &mut Document, at| crate::count::awake(doc, at, says)}</em></span> }
        </button>
    );
    signs::hears_gone(doc, node, it.heard.clone(), far.as_ref());
    node
}
