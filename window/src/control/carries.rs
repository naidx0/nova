//! What the other computers of the person have and this one has not, in one line for each of them, with one press: plugins,
//! services, skills, extensions, settings and passwords. Whoever wants to see all of it before chooses, and what came goes
//! again with one press.
//!
//! The line stands wherever somebody comes for it: under "Next" in Connections, once on the first page after this computer was
//! paired, in "Set up this computer", and on the page of that computer. Passwords have a way of their own behind it
//! (`pages/crossing.rs`), because the other computer asks who sits there.

use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use nova_desk::carry::{Carrying, Head, Is, Next};
use nova_desk::{HERE, Reach, words};
use nova_model::carry::Ticked;
use nova_model::computer::Kind;
use stencil_ui::{Document, NodeId, ui};

use super::differs;
use crate::float::by::By;
use crate::float::{Ask, Group, Pick, Picks, Ticks, Yes};
use crate::nova::Nova;
use crate::pages::{crossing, extensions};
use crate::press::press;
use crate::start::Icon;

/// Under the second press of a double one stands something else by then, so it takes nothing away.
const TWICE: f64 = 0.5;
/// So many rows have room without rolling. Of more one sees the groups first, and how many are in each.
const FEW: usize = 10;

#[derive(Default)]
struct Looked {
    /// The computers that were asked since somebody looks at this.
    asked: HashSet<String>,
    /// When one of these lines was pressed last.
    pressed: Option<f64>,
    /// The person wants to see all that this one has, as soon as it has said it, and what they pressed for that.
    wants: Option<(String, Option<By>)>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Does {
    /// It brings all that is new there, the passwords too.
    All(Next),
    Things(Next),
    Passwords(&'static str),
    /// What another computer changed here is as it was before. `long`: also what is no news any more.
    Changed {
        long: bool,
    },
}

impl Does {
    pub fn says(self) -> &'static str {
        match self {
            Self::All(next) | Self::Things(next) => next.says(),
            Self::Changed { .. } => Next::Back.says(),
            Self::Passwords(says) => says,
        }
    }
}

pub struct Line {
    pub road: String,
    pub name: String,
    pub made: Kind,
    pub says: String,
    /// That says already from where it is.
    whole: bool,
    /// It is of the passwords alone, and beside it can stand one for all else.
    pub passwords: bool,
    /// What the press does.
    pub next: Option<Does>,
    pub came: bool,
    pub works: bool,
    /// All passwords are known here, and a press asks for them once more.
    pub old: bool,
    /// Else it is only for somebody who sets this computer up.
    news: bool,
    pub chooses: bool,
}

impl Line {
    fn tells_what_came(&self) -> bool {
        self.came && !self.passwords
    }
}

/// By computer. While the person has pressed nothing so far, all that one has is one line.
pub fn lines(nova: &Nova) -> Vec<Line> {
    let (d, mut all, mut passwords) = (&nova.desk, vec![], crossing::lines(nova));
    for (at, it) in d.own_computers() {
        let Some(road) = it.road.filter(|road| *road != HERE) else { continue };
        let line = |says: String, next, chooses| Line {
            road: road.into(),
            name: d.nick(at),
            made: it.made,
            says,
            whole: false,
            passwords: false,
            next,
            came: false,
            works: false,
            old: false,
            news: true,
            chooses,
        };
        let (things, is) = (d.carry_line(road), d.carrying(road).map(|it| &it.is));
        let alone = things.is_none();
        let brings = things.as_ref().and_then(|it| it.next).filter(|it| matches!(it, Next::Bring | Next::Sync));
        let chooses = brings.is_some() || things.is_some() && d.carry_differs(road) > 0 && is == Some(&Is::There);
        let own = passwords.iter().position(|it| it.road == road).map(|at| passwords.remove(at));
        if let (Some(own), Some(next), Some(it)) = (own.as_ref().filter(|it| it.is_new()), brings, &things) {
            let says = if it.whole {
                format!("{}, {}", it.words, own.says)
            } else {
                words::and([d.carry_new(road), vec![own.says.clone()]].concat())
            };
            all.push(Line { whole: it.whole, ..line(says, Some(Does::All(next)), true) });
            continue;
        }
        if let Some(it) = things {
            let (came, works) = (is == Some(&Is::Came), is == Some(&Is::Comes));
            all.push(Line { came, works, whole: it.whole, ..line(it.words, it.next.map(Does::Things), chooses) });
        }
        // Until it has said how many passwords it has, its other line is enough.
        if let Some(it) = own.filter(|it| alone || !it.says.is_empty()) {
            let news = it.knows && !it.old && (it.next.is_some() || it.came);
            let (came, old, next) = (it.came, it.old, it.next.map(Does::Passwords));
            all.push(Line { passwords: true, came, old, news, ..line(it.says, next, false) });
        }
    }
    all
}

fn changed(nova: &Nova, long: bool) -> impl Iterator<Item = Line> {
    nova.desk.carry_changed(long).into_iter().map(move |(by, says)| Line {
        road: by.clone(),
        name: by,
        made: Kind::default(),
        says,
        whole: true,
        passwords: false,
        next: Some(Does::Changed { long }),
        came: false,
        works: false,
        old: false,
        news: true,
        chooses: false,
    })
}

fn news(nova: &Nova) -> Vec<Line> {
    lines(nova).into_iter().filter(|it| it.news).chain(changed(nova, false)).collect()
}

/// Something is new on another computer, or came just now.
pub fn any(nova: &Nova) -> bool {
    !news(nova).is_empty()
}

/// All of it that is news, each with its press.
pub fn over(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    draws(doc, at, &news(nova), "over", None)
}

/// On the page of this computer: what was changed here, for as long as it can come back.
pub fn on_this(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    draws(doc, at, &changed(nova, true).collect::<Vec<_>>(), "kept", None)
}

/// `back`: so many that came from there can go again, and the line says what of it.
fn draws(doc: &mut Document, at: NodeId, all: &[Line], id: &str, back: Option<usize>) -> NodeId {
    ui!(retain doc, at =>
        <div>
            for (n, it) in all.iter().enumerate(), key = (it.road.clone(), it.passwords) {
                <div class="whole-over">
                    <p class="whole-line" role="status">{if it.whole { it.says.clone() } else { format!("From {}: {}", it.name, it.says) }}</p>
                    if it.chooses { <button id={format!("{id}-choose-{n}")} class="act bare" on:click={press({ let road = it.road.clone(); move |n| chooses(n, &road) })}>"Choose"</button> }
                    if let Some(many) = back.filter(|_| it.tells_what_came()) { {|doc: &mut Document, at| goes_back(doc, at, &it.road, many)} }
                    if let Some(does) = it.next { <button id={format!("{id}-{n}")} class="act" on:click={press({ let road = it.road.clone(); move |n| goes(n, &road, does) })}>{does.says()}</button> }
                </div>
            }
        </div>
    )
}

/// On the page of such a computer: the same line. When nothing is new there one chooses from what it has all the same, and
/// what came goes again from here for as long as it can.
pub fn of(doc: &mut Document, node: NodeId, nova: &Nova, at: usize, road: &str) -> NodeId {
    let d = &nova.desk;
    let all: Vec<_> = news(nova).into_iter().filter(|it| it.road == road).collect();
    let here = d.own_computers().iter().any(|(h, it)| *h == at && it.reach == Reach::Here);
    // Not while a line has a press of its own, or something is on its way.
    let busy = nova.see::<Looked>().wants.is_some()
        || all.iter().any(|it| it.works || it.chooses || !it.passwords && it.next.is_some());
    let back = d.carried(road).filter(|_| all.iter().all(|it| it.next != Some(Does::Things(Next::Back))));
    // It stands in the line that says what came, and by itself where no line says it any more.
    let under = back.filter(|_| !all.iter().any(Line::tells_what_came));
    ui!(retain doc, node =>
        <div>
            <div>{|doc: &mut Document, at| draws(doc, at, &all, "its", back)}</div>
            if here && !busy || under.is_some() {
                <div class="centre-ways">
                    if here && !busy { <button id="its-choose" class="act bare need-quiet" on:click={press({ let road = road.to_owned(); move |n| looks(n, &road) })}>{Next::Bring.says()}</button> }
                    if let Some(many) = under { {|doc: &mut Document, at| goes_back(doc, at, road, many)} }
                </div>
            }
        </div>
    )
}

fn goes_back(doc: &mut Document, at: NodeId, road: &str, many: usize) -> NodeId {
    let road = road.to_owned();
    ui!(retain doc, at => <button id="its-back" class="act bare need-quiet" on:click={press(move |n| goes(n, &road, Does::Things(Next::Back)))}>{format!("{} {many}", Next::Back.says())}</button>)
}

/// The press on such a line.
pub fn goes(nova: &mut Nova, road: &str, does: Does) {
    let clock = nova.clock;
    let last = nova.quiet::<Looked>().pressed.replace(clock);
    match does {
        Does::All(_) => {
            crossing::bring(nova, road);
            extensions::brings_over(nova, road, None);
        }
        Does::Passwords(_) => crossing::bring(nova, road),
        Does::Changed { long } => nova.desk.carry_changed_back(road, long),
        Does::Things(Next::Bring | Next::Sync) => extensions::brings_over(nova, road, None),
        Does::Things(Next::Cancel) => nova.desk.carry_shut(road),
        Does::Things(Next::Again) => asks(nova, road, true),
        Does::Things(Next::Back) if last.is_some_and(|last| clock - last < TWICE) => {}
        Does::Things(Next::Back) => {
            extensions::takes_back(nova, road);
            nova.quiet::<Looked>().asked.remove(road);
        }
    }
}

fn asks(nova: &mut Nova, road: &str, pressed: bool) {
    let fits = extensions::fits(nova);
    nova.desk.carry_from(road, fits, pressed);
}

/// Before each picture: who looks at this wants to know what there is, once for each computer until they come again.
pub fn turn(nova: &mut Nova) {
    differs::turn(nova);
    if !crossing::in_sight(nova) {
        if !nova.see::<Looked>().asked.is_empty() {
            let its = nova.quiet::<Looked>();
            (its.asked, its.wants) = Default::default();
            nova.desk.carry_seen(nova.clock);
        }
        return;
    }
    nova.desk.carry_reads(nova.clock);
    let wants = nova.see::<Looked>().wants.clone();
    if let Some((road, by)) = wants.filter(|(road, _)| !nova.desk.carrying(road).is_some_and(Carrying::looks)) {
        nova.quiet::<Looked>().wants = None;
        if can_choose(nova, &road) {
            nova.as_pressed(by, |n| n.asks_by_itself(|n| chooses(n, &road)));
        }
    }
    let (all, asked) = (nova.desk.own_computers(), &nova.see::<Looked>().asked);
    // The engine here is who asks.
    if !all.iter().any(|(_, it)| it.road == Some(HERE) && it.reach == Reach::Here) {
        return;
    }
    let new = all.iter().filter(|(_, it)| it.reach == Reach::Here).filter_map(|(_, it)| it.road);
    let new: Vec<_> = new.filter(|road| *road != HERE && !asked.contains(*road)).map(str::to_owned).collect();
    for road in new {
        asks(nova, &road, false);
        nova.quiet::<Looked>().asked.insert(road);
    }
}

fn can_choose(nova: &Nova, road: &str) -> bool {
    nova.desk.carrying(road).is_some_and(|it| it.is == Is::There && !it.heads().is_empty())
}

/// All that it has for this computer, also when nothing of it is new. What one does not know yet is asked for first.
fn looks(nova: &mut Nova, road: &str) {
    if can_choose(nova, road) {
        return chooses(nova, road);
    }
    asks(nova, road, true);
    let by = nova.by();
    nova.quiet::<Looked>().wants = Some((road.to_owned(), by));
}

fn groups(nova: &Nova, it: &Carrying) -> Picks {
    let (d, heads) = (&nova.desk, it.heads());
    let pick = |(n, line): (usize, &nova_desk::carry::Line)| Pick {
        name: line.it.name.clone(),
        under: d.carry_says(it, line),
        does: line.does(),
        on: d.carry_is_new(line) || line.differs(),
        sides: differs::of(d, it, line, n == 0),
    };
    let rows: usize = heads.iter().map(|(head, all)| 1 + if *head == Head::Stays { 0 } else { all.len() }).sum();
    let one = |(head, lines): (Head, Vec<&nova_desk::carry::Line>)| Group {
        name: head.says(),
        ticks: match head {
            Head::More | Head::Different => Ticks::Each,
            Head::Stays => Ticks::No,
            _ => Ticks::All,
        },
        open: head == Head::Different || head != Head::Stays && rows <= FEW,
        all: lines.into_iter().enumerate().map(pick).collect(),
    };
    Picks(heads.into_iter().map(one).collect())
}

/// Each with a tick, what is new has one. Whoever takes it away is not offered that again.
pub fn chooses(nova: &mut Nova, road: &str) {
    let d = &nova.desk;
    let Some(it) = d.carrying(road) else { return };
    let on = |it: &nova_desk::carry::Line| (it.tick(), d.carry_is_new(it) || it.differs());
    let all: Vec<_> = it.heads().into_iter().flat_map(|it| it.1).map(on).collect();
    let next = if all.iter().any(|it| it.0.over.is_some()) { Next::Sync } else { Next::Bring };
    let title = if next == Next::Sync { "Sync with" } else { "Import from" };
    let (title, picks) = (format!("{title} {}", it.from), groups(nova, it));
    let new = || crossing::lines(nova).iter().any(|it| it.road == road && it.is_new());
    let along = new().then_some("Include passwords");
    let no = all.iter().any(|it| it.1).then(|| {
        let (all, road) = (all.clone(), road.to_owned());
        let named = along.is_some();
        let does = move |n: &mut Nova| leaves(n, &road, all.iter().filter(|it| it.1).map(|it| it.0.clone()), named);
        ("Don't import", Rc::new(does) as Rc<dyn Fn(&mut Nova)>)
    });
    let road = road.to_owned();
    let does = move |n: &mut Nova, yes: Yes| {
        let on: BTreeSet<_> = yes.picks.on().into_iter().collect();
        let (takes, other): (Vec<_>, Vec<_>) = all.into_iter().enumerate().partition(|it| on.contains(&it.0));
        // Of what both have the one that stays is what was lit at the yes.
        let sides: Vec<_> = yes.picks.0.iter().flat_map(|it| &it.all).map(|it| it.sides.as_ref()).collect();
        let lit = |(n, it): (usize, (Ticked, bool))| sides[n].map_or(it.0, |it| it.one.clone());
        let takes: Vec<Ticked> = takes.into_iter().map(lit).collect();
        let passwords = yes.along;
        yes.leaves(n);
        extensions::brings_over(n, &road, Some(&takes));
        leaves(n, &road, other.into_iter().filter(|it| it.1.1).map(|it| it.1.0), along.is_some() && !passwords);
        if passwords && crossing::lines(n).iter().any(|it| it.road == road && it.is_new()) {
            crossing::bring(n, &road);
        }
    };
    nova.yes_or_no(Ask {
        sign: Icon::ArrowDown,
        title,
        along,
        picks: Some(picks),
        yes: next.says(),
        no,
        does: Box::new(does),
        ..Ask::default()
    });
}

fn leaves(nova: &mut Nova, road: &str, all: impl Iterator<Item = Ticked>, passwords: bool) {
    nova.desk.carry_leaves(road, all.collect());
    if passwords {
        crossing::leaves(nova, road);
    }
}
