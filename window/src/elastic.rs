//! At both ends of what scrolls the content follows two fingers a little, less and less, and comes back softly when they let
//! go. The kit does that for a finger on a glass; this gives a trackpad the same, with the numbers of the kit, which are
//! Apple's. A wheel with steps, as Windows sends for each trackpad too, bounces once when it hits the end. Only what is painted
//! moves: nothing is laid out again. "Less motion" stops at the end.

use stencil_ui::css::Property;
use stencil_ui::input::ScrollPhase;
use stencil_ui::{Document, Event, EventKind, NodeId};

use crate::areas::Area;
use crate::news::News;
use crate::nova::Nova;

/// The most that it gives, in points.
const MOST: f32 = 24.0;
/// So hard a wheel hits the end: points a millisecond for each point that it had no room for. A step of 100 gives 14.
const HITS: f32 = 0.006;
/// So long after the first one its steps still count for the same hit: until it turns. What rolls on after that moves nothing,
/// or it would shake.
const ONE_HIT: f64 = 60.0;
/// A wheel that rested for so long hits anew.
const RESTED: f64 = 250.0;

struct Pull {
    node: NodeId,
    /// The axis: 0 is to the side, 1 is up and down.
    axis: usize,
    /// How far the fingers went past the end.
    far: f32,
    /// It comes back since then, from so far and so fast.
    back: Option<(f64, f32, f32)>,
}

#[derive(Default)]
struct Elastic {
    pull: Option<Pull>,
    /// What these fingers move, until they come again.
    holds: Option<NodeId>,
    /// They let go past the end, or what they threw arrived there: the rest of the throw moves nothing.
    spent: bool,
    /// Since when a wheel rolls against an end, and which way.
    hit: Option<(f64, f32)>,
    last: f64,
}

pub fn listen(doc: &mut Document) {
    let root = doc.root();
    doc.set_state(root, Elastic::default());
    doc.on(root, EventKind::Wheel, wheel);
}

/// The system's own curve: near the end it goes with the hand, and it never goes further than it may.
fn over(far: f32, resists: f32) -> f32 {
    ((1.0 - 1.0 / (far.abs() * resists / MOST + 1.0)) * MOST).copysign(far)
}

fn far(over: f32, resists: f32) -> f32 {
    let part = (over.abs() / MOST).min(0.99);
    (MOST / resists * (1.0 / (1.0 - part) - 1.0)).copysign(over)
}

/// The fastest that it may go on from there, so that it turns before it gave the most.
fn held(speed: f32, at: f32, rate: f32) -> f32 {
    let most = |ahead: f32| (MOST - ahead).max(0.0) * rate * std::f32::consts::E;
    speed.clamp(-most(-at), most(at))
}

/// How far its content is past the end now, and whether it still moves.
fn stands(doc: &Document, pull: &Pull) -> (f32, bool) {
    let tuning = doc.host_config().tuning;
    let Some((since, from, speed)) = pull.back else {
        return (over(pull.far, tuning.rubber_band_resistance), false);
    };
    let (time, rate) = ((doc.now - since).max(0.0) as f32, tuning.spring_rate);
    let at = (from + (speed + rate * from) * time) * (-rate * time).exp();
    (at, time < 1000.0 && (at.abs() > 0.25 || time < 50.0))
}

/// How fast it goes now, in points a millisecond.
fn speed(doc: &Document, pull: &Pull) -> f32 {
    let Some((since, from, speed)) = pull.back else { return 0.0 };
    let (time, rate) = ((doc.now - since).max(0.0) as f32, doc.host_config().tuning.spring_rate);
    (speed - (speed + rate * from) * rate * time) * (-rate * time).exp()
}

fn paints(doc: &mut Document, node: NodeId, axis: usize, over: f32) {
    let zoom = doc.current_zoom(node);
    let by = -over / zoom;
    let to = if axis == 1 { format!("0 {by}px") } else { format!("{by}px 0") };
    for it in doc.children(node).to_vec() {
        if !doc.node(it).is_text() {
            let mut style = doc.style(it);
            _ = if over == 0.0 { style.clear(Property::Translate) } else { style.text(Property::Translate, &to) };
        }
    }
}

/// How far it can go of so far.
fn room(doc: &Document, node: NodeId, axis: usize, by: f32) -> f32 {
    let (at, most) = (doc.node(node).scroll[axis], doc.max_scroll(node)[axis]);
    (at + by).clamp(0.0, most) - at
}

/// One step of a wheel. The kit scrolls by what there is room for; the rest hits the end of the outermost.
fn step(doc: &mut Document, ev: &Event) {
    let axis = usize::from(ev.delta.y.abs() >= ev.delta.x.abs());
    let all: Vec<_> = doc.inclusive_ancestors(ev.target).filter(|it| doc.user_scrollable(*it)[axis]).collect();
    let rest = all.iter().fold(ev.delta[axis], |rest, it| rest - room(doc, *it, axis, rest));
    let (root, now, rate) = (doc.root(), doc.now, doc.host_config().tuning.spring_rate);
    let Some(mut it) = doc.state_mut::<Elastic>(root).map(std::mem::take) else { return };
    let goes_on = it.hit.filter(|(_, way)| now - it.last < RESTED && way * rest > 0.0);
    it.hit = (rest.abs() > 0.01).then(|| goes_on.unwrap_or((now, rest.signum())));
    it.last = now;
    if let (Some((since, _)), Some(node)) = (it.hit, all.last().copied())
        && now - since < ONE_HIT
    {
        let same = |it: &&Pull| it.node == node && it.axis == axis;
        let (at, speed) = it.pull.as_ref().filter(same).map_or((0.0, 0.0), |it| (stands(doc, it).0, speed(doc, it)));
        if let Some(old) = it.pull.take_if(|it| !same(&&*it)) {
            paints(doc, old.node, old.axis, 0.0);
        }
        let speed = held(speed + rest * HITS, at, rate);
        it.pull = Some(Pull { node, axis, far: 0.0, back: Some((now, at, speed)) });
        doc.wake_at(now);
    }
    doc.set_state(root, it);
}

fn wheel(doc: &mut Document, ev: &mut Event) {
    let (fingers, throw) = (ev.phase != ScrollPhase::None, ev.momentum != ScrollPhase::None);
    if ev.is_prevented() || ev.mods.primary || crate::pace::at_once(doc) {
        return;
    }
    if !ev.precise {
        return step(doc, ev);
    }
    if !fingers && !throw {
        return;
    }
    let (root, now) = (doc.root(), doc.now);
    let Some(it) = doc.state_mut::<Elastic>(root).map(std::mem::take) else { return };
    let Elastic { mut pull, mut holds, mut spent, last, .. } = it;
    if ev.phase == ScrollPhase::Began {
        (holds, spent) = (None, false);
        // Taken hold of on its way back, it stays where it is under the hand.
        if let Some(it) = &mut pull
            && it.back.is_some()
        {
            let resists = doc.host_config().tuning.rubber_band_resistance;
            it.far = far(stands(doc, it).0, resists);
            it.back = None;
            holds = Some(it.node);
        }
    }
    if spent && throw {
        ev.prevent();
    } else {
        // Once it is pulled it keeps its direction, however the hand sways.
        let kept = pull.as_ref().filter(|it| it.back.is_none()).map(|it| it.axis);
        let axis = kept.unwrap_or(usize::from(ev.delta.y.abs() >= ev.delta.x.abs()));
        let by = ev.delta[axis];
        // One inside another hands on first: only when none on the way can go further does the outermost give way.
        let node = holds.or_else(|| {
            let all: Vec<_> = doc.inclusive_ancestors(ev.target).filter(|it| doc.user_scrollable(*it)[axis]).collect();
            let goes = all.iter().copied().find(|it| room(doc, *it, axis, by).abs() > 0.0);
            holds = goes;
            goes.or(all.last().copied())
        });
        if let Some(node) = node.filter(|it| by != 0.0 && doc.is_attached(*it) && doc.user_scrollable(*it)[axis]) {
            let was = pull
                .as_ref()
                .filter(|it| it.node == node && it.axis == axis && it.back.is_none())
                .map_or(0.0, |it| it.far);
            // On the way back the hand gives up first what it pulled.
            let (far, rest) = if was * by < 0.0 {
                let left = was + by;
                if left * was > 0.0 { (left, 0.0) } else { (0.0, left) }
            } else if was != 0.0 {
                (was + by, 0.0)
            } else {
                let room = room(doc, node, axis, by);
                if (by - room).abs() > 0.01 { (by - room, room) } else { (0.0, by) }
            };
            if throw && !fingers {
                if far != 0.0 {
                    let rate = doc.host_config().tuning.spring_rate;
                    let speed = held(by / (now - last).clamp(4.0, 34.0) as f32, 0.0, rate);
                    pull = Some(Pull { node, axis, far: 0.0, back: Some((now, 0.0, speed)) });
                    (spent, ev.delta[axis]) = (true, rest);
                }
            } else if far != 0.0 || was != 0.0 {
                holds = Some(node);
                pull = (far != 0.0).then_some(Pull { node, axis, far, back: None });
                let shows = pull.as_ref().map_or(0.0, |it| stands(doc, it).0);
                paints(doc, node, axis, shows);
                ev.delta[axis] = rest;
                if rest == 0.0 {
                    ev.prevent();
                }
            }
        }
        if matches!(ev.phase, ScrollPhase::Ended | ScrollPhase::Canceled)
            && let Some(it) = &mut pull
            && it.back.is_none()
        {
            it.back = Some((now, stands(doc, it).0, 0.0));
            spent = true;
        }
    }
    if pull.as_ref().is_some_and(|it| it.back.is_some()) {
        doc.wake_at(now);
    }
    doc.set_state(root, Elastic { pull, holds, spent, hit: None, last: now });
}

/// Brings back what was let go.
pub struct Back;

impl Area for Back {
    fn draw(&mut self, _: &mut Document, _: &Nova, _: &News) {}

    fn beat(&mut self, doc: &mut Document, _: &Nova) -> Option<f64> {
        let root = doc.root();
        let pull = doc.state_mut::<Elastic>(root)?.pull.take_if(|it| it.back.is_some())?;
        if doc.is_attached(pull.node) {
            let (at, moves) = stands(doc, &pull);
            let moves = moves && !crate::pace::at_once(doc);
            paints(doc, pull.node, pull.axis, if moves { at } else { 0.0 });
            if moves {
                doc.state_mut::<Elastic>(root)?.pull = Some(pull);
                doc.wake_at(doc.now);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use stencil_ui::{InputEvent, Modifiers, ScrollPhase as P, ui};

    use crate::tests::Screen;

    /// A list of 900 points in 300, and in it a smaller one of 400 in 100.
    fn lists() -> Screen {
        let mut s = Screen::new();
        let ui = &mut s.window.ui;
        let body = ui.body();
        let outer = "position: fixed; left: 0; top: 0; z-index: 99; width: 300px; height: 300px; overflow-y: auto";
        ui!(retain ui, body => <div class="outer" style={outer}>
            <div class="inner" style="height: 100px; overflow-y: auto"><div class="deep" style="height: 400px"></div></div>
            <div class="tail" style="height: 800px"></div>
        </div>);
        s.run(100.0);
        s
    }

    fn send(s: &mut Screen, y: f32, dy: f32, precise: bool, phase: P, momentum: P) {
        s.does(InputEvent::Wheel { x: 50.0, y, dx: 0.0, dy, precise, phase, momentum, mods: Modifiers::default() });
        s.frame();
    }

    fn fingers(s: &mut Screen, y: f32, dy: f32, times: usize) {
        send(s, y, 0.0, true, P::Began, P::None);
        (0..times).for_each(|_| send(s, y, dy, true, P::Changed, P::None));
    }

    fn top(s: &mut Screen, what: &str) -> f32 {
        let node = s.one(what);
        s.rect(node)[1]
    }

    #[test]
    fn past_the_end_it_follows_less_and_less_and_comes_back() {
        let mut s = lists();
        fingers(&mut s, 200.0, -40.0, 1);
        let one = top(&mut s, ".inner");
        send(&mut s, 200.0, -40.0, true, P::Changed, P::None);
        let two = top(&mut s, ".inner");
        assert!(one > 10.0 && one < 40.0, "{one}");
        assert!(two > one && two - one < one, "{one} {two}");
        let room = s.one(".outer");
        assert_eq!(s.window.ui.node(room).scroll.y, 0.0);
        // It waits for the hand, and the hand takes it back before it scrolls.
        s.run(300.0);
        assert_eq!(top(&mut s, ".inner"), two);
        send(&mut s, 200.0, 60.0, true, P::Changed, P::None);
        assert!(top(&mut s, ".inner") < one);
        assert_eq!(s.window.ui.node(room).scroll.y, 0.0);
        send(&mut s, 200.0, 0.0, true, P::Ended, P::None);
        let mut was = top(&mut s, ".inner");
        while was > 0.0 {
            s.frame();
            let now = top(&mut s, ".inner");
            assert!((0.0..=was).contains(&now), "it goes back and forth: {was} {now}");
            was = now;
            assert!(s.now < 5000.0, "it never comes back");
        }
    }

    #[test]
    fn at_the_lower_end_too_and_a_throw_that_arrives_there() {
        let mut s = lists();
        fingers(&mut s, 200.0, 590.0, 1);
        send(&mut s, 200.0, 0.0, true, P::Ended, P::None);
        let stands = top(&mut s, ".tail");
        send(&mut s, 200.0, 30.0, true, P::None, P::Began);
        send(&mut s, 200.0, 30.0, true, P::None, P::Changed);
        let mut least = top(&mut s, ".tail");
        for _ in 0..100 {
            send(&mut s, 200.0, 5.0, true, P::None, P::Changed);
            least = least.min(top(&mut s, ".tail"));
        }
        let end = top(&mut s, ".tail");
        assert!(end < stands, "it is at its end: {stands} {end}");
        assert!(end - least > 5.0 && end - least < 150.0, "{end} {least}");
    }

    #[test]
    fn one_in_another_hands_on_first() {
        let mut s = lists();
        fingers(&mut s, 50.0, 350.0, 1);
        send(&mut s, 50.0, 0.0, true, P::Ended, P::None);
        let (inner, outer) = (s.one(".inner"), s.one(".outer"));
        assert_eq!(s.window.ui.node(inner).scroll.y, 300.0);
        s.run(1000.0);
        fingers(&mut s, 50.0, 20.0, 2);
        assert_eq!(s.window.ui.node(outer).scroll.y, 40.0, "the one around it goes on");
        assert_eq!(s.window.ui.node(inner).scroll.y, 300.0);
    }

    /// How far it goes past its end until it rests again, in one and a half seconds.
    fn swings(s: &mut Screen, what: &str, from: f32) -> f32 {
        let mut most: f32 = 0.0;
        for _ in 0..90 {
            s.frame();
            let by = top(s, what) - from;
            most = if by.abs() > most.abs() { by } else { most };
        }
        assert_eq!(top(s, what), from, "it does not come back");
        most
    }

    /// The owner's 127: "when it hits, it bounces". On Windows each wheel and each trackpad comes in steps.
    #[test]
    fn a_wheel_with_steps_gives_softly_and_comes_back() {
        let mut s = lists();
        send(&mut s, 200.0, -100.0, false, P::None, P::None);
        assert!(top(&mut s, ".inner") < 12.0, "it jumps");
        let by = swings(&mut s, ".inner", 0.0);
        assert!((6.0..=24.0).contains(&by), "{by}");
        // Whoever rolls on at the end sees it once, and it does not shake.
        let (mut was, mut turns, mut up) = (0.0, 0, true);
        for n in 0..90 {
            if n % 5 == 0 {
                send(&mut s, 200.0, -100.0, false, P::None, P::None);
            } else {
                s.frame();
            }
            let now = top(&mut s, ".inner");
            assert!((0.0..=24.0).contains(&now), "{now}");
            if now != was && (now > was) != up {
                (up, turns) = (!up, turns + 1);
            }
            was = now;
        }
        assert_eq!((was, turns), (0.0, 1), "it goes back and forth");
        // What a step has room for scrolls, as ever, and nothing gives.
        send(&mut s, 200.0, 100.0, false, P::None, P::None);
        s.run(600.0);
        let room = s.one(".outer");
        assert_eq!(s.window.ui.node(room).scroll.y, 100.0);
        assert_eq!(top(&mut s, ".inner"), -100.0);
        // One inside another hands on first.
        send(&mut s, 200.0, -100.0, false, P::None, P::None);
        s.run(600.0);
        send(&mut s, 50.0, 350.0, false, P::None, P::None);
        s.run(600.0);
        let inner = s.one(".inner");
        assert_eq!([inner, room].map(|it| s.window.ui.node(it).scroll.y), [300.0, 50.0]);
        assert_eq!(top(&mut s, ".inner"), -50.0);
    }

    /// Lines, a page a step, a trackpad on Windows, a hard throw: never more than a little.
    #[test]
    fn nothing_gives_more_than_a_little() {
        for (step, apart, times) in [(3000.0, 1, 6), (100.0, 2, 30), (12.0, 1, 60), (900.0, 12, 5)] {
            let mut s = lists();
            let mut most: f32 = 0.0;
            for n in 0..apart * times {
                if n % apart == 0 {
                    send(&mut s, 200.0, -step, false, P::None, P::None);
                } else {
                    s.frame();
                }
                most = most.max(top(&mut s, ".inner"));
            }
            assert!((3.0..=24.0).contains(&most), "{step} points {times} times: {most}");
        }
        let mut s = lists();
        fingers(&mut s, 200.0, -400.0, 20);
        let held = top(&mut s, ".inner");
        assert!((15.0..=24.0).contains(&held), "{held}");
        let mut s = lists();
        send(&mut s, 200.0, -900.0, true, P::None, P::Began);
        let thrown = swings(&mut s, ".inner", 0.0);
        assert!((10.0..=24.0).contains(&thrown), "{thrown}");
    }

    /// In the talk itself, at its first word and at its last, with a wheel and with two fingers.
    #[test]
    fn the_talk_gives_a_little_at_both_ends() {
        let mut s = Screen::new();
        let all: Vec<_> = (0..60).map(|n| format!("Part {n} of what was said here.")).collect();
        s.say(&format!("say {}", all.join("\\n\\n")));
        s.until("all of it", |s| s.each(".answer").iter().any(|it| it.contains("Part 59")));
        s.run(2000.0);
        let talk = s.one(".talk-scroll");
        let (x, y) = s.middle(talk);
        let turns = |s: &mut Screen, dy: f32, precise: bool, phase: P| {
            let (dx, momentum, mods) = (0.0, P::None, Modifiers::default());
            s.does(InputEvent::Wheel { x, y, dx, dy, precise, phase, momentum, mods });
        };
        for way in [1.0, -1.0] {
            for _ in 0..40 {
                turns(&mut s, way * 300.0, false, P::None);
                s.run(50.0);
            }
            s.run(1000.0);
            let (at, most) = (s.window.ui.node(talk).scroll.y, s.window.ui.max_scroll(talk).y);
            assert!(most > 500.0 && at == if way > 0.0 { most } else { 0.0 }, "{at} of {most}");
            let stood = top(&mut s, ".talk-rows");
            turns(&mut s, way * 100.0, false, P::None);
            let wheel = swings(&mut s, ".talk-rows", stood) * -way;
            assert!((6.0..=24.0).contains(&wheel), "a wheel: {wheel}");
            turns(&mut s, 0.0, true, P::Began);
            for _ in 0..10 {
                turns(&mut s, way * 40.0, true, P::Changed);
                s.frame();
            }
            let hand = (top(&mut s, ".talk-rows") - stood) * -way;
            assert!((6.0..=24.0).contains(&hand), "two fingers: {hand}");
            turns(&mut s, 0.0, true, P::Ended);
            swings(&mut s, ".talk-rows", stood);
            assert_eq!(s.window.ui.node(talk).scroll.y, at, "it reads on where it was");
        }
    }

    #[test]
    fn with_less_motion_and_from_another_computer_it_stops_at_the_end() {
        for far in [false, true] {
            let mut s = lists();
            (s.window.ui.reduced_motion, s.window.rate.far) = (!far, far);
            s.run(300.0);
            for precise in [false, true] {
                fingers(&mut s, 200.0, -40.0, if precise { 3 } else { 0 });
                send(&mut s, 200.0, -120.0, precise, P::None, P::None);
                assert_eq!(swings(&mut s, ".inner", 0.0), 0.0);
            }
        }
    }

    /// `NOVA_PICTURES=<folder>`, run with `--ignored`: a wheel rolls the talk up to its first word and down to its last, 60
    /// pictures for each second.
    #[test]
    #[ignore = "pictures to look at"]
    fn film_of_the_talk_at_its_ends() {
        let mut s = Screen::new();
        let all: Vec<_> = (1..15).map(|n| format!("{n}. The till counts each coin once, and says so.")).collect();
        s.say(&format!("say {}", all.join("\\n\\n")));
        s.until("all of it", |s| s.each(".answer").iter().any(|it| it.contains("14. The") || it.contains("says so")));
        s.run(2000.0);
        s.window.ui.set_viewport(760.0, 560.0, 2.0);
        s.run(1000.0);
        let (x, y) = s.middle(s.one(".talk-scroll"));
        for n in 0..300 {
            let up = n < 150;
            if n % 150 >= 20 && n % 150 < 60 && n % 4 == 0 || n % 150 == 105 {
                let dy = if up { -100.0 } else { 100.0 };
                let (phase, momentum, mods) = (P::None, P::None, Modifiers::default());
                s.does(InputEvent::Wheel { x, y, dx: 0.0, dy, precise: false, phase, momentum, mods });
            }
            s.run(1000.0 / 60.0);
            s.shot(&format!("ends-{n:03}"));
        }
    }
}
