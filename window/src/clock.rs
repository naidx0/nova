//! How long something goes on, and how long ago it was. It counts by itself, and nothing around it is drawn for that. The
//! next time stands there in one picture: only a number that changes because something happened rolls (`count`).

use std::{cell::RefCell, rc::Rc};

use nova_desk::words;
use nova_model::Ms;
use stencil_ui::{Document, NodeId, TimerId, ui};

use crate::nova::now;
use crate::signs::{lent::Lent, under};

#[cfg(test)]
mod tests;

#[derive(Clone)]
struct Since {
    at: Ms,
    says: Rc<dyn Fn(Ms) -> String>,
    /// At this time of the wall it is asked again.
    next: Ms,
}

/// Before other words, as a talk says it. It has room for the longest it can say, so that those never move.
pub fn draw(doc: &mut Document, at: NodeId, since: Ms) -> NodeId {
    counts(doc, at, since, words::counts)
}

/// As short as it can be said, for the end of a line.
pub fn short(doc: &mut Document, at: NodeId, since: Ms) -> NodeId {
    counts(doc, at, since, words::clock)
}

/// The same for a step, and nothing until it is worth to be said.
pub fn step(doc: &mut Document, at: NodeId, since: Ms) -> NodeId {
    counts(doc, at, since, |ms| if ms < nova_desk::CLOCK { String::new() } else { words::clock(ms) })
}

/// Beside a question between agents.
pub fn waits(doc: &mut Document, at: NodeId, since: Ms) -> NodeId {
    counts(doc, at, since, words::no_answer)
}

/// Words that change with each second until a moment that comes, and then no more. They are given how long it is since then,
/// which is less than nothing before.
pub fn until(doc: &mut Document, at: NodeId, then: Ms, says: impl Fn(Ms) -> String + 'static) -> NodeId {
    let node = ui!(retain doc, at => <span></span>);
    beats_with(doc, node, then, Rc::new(says), wall(doc));
    node
}

/// What stands there with the next second.
struct Held(Rc<RefCell<String>>);

/// Other words for what `holds` made: nothing is drawn for them before the next second.
pub fn held(doc: &mut Document, node: NodeId, words: &str) {
    let Some(it) = doc.state::<Held>(node).filter(|it| *it.0.borrow() != words) else { return };
    words.clone_into(&mut it.0.borrow_mut());
    let next = (wall(doc) / 1_000 + 1) * 1_000;
    if let Some(it) = doc.state_mut::<Since>(node) {
        it.next = next;
    }
    comes(doc, next);
}

/// Words that come as often as a program says something, and stand there anew only with the next second: mostly the clock beside
/// them needs that picture anyway. `now`: they stand there at once.
pub fn holds(doc: &mut Document, at: NodeId, words: &str, now: bool) -> NodeId {
    let node = ui!(retain doc, at => <pre></pre>);
    if doc.state::<Held>(node).is_some() && !now {
        held(doc, node, words);
        return node;
    }
    let held = Rc::new(RefCell::new(words.to_owned()));
    let (says, wall) = (held.clone(), wall(doc));
    doc.set_state(node, Held(held));
    beats_with(doc, node, wall, Rc::new(move |_| says.borrow().clone()), wall);
    node
}

/// How long ago it was.
pub fn ago(doc: &mut Document, at: NodeId, then: Ms) -> NodeId {
    timed(doc, at, then, words::passed)
}

/// The same as short as it can be said, for the end of a line: "now", "5 min".
pub fn brief(doc: &mut Document, at: NodeId, then: Ms) -> NodeId {
    timed(doc, at, then, words::ago)
}

/// How old numbers are: "5 min ago". New ones say nothing.
pub fn said(doc: &mut Document, at: NodeId, then: Ms) -> NodeId {
    timed(doc, at, then, words::said)
}

/// Beside what a helper does: nothing while something came of it lately. `goes_on`: a step of it runs since then.
pub fn quiet(doc: &mut Document, at: NodeId, heard: Ms, goes_on: bool) -> NodeId {
    timed(doc, at, heard, if goes_on { words::runs_for } else { words::quiet })
}

/// Words with how long ago it was, or that change with it. They are given how long it is. Two beside each other each need a
/// node around them: in one the kit takes the second for the first.
pub fn tells(doc: &mut Document, at: NodeId, then: Ms, says: impl Fn(Ms) -> String + 'static) -> NodeId {
    let node = ui!(retain doc, at => <span></span>);
    counts_on(doc, node, then, Rc::new(says), Place::Words);
    node
}

/// Until when a plan is at its limit, and how far the hours of the person are ahead. These words change at midnight and in the last
/// minute, so they are looked at on the hours of the person.
pub fn plan_opens(doc: &mut Document, at: NodeId, (until, ahead): (Ms, Ms)) -> NodeId {
    let hour = until - (until + ahead).rem_euclid(HOUR);
    tells(doc, at, hour, move |ms| words::plan_opens(until, hour + ms, ahead))
}

/// The same for what is only heard or stands under the pointer: this attribute of a node that has it from here alone.
pub fn names(
    doc: &mut Document,
    node: NodeId,
    attribute: &'static str,
    then: Ms,
    says: impl Fn(Ms) -> String + 'static,
) {
    counts_on(doc, node, then, Rc::new(says), Place::Attribute(attribute));
}

/// Whether nothing came of a helper for so long that no light goes over its name.
pub fn silent(heard: Ms, wall: Ms) -> bool {
    let ms = wall - heard;
    !words::quiet(ms).is_empty()
}

const MINUTE: Ms = 60_000;
const HOUR: Ms = 60 * MINUTE;

/// All that count. The window wakes when the first of them says something else. Until then one that comes counts from the same
/// second: to read the wall for each of them can split one second across two pictures.
struct Beat {
    all: Vec<NodeId>,
    wall: Ms,
    next: Ms,
    /// The moment of the document for that, and none while nobody sees the window.
    asked: Option<(f64, TimerId)>,
}

/// This attribute says the same from now on, whatever counted in it.
pub fn forgets(doc: &mut Document, node: NodeId, attribute: &'static str, words: &str) {
    if doc.take_state::<Was>(node).is_some()
        && let Some(passes) = doc.state_mut::<Passes>(doc.root())
    {
        passes.all.retain(|it| *it != node);
    }
    doc.set_attr(node, attribute, words.to_owned());
}

fn wall(doc: &Document) -> Ms {
    let now = now();
    doc.state::<Beat>(doc.root()).map_or(now, |beat| now.min(beat.next - 1).max(beat.wall))
}

fn counts(doc: &mut Document, at: NodeId, since: Ms, says: fn(Ms) -> String) -> NodeId {
    let wall = wall(doc);
    // Something without a beginning says no time.
    if since <= 0 {
        return ui!(retain doc, at => <span></span>);
    }
    let node = ui!(retain doc, at => <span class="digits clock" class:long={seconds(since, wall) >= MINUTE}></span>);
    beats_with(doc, node, since, Rc::new(move |ms| says(ms.max(0))), wall);
    node
}

/// A line in the colours of its program, as it stands there.
struct Inked(String);

/// These words are there now. Of `nova_model::Call::inked` each part has its colour.
fn stands(doc: &mut Document, node: NodeId, words: &str) {
    if !words.contains('\u{1b}') {
        doc.take_state::<Inked>(node);
        doc.set_frame_text(node, words);
        return;
    }
    if doc.state::<Inked>(node).is_some_and(|it| it.0 == words) {
        return;
    }
    if doc.state::<Inked>(node).is_none() {
        doc.set_text(node, "");
    }
    let of = |ink: nova_model::Ink| INKS[usize::from(ink).min(INKS.len() - 1)];
    ui!(retain doc, node => <span>for (n, (ink, part)) in nova_model::inks(words).into_iter().enumerate(), key = n { <span class={of(ink)}>{part}</span> }</span>);
    doc.set_state(node, Inked(words.into()));
}

/// By the bits of `nova_model::Ink`.
const INKS: [&str; 9] = [
    "ink-as-is",
    "ink-red",
    "ink-green",
    "ink-yellow",
    "ink-blue",
    "ink-magenta",
    "ink-cyan",
    "ink-as-is",
    "ink-quiet",
];

/// From here on this node counts with the others. How long it can rest is found out with their next beat, and not each time that
/// a row is drawn anew.
fn beats_with(doc: &mut Document, node: NodeId, at: Ms, says: Rc<dyn Fn(Ms) -> String>, wall: Ms) {
    let root = doc.root();
    stands(doc, node, &says(whole(at, wall)));
    let (is_new, is_held) = (doc.state::<Since>(node).is_none(), doc.state::<Held>(node).is_some());
    let next = if is_held { Ms::MAX } else { (wall / 1_000 + 1) * 1_000 };
    doc.set_state(node, Since { at, says, next });
    if doc.state::<Beat>(root).is_none() {
        doc.set_state(root, Beat { all: vec![], wall, next: Ms::MAX, asked: None });
    }
    let beat = doc.state_mut::<Beat>(root).expect("it was just put there");
    beat.wall = wall;
    if is_new {
        beat.all.push(node);
    }
    comes(doc, next);
}

/// One of them says something else then, and the window wakes for the first. Not while nobody sees it: `turn` asks again with
/// the first picture that somebody can see.
fn comes(doc: &mut Document, next: Ms) {
    let (root, is_seen) = (doc.root(), !doc.occluded());
    let Some(beat) = doc.state_mut::<Beat>(root).filter(|it| next < it.next) else { return };
    beat.next = next;
    if let Some((_, before)) = beat.asked.take() {
        doc.cancel_timer_for(root, before);
    }
    if is_seen {
        let (begun, wall) = together(doc);
        let left = (next - wall).max(0) as f64;
        let at = begun + left + if left > 1_000.0 { LATER } else { 0.0 };
        let asked = (at, doc.after_for(root, at - doc.now, beats));
        doc.state_mut::<Beat>(root).expect("it was just there").asked = Some(asked);
    }
}

/// When the picture began, by the clock of the document and by the one at the wall. The first stands still while a picture is
/// worked out, and the other goes on: what is left until a second is reckoned from here.
#[derive(Clone, Copy)]
struct Begun(f64, Ms);

/// As early as can be in each picture.
pub fn begins(doc: &mut Document) {
    let (root, it) = (doc.root(), Begun(doc.now, now()));
    if doc.state::<Begun>(root).is_none_or(|before| before.0 != it.0) {
        doc.set_state(root, it);
    }
}

/// Two moments that are the same one, for both clocks.
fn together(doc: &mut Document) -> (f64, Ms) {
    let (root, wall) = (doc.root(), now());
    match doc.state::<Begun>(root) {
        Some(&Begun(at, then)) if (then..then + MINUTE).contains(&wall) => (at, then),
        // There was no picture yet, or the clock at the wall was put right since then.
        _ => {
            doc.set_state(root, Begun(doc.now, wall));
            (doc.now, wall)
        }
    }
}

fn beats(doc: &mut Document) {
    begins(doc);
    let (root, wall) = (doc.root(), now());
    let Some(mut beat) = doc.take_state::<Beat>(root) else { return };
    if let Some((_, before)) = beat.asked.take() {
        doc.cancel_timer_for(root, before);
    }
    if doc.occluded() {
        doc.set_state(root, beat);
        return;
    }
    // The clock of the pictures was a little ahead of the wall. To draw what is due now would be to draw twice for one second.
    // Where the wall stands still nothing is waited for.
    if wall > beat.wall && (1..=AHEAD).contains(&(beat.next - wall)) {
        let next = std::mem::replace(&mut beat.next, Ms::MAX);
        beat.wall = wall;
        doc.set_state(root, beat);
        return comes(doc, next);
    }
    // It was put back, so what was to come next comes later.
    let back = wall < beat.wall;
    // What was asked for is due, also where the two clocks do not go on together.
    let due = wall.max(beat.next);
    let mut next = Ms::MAX;
    beat.all.retain(|&node| {
        let Some(mut it) = doc.state::<Since>(node).cloned() else { return false };
        if back || it.next <= due {
            let long = whole(it.at, wall);
            let words = (it.says)(long);
            stands(doc, node, &words);
            doc.toggle_class(node, "long", long >= MINUTE);
            // What is held is another one only when somebody says so.
            it.next = if doc.state::<Held>(node).is_some() {
                Ms::MAX
            } else {
                wall / 1_000 * 1_000 + same_for(&it, long, &words)
            };
            doc.set_state(node, it.clone());
        }
        next = next.min(it.next);
        true
    });
    if !beat.all.is_empty() {
        doc.set_state(root, Beat { wall, next: Ms::MAX, ..beat });
        comes(doc, next);
    }
}

/// So long it says the same: mostly until the next second or minute, and else for an hour or a day.
fn same_for(it: &Since, long: Ms, words: &str) -> Ms {
    let soon = (1..=60).map(|n| n * 1_000).find(|&more| (it.says)(long + more) != words);
    soon.unwrap_or_else(|| if long < 0 { MINUTE } else { lasts(long, words, &*it.says) - long })
}

/// Something that was, and that says by itself how long ago. The window asks once for the moment in which the first of all
/// these words is another one, so it sleeps for as long as they are right.
#[derive(Clone)]
struct Was {
    then: Ms,
    says: Rc<dyn Fn(Ms) -> String>,
    place: Place,
    /// At this time of the wall it says something else.
    next: Ms,
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Words,
    Attribute(&'static str),
}

/// All of them, when they were looked at last, and when the next one changes and the window is to wake for that.
struct Passes {
    all: Vec<NodeId>,
    seen: Ms,
    first: Ms,
    wakes: Ms,
    /// One came, or is about something else.
    fresh: bool,
    /// The moment of the document that the window asked for. It can be taken back, which `wake_at` cannot.
    asked: Option<(f64, TimerId)>,
}

/// Those that change so close to each other do it in one picture. Nobody is told the wrong time for longer than that.
const TOGETHER: Ms = 10_000;
/// The same in a window that nobody touched for a while: one picture a minute, for all. One alone takes 90 MB for a moment, and ten
/// sessions in the list can ask for ten of them. With the first touch all are right.
const AT_REST: Ms = MINUTE;

fn timed(doc: &mut Document, at: NodeId, then: Ms, says: fn(Ms) -> String) -> NodeId {
    // Something without a beginning says no time.
    if then <= 0 {
        return ui!(retain doc, at => <span></span>);
    }
    let node = ui!(retain doc, at => <span class="digits"></span>);
    counts_on(doc, node, then, Rc::new(says), Place::Words);
    node
}

fn counts_on(doc: &mut Document, node: NodeId, then: Ms, says: Rc<dyn Fn(Ms) -> String>, place: Place) {
    let (root, wall) = (doc.root(), now());
    let known = doc.state::<Was>(node).is_some();
    let mut it = Was { then, says, place, next: Ms::MAX };
    turns(doc, node, &mut it, wall);
    doc.set_state(node, it);
    if doc.state::<Passes>(root).is_none() {
        doc.set_state(
            root,
            Passes { all: vec![], seen: wall, first: Ms::MAX, wakes: Ms::MAX, fresh: true, asked: None },
        );
    }
    let all = doc.state_mut::<Passes>(root).expect("it was just put there");
    all.fresh = true;
    if !known {
        all.all.push(node);
    }
}

/// It says what is right now, and knows until when.
fn turns(doc: &mut Document, node: NodeId, it: &mut Was, wall: Ms) {
    let long = wall - it.then;
    let words = (it.says)(long);
    it.next = it.then + lasts(long, &words, &*it.says);
    match it.place {
        Place::Words => {
            if doc.parent(node).is_some_and(|it| doc.has_class(it, "silences"))
                && let Some(helper) = doc.closest(node, ".helps")
            {
                doc.toggle_class(helper, "silent", silent(it.then, wall));
            }
            doc.set_frame_text(node, &words);
        }
        Place::Attribute(name) => doc.set_attr(node, name, words),
    }
}

/// Until it is so long ago these words are right. They change at whole minutes, later only at whole hours, and then at days.
/// Of what is still to come it is the same, the other way round.
fn lasts(long: Ms, words: &str, says: &dyn Fn(Ms) -> String) -> Ms {
    const DAY: Ms = 24 * HOUR;
    let mut at = long;
    // What is only said in years asks once in two hundred days.
    for _ in 0..200 {
        at = match at {
            // Until then a whole one is over in the moment behind it.
            ..0 => {
                let step = if at <= -2 * DAY {
                    DAY
                } else if at <= -HOUR {
                    HOUR
                } else {
                    MINUTE
                };
                let whole = at / step * step;
                if whole > at { whole } else { at + 1 }
            }
            0..HOUR => (at / MINUTE + 1) * MINUTE,
            HOUR..172_800_000 => (at / HOUR + 1) * HOUR,
            _ => (at / DAY + 1) * DAY,
        };
        if says(at) != words {
            break;
        }
    }
    at
}

/// Before each picture. The window wakes for the next of them, and not while nobody sees it. A computer that slept and a clock
/// that was put right are found here too: only the clock at the wall counts.
pub fn turn(doc: &mut Document) {
    if doc.occluded() {
        return;
    }
    let (root, wall, clock, (begun, then)) = (doc.root(), now(), doc.now, together(doc));
    if let Some(it) = doc.state_mut::<Beat>(root) {
        // Its second is over, or the clock was put back.
        if wall < it.wall || wall >= it.next {
            beats(doc);
        } else if it.next < Ms::MAX && it.asked.is_none_or(|(at, _)| at - begun > (it.next - then) as f64 + LATER) {
            // It is right until then, only the window would wake too late: nobody saw it, the computer slept, or the clock was
            // put forward a little. So it asks anew, and what is held goes on waiting for its second.
            let next = std::mem::replace(&mut it.next, Ms::MAX);
            comes(doc, next);
        }
    }
    let Some(mut passes) = doc.take_state::<Passes>(root) else { return };
    // It was put back, so what was to come next comes later.
    let back = wall < std::mem::replace(&mut passes.seen, wall);
    // At rest much wakes the window and draws nothing. One that is due does not make a picture of that, but waits for the others.
    let rests = crate::pace::rests(doc);
    if std::mem::take(&mut passes.fresh) || back || wall >= if rests { passes.wakes } else { passes.first } {
        let mut next = Vec::with_capacity(passes.all.len());
        passes.all.retain(|&node| {
            let Some(mut it) = doc.state::<Was>(node).cloned() else { return false };
            if back || it.next <= wall {
                turns(doc, node, &mut it, wall);
                next.push(it.next);
                doc.set_state(node, it);
            } else {
                next.push(it.next);
            }
            true
        });
        let Some(first) = next.iter().copied().min() else {
            if let Some((_, asked)) = passes.asked {
                doc.cancel_timer_for(root, asked);
            }
            return;
        };
        let together = if rests { AT_REST } else { TOGETHER };
        passes.first = first;
        passes.wakes = next.into_iter().filter(|it| *it - first <= together).max().unwrap_or(first);
    }
    let wakes = begun + (passes.wakes - then) as f64 + LATER;
    if passes.asked.is_none_or(|(at, _)| at <= clock || (at - wakes).abs() > 1_000.0) {
        if let Some((_, before)) = passes.asked {
            doc.cancel_timer_for(root, before);
        }
        passes.asked = Some((wakes, doc.after_for(root, wakes - clock, turn)));
    }
    doc.set_state(root, passes);
}

/// Whether some of them change in this picture, in a window at rest.
pub fn changes(doc: &Document) -> bool {
    doc.state::<Passes>(doc.root()).is_some_and(|it| it.asked.is_some() && now() >= it.wakes)
}

/// Nobody sees the window from here on, so it wakes for none of them. `turn` asks again with the first picture that somebody
/// can see.
pub fn sleeps(doc: &mut Document) {
    let root = doc.root();
    let passes = doc.state_mut::<Passes>(root).and_then(|it| it.asked.take());
    let beat = doc.state_mut::<Beat>(root).and_then(|it| it.asked.take());
    for (_, asked) in passes.into_iter().chain(beat) {
        doc.cancel_timer_for(root, asked);
    }
}

/// The two clocks do not go by the same milliseconds, and to wake a little too early would be to wake twice.
const LATER: f64 = 20.0;
/// What wakes the window no more than this before its second was meant for that second.
const AHEAD: Ms = 50;

/// Count the same wall-clock boundaries while running and when the final duration arrives.
pub fn seconds(start: Ms, end: Ms) -> Ms {
    whole(start, end).max(0)
}

/// The same also when the end is before the start.
fn whole(start: Ms, end: Ms) -> Ms {
    (end / 1_000 - start / 1_000) * 1_000
}

/// The light of a talk: over the words of what is done now (`--at-work`), and with every second time along the line of the
/// box (`--shoots`). They are one light and begin in the same moment, so there is one clock for all of them. Who comes later
/// joins it, and keeps its place when its words change.
struct Sweep {
    start: f64,
    lit: Vec<Ray>,
}
struct Lit;

struct Ray {
    it: NodeId,
    light: Light,
    /// When it was seen last, and how wide it was.
    seen: Option<(f64, f64)>,
}

/// So long one that was seen counts as seen. To ask in each picture where it stands took a fifteenth of the work while an
/// agent writes.
const SEEN: f64 = 100.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Light {
    Words,
    Line,
}

pub const WORDS: f64 = 2400.0;
pub const LINE: f64 = 4800.0;
/// So long it is on its way along the line, as `shoots` in talk.css.
pub const RUNS: f64 = 1000.0;
/// Points a millisecond over the words, and how wide it is there, as `.talk-says` in look.css.
const GOES: f64 = 0.3;
pub const WIDE: f64 = 96.0;
/// So far it goes until it comes again.
pub const WAY: f64 = GOES * WORDS;
/// The kit can sample the previous 15 Hz tick when it takes over. Even that tick must be past the edge.
const PAST: f64 = 1000.0 / 15.0;

/// Without a light, as in look.css: a sheet of glass lies over it.
const UNDER: &str = "under-glass";

/// Looks where the lights of a talk stand. Before `runs` and `shoots`, in every picture.
pub fn looks(doc: &mut Document) {
    let (root, now) = (doc.root(), doc.now);
    let Some(mut sweep) = doc.take_state::<Sweep>(root) else { return };
    for ray in &mut sweep.lit {
        if ray.seen.is_none_or(|(at, _)| now - at >= SEEN) {
            let lit = doc.state::<Lit>(ray.it).is_some();
            let under = lit && under::is(doc, ray.it);
            if lit && doc.has_class(ray.it, UNDER) != under {
                doc.toggle_class(ray.it, UNDER, under);
                joins(doc, ray.it, sweep.start);
            }
            let seen = lit && !under && doc.visible(ray.it);
            ray.seen = seen.then(|| (now, f64::from(doc.rect_now(ray.it).raw().w)));
        }
    }
    doc.set_state(root, sweep);
}

/// Since when the light over the words is on its way, in milliseconds. Where no talk has one, what goes with it goes on.
pub fn light(doc: &Document) -> f64 {
    (doc.now - doc.state::<Sweep>(doc.root()).map_or(0.0, |it| it.start)).rem_euclid(WORDS)
}

/// How long until a light of a talk moves. Nothing while one does, and none when there is none.
pub fn runs(doc: &Document) -> Option<f64> {
    due(doc, |_| true)
}

/// Whether the one along the line is on its way. It goes three times as fast as the one over the words.
pub fn shoots(doc: &Document) -> bool {
    due(doc, |it| it == Light::Line) == Some(0.0)
}

fn due(doc: &Document, of: impl Fn(Light) -> bool) -> Option<f64> {
    if crate::pace::at_once(doc) || doc.occluded() {
        return None;
    }
    let sweep = doc.state::<Sweep>(doc.root())?;
    let since = (doc.now - sweep.start).rem_euclid(LINE);
    let lit = sweep.lit.iter().filter(|ray| of(ray.light) && doc.state::<Lit>(ray.it).is_some());
    lit.filter_map(|ray| {
        // The system plays it. Of the one along the line a Mac has to hear each time when it goes next, all else goes on.
        if doc.state::<Lent>(ray.it).is_some() {
            return (ray.light == Light::Line && ONCE).then_some(LINE - since);
        }
        let (_, wide) = ray.seen?;
        let (period, duration) = match ray.light {
            Light::Line => (LINE, RUNS),
            Light::Words => (WORDS, (WIDE + wide) / GOES),
        };
        let at = since % period;
        Some(if at < duration + PAST { 0.0 } else { period - at })
    })
    .reduce(f64::min)
}

/// A Mac is told of each time that the light goes along the line. Windows is told once, and then it goes again and again.
const ONCE: bool = cfg!(target_os = "macos");

/// When the light goes along the line: next, or it began to when it is on its way, where the system is told of each time.
/// Else since when it does. In milliseconds of the document.
pub fn line(doc: &Document) -> Option<f64> {
    let start = began(doc)?;
    if !ONCE {
        return Some(start);
    }
    let since = (doc.now - start).rem_euclid(LINE);
    let next = if since < RUNS { 0.0 } else { 1.0 };
    // The same number in every picture until then.
    Some(start + (((doc.now - start) / LINE).floor() + next) * LINE)
}

/// When the lights of a talk began, all of them. In milliseconds of the document.
pub fn began(doc: &Document) -> Option<f64> {
    doc.state::<Sweep>(doc.root()).map(|sweep| sweep.start)
}

/// The system has this light, or it is ours again and goes on where it is.
pub fn lends(doc: &mut Document, node: NodeId, it: bool) {
    if title(doc, node) {
        doc.toggle_class(node, "title-played", it);
        if !it {
            goes_over(doc, node);
        }
        return;
    }
    let Some(start) = began(doc) else { return };
    for (light, played) in [("edge-light", "edge-played"), ("talk-says", "says-played"), ("told-lit", "says-played")] {
        if doc.has_class(node, light) {
            doc.toggle_class(node, played, it);
            joins(doc, node, start);
        }
    }
}

/// It begins now, on this beat, where the others are. With the next picture another one can have come.
fn joins(doc: &mut Document, node: NodeId, start: f64) {
    let beat = doc.frame_policy().beat_floor(doc.now);
    doc.set_style(node, format!("animation-delay: -{}ms", (beat - start).rem_euclid(LINE)));
    doc.resolve_pending_styles(node);
}

pub fn shine(doc: &mut Document, name: Option<NodeId>, light: Light) {
    let Some(name) = name else { return };
    if light == Light::Words {
        crate::signs::lent::offers(doc, name);
    }
    if doc.state::<Lit>(name).is_none() {
        let root = doc.root();
        let beat = doc.frame_policy().beat_floor(doc.now);
        let mut sweep = doc.take_state::<Sweep>(root).unwrap_or(Sweep { start: beat, lit: vec![] });
        sweep.lit.retain(|ray| doc.state::<Lit>(ray.it).is_some());
        // The first one begins at its beginning, and not somewhere in the middle.
        if sweep.lit.is_empty() {
            sweep.start = beat;
        }
        sweep.lit.push(Ray { it: name, light, seen: None });
        let start = sweep.start;
        doc.set_state(root, sweep);
        joins(doc, name, start);
        doc.set_state(name, Lit);
    }
}

/// The way of the light over the title of a session and its rest, as `passes` in look.css.
const PASSES: f64 = 23_000.0;

/// So long it takes on that way.
const CROSSES: f64 = 2_000.0;

struct Lights(Vec<NodeId>);

/// How wide the light over a title is, as in left.css. It begins right before the title, and after `CROSSES` it is so far that
/// it has left every one. Where the system plays it, it goes on as fast until it begins anew after `TITLES`.
pub const TITLE_LIGHT: f64 = 288.0;
pub const TITLES: f64 = PASSES;
pub const TITLE_WAY: f64 = (264.0 + TITLE_LIGHT) * PASSES / CROSSES;

/// At a title: the light goes over it now and then.
struct Title;

pub fn title(doc: &Document, node: NodeId) -> bool {
    doc.state::<Title>(node).is_some()
}

/// Whether a light that we draw is on its way over a title or a helper now.
pub fn crosses(doc: &mut Document) -> bool {
    let root = doc.root();
    if doc.now % PASSES > CROSSES || crate::pace::at_once(doc) {
        return false;
    }
    let Some(mut lights) = doc.take_state::<Lights>(root) else { return false };
    lights.0.retain(|&it| doc.state::<Lit>(it).is_some());
    let some = lights.0.iter().any(|&it| doc.state::<Lent>(it).is_none());
    if !lights.0.is_empty() {
        doc.set_state(root, lights);
    }
    some
}

/// Seldom, and over all titles in the same moment. Each had one of its own, and with a few at work the list shone nearly
/// always. Now it is still for 21 s of 23, however many work.
pub fn passes(doc: &mut Document, name: Option<NodeId>, busy: bool) {
    let Some(name) = name else { return };
    if busy && doc.state::<Lit>(name).is_none() {
        crate::signs::lent::offers(doc, name);
        goes_over(doc, name);
        doc.set_state(name, Lit);
        doc.set_state(name, Title);
        let root = doc.root();
        match doc.state_mut::<Lights>(root) {
            Some(lights) => lights.0.push(name),
            None => doc.set_state(root, Lights(vec![name])),
        }
    } else if !busy && doc.take_state::<Lit>(name).is_some() {
        doc.take_state::<Title>(name);
        doc.toggle_class(name, "title-played", false);
        // In every picture the kit looks what lies over each that is offered.
        doc.unembed_native(name);
        doc.set_style(name, "");
    }
}

/// It begins now, as the light of a talk does, where all the others are.
fn goes_over(doc: &mut Document, title: NodeId) {
    let at = doc.frame_policy().beat_floor(doc.now) % PASSES;
    doc.set_style(title, format!("animation-delay: -{at}ms"));
    doc.resolve_pending_styles(title);
}
