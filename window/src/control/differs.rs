//! One thing that two computers have and not the same: both sides beside each other in one line, and the one that stays is lit.
//! A press takes the other side, and one on the side that is lit leaves both as they are.

use nova_desk::carry::{Carrying, Line};
use nova_desk::{Desk, HERE};
use nova_model::carry::{Carries, Stays, Ticked, Words};
use stencil_ui::{Document, NodeId, ui};

use crate::changes;
use crate::float::{Pick, alters, sides};
use crate::nova::Nova;
use crate::press::press;
use crate::rove::several;
use crate::unroll::rolls;

#[derive(Clone)]
pub struct Sides {
    /// What the person decides about, with the one that stays as it is lit now.
    pub one: Ticked,
    road: String,
    /// The names of both computers stand once, over the first.
    heads: Option<[String; 2]>,
    says: [String; 2],
    /// Why each of them stays, and what it starts on the computer where it is new: here, there, and both.
    whys: [(String, String); 3],
    /// Nobody decided so far, so also both is an answer.
    new: bool,
    seen: Seen,
}

/// How far the words of two skills are.
#[derive(Clone)]
enum Seen {
    No,
    Looks,
    There(Vec<Words>),
    Wrong(String),
}

impl Sides {
    fn stays(&self) -> Stays {
        self.one.over.as_ref().map_or(Stays::Both, |it| it.stays)
    }

    pub fn change(&self) -> bool {
        self.stays() != Stays::Both
    }

    fn now(&self) -> &(String, String) {
        &self.whys[match self.stays() {
            Stays::Here => 0,
            Stays::There => 1,
            Stays::Both => 2,
        }]
    }
}

/// None: it is not on both.
pub fn of(d: &Desk, it: &Carrying, line: &Line, first: bool) -> Option<Sides> {
    line.here.as_ref()?;
    let here = d.own_computers().into_iter().find(|(_, it)| it.road == Some(HERE));
    let here = here.map_or_else(|| "Here".into(), |(at, _)| d.nick(at));
    let why = |stays| (d.carry_why(line, stays), line.side_does(stays, &it.from));
    Some(Sides {
        one: line.tick(),
        road: it.road.clone(),
        heads: first.then(|| [here, it.from.clone()]),
        says: d.carry_sides(line),
        whys: [why(Stays::Here), why(Stays::There), why(Stays::Both)],
        new: line.differs(),
        seen: Seen::No,
    })
}

fn takes(nova: &mut Nova, (g, n): (usize, usize), to: Stays) {
    let mut asks = None;
    alters(nova, g, n, |pick| {
        let Some(it) = &mut pick.sides else { return };
        let to = if it.stays() == to { Stays::Both } else { to };
        it.one.over.iter_mut().for_each(|it| it.stays = to);
        pick.on = it.new || to != Stays::Both;
        // What goes and what stays change places in what one reads.
        if !matches!(it.seen, Seen::No) {
            asks = Some((it.road.clone(), it.one.clone()));
        }
    });
    if let Some((road, one)) = asks {
        nova.act(|d| d.carry_compares(&road, one));
    }
}

/// What is not the same is seen in its place, or no more.
fn sees(nova: &mut Nova, (g, n): (usize, usize)) {
    let mut asks = None;
    alters(nova, g, n, |pick| {
        let Some(it) = &mut pick.sides else { return };
        it.seen = if matches!(it.seen, Seen::No) {
            asks = Some((it.road.clone(), it.one.clone()));
            Seen::Looks
        } else {
            Seen::No
        };
    });
    if let Some((road, one)) = asks {
        nova.act(|d| d.carry_compares(&road, one));
    }
}

/// Before each picture: what the other computer said stands where somebody asked for it.
pub fn turn(nova: &mut Nova) {
    while let Some((one, got)) = nova.desk.carry_compared() {
        let asked = sides(nova).find(|it| it.one == one && !matches!(it.seen, Seen::No));
        if let Some(it) = asked {
            it.seen = got.map_or_else(Seen::Wrong, Seen::There);
        }
    }
}

/// All of a group, in the place of its rows with ticks.
pub fn draws(doc: &mut Document, at: NodeId, g: usize, all: &[Pick]) -> NodeId {
    let all = all.iter().enumerate().filter_map(|(n, pick)| Some((n, pick, pick.sides.as_ref()?)));
    ui!(retain doc, at =>
        <div class="yes-group-in">
            for (n, pick, it) in all, key = n { <div class="differs">{|doc: &mut Document, at| one(doc, at, &pick.name, it, (g, n))}</div> }
        </div>
    )
}

fn one(doc: &mut Document, at: NodeId, name: &str, it: &Sides, place: (usize, usize)) -> NodeId {
    let ((why, does), (g, n)) = (it.now(), place);
    let open = !matches!(it.seen, Seen::No);
    let [here, there] = it.says.clone();
    let both =
        [(format!("side-{g}-{n}-here"), here, Stays::Here), (format!("side-{g}-{n}-there"), there, Stays::There)];
    ui!(retain doc, at =>
        <div>
            if let Some([here, there]) = &it.heads { <p class="differs-heads"><span class="fades">{here}</span><span class="fades">{there}</span></p> }
            <p class="differs-top"><span class="yes-pick-name fades">{name}</span><span class="yes-pick-under">{why}</span></p>
            {|doc: &mut Document, at| several(doc, at, name, "several differs-two", both, it.stays(), move |n, to| takes(n, place, to))}
            if !does.is_empty() { <p class="differs-does">{does}</p> }
            if it.one.kind == Carries::Skill {
                <button id={format!("side-{g}-{n}-see")} class="act bare differs-see" aria-expanded={open.to_string()} on:click={press(move |n| sees(n, place))}>{if open { "Hide changes" } else { "See changes" }}</button>
            }
            {|doc: &mut Document, at| rolls(doc, at, open, |doc, at| words(doc, at, &it.seen))}
        </div>
    )
}

fn words(doc: &mut Document, at: NodeId, seen: &Seen) -> NodeId {
    let (all, says) = match seen {
        Seen::There(all) if all.is_empty() => (&[][..], Some("Only file permissions are different")),
        Seen::There(all) => (&all[..], None),
        Seen::Wrong(why) => (&[][..], Some(&**why)),
        Seen::Looks | Seen::No => (&[][..], Some("Comparing")),
    };
    ui!(retain doc, at =>
        <div class="differs-words" role="status">
            if let Some(says) = says { <p class="differs-does">{says}</p> }
            for it in all, key = it.path.clone() {
                <div>
                    <p class="differs-does fades">{&it.path}</p>
                    if it.lines.is_empty() { <p class="differs-does">{if it.cut { "Too long to show here" } else if it.ends { "Only the line endings are different" } else if it.empty { "This file is empty" } else { "This file can't be shown as text" }}</p> }
                    for (n, line) in it.lines.iter().enumerate(), key = n { <div>{|doc: &mut Document, at| changes::reads(doc, at, line)}</div> }
                    if it.cut && !it.lines.is_empty() { <p class="differs-does">"The rest is too long to show here"</p> }
                </div>
            }
        </div>
    )
}
