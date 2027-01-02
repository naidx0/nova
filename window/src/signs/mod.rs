//! The small signs, one look for all: the cells that say something is at work, the dots while Nova writes, and Nova's face.
//!
//! Each paints itself from the clock of the picture and asks for the next one while it moves and can be seen. Nothing of
//! the document changes for that, and at rest nothing is drawn.

pub mod boxed;
pub mod cells;
mod face;
mod gleam;
pub mod lent;
pub mod letters;
mod players;
mod small;
mod still;
#[cfg(test)]
mod tests;
pub mod under;

use nova_model::ThingId;
use std::collections::HashMap;
use stencil_ui::{Document, ExitTransition, NodeId, color::Rgba, ui};

use crate::clock;
use crate::marks;
use crate::nova::Nova;
use crate::start::Icon;
pub use cells::Cells;
use cells::{Arc, Hexagon};
pub use face::{Face, Form, Mood};
#[cfg(test)]
pub use gleam::Gleam;
use gleam::Goes;
use nova_desk::{Absent, Far, Shape, Sign, words};
use small::Dots;

/// While something moves. No screen is so slow that it would show fewer.
const FRAME: f64 = 1.0 / 60.0;
/// A late picture never makes a leap.
const LATE: f64 = 0.1;
/// Longer than anybody waits.
const LONG: f64 = 3600.0;

/// Nova reads something for the person.
pub fn reads(doc: &mut Document, at: NodeId) -> NodeId {
    cells(doc, at, Shape::Read, 15)
}

/// Cells that stand still, where the words beside them have the light.
pub fn still(doc: &mut Document, at: NodeId) -> NodeId {
    let node = cells(doc, at, Shape::Run, 12);
    if let Some(mut it) = doc.painted_mut::<Cells>(node) {
        it.still = true;
    }
    node
}

include!(concat!(env!("OUT_DIR"), "/who.rs"));
/// The colour of the helper with this place, one of those in tokens.css.
pub fn ink(place: usize) -> String {
    format!("var(--helper-{})", nova_desk::ink(place))
}

/// The sign of the helper with this place: a cell of its own colour with a drawing of its own. `rests`: the same, dimmed.
pub fn who(doc: &mut Document, at: NodeId, place: usize, rests: bool) -> NodeId {
    cell(doc, at, place, rests, false)
}

/// The same while it is at work: a light goes over it.
pub fn works(doc: &mut Document, at: NodeId, place: usize) -> NodeId {
    cell(doc, at, place, false, true)
}

fn cell(doc: &mut Document, at: NodeId, place: usize, rests: bool, works: bool) -> NodeId {
    ui!(retain doc, at => <i class="who" class:rests={rests} style={format!("--who: {}", ink(place))} aria-hidden="true"><i:cell/>if works { {|doc: &mut Document, at| gleam::over(doc, at, Goes::Round(place))} }<i:{WHO[place % WHO.len()]}/></i>)
}

/// Which sign each that helps has.
struct Places(std::sync::Arc<HashMap<ThingId, usize>>);

pub fn knows(doc: &mut Document, desk: &nova_desk::Desk) {
    let (root, now) = (doc.root(), desk.places_of_helpers());
    if doc.state::<Places>(root).is_none_or(|it| !std::sync::Arc::ptr_eq(&it.0, now)) {
        doc.set_state(root, Places(now.clone()));
    }
}

/// Whose words these are, whatever it is at now.
pub fn named(doc: &mut Document, at: NodeId, who: ThingId) -> NodeId {
    let place = doc.state::<Places>(doc.root()).and_then(|it| it.0.get(&who).copied());
    match place {
        Some(place) => self::who(doc, at, place, false),
        None => helper(doc, at, None, Far::Works),
    }
}

/// A helper wherever it stands: its own sign as long as it is at it, and else how far it is. A step that nobody has yet is an
/// open cell.
pub fn helper(doc: &mut Document, at: NodeId, who: Option<ThingId>, far: Far) -> NodeId {
    let place = who.and_then(|it| doc.state::<Places>(doc.root())?.0.get(&it).copied());
    let node = match (far, place) {
        (Far::Waits, _) => ui!(retain doc, at => <i class="needs"><i:asks/></i>),
        (Far::Done, _) => ui!(retain doc, at => <i:{Icon::Done} class="sign-shape sign-done"/>),
        (Far::Stopped, _) => ui!(retain doc, at => <i:{Icon::Wrong} class="sign-shape sign-wrong"/>),
        (Far::Limit, _) => marks::draw(doc, at, Sign::Limit, Icon::Limit),
        (Far::Works, Some(place)) => works(doc, at, place),
        (_, Some(place)) => self::who(doc, at, place, far == Far::ToCome),
        (_, None) => {
            ui!(retain doc, at => <i class="who nobody" aria-hidden="true"><svg viewBox="0 0 24 24"><path class="helper-ground" d="M12 3 19.8 7.5V16.5L12 21 4.2 16.5V7.5Z"/></svg></i>)
        }
    };
    doc.add_class(node, "helper-is");
    for (is, class) in [
        (Far::ToCome, "to-come"),
        (Far::Works, "works"),
        (Far::Waits, "asks"),
        (Far::Done, "done"),
        (Far::Stopped, "failed"),
    ] {
        doc.toggle_class(node, class, is == far);
    }
    node
}

/// It was done a moment ago: the light goes over it once more.
pub fn done(doc: &mut Document, at: NodeId) -> NodeId {
    let now = doc.now;
    ui!(retain doc, at => <i class="gleams helper-is done" aria-hidden="true"><i:{Icon::Done} class="sign-shape sign-done"/>{|doc: &mut Document, at| gleam::over(doc, at, Goes::Once(now))}</i>)
}

/// A sign asks for its next picture when it is painted, and for none where nobody sees it. So all are painted anew when
/// somebody does.
pub fn go_on(doc: &mut Document) {
    doc.query_all(".glyph, .gleam").into_iter().flatten().for_each(|sign| doc.mark_repaint(sign));
}

/// Whether one of them says that something is at work. With less motion they come too seldom to count as what moves.
pub fn at_work(doc: &Document) -> bool {
    let works = |it: NodeId| {
        doc.painted::<Dots>(it).is_some()
            || doc.painted::<Arc>(it).is_some_and(|it| !it.still)
            || doc.painted::<Hexagon>(it).is_some()
            || doc.painted::<Cells>(it).is_some_and(|it| !it.still)
            || doc.painted::<Face>(it).is_some_and(|it| it.at_work())
            || doc.painted::<gleam::Gleam>(it).is_some_and(|it| it.at_work())
    };
    doc.query_all(".glyph, .gleam").into_iter().flatten().any(works)
}

/// A session at work, wherever it is one of many: in a list, in its tab, in a plan. `still`: it only waits for something that it
/// began.
pub fn one_of_many(doc: &mut Document, at: NodeId, still: bool) -> NodeId {
    let node = ui!(retain doc, at => <i class="glyph" style="width: 14px; height: 14px" aria-hidden="true"></i>);
    let was = doc.painted::<Arc>(node).map(|it| it.still);
    if was != Some(still) {
        // Where its place was there before it, it comes out of the dot that stood there.
        let came = doc.parent(at).filter(|it| was.is_none() && stood(doc, *it)).map(|_| doc.now);
        doc.set_painted(node, Arc { still, ink: Rgba::BLACK, came });
    }
    lent::offers(doc, node);
    node
}

/// Whether a picture had this already.
fn stood(doc: &Document, it: NodeId) -> bool {
    doc.rect_now(it).raw().w > 0.0
}

/// How the ring leaves a place in which another sign comes: it goes out there, over what comes.
pub const GIVES: ExitTransition = ExitTransition::class("gives");

/// How it stood when it was drawn last, and whether it turned from work to that.
struct Was(&'static str, bool);

/// It ended while one looks: its ring gives way to the sign. Nobody sees that of one that comes with it.
pub fn turns(doc: &mut Document, node: NodeId, light: &'static str) {
    let turned = doc.take_state::<Was>(node).is_some_and(|Was(was, turned)| {
        if was == light { turned } else { was == "busy" && !light.starts_with("read") }
    });
    doc.toggle_class(node, "turned", turned);
    doc.set_state(node, Was(light, turned));
}

/// Over the box of a talk while its agent is at work, whatever it does. The words beside it say that.
pub fn over_box(doc: &mut Document, at: NodeId) -> NodeId {
    let node = ui!(retain doc, at => <i class="glyph" style="width: 16px; height: 16px" aria-hidden="true"></i>);
    if doc.painted::<Hexagon>(node).is_none() {
        let came = doc.closest(at, ".box-above").filter(|it| stood(doc, *it)).map(|_| doc.now);
        doc.set_painted(node, Hexagon { ink: Rgba::BLACK, came });
    }
    lent::offers(doc, node);
    node
}

/// Nova itself writes. Nobody else has this.
pub fn writes(doc: &mut Document, at: NodeId) -> NodeId {
    // The words beside it say what works.
    let node = ui!(retain doc, at => <i class="glyph" style={format!("width: {0}px; height: {0}px", small::SIZE)} aria-hidden="true"></i>);
    if doc.painted::<Dots>(node).is_none() {
        doc.set_painted(node, Dots { ink: Rgba::BLACK });
    }
    lent::offers(doc, node);
    node
}

/// What happens now, before the words that say it, in a talk.
pub fn now(doc: &mut Document, at: NodeId, does: Shape) -> NodeId {
    cells(doc, at, does, 16)
}

/// Something is asked for right now, in the place of the picture of a service.
pub fn waits(doc: &mut Document, at: NodeId) -> NodeId {
    cells(doc, at, Shape::Run, 18)
}

fn cells(doc: &mut Document, at: NodeId, does: Shape, size: u32) -> NodeId {
    let size = format!("width: {size}px; height: {size}px");
    let node = ui!(retain doc, at => <i class="glyph" style={size} aria-hidden="true"></i>);
    let other = doc.painted_mut::<Cells>(node).map(|mut it| std::mem::replace(&mut it.does, does) != does);
    match other {
        None => doc.set_painted(node, Cells::new(does)),
        Some(true) => doc.mark_paint(node),
        Some(false) => {}
    }
    lent::offers(doc, node);
    node
}

/// What the agent of this talk does this second.
pub fn does(nova: &Nova, thing: nova_model::ThingId) -> Shape {
    match nova.desk.entry(thing).map(|it| it.sign) {
        Some(Sign::Works(does)) => does,
        _ => Shape::Think,
    }
}

/// The colours of the face: the name that is kept, and in tokens.css `--face-` with that. An unknown one is the first.
pub const COLOURS: [(&str, &str); 7] = [
    ("white", "White"),
    ("coral", "Coral"),
    ("amber", "Amber"),
    ("green", "Green"),
    ("blue", "Blue"),
    ("violet", "Violet"),
    ("pink", "Pink"),
];

pub fn colour(name: &str) -> &'static str {
    COLOURS.into_iter().find(|it| it.0 == name).unwrap_or(COLOURS[0]).0
}

/// How the person made it look.
pub fn looks(nova: &Nova) -> (&'static str, Form) {
    nova.desk.face().map_or((COLOURS[0].0, Form::Soft), |it| (colour(&it.color), Form::of(&it.shape)))
}

/// Nova's face, and nobody else's, 16 to 96. What it shows comes from what Nova is at. What lies behind it is `--ground`
/// of its place. When it needs the person the sign of that lies on its shoulder; at 16 there is no room for one.
pub fn nova(doc: &mut Document, at: NodeId, nova: &Nova, size: u32) -> NodeId {
    let mood = match mood(nova).0 {
        Mood::Needs if size <= 16 => Mood::Rest,
        it => it,
    };
    face(doc, at, mood, looks(nova), size)
}

/// The same as it would look.
pub fn face(doc: &mut Document, at: NodeId, mood: Mood, (colour, form): (&str, Form), size: u32) -> NodeId {
    let wide = (f64::from(size) * 0.32).max(12.0);
    let from = |way: f64| f64::from(size) / 2.0 + way * face::shoulder(size.into()) - wide / 2.0;
    let sign = format!("left: {:.1}px; top: {:.1}px; --sign: {wide:.0}px", from(1.0), from(-1.0));
    let node = ui!(retain doc, at =>
        <i class="glyph" style={format!("width: {size}px; height: {size}px; color: var(--face-{colour})")} aria-hidden="true">
            if mood == Mood::Needs { <i class="needs calls" style={sign}><i:asks/></i> }
        </i>
    );
    match doc.painted_mut::<Face>(node).map(|mut it| it.set(mood, form)) {
        None => doc.set_painted(node, Face::new(mood, form)),
        Some(true) => doc.mark_paint(node),
        Some(false) => {}
    }
    node
}

/// What a computer is, dimmed, and the small mark that it sleeps. Of one that only does not answer nobody knows that, so it has
/// no mark.
pub fn asleep(doc: &mut Document, at: NodeId, made: nova_model::computer::Kind, silent: bool) -> NodeId {
    ui!(retain doc, at => <span class="gone-is"><i:{marks::computer(made)}/>if !silent { <i:{Icon::Away} class="gone-mark"/> }</span>)
}

/// A computer that is away, the same wherever that is said: its own sign, dimmed, with one small mark, and its short name.
/// Under the pointer stands since when and what it means, and that is what one hears. `tells`: not where the line around it
/// says so already. The engine of the computer that one sits at has no sign, as that one is not away.
pub fn gone(doc: &mut Document, at: NodeId, it: &Absent, tells: bool) -> NodeId {
    if it.engine {
        return ui!(retain doc, at => <span class="fades">{it.says()}</span>);
    }
    let mut heard = NodeId::default();
    let node = ui!(retain doc, at =>
        <span class="gone"><span ref={&mut heard} class="gone-in" role={tells.then_some("img")}>{|doc: &mut Document, at| asleep(doc, at, it.made, it.silent)}<span class="fades">{&it.nick}</span></span></span>
    );
    if tells {
        for (node, attribute) in [(node, "title"), (heard, "aria-label")] {
            let it = it.clone();
            clock::names(doc, node, attribute, it.seen, move |ms| it.tells(ms));
        }
    }
    node
}

/// A line that is heard as these words says behind them who is away. Else the words stay as they are.
pub fn hears_gone(doc: &mut Document, node: NodeId, before: String, it: Option<&Absent>) {
    match it.cloned() {
        None => clock::forgets(doc, node, "aria-label", &before),
        Some(it) => {
            clock::names(doc, node, "aria-label", it.seen, move |ms| marks::listed(&[&before, &it.tells(ms)]));
        }
    }
}

/// Beside its name, and the foot has the whole sentence.
pub fn away(nova: &Nova, id: nova_model::ThingId) -> &str {
    match nova.desk.away_from(id) {
        words::ENGINE_AWAY => "Not responding",
        it => it,
    }
}

/// What Nova is in, and which errand it is at. What it does for that this moment stands in the talk.
pub fn mood(nova: &Nova) -> (Mood, Option<String>) {
    let Some((id, it)) = nova.desk.nova().and_then(|id| Some((id, nova.desk.entry(id)?))) else {
        return (Mood::Asleep, None);
    };
    if it.away {
        return (Mood::Asleep, Some(away(nova, id).into()));
    }
    let errands = nova.desk.errands();
    let waits = errands.iter().find(|it| nova.desk.errand_waits(it));
    let at = waits.or(errands.iter().find(|it| !it.state.over())).map(|it| it.what.clone());
    let mood = match it.sign {
        Sign::NeedsYou => Mood::Needs,
        _ if nova.desk.run_that_asks().is_some() => Mood::Needs,
        Sign::Works(Shape::Think) => Mood::Thinks,
        Sign::Works(_) => Mood::Works,
        _ if waits.is_some() => Mood::Needs,
        _ if nova.here() == Some(id) && !nova.desk.paper(id).text.is_empty() => Mood::Listens,
        Sign::New | Sign::Seen | Sign::Waits => Mood::Done,
        Sign::None | Sign::Limit | Sign::Stopped => Mood::Rest,
    };
    (mood, at)
}

/// Towards its goal and never past it. True while it moves.
fn follow([at, speed]: &mut [f64; 2], goal: f64, rate: f64, dt: f64) -> bool {
    let d = *at - goal;
    let (k, e) = ((*speed + rate * d) * dt, (-rate * dt).exp());
    let x = (d + k) * e;
    if d * x < 0.0 || x.abs() < 4e-3 && speed.abs() < 0.06 {
        (*at, *speed) = (goal, 0.0);
    } else {
        (*at, *speed) = (goal + x, (*speed - rate * k) * e);
    }
    *speed != 0.0 || *at != goal
}

fn mix(a: f64, b: f64, k: f64) -> f64 {
    a + (b - a) * k
}
