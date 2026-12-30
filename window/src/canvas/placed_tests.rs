//! Where what an agent draws comes to lie, how its arrows go, what it clears and how that comes back. Much of it on a drawing
//! that nobody sees: there only places count.

use std::collections::{BTreeMap, HashSet};

use nova_model::tools::Drew;
use nova_model::{Down, PageAsk, PageWant, Row, ThingId, Up};
use serde_json::{Value, json};
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::{Batch, Command, Editor, End, Make, StyleEdit};
use stencil_canvas::export;
use stencil_canvas::geom::flatten::{Polyline, flatten};
use stencil_canvas::geom::{self, DRect};
use stencil_canvas::model::{Change, Form, Head, Id, Kind, Op, Pen, Route, Shape, Snapshot, VAlign};
use stencil_math::DVec2;
use stencil_ui::{Key, PointerButton};

use super::room::{ROUND, cover, crosses};
use super::sight::bakery;
use super::tests::{MAIN, at, begun, draws, here, holds, one_that_just_came, ready, seen, steps, view, view_of};
use super::{Proposals, agent, by_name, frames, luck, replaced, settle, sketch};
use crate::tests::Screen;

/// A drawing that nobody sees, and what the agent heard last.
struct Paper {
    s: Screen,
    is: Doc,
    heard: String,
}

impl Paper {
    fn new() -> Self {
        Self { s: begun().0, is: Doc::new(Snapshot::default()), heard: String::new() }
    }

    /// What an agent does. `only`: the frames that the person points at.
    fn tries(&mut self, its: Value, only: &[Id]) -> Result<(), String> {
        let steps: Vec<_> = its.as_array().unwrap().iter().map(|it| it.as_object().unwrap().clone()).collect();
        let (made, all) = agent::on(&mut self.s.window.ui, &self.is.snapshot(), &steps, only)?;
        (self.heard, self.is) = (made.moved, Doc::new(all));
        Ok(())
    }

    fn does(&mut self, its: Value) {
        self.tries(its, &[]).unwrap_or_else(|why| panic!("{why}"));
    }

    /// What a person does, for whom nothing is moved.
    fn by_hand(&mut self, does: impl FnOnce(&mut Batch)) {
        let mut it = Editor::new(self.is.snapshot(), luck());
        view(&self.s).edit(&mut self.s.window.ui, |_, m| does(&mut it.batch(m)));
        self.is = Doc::new(it.doc().snapshot());
    }

    /// What has these words, or the frame that is called so.
    fn id(&self, words: &str) -> Id {
        frames::root(&self.is, says(&self.is, words))
    }

    fn lies(&self, words: &str) -> DRect {
        let id = self.id(words);
        frames::of(&self.is, id).map_or_else(|| settle::lies(&self.is, id), |it| it.lies)
    }

    fn at(&self, words: &str) -> (f64, f64) {
        let it = self.lies(words);
        (it.x.round(), it.y.round())
    }

    fn size(&self, words: &str) -> (f64, f64) {
        let it = self.lies(words);
        (it.w.round(), it.h.round())
    }

    /// Where it is on something else.
    fn on(&self, words: &str, other: &str) -> (f64, f64) {
        let (it, on) = (self.at(words), self.at(other));
        (it.0 - on.0, it.1 - on.1)
    }

    /// On this frame lie these, and nothing else but arrows.
    fn has(&self, frame: &str, its: &[&str]) {
        let is_line = |it: &Id| lines(&self.is).contains(it);
        let on: HashSet<_> = frames::on(&self.is, self.id(frame)).into_iter().filter(|it| !is_line(it)).collect();
        assert_eq!(on, its.iter().map(|it| self.id(it)).collect(), "on {frame}: {}", self.heard);
    }
}

fn boxed(all: &mut Batch, words: &str, x: f64, y: f64, w: f64, h: f64) -> Id {
    all.add(Make::Geo { form: Form::Rect, rect: DRect { x, y, w, h }, label: words.into() }, &[]).unwrap()
}

fn framed(all: &mut Batch, words: &str, x: f64, y: f64, w: f64, h: f64) {
    frames::adds(all, DRect { x, y, w, h }, words).unwrap();
}

pub(super) fn red_png() -> Vec<u8> {
    let (mut png, pixels) = (vec![], vec![stencil_ui::color::Rgba8([200, 30, 30, 255]); 40 * 30]);
    stencil_image::encode_png(40, 30, &pixels, &mut png).unwrap();
    png
}

/// Its arrows and lines.
fn lines(all: &Doc) -> Vec<Id> {
    let is_line = |id: &Id| matches!(all.shape(*id).map(|it| &it.kind), Some(Kind::Arrow(_) | Kind::Line(_)));
    all.children(None).iter().copied().filter(is_line).collect()
}

/// Each straight part of an arrow or a line, on the page.
fn parts(all: &Doc, line: Id) -> Vec<(DVec2, DVec2)> {
    let path = match &all.shape(line).unwrap().kind {
        Kind::Arrow(it) => geom::route(it),
        Kind::Line(it) => geom::line_path(it),
        it => panic!("{it:?}"),
    };
    let (at, ways) = (all.transform(line), flatten(&path, 0.5));
    let on_page = |(a, b)| (at.transform_point2(a), at.transform_point2(b));
    ways.iter().flat_map(Polyline::edges).map(on_page).collect()
}

fn goes_through(all: &Doc, line: Id, it: &DRect) -> bool {
    parts(all, line).into_iter().any(|(a, b)| crosses(a, b, it))
}

fn is_square((a, b): &(DVec2, DVec2)) -> bool {
    (a.x - b.x).abs() < 0.5 || (a.y - b.y).abs() < 0.5
}

/// One line, level or upright.
fn is_level(all: &Doc, line: Id) -> bool {
    let way = parts(all, line);
    way.len() == 1 && is_square(&way[0])
}

/// Where in its boxes an arrow aims, without the hair by which Nova knows its own.
fn spots(all: &Doc, line: Id) -> [DVec2; 2] {
    let Kind::Arrow(it) = &all.shape(line).unwrap().kind else { panic!("an arrow") };
    [it.start.bind, it.end.bind].map(|it| (it.unwrap().anchor * 1e4).round() / 1e4)
}

/// Where the kit makes an arrow aim, and most hands.
const MIDDLE: DVec2 = DVec2::splat(0.5);

/// An arrow ends at what it holds on to. It goes through nothing but the line of a frame, and not back through its own ends.
fn arrows_go_round(all: &Doc) {
    let arrows = lines(all);
    for line in &arrows {
        if let Kind::Arrow(it) = &all.shape(*line).unwrap().kind {
            for (end, bind) in [&it.start, &it.end].into_iter().filter_map(|it| Some((it.point, it.bind.as_ref()?))) {
                let (at, is) = (all.transform(*line).transform_point2(end), settle::lies(all, bind.target));
                assert!(is.outset(20.0).contains(at) && !is.outset(-20.0).contains(at), "{at} is not at {is:?}");
            }
        }
        let ways = parts(all, *line);
        assert!(ways.len() == 1 || ways.iter().all(is_square), "{ways:?}");
        let ([from, to], last) = (frames::ends(all, *line), ways.len() - 1);
        for (end, ways) in [(from, &ways[1..]), (to, &ways[..last])] {
            let Some(is) = end.filter(|it| frames::of(all, *it).is_none()).map(|it| settle::lies(all, it)) else {
                continue;
            };
            assert!(!ways.iter().any(|(a, b)| crosses(*a, *b, &is)), "{ways:?} back through {is:?}");
        }
        for is in [from, to].into_iter().flatten().filter(|it| frames::of(all, *it).is_none()) {
            let is = settle::lies(all, is).outset(-8.0);
            assert!(!ways.iter().any(|(a, b)| crosses(*a, *b, &is)), "{ways:?} over the middle of {is:?}");
        }
    }
    for (line, leaf) in arrows.iter().flat_map(|it| all.paint_order().iter().map(move |leaf| (*it, *leaf))) {
        let edge = frames::of(all, frames::root(all, leaf)).is_some_and(|it| it.edge == leaf);
        if !edge && !arrows.contains(&leaf) && !frames::ends(all, line).contains(&Some(leaf)) {
            let is = settle::lies(all, leaf);
            assert!(!goes_through(all, line, &is), "{:?} through {is:?}", parts(all, line));
        }
    }
}

/// All that lies on the page, without the arrows: a frame as large as its line.
fn solid(all: &Doc) -> Vec<(Id, DRect)> {
    let is_line = |id: &Id| matches!(all.shape(*id).map(|it| &it.kind), Some(Kind::Arrow(_) | Kind::Line(_)));
    let its = all.children(None).iter().copied().filter(|it| !is_line(it));
    its.map(|it| (it, frames::of(all, it).map_or_else(|| all.bounds(it), |it| it.lies))).collect()
}

fn says(all: &Doc, words: &str) -> Id {
    let its = |id: &Id| all.shape(*id).is_some_and(|it| it.kind.text() == Some(words));
    all.paint_order().iter().copied().find(its).unwrap_or_else(|| panic!("no {words}"))
}

/// No two lie over each other, but for what is on a frame.
fn none_covers(all: &Doc) {
    let its = solid(all);
    for (n, (a, is)) in its.iter().enumerate() {
        for (b, other) in &its[..n] {
            let on = |frame: Id, it: Id| frames::of(all, frame).is_some() && frames::on(all, frame).contains(&it);
            assert!(on(*a, *b) || on(*b, *a) || !cover(is, other), "{is:?} over {other:?}");
        }
    }
}

/// An agent draws these on a drawing with one box of the person at 0, 0, and this is what it hears.
pub(super) fn drawn_by_agent(s: &mut Screen, thing: ThingId, its: Value) -> String {
    // What is chosen would go along as what the message is about.
    view_of(s, thing).edit(&mut s.window.ui, |it, _| it.select(&[]));
    s.run(100.0);
    // Not what one sees of them: the first are out of sight soon.
    let answers = |s: &Screen| {
        let its = s.window.nova.desk.talk(here(s)).filter_map(|it| match it.is {
            nova_desk::Is::Words { text, live: false } => Some((it.id, text.to_owned())),
            _ => None,
        });
        its.collect::<Vec<_>>()
    };
    let before: Vec<_> = answers(s).into_iter().map(|it| it.0).collect();
    s.say(&steps("Drawing", its));
    let new =
        |s: &Screen| answers(s).into_iter().filter(|it| !before.contains(&it.0)).map(|it| it.1).collect::<String>();
    s.until("it answers", |s| !new(s).is_empty() && s.window.nova.desk.running().is_empty());
    s.run(300.0);
    new(s)
}

/// Four times as many boxes with their arrows are four times the work, for a box looks only at what lies near it. It once asked
/// each other one, and that each other one: the window stood still for 14 seconds.
#[test]
fn a_large_ask_looks_no_further_for_each_of_its_boxes() {
    let looked = || super::gone_through() + super::order::tests::LOOKED.get();
    let worked = |frames: usize, by_id: bool| {
        let mut steps = vec![];
        for n in 0..frames {
            let name = format!("Part {n}");
            let at = [n % 5 * 2_000, n / 5 * 1_000];
            steps.push(json!({"add": "frame", "at": at, "size": [1_800, 800], "words": name}));
            steps.extend((0..20).map(|it| {
                let at = [40 + it % 5 * 340, 50 + it / 5 * 180];
                json!({"add": "box", "id": format!("b{}", n * 20 + it), "in": name, "at": at, "size": [240, 100], "words": format!("Box {}", n * 20 + it)})
            }));
        }
        let arrows = |id: &dyn Fn(usize) -> String| -> Vec<Value> {
            let ends = (0..frames * 20).filter(|it| it % 5 < 4).map(|it| (id(it), id(it + 1)));
            ends.map(|(from, to)| json!({"add": "arrow", "from": from, "to": to})).collect()
        };
        let mut p = Paper::new();
        if by_id {
            p.does(steps.into());
            let its = arrows(&|it| p.id(&format!("Box {it}")).to_string());
            let was = looked();
            p.does(its.into());
            return looked() - was;
        }
        steps.extend(arrows(&|it| format!("b{it}")));
        let was = looked();
        p.does(steps.into());
        looked() - was
    };
    for by_id in [false, true] {
        let (few, many) = (worked(4, by_id), worked(16, by_id));
        assert!(few > 0 && many < few * 5, "{few} and {many}, by id: {by_id}");
    }
}

/// The numbers of shapes are luck, and nothing hangs on them: not which of two goes elsewhere, which arrow has the middle, or
/// whose words come first.
#[test]
fn the_same_steps_make_the_same_drawing() {
    let looks = |all: &Doc| {
        let nth = |id: Id| Id(all.paint_order().iter().position(|it| *it == id).unwrap() as u64);
        let bare = |id: &Id| {
            let mut it = Shape { id: nth(*id), parent: None, ..all.shape(*id).unwrap().clone() };
            if let Kind::Arrow(it) = &mut it.kind {
                let binds = [&mut it.start.bind, &mut it.end.bind].into_iter().flatten();
                binds.for_each(|it| it.target = nth(it.target));
            }
            it
        };
        all.paint_order().iter().map(bare).collect::<Vec<_>>()
    };
    let boxes = [("a", 0, 0, "Shop"), ("b", 500, 0, "Bank"), ("c", 0, 500, "Van"), ("d", 500, 500, "Door")];
    let boxes = boxes
        .map(|(id, x, y, words)| json!({"add": "box", "id": id, "at": [x, y], "size": [240, 100], "words": words}));
    let arrows = [("a", "b", "asks"), ("b", "a", "says"), ("a", "b", "pays"), ("a", "d", "goes"), ("b", "c", "comes")];
    let arrows = arrows.map(|(from, to, words)| json!({"add": "arrow", "from": from, "to": to, "words": words}));
    let framed = json!([
        {"add": "frame", "at": [0, 900], "size": [900, 500], "words": "Yard"},
        {"add": "box", "in": "Yard", "at": [40, 40], "size": [200, 100], "words": "Gate"},
        {"add": "box", "in": "Yard", "at": [300, 40], "size": [200, 100], "words": "Shed"},
    ]);
    let made = (0..8).map(|_| {
        let mut p = Paper::new();
        p.does(boxes.iter().chain(&arrows).cloned().collect::<Vec<_>>().into());
        p.does(framed.clone());
        // Each would lie over the other one now, and one of them goes.
        let [gate, shed] = ["Gate", "Shed"].map(|it| p.id(it).to_string());
        p.does(json!([
            {"change": shed, "size": [320, 120]},
            {"change": gate, "size": [320, 120]},
            {"change": "Yard", "at": [1_200, 900]},
        ]));
        looks(&p.is)
    });
    let made: Vec<_> = made.collect();
    assert!(made[0].len() > 10);
    for (is, first) in made.iter().flat_map(|it| it.iter().zip(&made[0])) {
        assert_eq!(is, first);
    }
}

/// The person reads from what came first, and an agent goes on from where its boxes are.
#[test]
fn the_first_of_two_stays_and_the_later_one_goes_to_the_nearest_room() {
    let mut p = Paper::new();
    p.does(json!([
        {"add": "box", "at": [0, 0], "words": "Cart"},
        {"add": "box", "at": [20, 30], "words": "Till"},
    ]));
    assert_eq!((p.at("Cart"), p.at("Till")), ((0.0, 0.0), (20.0, 160.0)));
    let heard = &p.heard;
    assert!(heard.contains("\"Till\"") && heard.contains("would lie over \"Cart\""), "{heard}");
    assert!(heard.contains("so it is at 20,160."), "{heard}");
    // What was there never moves for it.
    p.does(json!([{"add": "box", "at": [10, 10], "words": "Tax"}]));
    assert_eq!((p.at("Cart"), p.at("Till"), p.at("Tax")), ((0.0, 0.0), (20.0, 160.0), (10.0, -160.0)));
    none_covers(&p.is);
}

#[test]
fn what_has_no_place_stands_in_rows_beside_all_that_is_there() {
    let mut p = Paper::new();
    p.by_hand(|all| _ = boxed(all, "Mine", 0.0, 0.0, 900.0, 400.0));
    let mut its: Vec<_> = (0..6).map(|n| json!({"add": "box", "words": format!("Part {n}")})).collect();
    its.extend([json!({"add": "note", "words": "Later"}), json!({"add": "text", "words": "By hand"})]);
    p.does(its.into());
    none_covers(&p.is);
    assert!(p.heard.is_empty(), "nobody said where: {}", p.heard);
    assert_eq!((p.on("Part 1", "Part 0"), p.on("Part 4", "Part 0")), ((240.0, 0.0), (0.0, 160.0)));
    assert!(p.at("Part 0").1 > 500.0, "with air under what is there: {:?}", p.at("Part 0"));
}

/// "In a row or a grid and not one long column", also when nobody says where: one reads them in the order in which they came,
/// whether each came by itself or all of them at once.
#[test]
fn frames_without_a_place_stand_in_rows_as_they_came() {
    let names: Vec<_> = (1..=9).map(|n| format!("Part {n}")).collect();
    let steps = |name: &str| {
        let boxed =
            |n: usize| json!({"add": "box", "in": name, "words": format!("{name}, {n}"), "about": "What it does"});
        [vec![json!({"add": "frame", "words": name})], (1..=7).map(boxed).collect()].concat()
    };
    for at_once in [false, true] {
        let mut p = Paper::new();
        if at_once {
            p.does(names.iter().flat_map(|it| steps(it)).collect());
        } else {
            names.iter().for_each(|it| p.does(steps(it).into()));
        }
        none_covers(&p.is);
        let all: Vec<_> = frames::in_order(&p.is).iter().map(|it| frames::called(&p.is, it)).collect();
        assert_eq!(all, names, "at once: {at_once}");
        let is = p.is.content().unwrap();
        assert!((0.7..2.6).contains(&(is.w / is.h)), "at once: {at_once}: {is:?}");
        let rows: HashSet<_> = names.iter().map(|it| p.at(it).1 as i64).collect();
        assert!((3..=4).contains(&rows.len()), "at once: {at_once}: {rows:?}");
        for name in &names {
            assert_eq!(frames::on(&p.is, p.id(name)).len(), 7, "{name}");
        }
    }
}

/// With its words on it a box is higher than one thought, and a line of words wider: around all of it there is air.
#[test]
fn what_has_no_place_has_room_for_all_of_its_words() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        framed(all, "Shop", 0.0, 0.0, 900.0, 900.0);
        for (words, x, y) in [("Cart", 40.0, 40.0), ("Till", 240.0, 400.0), ("Van", 0.0, 2_000.0)] {
            boxed(all, words, x, y, 180.0, 100.0);
        }
    });
    let was = p.is.snapshot();
    let words = ["Every parcel is weighed once more before it leaves the house."; 8].join(" ");
    for step in [json!({"add": "box"}), json!({"change": p.id("Van").to_string()})] {
        p.is = Doc::new(was.clone());
        let mut step = step;
        (step["in"], step["words"]) = ("Shop".into(), words.clone().into());
        p.does(json!([step]));
        assert!(p.size(&words).1 > 300.0, "or it proves nothing: {:?}", p.size(&words));
        assert_eq!((p.at(&words), &*p.heard), ((480.0, 40.0), ""));
    }

    let line = "One line of words that is wider than a box is";
    p.does(json!([{"add": "text", "words": line}, {"add": "box", "words": "Door"}]));
    assert!(p.size(line).0 > 240.0, "or it proves nothing: {:?}", p.size(line));
    let (is, door) = (p.lies(line), p.lies("Door"));
    assert!((door.x - is.right() - 60.0).abs() < 0.5 && (door.y - is.y).abs() < 0.5, "{door:?} after {is:?}");
    assert_eq!(p.heard, "");
}

/// Rows and columns are what makes it readable, so all of it goes, and the agent reads one line and not one for each box.
#[test]
fn a_layout_over_an_old_one_moves_as_it_is() {
    let mut p = Paper::new();
    p.does(json!([
        {"add": "box", "at": [0, 0], "words": "Cart"},
        {"add": "box", "at": [300, 0], "words": "Till"},
        {"add": "box", "at": [0, 200], "words": "Tax"},
    ]));
    let old = |p: &Paper| ["Cart", "Till", "Tax"].map(|it| p.at(it));
    let was = old(&p);
    // The last one stands far away, and an arrow holds it.
    p.does(json!([
        {"add": "box", "id": "a", "at": [0, 0], "words": "Van"},
        {"add": "box", "at": [300, 0], "words": "Driver"},
        {"add": "box", "at": [0, 200], "words": "Route"},
        {"add": "box", "id": "d", "at": [900, 200], "words": "Door"},
        {"add": "arrow", "from": "a", "to": "d"},
    ]));
    assert_eq!(old(&p), was);
    let by = ["Driver", "Route", "Door"].map(|it| p.on(it, "Van"));
    assert_eq!(by, [(300.0, 0.0), (0.0, 200.0), (900.0, 200.0)]);
    none_covers(&p.is);
    arrows_go_round(&p.is);
    assert_eq!(p.heard.lines().filter(|it| !it.is_empty()).count(), 1, "{}", p.heard);
    assert!(p.heard.contains("or one of 3 more would lie over"), "{}", p.heard);
}

/// Two change places, and one comes where another goes away: only after the last step one sees what covers what.
#[test]
fn what_lies_where_is_looked_at_after_the_last_step() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        framed(all, "Shop", 0.0, 0.0, 800.0, 300.0);
        for (words, x, y) in [("Cart", 40.0, 60.0), ("Till", 400.0, 60.0), ("Van", 0.0, 900.0), ("Door", 400.0, 900.0)]
        {
            boxed(all, words, x, y, 180.0, 100.0);
        }
    });
    let puts = |p: &Paper, words: &str, at: (f64, f64)| json!({"change": p.id(words).to_string(), "at": [at.0, at.1]});
    for (a, b) in [("Cart", "Till"), ("Van", "Door")] {
        let (was, to) = (p.at(a), p.at(b));
        p.does(json!([puts(&p, a, to), puts(&p, b, was)]));
        assert_eq!((p.at(a), p.at(b), &*p.heard), (to, was, ""));
    }
    let was = p.at("Van");
    p.does(json!([{"add": "box", "at": [was.0, was.1], "words": "Bike"}, {"remove": p.id("Van").to_string()}]));
    assert_eq!((p.at("Bike"), &*p.heard), (was, ""));

    // The first comes where the later one was, and the later one a little beside that.
    for (a, b) in [("Cart", "Till"), ("Bike", "Door")] {
        let to = p.at(b);
        p.does(json!([puts(&p, a, to), puts(&p, b, (to.0 + 20.0, to.1 + 30.0))]));
        assert_eq!(p.at(a), to);
        assert!(!cover(&p.lies(a), &p.lies(b)) && p.heard.contains(&format!("{b:?}")), "{}", p.heard);
    }
    p.has("Shop", &["Cart", "Till"]);

    // What the person laid over another goes with it, one step after the other.
    p.by_hand(|all| {
        boxed(all, "Tax", 0.0, 2_000.0, 180.0, 100.0);
        boxed(all, "Bill", 50.0, 2_030.0, 180.0, 100.0);
    });
    p.does(json!([puts(&p, "Tax", (3_000.0, 2_000.0)), puts(&p, "Bill", (3_050.0, 2_030.0))]));
    assert_eq!((p.at("Tax"), p.at("Bill"), &*p.heard), ((3_000.0, 2_000.0), (3_050.0, 2_030.0), ""));
}

/// It comes before its frame or after it, and the frame may be new, get larger or be moved there.
#[test]
fn what_lies_on_a_frame_in_the_end_belongs_to_it() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        boxed(all, "Cart", 0.0, 0.0, 180.0, 100.0);
        boxed(all, "Mine", 1_100.0, 100.0, 180.0, 100.0);
    });
    let (was, cart) = (p.is.snapshot(), p.id("Cart").to_string());
    let frame = json!({"add": "frame", "at": [1_000, 0], "size": [600, 400], "words": "Shop"});
    let moves = json!({"change": cart, "at": [1_060, 60]});
    for its in [json!([frame, moves]), json!([moves, frame])] {
        p.is = Doc::new(was.clone());
        p.does(its);
        assert_eq!((p.on("Cart", "Shop"), p.at("Mine")), ((60.0, 60.0), (1_100.0, 100.0)));
        p.has("Shop", &["Cart"]);
        none_covers(&p.is);
    }

    p.is = Doc::new(Snapshot::default());
    p.by_hand(|all| framed(all, "Shop", 0.0, 0.0, 400.0, 300.0));
    let was = p.is.snapshot();
    for (at, frame) in [([450, 40], json!({"size": [800, 300]})), ([2_060, 60], json!({"at": [2_000, 0]}))] {
        p.is = Doc::new(was.clone());
        let mut frame = frame;
        frame["change"] = "Shop".into();
        p.does(json!([{"add": "box", "at": at, "words": "Tax"}, frame]));
        assert_eq!((p.at("Tax"), &*p.heard), ((f64::from(at[0]), f64::from(at[1])), ""));
        p.has("Shop", &["Tax"]);
    }
    // Nobody said where this is, so it is not on a frame that comes over it, and nobody hears that it went.
    p.is = Doc::new(was.clone());
    p.does(json!([{"add": "box", "words": "Tax"}, {"change": "Shop", "size": [3_000, 300]}]));
    p.has("Shop", &[]);
    none_covers(&p.is);
    assert_eq!(p.heard, "");

    // What came on it goes with it, also when a frame around something else came between.
    p.is = Doc::new(was);
    p.by_hand(|all| _ = boxed(all, "Mine", 0.0, 2_000.0, 180.0, 100.0));
    p.does(json!([
        {"change": "Shop", "words": "Store"},
        {"add": "box", "in": "Store", "words": "Tax"},
        {"add": "frame", "around": [p.id("Mine").to_string()], "words": "Own"},
        {"change": "Store", "at": [4_000, 0]},
    ]));
    assert_eq!((p.at("Store"), p.on("Tax", "Store"), &*p.heard), ((4_000.0, 0.0), (40.0, 40.0), ""));
}

/// All of a layout was moved: so are a line between its boxes and an arrow that leads into the open.
#[test]
fn a_line_goes_with_what_it_was_drawn_beside() {
    let mut p = Paper::new();
    p.by_hand(|all| _ = boxed(all, "Mine", 0.0, 0.0, 180.0, 100.0));
    p.does(json!([
        {"add": "box", "id": "a", "at": [10, 10], "words": "Cart"},
        {"add": "box", "at": [10, 250], "words": "Till"},
        {"add": "line", "from": [10, 180], "to": [400, 180]},
        {"add": "arrow", "from": "a", "to": [600, 60]},
    ]));
    let by = p.lies("Cart").origin() - DVec2::splat(10.0);
    assert!(by.length() > 50.0 && p.on("Till", "Cart") == (0.0, 240.0), "{by} {}", p.heard);
    let ends: Vec<_> = lines(&p.is).into_iter().map(|it| parts(&p.is, it).last().unwrap().1 - by).collect();
    let were = [DVec2::new(400.0, 180.0), DVec2::new(600.0, 60.0)];
    assert!(ends.len() == 2 && ends.iter().zip(were).all(|(is, was)| is.distance(was) < 0.5), "{ends:?}");
}

/// A larger size or more words, on a frame that is too small for it: the box stays on it, and the frame gets larger.
#[test]
fn what_gets_larger_on_a_frame_stays_on_it() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        framed(all, "Shop", 0.0, 0.0, 400.0, 300.0);
        boxed(all, "Cart", 40.0, 150.0, 180.0, 100.0);
        boxed(all, "Till", 410.0, 0.0, 180.0, 300.0);
        boxed(all, "Door", 0.0, 700.0, 180.0, 100.0);
        framed(all, "All", 2_000.0, 0.0, 900.0, 600.0);
        framed(all, "Delivery", 2_060.0, 100.0, 400.0, 300.0);
        boxed(all, "Van", 2_100.0, 200.0, 180.0, 100.0);
    });
    let (cart, shop) = (p.id("Cart").to_string(), p.id("Shop"));
    p.tries(json!([{"change": cart, "size": [180, 400]}]), &[shop]).unwrap();
    assert_eq!((p.at("Cart"), &*p.heard), ((40.0, 150.0), ""));
    assert_eq!((p.at("Shop"), p.size("Shop")), ((0.0, 0.0), (400.0, 590.0)));
    p.has("Shop", &["Cart"]);
    let why = p.tries(json!([{"change": cart, "size": [180, 700]}]), &[]).unwrap_err();
    assert!(why.contains("no room for \"Cart\"") && why.contains("\"Door\""), "{why}");

    // It goes along when its frame goes somewhere in the same ask.
    p.does(json!([{"change": cart, "size": [180, 900]}, {"change": "Shop", "at": [0, 3_000]}]));
    assert_eq!((p.on("Cart", "Shop"), p.size("Shop")), ((40.0, 150.0), (400.0, 1_090.0)));
    p.has("Shop", &["Cart"]);

    // One frame on another. That one's line is not crossed for a box, and it gets larger for the frame.
    let why = p.tries(json!([{"change": p.id("Van").to_string(), "size": [180, 450]}]), &[]).unwrap_err();
    assert!(why.contains("no room for \"Van\"") && why.contains("\"All\""), "{why}");
    p.does(json!([{"change": "Delivery", "size": [1_000, 300]}]));
    assert_eq!((p.size("All"), p.on("Delivery", "All"), &*p.heard), ((1_100.0, 600.0), (60.0, 100.0), ""));
    p.has("All", &["Delivery", "Van"]);
}

/// Over another box, close to the line of its frame, with an arrow through something: somebody wanted it so.
#[test]
fn what_only_gets_other_words_stays_as_it_is() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        framed(all, "Shop", 0.0, 0.0, 400.0, 300.0);
        let (a, b) = (boxed(all, "Cart", 215.0, 100.0, 180.0, 100.0), boxed(all, "Door", 900.0, 100.0, 180.0, 100.0));
        boxed(all, "Tax", 150.0, 150.0, 180.0, 100.0);
        boxed(all, "Till", 420.0, 100.0, 180.0, 100.0);
        all.add(Make::Arrow { from: End::Shape(a), to: End::Shape(b), label: String::new() }, &[]).unwrap();
    });
    let cart = p.id("Cart");
    let others = |p: &Paper| p.is.snapshot().shapes.into_iter().filter(|it| it.id != cart).collect::<Vec<_>>();
    let was = others(&p);
    p.does(json!([{"change": cart.to_string(), "words": "Basket"}]));
    assert_eq!((p.at("Basket"), &*p.heard), ((215.0, 100.0), ""));
    assert_eq!(others(&p), was);
}

/// A box goes into a frame that lies in it, and two frames of one size lie over each other. Neither is on the other then.
#[test]
fn two_are_never_on_each_other() {
    let mut p = Paper::new();
    let area = json!({"add": "box", "id": "a", "at": [0, 0], "size": [800, 600], "words": "Area"});
    let frame = json!({"add": "frame", "at": [100, 100], "size": [300, 200], "words": "Shop"});
    for goes in [json!({"change": "a", "in": "Shop"}), json!({"change": "a", "in": "Shop", "at": [0, 0]})] {
        p.is = Doc::new(Snapshot::default());
        p.does(json!([area, frame, goes]));
        p.has("Shop", &["Area"]);
    }

    p.is = Doc::new(Snapshot::default());
    p.by_hand(|all| {
        framed(all, "Shop", 100.0, 100.0, 300.0, 200.0);
        boxed(all, "Area", 0.0, 0.0, 800.0, 600.0);
    });
    p.does(json!([{"change": p.id("Area").to_string(), "in": "Shop"}]));
    p.has("Shop", &["Area"]);

    p.is = Doc::new(Snapshot::default());
    p.by_hand(|all| {
        framed(all, "Shop", 0.0, 0.0, 400.0, 300.0);
        framed(all, "Delivery", 0.0, 0.0, 400.0, 300.0);
    });
    p.does(json!([{"change": "Shop", "at": [2_000, 0]}, {"change": "Delivery", "at": [2_000, 0]}]));
    assert_eq!((p.at("Shop"), p.at("Delivery"), &*p.heard), ((2_000.0, 0.0), (2_000.0, 0.0), ""));
}

/// The agent wants its frame where something is. What is on it lies as it wrote, as if the ground were free.
#[test]
fn what_comes_on_a_new_frame_lies_there_as_its_steps_say() {
    let mut p = Paper::new();
    p.by_hand(|all| _ = boxed(all, "Mine", 0.0, 0.0, 180.0, 100.0));
    p.does(json!([
        {"add": "frame", "at": [-100, -100], "size": [900, 400], "words": "Delivery"},
        {"add": "box", "in": "Delivery", "id": "a", "at": [100, 100], "words": "Van"},
        {"add": "box", "in": "Delivery", "id": "b", "at": [500, 100], "words": "Door"},
        {"add": "arrow", "from": "a", "to": "b"},
    ]));
    assert_eq!((p.on("Van", "Delivery"), p.on("Door", "Delivery")), ((100.0, 100.0), (500.0, 100.0)));
    assert_eq!(p.at("Mine"), (0.0, 0.0));
    none_covers(&p.is);
    let heard: Vec<_> = p.heard.lines().filter(|it| !it.is_empty()).collect();
    assert!(matches!(heard[..], [one] if one.contains("\"Delivery\"")), "{heard:?}");
}

/// What stands beside a frame is not on it, and it does not get there because the frame grows. When there is no room at all
/// nothing is drawn, and what the agent is told to do then helps.
#[test]
fn a_frame_gets_larger_only_where_nothing_stands_beside_it() {
    let mut p = Paper::new();
    p.does(json!([
        {"add": "frame", "at": [0, 0], "size": [300, 200], "words": "Shop"},
        {"add": "box", "in": "Shop", "at": [40, 40], "words": "Cart"},
        {"add": "frame", "at": [400, 0], "size": [300, 200], "words": "Delivery"},
        {"add": "box", "in": "Delivery", "at": [40, 40], "words": "Van"},
    ]));
    let was = p.lies("Delivery");
    p.does(json!([{"add": "box", "in": "Shop", "at": [280, 40], "words": "Tax"}]));
    assert_eq!((p.lies("Delivery"), p.at("Shop")), (was, (0.0, 0.0)));
    assert!(frames::on(&p.is, p.id("Shop")).contains(&p.id("Tax")), "{}", p.heard);
    assert!(p.heard.contains("\"Tax\""), "{}", p.heard);
    none_covers(&p.is);

    p.is = Doc::new(Snapshot::default());
    p.does(json!([
        {"add": "frame", "at": [0, 0], "size": [260, 180], "words": "Shop"},
        {"add": "box", "in": "Shop", "at": [40, 40], "words": "Cart"},
        {"add": "box", "at": [300, 0], "size": [100, 180], "words": "Right"},
        {"add": "box", "at": [0, 220], "size": [260, 100], "words": "Below"},
    ]));
    let card = json!([{"add": "box", "at": [900, 0], "words": "Far"}, {"add": "box", "in": "Shop", "words": "Card"}]);
    let why = p.tries(card.clone(), &[]).unwrap_err();
    assert!(why.contains("Nothing was drawn. There is no room for \"Card\""), "{why}");
    assert!(why.contains("stands beside it"), "{why}");
    let step = &why[why.find("{\"change\"").unwrap()..=why.rfind('}').unwrap()];
    p.does(json!([serde_json::from_str::<Value>(step).unwrap()]));
    assert_eq!(p.on("Cart", "Shop"), (40.0, 40.0), "what is on it went along");
    p.does(card);
    none_covers(&p.is);

    // One that comes in the same ask, on another: it has its size before what came later finds its place beside it.
    p.is = Doc::new(Snapshot::default());
    p.does(json!([
        {"add": "frame", "at": [0, 0], "size": [1000, 500], "words": "All"},
        {"add": "frame", "at": [40, 60], "size": [300, 200], "words": "Shop"},
        {"add": "box", "at": [380, 60], "words": "Till"},
        {"add": "box", "in": "Shop", "at": [40, 40], "words": "Cart"},
        {"add": "box", "in": "Shop", "at": [240, 40], "words": "Tax"},
    ]));
    let on = [("Shop", "All"), ("Cart", "Shop"), ("Tax", "Shop")].map(|it| p.on(it.0, it.1));
    assert_eq!(on, [(40.0, 60.0), (40.0, 40.0), (240.0, 40.0)]);
    p.has("Shop", &["Cart", "Tax"]);
    p.has("All", &["Shop", "Cart", "Tax", "Till"]);
    assert!(p.heard.contains("\"Till\""), "{}", p.heard);
}

/// It is as large as what comes on it, unless somebody says how large.
#[test]
fn a_frame_that_is_cleared_fits_what_comes_on_it() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        framed(all, "Shop", 0.0, 0.0, 800.0, 500.0);
        boxed(all, "Cart", 40.0, 40.0, 180.0, 100.0);
    });
    let was = p.is.snapshot();
    let new = json!({"add": "box", "in": "Shop", "words": "New"});
    for (its, w, h) in [
        (json!([{"replace": "Shop"}]), 800.0, 500.0),
        (json!([{"replace": "Shop"}, new]), 260.0, 180.0),
        (json!([{"replace": "Shop", "size": [900, 700]}, new]), 900.0, 700.0),
        (json!([{"replace": "Shop"}, {"change": "Shop", "size": [900, 700]}, new]), 900.0, 700.0),
    ] {
        p.is = Doc::new(was.clone());
        p.does(its.clone());
        assert_eq!((p.at("Shop"), p.size("Shop")), ((0.0, 0.0), (w, h)), "{its}");
        assert!(!p.is.snapshot().shapes.iter().any(|it| it.kind.text() == Some("Cart")), "{its}");
    }
    // It was there, so what comes beside it in the same ask goes out of its way, also when that came first.
    p.is = Doc::new(was);
    p.does(json!([
        {"add": "box", "at": [850, 0], "words": "Far"},
        {"replace": "Shop"},
        {"add": "box", "in": "Shop", "at": [700, 40], "words": "Wide"},
    ]));
    assert_eq!((p.at("Shop"), p.size("Shop")), ((0.0, 0.0), (920.0, 180.0)));
    p.has("Shop", &["Wide"]);
    none_covers(&p.is);
}

#[test]
fn a_frame_around_what_is_there_takes_in_nothing_else() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        boxed(all, "Cart", 0.0, 0.0, 180.0, 100.0);
        boxed(all, "Till", 200.0, 0.0, 180.0, 100.0);
    });
    let [cart, till] = ["Cart", "Till"].map(|it| p.id(it).to_string());
    let why = p.tries(json!([{"add": "frame", "around": [cart], "words": "Shop"}]), &[]).unwrap_err();
    assert!(why.contains("would then cover \"Till\""), "{why}");
    // What comes in the same breath finds its place first, and the frame stands around that too.
    p.does(json!([
        {"add": "box", "id": "new", "at": [10, 10], "words": "Tax"},
        {"add": "frame", "around": ["new", cart, till], "words": "Shop"},
    ]));
    assert_eq!((p.at("Cart"), p.at("Till")), ((0.0, 0.0), (200.0, 0.0)));
    p.has("Shop", &["Cart", "Till", "Tax"]);
    none_covers(&p.is);

    // The nearest room may be on a side to which no frame gets larger.
    p.is = Doc::new(Snapshot::default());
    p.by_hand(|all| {
        boxed(all, "Cart", 0.0, 0.0, 180.0, 100.0);
        boxed(all, "Till", 300.0, 0.0, 180.0, 100.0);
    });
    p.does(json!([
        {"add": "box", "id": "new", "at": [-150, 0], "size": [180, 100], "words": "Tax"},
        {"add": "frame", "around": ["new", p.id("Cart").to_string()], "words": "Shop"},
    ]));
    assert_eq!(p.at("Tax"), (-240.0, 0.0), "{}", p.heard);
    p.has("Shop", &["Cart", "Tax"]);
}

/// All that is named is there already: it stays as it is, with its arrow, and so does the frame that is one of them.
#[test]
fn a_frame_around_a_frame_moves_nothing() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        boxed(all, "Cart", 0.0, 0.0, 180.0, 100.0);
        boxed(all, "Till", 200.0, 0.0, 180.0, 100.0);
        boxed(all, "Tax", 0.0, 160.0, 180.0, 100.0);
    });
    let [cart, till, tax] = ["Cart", "Till", "Tax"].map(|it| p.id(it).to_string());
    p.does(json!([{"add": "frame", "around": [cart, till, tax], "words": "Shop"}]));
    p.does(json!([{"add": "arrow", "from": cart, "to": till}]));
    let was = p.is.snapshot().shapes;
    let its = ["Shop", "Cart", "Till", "Tax"].map(|it| p.id(it).to_string()).into_iter();
    let its: Vec<_> = its.chain([lines(&p.is)[0].to_string()]).collect();
    p.does(json!([{"add": "frame", "around": its, "words": "All"}]));
    p.has("All", &["Shop", "Cart", "Till", "Tax"]);
    let now = p.is.snapshot().shapes;
    assert!(was.iter().all(|it| now.contains(it)) && p.heard.is_empty(), "{}", p.heard);

    // Its name would lie on the name of the frame that is there.
    for (x, y, goes) in [(40.0, 40.0, false), (80.0, 110.0, true)] {
        p.is = Doc::new(Snapshot::default());
        p.by_hand(|all| {
            framed(all, "All", 0.0, 0.0, 900.0, 600.0);
            boxed(all, "Cart", x, y, 180.0, 100.0);
        });
        let done = p.tries(json!([{"add": "frame", "around": [p.id("Cart").to_string()], "words": "Shop"}]), &[]);
        assert_eq!(done.is_ok(), goes, "{done:?}");
        assert!(done.err().is_none_or(|why| why.contains("would then cover \"All\"")));
    }

    // Around what just came on another frame it is on that too, however close to its line that is.
    p.is = Doc::new(Snapshot::default());
    p.by_hand(|all| framed(all, "All", 0.0, 0.0, 900.0, 600.0));
    p.does(json!([
        {"add": "box", "in": "All", "id": "a", "at": [10, 10], "words": "Cart"},
        {"add": "frame", "around": ["a"], "words": "Shop"},
    ]));
    p.has("All", &["Shop", "Cart"]);
    p.has("Shop", &["Cart"]);
}

/// An agent moves a box onto another, or makes it so large that it would cover others. What the person laid over another stays
/// so, whatever is done to it.
#[test]
fn what_is_changed_goes_where_there_is_room_and_what_lay_so_may_stay() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        for (words, x, y) in [("Cart", 0.0, 0.0), ("Till", 400.0, 0.0), ("Tax", 0.0, 400.0), ("Bill", 50.0, 430.0)] {
            boxed(all, words, x, y, 180.0, 100.0);
        }
    });
    let id = |p: &Paper, words: &str| p.id(words).to_string();
    let laid = ((0.0, 400.0), (50.0, 430.0));
    p.does(json!([{"change": id(&p, "Bill"), "words": "Invoice"}, {"change": id(&p, "Tax"), "size": [300, 150]}]));
    assert_eq!((p.at("Tax"), p.at("Invoice"), &*p.heard), (laid.0, laid.1, ""));

    p.does(json!([{"change": id(&p, "Till"), "at": [100, 20]}]));
    assert_eq!(p.at("Cart"), (0.0, 0.0));
    assert!(!cover(&p.lies("Till"), &p.lies("Cart")) && p.heard.contains("\"Till\""), "{}", p.heard);

    p.does(json!([{"change": id(&p, "Cart"), "size": [700, 600]}]));
    assert_eq!((p.at("Tax"), p.at("Invoice")), laid);
    for other in ["Till", "Tax", "Invoice"] {
        assert!(!cover(&p.lies("Cart"), &p.lies(other)), "over {other}: {}", p.heard);
    }

    p.does(json!([
        {"add": "frame", "at": [5000, 0], "size": [400, 300], "words": "Shop"},
        {"add": "box", "in": "Shop", "at": [60, 60], "words": "Door"},
    ]));
    p.does(json!([{"change": "Shop", "at": [0, 400]}]));
    assert_eq!((p.on("Door", "Shop"), p.at("Tax")), ((60.0, 60.0), laid.0));
    assert!(p.heard.contains("\"Shop\"") && !cover(&p.lies("Shop"), &p.lies("Tax")), "{}", p.heard);
    // It is on that frame already.
    p.does(json!([{"change": id(&p, "Door"), "in": "Shop", "words": "Way out"}]));
    assert_eq!((p.on("Way out", "Shop"), &*p.heard), ((60.0, 60.0), ""));
}

/// An arrow, a line and a stroke by hand have little of the paper, and words in a box even less. None of it is covered. In an
/// empty part of a box and on a picture one may draw.
#[test]
fn what_is_thin_is_in_the_way_too_and_a_box_or_a_picture_is_ground() {
    let mut p = Paper::new();
    let ink: Vec<_> = (0..60).map(|n| DVec2::new(f64::from(n) * 10.0, 1_000.0 + f64::from(n % 5) * 8.0)).collect();
    p.by_hand(|all| {
        let (a, b) = (boxed(all, "Cart", 0.0, 0.0, 180.0, 100.0), boxed(all, "Till", 900.0, 0.0, 180.0, 100.0));
        let arrow = Make::Arrow { from: End::Shape(a), to: End::Shape(b), label: "pays".into() };
        let line = Make::Line { from: DVec2::new(0.0, 500.0), to: DVec2::new(900.0, 500.0) };
        let picture = Make::Image { bytes: red_png(), at: DVec2::new(0.0, 3_000.0), width: Some(800.0) };
        for it in [arrow, line, Make::Ink { points: ink.clone(), pen: Pen::Ink }, picture] {
            all.add(it, &[]).unwrap();
        }
        boxed(all, "", 0.0, 2_000.0, 800.0, 600.0);
        boxed(all, "Area", 1_000.0, 2_000.0, 800.0, 600.0);
    });
    let was = p.is.snapshot().shapes;
    for (words, x, y) in
        [("On its way", 300, 0), ("On the line", 300, 460), ("By ink", 100, 960), ("On words", 1310, 2260)]
    {
        p.does(json!([{"add": "box", "at": [x, y], "words": words}]));
        assert!(p.heard.contains(words), "{words} stayed: {}", p.heard);
        let is = p.lies(words);
        assert!(lines(&p.is).into_iter().all(|it| !goes_through(&p.is, it, &is)), "{words}: {is:?}");
        assert!(!ink.iter().any(|it| is.contains(*it)), "{words}: {is:?}");
    }
    assert!(!cover(&p.lies("On words"), &DRect { x: 1_370.0, y: 2_290.0, w: 60.0, h: 20.0 }));
    for (words, x, y) in [("In a box", 100, 2_100), ("Beside words", 1_100, 2_100), ("A mark", 100, 3_100)] {
        p.does(json!([{"add": "box", "at": [x, y], "words": words}]));
        assert_eq!((p.at(words), &*p.heard), ((x.into(), y.into()), ""));
    }
    let now = p.is.snapshot().shapes;
    assert!(was.iter().all(|it| now.contains(it)), "what was there is as it was");
}

/// A box with a word on it holds others, whichever came first, and one reads its word over them.
#[test]
fn a_box_stands_behind_what_is_in_it() {
    let mut p = Paper::new();
    for first in ["Area", "Shelf"] {
        p.is = Doc::new(Snapshot::default());
        let mut its = vec![
            json!({"add": "box", "at": [0, 0], "size": [600, 400], "words": "Area"}),
            json!({"add": "box", "at": [50, 150], "words": "Shelf"}),
        ];
        its.sort_by_key(|it| it["words"] != first);
        p.does(its.into());
        assert_eq!((p.at("Area"), p.at("Shelf"), &*p.heard), ((0.0, 0.0), (50.0, 150.0), ""), "{first} first");
        let Kind::Geo(it) = &p.is.shape(p.id("Area")).unwrap().kind else { panic!("a box") };
        assert_eq!(it.label.style.valign, VAlign::Top, "{first} first");
        assert_eq!(p.is.paint_order(), [p.id("Area"), p.id("Shelf")], "{first} first");
    }
    // It is no frame: what is in it stays when it goes, in this ask as in a later one.
    p.does(json!([{"change": p.id("Area").to_string(), "at": [1_000, 0]}]));
    assert_eq!((p.at("Area"), p.at("Shelf")), ((1_000.0, 0.0), (50.0, 150.0)));
    p.is = Doc::new(Snapshot::default());
    p.does(json!([
        {"add": "box", "id": "a", "at": [0, 0], "size": [600, 400], "words": "Area"},
        {"add": "box", "at": [50, 150], "words": "Shelf"},
        {"change": "a", "at": [1_000, 0]},
    ]));
    assert_eq!((p.at("Area"), p.at("Shelf"), &*p.heard), ((1_000.0, 0.0), (50.0, 150.0), ""));

    // Around what was there only an empty one may stand: words of its own would lie somewhere on that.
    p.is = Doc::new(Snapshot::default());
    p.by_hand(|all| {
        boxed(all, "Cart", 100.0, 100.0, 180.0, 100.0);
        boxed(all, "Till", 400.0, 100.0, 180.0, 100.0);
    });
    p.does(json!([{"add": "box", "at": [0, 0], "size": [700, 300]}]));
    let (first, all) = (p.is.paint_order()[0], p.is.children(None).len());
    let is = settle::lies(&p.is, first);
    assert_eq!((is, all, &*p.heard), (DRect { x: 0.0, y: 0.0, w: 700.0, h: 300.0 }, 3, ""));
    p.does(json!([{"add": "box", "at": [0, 0], "size": [700, 300], "words": "Both"}]));
    assert!(!cover(&p.lies("Both"), &p.lies("Cart")), "{}", p.heard);
    assert_eq!((p.at("Cart"), p.at("Till")), ((100.0, 100.0), (400.0, 100.0)));
}

#[test]
fn a_set_lies_as_it_was_made_and_covers_nothing() {
    let mut p = Paper::new();
    p.does(json!([
        {"add": "frame", "at": [0, 0], "size": [400, 340], "words": "Till"},
        {"add": "box", "in": "Till", "at": [60, 40], "words": "Pay"},
        {"add": "box", "in": "Till", "at": [60, 200], "words": "Print"},
    ]));
    let file = String::from_utf8(export::file(&p.is)).unwrap();
    p.is = Doc::new(Snapshot::default());
    p.by_hand(|all| _ = boxed(all, "Mine", 0.0, 0.0, 180.0, 100.0));
    p.does(json!([
        {"add": "set", "set": "Till", "file": file, "at": [10, 10], "words": "Front till"},
        {"add": "box", "in": "Front till", "words": "Drawer"},
    ]));
    assert_eq!((p.on("Pay", "Front till"), p.on("Print", "Front till")), ((60.0, 40.0), (60.0, 200.0)));
    assert_eq!((p.at("Mine"), frames::on(&p.is, p.id("Front till")).len()), ((0.0, 0.0), 3));
    assert!(p.heard.contains("\"Front till\""), "{}", p.heard);
    none_covers(&p.is);

    // One without a frame, and what lies at the very back in it is an arrow.
    p.is = Doc::new(Snapshot::default());
    p.by_hand(|all| {
        let (a, b) = (boxed(all, "Van", 0.0, 0.0, 180.0, 100.0), boxed(all, "Door", 500.0, 0.0, 180.0, 260.0));
        let arrow = Make::Arrow { from: End::Shape(a), to: End::Shape(b), label: String::new() };
        let arrow = all.add(arrow, &[]).unwrap();
        all.run(&[arrow], Command::SendToBack).unwrap();
    });
    let file = String::from_utf8(export::file(&p.is)).unwrap();
    p.is = Doc::new(Snapshot::default());
    p.by_hand(|all| _ = boxed(all, "Mine", 0.0, 0.0, 180.0, 100.0));
    p.does(json!([{"add": "set", "set": "Way", "file": file, "at": [10, 10]}]));
    assert_eq!((p.at("Mine"), p.on("Door", "Van")), ((0.0, 0.0), (500.0, 0.0)));
    let line = lines(&p.is)[0];
    assert_eq!(frames::ends(&p.is, line), ["Van", "Door"].map(|it| Some(p.id(it))));
    assert_eq!((spots(&p.is, line), is_level(&p.is, line)), ([MIDDLE; 2], false), "as somebody made it");
    none_covers(&p.is);
}

/// The person points at a frame. What is cleared and drawn stays on it, also when more comes than there was room for.
#[test]
fn on_the_frame_that_the_person_points_at_an_agent_clears_and_draws() {
    let mut p = Paper::new();
    p.does(json!([
        {"add": "frame", "at": [0, 0], "size": [500, 300], "words": "Shop"},
        {"add": "box", "in": "Shop", "id": "a", "at": [40, 60], "words": "Cart"},
        {"add": "box", "id": "b", "at": [700, 60], "words": "Door"},
        {"add": "arrow", "from": "b", "to": "a"},
    ]));
    let (shop, door) = (p.id("Shop"), p.lies("Door"));
    let why = p.tries(json!([{"remove": p.id("Door").to_string()}]), &[shop]).unwrap_err();
    assert!(why.contains("Step 1: The person points at the frame"), "{why}");
    // The arrow comes from outside, and leads to nothing any more.
    p.tries(json!([{"remove": p.id("Cart").to_string()}]), &[shop]).unwrap();
    assert!(lines(&p.is).is_empty() && p.heard.contains("What led there went with it"), "{}", p.heard);

    let many = (0..5).map(|n| json!({"add": "box", "in": "Shop", "words": format!("Part {n}")}));
    let its: Vec<_> = [json!({"replace": "Shop"})].into_iter().chain(many).collect();
    p.tries(its.into(), &[shop]).unwrap();
    assert_eq!((p.lies("Door"), p.id("Shop")), (door, shop));
    assert_eq!(frames::on(&p.is, shop).len(), 5);
    none_covers(&p.is);

    // What somebody locked goes with nobody.
    let part = p.id("Part 0");
    p.by_hand(|all| all.lock(&[part], true).unwrap());
    let why = p.tries(json!([{"replace": "Shop"}]), &[]).unwrap_err();
    assert!(why.contains("locked"), "{why}");
}

/// Through the name of a frame, through what stands on it, and as a line that holds on to nothing.
#[test]
fn an_arrow_goes_round_names_and_what_stands_on_a_frame() {
    let mut p = Paper::new();
    p.does(json!([
        {"add": "frame", "at": [300, 200], "size": [700, 300], "words": "Checkout"},
        {"add": "box", "in": "Checkout", "id": "near", "at": [40, 100], "words": "Card"},
        {"add": "box", "in": "Checkout", "id": "far", "at": [480, 100], "words": "Bill"},
        {"add": "box", "id": "left", "at": [-100, 300], "words": "Cart"},
        {"add": "box", "id": "over", "at": [150, -100], "words": "Door"},
        {"add": "box", "at": [400, 1_950], "words": "Tax"},
    ]));
    let name = settle::lies(&p.is, says(&p.is, "Checkout"));
    assert!(crosses(p.lies("Door").center(), p.lies("Card").center(), &name), "or it proves nothing: {name:?}");
    let ids = ["Cart", "Bill", "Door", "Card"].map(|it| p.id(it).to_string());
    p.does(json!([
        {"add": "arrow", "from": ids[0], "to": ids[1]},
        {"add": "arrow", "from": ids[2], "to": ids[3]},
        {"add": "arrow", "from": ids[0], "to": "Checkout"},
        {"add": "line", "from": [0, 2_000], "to": [900, 2_000]},
    ]));
    assert_eq!((lines(&p.is).len(), &*p.heard), (4, ""));
    arrows_go_round(&p.is);

    // Walls all around it: the arrow is there, and its agent hears what is wrong with it.
    p.is = Doc::new(Snapshot::default());
    p.by_hand(|all| {
        boxed(all, "Cart", 0.0, 0.0, 180.0, 100.0);
        boxed(all, "Till", 900.0, 0.0, 180.0, 100.0);
        for (x, y, w, h) in [(-100, -100, 400, 50), (-100, 150, 400, 50), (-100, -50, 50, 200), (250, -50, 50, 200)] {
            boxed(all, "", x.into(), y.into(), w.into(), h.into());
        }
    });
    p.does(
        json!([{"add": "arrow", "from": p.id("Cart").to_string(), "to": p.id("Till").to_string(), "words": "pays"}]),
    );
    assert!(lines(&p.is).len() == 1 && p.heard.contains("finds no way round"), "{}", p.heard);
}

/// As high as their words need, two in a row are seldom equally high, and still one line leads from the one to the other.
#[test]
fn an_arrow_goes_level_in_a_row_and_upright_in_a_column() {
    let mut p = Paper::new();
    p.does(json!([
        {"add": "box", "id": "a", "at": [0, 0], "size": [240, 100], "words": "Cart"},
        {"add": "box", "id": "b", "at": [400, 0], "size": [240, 260], "words": "Till"},
        {"add": "box", "id": "c", "at": [0, 400], "size": [600, 100], "words": "Books"},
        {"add": "arrow", "from": "a", "to": "b"},
        {"add": "arrow", "from": "a", "to": "c"},
        {"add": "arrow", "from": "b", "to": "c"},
    ]));
    let ways: Vec<_> = lines(&p.is).into_iter().map(|it| parts(&p.is, it)).collect();
    assert!(ways.iter().all(|it| it.len() == 1 && is_square(&it[0])), "{ways:?}");
    arrows_go_round(&p.is);
    // The one gets higher, the other lower, and later they stand in no row: then it leads from middle to middle.
    let (cart, till) = (p.id("Cart").to_string(), p.id("Till").to_string());
    let line = lines(&p.is).into_iter().find(|it| frames::ends(&p.is, *it) == [Some(p.id("Cart")), Some(p.id("Till"))]);
    let line = line.unwrap();
    p.does(json!([{"change": cart, "size": [240, 240]}]));
    let high = |p: &Paper| parts(&p.is, line)[0].0.y.round();
    assert!(is_level(&p.is, line) && high(&p) == 120.0, "{:?}", parts(&p.is, line));
    p.does(json!([{"change": till, "size": [240, 90]}]));
    assert!(is_level(&p.is, line) && high(&p) == 45.0, "{:?}", parts(&p.is, line));
    p.does(json!([{"change": till, "at": [900, 900]}]));
    assert_eq!(spots(&p.is, line), [MIDDLE; 2]);
    arrows_go_round(&p.is);
}

/// How this arrow turns: once down or up, across and on, and out of the middle of a box.
fn is_led_across(all: &Doc, line: Id) -> bool {
    let way = parts(all, line);
    let is_upright = |it: &(DVec2, DVec2)| (it.0.x - it.1.x).abs() < 0.5;
    way.len() == 3 && way.iter().all(is_square) && is_upright(&way[0]) && !is_upright(&way[1]) && is_upright(&way[2])
}

/// "One rule for one drawing": from the end of a row to the next it is down, across and down, in each of its frames.
#[test]
fn from_row_to_row_every_arrow_goes_the_same_way() {
    let mut p = Paper::new();
    p.does(bakery::now().into());
    let rows: Vec<_> = lines(&p.is).into_iter().filter(|it| !is_level(&p.is, *it)).collect();
    assert_eq!(rows.len(), 11, "six frames of three rows, and one of them has two");
    for line in rows {
        assert!(is_led_across(&p.is, line), "{:?}", parts(&p.is, line));
    }
    arrows_go_round(&p.is);
}

/// The one lies on the other, or so near beside it that they look like one.
fn runs_along(one: &[DVec2], other: &[DVec2]) -> bool {
    let near = |a: &[DVec2]| DRect::from_corners(a[0], a[1]).outset(ROUND / 4.0);
    let is = |a: &[DVec2]| [(a[0].y - a[1].y).abs() < 0.5, (a[0].x - a[1].x).abs() < 0.5];
    one.windows(2).any(|a| {
        let same = |b: &[DVec2]| is(a).iter().zip(is(b)).any(|(a, b)| *a && b);
        other.windows(2).any(|b| same(b) && cover(&near(a), &near(b)))
    })
}

/// Each to the next one below: where one would come down on the way of another, the eye would take the wrong turn. From one box
/// to three, and from three to one, it is one line that parts.
#[test]
fn an_arrow_does_not_run_along_another_one() {
    let boxes = |rows: usize| {
        let its = (0..rows * 3).map(|n| {
            let id = format!("{}{}", ["a", "b"][n / 3], n % 3);
            json!({"add": "box", "id": id, "at": [n % 3 * 400, n / 3 * 300], "size": [240, 100], "words": id})
        });
        its.collect::<Vec<_>>()
    };
    let arrow = |(from, to): &(&str, &str)| json!({"add": "arrow", "from": from, "to": to});
    let along = |all: &Doc| {
        let ways: Vec<Vec<DVec2>> = lines(all)
            .iter()
            .map(|it| {
                let its = parts(all, *it);
                its.iter().map(|it| it.0).chain(its.last().map(|it| it.1)).collect()
            })
            .collect();
        (1..ways.len()).any(|n| ways[..n].iter().any(|it| runs_along(it, &ways[n])))
    };
    for (arrows, apart) in [
        ([("a0", "b1"), ("a1", "b2")], true),
        ([("a1", "b2"), ("a0", "b1")], true),
        ([("a1", "b0"), ("a2", "b1")], true),
        ([("a0", "b1"), ("a0", "b2")], false),
        ([("a0", "b1"), ("a2", "b1")], false),
    ] {
        // Both in one ask, and one after the other.
        for later in [false, true] {
            let mut p = Paper::new();
            let mut its = [boxes(2), vec![arrow(&arrows[0])]].concat();
            if later {
                p.does(its.into());
                let (from, to) = (p.id(arrows[1].0).to_string(), p.id(arrows[1].1).to_string());
                its = vec![json!({"add": "arrow", "from": from, "to": to})];
            } else {
                its.push(arrow(&arrows[1]));
            }
            p.does(its.into());
            let all = lines(&p.is);
            assert!(all.len() == 2 && all.iter().all(|it| is_led_across(&p.is, *it)), "{arrows:?}");
            assert_eq!(
                along(&p.is),
                !apart,
                "{arrows:?}: {:?}",
                all.iter().map(|it| parts(&p.is, *it)).collect::<Vec<_>>()
            );
            arrows_go_round(&p.is);
        }
    }
    // Each on the way of the other, wherever they turn: then one slants.
    let mut p = Paper::new();
    p.does([boxes(2), [("a0", "b2"), ("a2", "b0")].iter().map(arrow).collect()].concat().into());
    let led = lines(&p.is).iter().filter(|it| is_led_across(&p.is, **it)).count();
    assert!(led == 1 && !along(&p.is));
}

/// Three over the same boxes of a row, and each beside the others. Of two that belong together, for they share an end, one may
/// lie on the other.
#[test]
fn arrows_that_go_round_the_same_go_beside_each_other() {
    let boxes =
        (0..6).map(|n| json!({"add": "box", "id": format!("a{n}"), "at": [n * 300, 0], "words": format!("a{n}")}));
    let boxes: Vec<_> = boxes.collect();
    let arrow = |from: &str, to: &str| json!({"add": "arrow", "from": from, "to": to});
    let all = [("a0", "a3"), ("a1", "a4"), ("a2", "a5"), ("a5", "a1")];
    for later in [false, true] {
        let mut p = Paper::new();
        if later {
            p.does(boxes.clone().into());
            for (from, to) in all {
                let (from, to) = (p.id(from).to_string(), p.id(to).to_string());
                p.does(json!([arrow(&from, &to)]));
            }
        } else {
            p.does([boxes.clone(), all.map(|it| arrow(it.0, it.1)).to_vec()].concat().into());
        }
        let its = lines(&p.is);
        assert_eq!(its.len(), all.len());
        let way = |id: Id| {
            let its = parts(&p.is, id);
            its.iter().map(|it| it.0).chain(its.last().map(|it| it.1)).collect::<Vec<_>>()
        };
        for (n, id) in its.iter().enumerate() {
            for other in &its[..n] {
                assert!(!runs_along(&way(*id), &way(*other)), "{:?} along {:?}", way(*id), way(*other));
            }
            // Its head has some of its line behind it.
            let last = parts(&p.is, *id).last().map(|(a, b)| a.distance(*b)).unwrap();
            assert!(last > ROUND / 2.0, "{:?}", way(*id));
        }
        arrows_go_round(&p.is);
    }
}

/// Two beside each other have a level way, and in the middle of it another arrow already goes across. The new one goes elsewhere.
#[test]
fn a_level_arrow_does_not_run_along_another_one_either() {
    let mut p = Paper::new();
    let boxes = [("a", 0, 0), ("b", 600, 0), ("c", 400, -300), ("d", 200, 300)];
    let boxes = boxes.map(|(id, x, y)| json!({"add": "box", "id": id, "at": [x, y], "size": [240, 100], "words": id}));
    p.does([boxes.to_vec(), vec![json!({"add": "arrow", "from": "c", "to": "d"})]].concat().into());
    let across = parts(&p.is, lines(&p.is)[0]);
    let is_there = across.iter().any(|(a, b)| a.y == b.y && p.lies("a").center().y == a.y && a.x != b.x);
    assert!(is_there, "or it proves nothing: {across:?}");
    let (from, to) = (p.id("a").to_string(), p.id("b").to_string());
    p.does(json!([{"add": "arrow", "from": from, "to": to}]));
    let ways = lines(&p.is).into_iter().map(|it| {
        let its = parts(&p.is, it);
        its.iter().map(|it| it.0).chain(its.last().map(|it| it.1)).collect::<Vec<_>>()
    });
    let ways: Vec<_> = ways.collect();
    assert!(ways.len() == 2 && !runs_along(&ways[0], &ways[1]), "{ways:?}");
    arrows_go_round(&p.is);
}

/// It says that two belong together, and not which way. It stays at both, and is led as an arrow is.
#[test]
fn a_line_stays_at_its_shapes_and_has_no_head() {
    let mut p = Paper::new();
    p.does(json!([
        {"add": "box", "id": "a", "at": [0, 0], "words": "Cart"},
        {"add": "box", "id": "b", "at": [400, 0], "words": "Till"},
        {"add": "line", "from": "a", "to": "b", "words": "same key"},
        {"add": "line", "from": "a", "to": [100, 600]},
        {"add": "arrow", "from": "b", "to": [500, 600]},
    ]));
    let heads = |id: &Id| match &p.is.shape(*id).unwrap().kind {
        Kind::Arrow(it) => (it.heads.start, it.heads.end),
        it => panic!("{it:?}"),
    };
    let (its, none) = (lines(&p.is), (Head::None, Head::None));
    assert_eq!(its.iter().map(|it| heads(it) == none).collect::<Vec<_>>(), [true, true, false]);
    assert_eq!(frames::ends(&p.is, its[0]), [Some(p.id("Cart")), Some(p.id("Till"))]);
    assert_eq!(frames::ends(&p.is, its[1]), [Some(p.id("Cart")), None]);
    arrows_go_round(&p.is);
}

/// The person pulls a box slowly past the place where its arrow turns elsewhere, for another one goes there: at each place it
/// has one way, there and back, and it does not change while the hand rests.
#[test]
fn an_arrow_has_one_way_at_each_place() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let its = json!([
        {"add": "box", "id": "a", "at": [0, 0], "size": [240, 100], "words": "Cart"},
        {"add": "box", "id": "b", "at": [400, 0], "size": [240, 100], "words": "Shelf"},
        {"add": "box", "id": "c", "at": [800, 300], "size": [240, 100], "words": "Till"},
        {"add": "box", "id": "d", "at": [330, 300], "size": [240, 100], "words": "Door"},
        {"add": "arrow", "from": "b", "to": "c"},
        {"add": "arrow", "from": "a", "to": "d"},
    ]);
    asks(&mut s, thing, its);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let (other, line, door) = (lines(&doc(&s))[0], lines(&doc(&s))[1], says(&doc(&s), "Door"));
    let stays = parts(&doc(&s), other);
    let mut ways: Vec<Vec<(DVec2, DVec2)>> = vec![];
    let there = (0..=240).chain((0..240).rev());
    for (n, at) in there.enumerate() {
        if n > 0 {
            let by = DVec2::new(if n <= 240 { 1.0 } else { -1.0 }, 0.0);
            view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).translate(&[door], by)).unwrap();
            s.run(9.0);
        }
        let all = doc(&s);
        let way = parts(&all, line);
        assert_eq!(parts(&all, other), stays, "nobody touched that one");
        let same = |a: &[(DVec2, DVec2)]| {
            a.len() == way.len() && a.iter().zip(&way).all(|(a, b)| a.0.distance(b.0) < 0.1 && a.1.distance(b.1) < 0.1)
        };
        if n % 40 == 0 {
            s.run(400.0);
            assert!(same(&parts(&doc(&s), line)), "it goes elsewhere while the hand rests, at {at}");
        }
        match ways.get(at) {
            Some(was) => assert!(same(was), "at {at} it went {was:?} and now {way:?}"),
            None => ways.push(way),
        }
    }
    let turns: BTreeMap<_, _> = ways.iter().map(|it| ((it.len(), it[it.len() / 2].0.y.round() as i64), ())).collect();
    assert!(turns.len() > 1, "or it proves nothing: {turns:?}");
    arrows_go_round(&doc(&s));
}

/// Too little of both is in one row, that spot is not in a triangle, or something lies there. Then it goes through the middles,
/// with two corners where there is room for these, and slanting where there is none.
#[test]
fn an_arrow_goes_from_middle_to_middle_where_level_is_no_good() {
    let mut p = Paper::new();
    let cart = json!({"add": "box", "id": "a", "at": [0, 0], "size": [240, 100], "words": "Cart"});
    let arrow = json!({"add": "arrow", "from": "a", "to": "b"});
    let till = |at: [i32; 2], size: [i32; 2]| json!({"add": "box", "id": "b", "at": at, "size": size, "words": "Till"});
    for (its, level) in [
        (json!([cart, till([400, 40], [240, 100]), arrow]), true),
        (json!([cart, till([400, 60], [240, 100]), arrow]), false),
        (json!([cart, till([400, 0], [240, 300]), arrow]), true),
        (json!([cart, till([400, 0], [240, 300]), {"add": "box", "at": [300, 20], "size": [40, 40]}, arrow]), false),
        (
            json!([{"add": "round", "id": "a", "at": [0, 0], "size": [600, 200], "words": "Cart"}, till([200, 400], [100, 100]), arrow]),
            true,
        ),
        (
            json!([{"add": "triangle", "id": "a", "at": [0, 0], "size": [600, 200], "words": "Cart"}, till([80, 400], [100, 100]), arrow]),
            false,
        ),
    ] {
        p.is = Doc::new(Snapshot::default());
        p.does(its.clone());
        let line = lines(&p.is)[0];
        let (way, spots) = (parts(&p.is, line), spots(&p.is, line));
        assert!(
            way.len() == if level { 1 } else { 3 } && is_level(&p.is, line) == level && (spots == [MIDDLE; 2]) != level,
            "{its}: {way:?} {spots:?}"
        );
        arrows_go_round(&p.is);
    }
    for till in [till([260, 110], [240, 100]), till([400, 180], [240, 100])] {
        p.is = Doc::new(Snapshot::default());
        let tax = json!({"add": "box", "at": [20, 118], "size": [340, 44], "words": "Tax"});
        p.does(if till["at"][0] == 260 { json!([cart, till, arrow]) } else { json!([cart, till, tax, arrow]) });
        let line = *lines(&p.is).last().unwrap();
        assert_eq!(spots(&p.is, line), [MIDDLE; 2]);
        arrows_go_round(&p.is);
        assert!(!is_led_across(&p.is, line), "{:?}", parts(&p.is, line));
    }
}

/// There and back, and once more: none goes along another one, or over its words. Also after one of the boxes went elsewhere, and
/// where the first one was there before.
#[test]
fn arrows_between_the_same_two_go_beside_each_other() {
    let mut p = Paper::new();
    // Theirs stays as they have it, also where the words of another are so long that they lie on it.
    let apart = |all: &Doc, theirs: Option<Id>| {
        arrows_go_round(all);
        for (a, b) in lines(all).iter().flat_map(|a| lines(all).into_iter().map(move |b| (*a, b))) {
            if a == b || Some(b) == theirs {
                continue;
            }
            let Kind::Arrow(it) = &all.shape(a).unwrap().kind else { panic!("an arrow") };
            let words = geom::label_box(it).unwrap().transform(&all.transform(a));
            assert!(!goes_through(all, b, &words), "{:?} over {words:?} of {:?}", parts(all, b), parts(all, a));
        }
    };
    let boxes = [([500, 0], 3, true), ([0, 400], 2, true), ([600, 500], 2, false), ([600, 600], 2, false)];
    let boxes = boxes.map(|(to, many, level)| ("box", [240, 100], to, many, level));
    let framed = [("frame", [400, 300], [900, 0], 3, true), ("frame", [400, 300], [1_000, 800], 2, false)];
    for (kind, size, to, many, level) in boxes.into_iter().chain(framed) {
        for (later, by_hand) in [(false, false), (true, false), (true, true)] {
            p.is = Doc::new(Snapshot::default());
            let two = ["a", "b"].into_iter().zip([[0, 0], to]).zip(["Shop", "Bank"]);
            let two =
                two.map(|((id, at), words)| json!({"add": kind, "id": id, "at": at, "size": size, "words": words}));
            let mut its: Vec<_> = two.collect();
            let arrows = |a: String, b: String| {
                let all = [(&a, &b, "asks"), (&b, &a, "sends what it knows"), (&a, &b, "pays")];
                all[..many].iter().map(|it| json!({"add": "arrow", "from": it.0, "to": it.1, "words": it.2})).collect()
            };
            let mut new: Vec<_> = arrows("a".into(), "b".into());
            if later {
                p.does(std::mem::take(&mut its).into());
                let [a, b] = ["Shop", "Bank"].map(|it| p.id(it));
                new = arrows(a.to_string(), b.to_string());
                let first = new.remove(0);
                if by_hand {
                    let [from, to] = [a, b].map(|it| End::Shape(frames::of(&p.is, it).map_or(it, |it| it.edge)));
                    p.by_hand(|all| _ = all.add(Make::Arrow { from, to, label: "asks".into() }, &[]).unwrap());
                } else {
                    p.does(json!([first]));
                }
            }
            p.does([its, new].concat().into());
            let all = lines(&p.is);
            assert_eq!((all.len(), all.iter().all(|it| is_level(&p.is, *it))), (many, level), "{kind} {to:?}");
            let theirs = by_hand.then(|| all[0]);
            apart(&p.is, theirs);
            let (at, wide) = ([to[0] + 40, to[1] + 20], [size[0] + 40, size[1] + 60]);
            p.does(json!([{"change": p.id("Bank").to_string(), "at": at, "size": wide}]));
            apart(&p.is, theirs);
            assert!(theirs.is_none_or(|it| spots(&p.is, it) == [MIDDLE; 2]));
        }
    }
}

/// It keeps its aim when an agent changes one of its boxes, and under the hand nobody leads it.
#[test]
fn an_arrow_of_the_person_is_not_aimed_elsewhere() {
    let mut p = Paper::new();
    let draws = |all: &mut Batch| {
        let (a, b) = (boxed(all, "Cart", 0.0, 0.0, 240.0, 100.0), boxed(all, "Till", 400.0, 0.0, 240.0, 200.0));
        boxed(all, "Tax", 280.0, 300.0, 80.0, 80.0);
        all.add(Make::Arrow { from: End::Shape(a), to: End::Shape(b), label: String::new() }, &[]).unwrap();
    };
    p.by_hand(draws);
    p.does(json!([{"change": p.id("Till").to_string(), "size": [240, 260]}]));
    let line = lines(&p.is)[0];
    assert_eq!((spots(&p.is, line), is_level(&p.is, line)), ([MIDDLE; 2], false));

    let (mut s, _) = begun();
    let thing = here(&s);
    view(&s).edit(&mut s.window.ui, |it, m| draws(&mut it.batch(m)));
    s.run(100.0);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let [till, tax] = ["Till", "Tax"].map(|it| says(&doc(&s), it));
    for by in [DVec2::new(0.0, 60.0), DVec2::new(0.0, 480.0)] {
        view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).translate(&[till], by)).unwrap();
        s.run(20.0);
        let (all, line) = (doc(&s), lines(&doc(&s))[0]);
        assert_eq!((spots(&all, line), parts(&all, line).len()), ([MIDDLE; 2], 1));
    }
    let all = doc(&s);
    assert!(goes_through(&all, lines(&all)[0], &settle::lies(&all, tax)), "or it proves nothing");
}

/// It would only touch the corner of the third one, and that looks as if it went through. Words about it may be close to it.
#[test]
fn an_arrow_keeps_away_from_the_corner_of_another_box() {
    let mut p = Paper::new();
    p.does(json!([
        {"add": "box", "id": "a", "at": [760, 50], "size": [280, 164], "words": "Cold room"},
        {"add": "box", "at": [400, 320], "size": [280, 137], "words": "Loading"},
        {"add": "box", "id": "b", "at": [40, 320], "size": [280, 162], "words": "Second look"},
        {"add": "arrow", "from": "a", "to": "b"},
    ]));
    let (line, other) = (lines(&p.is)[0], p.lies("Loading"));
    let [a, b] = ["Cold room", "Second look"].map(|it| p.lies(it).center());
    assert!(!crosses(a, b, &other) && crosses(a, b, &other.outset(8.0)), "or it proves nothing");
    assert!(!goes_through(&p.is, line, &other.outset(8.0)), "{:?} at {other:?}", parts(&p.is, line));
    arrows_go_round(&p.is);

    // Words that stand close to it are about it.
    for (till, words, turns) in [([600, 0], [300, 24], 0), ([600, 300], [94, 110], 2)] {
        let mut p = Paper::new();
        p.does(json!([
            {"add": "box", "id": "a", "at": [0, 0], "size": [180, 100], "words": "Cart"},
            {"add": "box", "id": "b", "at": till, "size": [180, 100], "words": "Till"},
            {"add": "text", "at": words, "words": "at once"},
            {"add": "arrow", "from": "a", "to": "b"},
        ]));
        let (line, words) = (lines(&p.is)[0], p.lies("at once"));
        let (way, close) = (parts(&p.is, line), goes_through(&p.is, line, &words.outset(8.0)));
        assert!(way.len() == turns + 1 && close && !goes_through(&p.is, line, &words), "{way:?} at {words:?}");
    }
}

/// They slide along the arrow. Where there is no place on it either, its agent hears that they are too long.
#[test]
fn the_words_of_an_arrow_lie_on_nothing() {
    let mut p = Paper::new();
    let words = |p: &Paper, line: Id| {
        let Kind::Arrow(it) = &p.is.shape(line).unwrap().kind else { panic!("an arrow") };
        geom::label_box(it).unwrap().transform(&p.is.transform(line))
    };
    p.does(json!([
        {"add": "box", "id": "a", "at": [0, 0], "words": "Cart"},
        {"add": "box", "id": "b", "at": [900, 0], "words": "Till"},
        {"add": "box", "at": [450, 58], "words": "Tax"},
        {"add": "arrow", "from": "a", "to": "b", "words": "pays"},
    ]));
    let is = words(&p, lines(&p.is)[0]);
    // Nova knows its own spots by a hair, so it is not to the last digit.
    assert!(!cover(&is, &p.lies("Tax")) && (is.center().y - 50.0).abs() < 0.01, "{is:?}");
    p.does(json!([
        {"add": "box", "id": "a", "at": [0, 1_000], "words": "Van"},
        {"add": "box", "id": "b", "at": [260, 1_000], "words": "Door"},
        {"add": "arrow", "from": "a", "to": "b", "words": "brings what somebody bought"},
    ]));
    assert!(p.heard.contains("The words of the arrow") && p.heard.contains("use fewer"), "{}", p.heard);
}

/// It came in this ask, whatever is done to it, or to its frame, after that.
#[test]
fn an_arrow_that_gets_its_words_later_goes_round_too() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        framed(all, "Shop", 0.0, 0.0, 1_100.0, 300.0);
        for (words, x) in [("Cart", 40.0), ("Tax", 440.0), ("Till", 840.0)] {
            boxed(all, words, x, 60.0, 180.0, 100.0);
        }
    });
    let (was, [cart, till]) = (p.is.snapshot(), ["Cart", "Till"].map(|it| p.id(it).to_string()));
    for later in [json!({"change": "a", "words": "pays"}), json!({"change": "Shop", "words": "Store"})] {
        p.is = Doc::new(was.clone());
        p.does(json!([{"add": "arrow", "id": "a", "from": cart, "to": till}, later]));
        assert_eq!(lines(&p.is).len(), 1);
        arrows_go_round(&p.is);
    }
}

/// The person led it through a box. An agent that moves the frame with both of them does nothing to that.
#[test]
fn an_arrow_goes_along_with_its_frame_as_somebody_led_it() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        framed(all, "Shop", 0.0, 0.0, 1_100.0, 300.0);
        let [a, _, b] = [("Cart", 40.0), ("Tax", 440.0), ("Till", 840.0)]
            .map(|(words, x)| boxed(all, words, x, 60.0, 180.0, 100.0));
        all.add(Make::Arrow { from: End::Shape(a), to: End::Shape(b), label: "pays".into() }, &[]).unwrap();
    });
    let line = lines(&p.is)[0];
    let led = |p: &Paper| {
        let Kind::Arrow(it) = p.is.shape(line).unwrap().kind.clone() else { panic!("an arrow") };
        (it.route, it.waypoints, it.label_at, parts(&p.is, line).len())
    };
    let was = led(&p);
    assert!(goes_through(&p.is, line, &p.lies("Tax")), "or it proves nothing");
    p.does(json!([{"change": "Shop", "at": [0, 2_000]}]));
    assert_eq!((led(&p), p.at("Tax")), (was, (440.0, 2_060.0)));
    assert!(goes_through(&p.is, line, &p.lies("Tax")));
}

/// This one goes as a new one between the same two would go now.
fn goes_as_a_new_one(p: &mut Paper, all: &Doc, line: Id) {
    let led = parts(all, line);
    let [from, to] = frames::ends(all, line).map(|it| it.unwrap().to_string());
    p.is = Doc::new(all.snapshot());
    p.does(json!([{"remove": line.to_string()}, {"add": "arrow", "id": "a", "from": from, "to": to}]));
    let new = lines(&p.is).into_iter().find(|it| all.shape(*it).is_none()).unwrap();
    let new = parts(&p.is, new);
    let same = |(a, b): (&(DVec2, DVec2), &(DVec2, DVec2))| a.0.distance(b.0) < 0.5 && a.1.distance(b.1) < 0.5;
    assert!(led.len() == new.len() && led.iter().zip(&new).all(same), "{led:?} and not {new:?}");
}

/// Its corners were right for where its ends were.
#[test]
fn an_arrow_with_corners_does_not_run_back_through_its_own_box() {
    let mut p = Paper::new();
    p.does(json!([
        {"add": "box", "id": "a", "at": [0, 0], "words": "Cart"},
        {"add": "box", "at": [400, 0], "words": "Tax"},
        {"add": "box", "id": "b", "at": [800, 0], "words": "Till"},
        {"add": "arrow", "from": "a", "to": "b"},
    ]));
    let was = p.is.snapshot();
    assert!(parts(&p.is, lines(&p.is)[0]).len() > 2, "or it proves nothing");
    for (words, x, y) in
        [("Till", 800, 800), ("Till", -600, 0), ("Till", 0, 600), ("Cart", 1_600, 0), ("Cart", 700, -500)]
            .into_iter()
            .chain([("Cart", 0, 60), ("Cart", 0, 40), ("Till", 800, 30), ("Till", 800, -45)])
    {
        p.is = Doc::new(was.clone());
        p.does(json!([{"change": p.id(words).to_string(), "at": [x, y]}]));
        assert_eq!(p.at(words), (x.into(), y.into()));
        arrows_go_round(&p.is);
        let all = Doc::new(p.is.snapshot());
        goes_as_a_new_one(&mut p, &all, lines(&all)[0]);
    }
}

/// They are good for where its boxes are. When an agent moves one of these so that they lead back through it, Nova leads the arrow.
#[test]
fn corners_of_a_person_stay_as_long_as_they_are_good() {
    let mut p = Paper::new();
    let upright = vec![DVec2::new(90.0, 350.0), DVec2::new(490.0, 350.0)];
    for (to, corners, good, bad) in [
        ((400.0, 600.0), upright, [500, 700], [[400, -600], [300, 20], [-600, 0]]),
        ((600.0, 200.0), vec![], [700, 260], [[0, 600], [-600, 100], [20, -500]]),
    ] {
        p.is = Doc::new(Snapshot::default());
        p.by_hand(|all| {
            let (a, b) = (boxed(all, "Cart", 0.0, 0.0, 180.0, 100.0), boxed(all, "Till", to.0, to.1, 180.0, 100.0));
            all.add(Make::Arrow { from: End::Shape(a), to: End::Shape(b), label: String::new() }, &[]).unwrap();
        });
        let (line, cart, till) = (lines(&p.is)[0], p.id("Cart"), p.id("Till").to_string());
        // Its ends are where they belong once a step of the kit touched what they hold on to. That stretches the corners, so
        // they are said again.
        for _ in 0..2 {
            let mut all = p.is.snapshot();
            for is in &mut all.shapes {
                let own = DVec2::new(is.x, is.y);
                let Kind::Arrow(it) = &mut is.kind else { continue };
                (it.route, it.waypoints) = (Route::Elbow, corners.iter().map(|it| *it - own).collect());
            }
            p.is = Doc::new(all);
            p.by_hand(|all| all.translate(&[cart], DVec2::ZERO).unwrap());
        }
        arrows_go_round(&p.is);
        let was = p.is.snapshot();
        p.does(json!([{"change": till, "at": good}]));
        arrows_go_round(&p.is);
        let Kind::Arrow(it) = &p.is.shape(line).unwrap().kind else { panic!("an arrow") };
        assert_eq!((it.route, it.waypoints.len(), settle::is_led(it)), (Route::Elbow, corners.len(), false));
        for at in bad {
            p.is = Doc::new(was.clone());
            p.does(json!([{"change": till, "at": at}]));
            arrows_go_round(&p.is);
        }
    }
}

/// The person let its ends go at the side of the one and in a corner of the other. When Nova leads it, it still leads there.
#[test]
fn an_arrow_leads_to_the_spot_that_the_person_chose() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        let [a, _, b] = [("Cart", 0.0, 0.0), ("Tax", 400.0, 300.0), ("Till", 800.0, 0.0)]
            .map(|(words, x, y)| boxed(all, words, x, y, 180.0, 100.0));
        all.add(Make::Arrow { from: End::Shape(a), to: End::Shape(b), label: String::new() }, &[]).unwrap();
    });
    let (line, mut all) = (lines(&p.is)[0], p.is.snapshot());
    for it in &mut all.shapes {
        let Kind::Arrow(it) = &mut it.kind else { continue };
        it.start.bind.as_mut().unwrap().anchor = DVec2::new(1.0, 0.25);
        it.end.bind.as_mut().unwrap().anchor = DVec2::new(0.1, 0.8);
    }
    p.is = Doc::new(all);
    p.does(json!([{"change": p.id("Till").to_string(), "at": [800, 600]}]));
    arrows_go_round(&p.is);
    let ways = parts(&p.is, line);
    let (from, to) = (ways[0].0, ways[ways.len() - 1].1);
    assert!(ways.len() > 1 && from.distance(DVec2::new(180.0, 25.0)) < 1.0, "{ways:?}");
    assert!((to.y - 680.0).abs() < 1.0 || (to.x - 818.0).abs() < 1.0, "{ways:?}");

    // On an arrow of an agent: to the hair on the middle line of the box, and straight down from where Nova had it.
    let spots_of_theirs: [fn(DVec2) -> DVec2; 2] = [|_| DVec2::new(0.9, 0.5), |was| DVec2::new(was.x, was.y + 0.25)];
    for chosen in spots_of_theirs {
        p.is = Doc::new(Snapshot::default());
        p.does(json!([
            {"add": "box", "id": "a", "at": [0, 0], "size": [240, 100], "words": "Cart"},
            {"add": "box", "id": "b", "at": [400, 0], "size": [240, 260], "words": "Till"},
            {"add": "arrow", "from": "a", "to": "b"},
        ]));
        let (line, mut all) = (lines(&p.is)[0], p.is.snapshot());
        for it in &mut all.shapes {
            let Kind::Arrow(it) = &mut it.kind else { continue };
            let end = it.end.bind.as_mut().unwrap();
            end.anchor = chosen(end.anchor);
        }
        p.is = Doc::new(all);
        let was = spots(&p.is, line);
        p.does(json!([{"change": p.id("Till").to_string(), "size": [240, 200]}]));
        assert_eq!(spots(&p.is, line), was);
    }
}

/// The person drags a whole frame, or both boxes: the arrow is there as it was, and no way is looked for in each picture. So is
/// one that goes askew, with what they put on it.
#[test]
fn an_arrow_goes_along_as_it_is_where_both_its_ends_go() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let its = json!([
        {"add": "box", "id": "a", "at": [0, 0], "words": "Cart"},
        {"add": "box", "at": [400, 0], "words": "Tax"},
        {"add": "box", "id": "b", "at": [800, 0], "words": "Till"},
        {"add": "arrow", "from": "a", "to": "b"},
        {"add": "box", "id": "c", "at": [0, 1_500], "words": "Rent"},
        {"add": "box", "id": "d", "at": [600, 2_100], "words": "Bank"},
        // Nowhere between the two rows is there a way across, so it slants.
        {"add": "box", "at": [500, 1_620], "size": [60, 240], "words": "Wall"},
        {"add": "box", "at": [150, 1_840], "size": [60, 240], "words": "Gate"},
        {"add": "arrow", "from": "c", "to": "d"},
    ]);
    asks(&mut s, thing, its);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let goes = |s: &mut Screen, ids: &[Id], by: DVec2| {
        view(s).edit(&mut s.window.ui, |it, m| it.batch(m).translate(ids, by)).unwrap();
        s.run(20.0);
    };
    let (line, [cart, till]) = (lines(&doc(&s))[0], ["Cart", "Till"].map(|it| says(&doc(&s), it)));
    let was = parts(&doc(&s), line);
    assert!(was.len() > 2, "or it proves nothing");
    (0..4).for_each(|_| goes(&mut s, &[cart, till], DVec2::new(10.0, 150.0)));
    let (is, by) = (parts(&doc(&s), line), DVec2::new(40.0, 600.0));
    let same = |(is, was): (&(DVec2, DVec2), &(DVec2, DVec2))| {
        is.0.distance(was.0 + by) < 0.5 && is.1.distance(was.1 + by) < 0.5
    };
    assert!(is.len() == was.len() && is.iter().zip(&was).all(same), "{was:?} and then {is:?}");
    // Now they lie otherwise to each other, and nothing is between them here.
    goes(&mut s, &[till], DVec2::new(3.0, 0.0));
    assert_eq!(parts(&doc(&s), line).len(), 1);

    let (line, [rent, bank]) = (lines(&doc(&s))[1], ["Rent", "Bank"].map(|it| says(&doc(&s), it)));
    let at = parts(&doc(&s), line).iter().map(|it| it.0.midpoint(it.1)).next().unwrap() - DVec2::splat(30.0);
    let tax = view(&s).edit(&mut s.window.ui, |it, m| boxed(&mut it.batch(m), "Levy", at.x, at.y, 60.0, 60.0));
    s.run(20.0);
    (0..4).for_each(|_| goes(&mut s, &[rent, bank, tax], DVec2::new(10.0, 15.0)));
    let through = |s: &Screen| goes_through(&doc(s), line, &settle::lies(&doc(s), tax));
    assert!(parts(&doc(&s), line).len() == 1 && through(&s));
    goes(&mut s, &[bank], DVec2::new(0.0, 3.0));
    assert!(!through(&s));
}

/// The part that the person takes elsewhere stays where they put it, also when an agent moves one of its boxes. Where they let
/// one of its ends go on another box, it is led there.
#[test]
fn what_the_person_does_to_an_arrow_counts() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let its = json!([
        {"add": "box", "id": "a", "at": [0, 0], "words": "Cart"},
        {"add": "box", "at": [400, 0], "words": "Tax"},
        {"add": "box", "id": "b", "at": [800, 0], "words": "Till"},
        {"add": "box", "at": [1_200, 40], "words": "Bill"},
        {"add": "arrow", "from": "a", "to": "b"},
    ]);
    asks(&mut s, thing, its);
    s.run(1_500.0);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let was = shapes(&s, thing);
    let (line, [till, bill]) = (lines(&doc(&s))[0], ["Till", "Bill"].map(|it| says(&doc(&s), it)));
    let arrow = |s: &Screen| {
        let all = doc(s);
        let Kind::Arrow(it) = all.shape(line).unwrap().kind.clone() else { panic!("an arrow") };
        (settle::is_led(&it), parts(&all, line))
    };
    let pulls = |s: &mut Screen, from: DVec2, to: DVec2| {
        view(s).edit(&mut s.window.ui, |it, _| it.select(&[line]));
        s.run(300.0);
        let (from, to) = (seen(s, from.x, from.y), seen(s, to.x, to.y));
        s.pulls(from, to);
    };
    let (led, ways) = arrow(&s);
    assert!(led && ways.len() == 3, "{ways:?}");
    let ((a, b), up) = (ways[1], DVec2::new(0.0, -120.0));
    pulls(&mut s, (a + b) / 2.0, (a + b) / 2.0 + up);
    let (led, ways) = arrow(&s);
    let high = ways[1].0.y;
    assert!(!led && ways.len() == 3 && (high - a.y - up.y).abs() < 4.0, "{a} {ways:?}");
    asks(&mut s, thing, json!([{"change": till.to_string(), "at": [860, 0]}]));
    let (led, ways) = arrow(&s);
    assert!(!led && ways.len() == 3 && (ways[1].0.y - high).abs() < 0.5, "{high} {ways:?}");
    arrows_go_round(&doc(&s));
    // Each back with its own step, and then it is Nova's again.
    for _ in 0..2 {
        view(&s).run(&mut s.window.ui, Command::Undo);
        s.run(20.0);
    }
    assert_eq!(shapes(&s, thing), was);

    let (all, end) = (doc(&s), arrow(&s).1[2].1);
    pulls(&mut s, end, settle::lies(&all, bill).center());
    let all = doc(&s);
    assert_eq!(frames::ends(&all, line)[1], Some(bill));
    arrows_go_round(&all);
    goes_as_a_new_one(&mut Paper::new(), &all, line);
}

/// The person drags what it leads to, and it goes along as if it was drawn there. It is still the agent's, and back is back.
#[test]
fn an_arrow_finds_its_way_anew_under_the_hand_of_the_person() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let its = json!([
        {"add": "box", "id": "a", "at": [0, 0], "words": "Cart"},
        {"add": "box", "at": [400, 0], "words": "Tax"},
        {"add": "box", "id": "b", "at": [800, 0], "words": "Till"},
        {"add": "arrow", "from": "a", "to": "b", "words": "pays"},
    ]);
    asks(&mut s, thing, its);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let (was, line, mut p) = (shapes(&s, thing), lines(&doc(&s))[0], Paper::new());
    let [cart, till] = ["Cart", "Till"].map(|it| says(&doc(&s), it));
    assert!(parts(&doc(&s), line).len() > 2, "or it proves nothing");
    let there = [(till, 0.0, 40.0), (cart, 0.0, -30.0), (till, -200.0, 500.0), (cart, 900.0, 20.0)];
    // In the end nothing is between them, and then they come back to where something was.
    let ways = there.into_iter().chain([(cart, -900.0, 10.0), (till, 200.0, -540.0)]).collect::<Vec<_>>();
    let mut corners = HashSet::new();
    for &(id, x, y) in &ways {
        for _ in 0..5 {
            let by = DVec2::new(x, y) / 5.0;
            view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).translate(&[id], by)).unwrap();
            s.run(20.0);
        }
        let all = doc(&s);
        arrows_go_round(&all);
        goes_as_a_new_one(&mut p, &all, line);
        assert!(replaced::is_agents(&s.window.nova, thing, all.shape(line).unwrap()));
        corners.insert(parts(&all, line).len());
    }
    assert!(corners.len() > 1, "or its looks prove nothing: {corners:?}");
    let (heard, _) = asks(&mut s, thing, json!([{"remove": line.to_string()}]));
    assert!(!heard.contains("asked first") && lines(&doc(&s)).is_empty(), "{heard}");
    for _ in 0..=5 * ways.len() {
        view(&s).run(&mut s.window.ui, Command::Undo);
        s.run(20.0);
    }
    assert_eq!(shapes(&s, thing), was);
}

/// Pulled elsewhere, made lower, put in line with the other: it is level wherever a new one would be, also in another colour, and
/// back is back. The same for one that was brought back, which is nobody's but the person's.
#[test]
fn an_arrow_stays_level_under_the_hand_of_the_person() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let its = json!([
        {"add": "box", "id": "a", "at": [0, 0], "size": [240, 100], "words": "Cart"},
        {"add": "box", "id": "b", "at": [400, 0], "size": [240, 260], "words": "Till"},
        {"add": "arrow", "from": "a", "to": "b"},
    ]);
    asks(&mut s, thing, its);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let (line, [cart, till]) = (lines(&doc(&s))[0], ["Cart", "Till"].map(|it| says(&doc(&s), it)));
    let is_agents = |s: &Screen| replaced::is_agents(&s.window.nova, thing, &shapes(s, thing)[&line]);
    let hand = |s: &mut Screen, does: &dyn Fn(&mut Batch)| {
        view(s).edit(&mut s.window.ui, |it, m| does(&mut it.batch(m)));
        s.run(20.0);
    };
    let by = |x: f64, y: f64| move |all: &mut Batch| all.translate(&[till], DVec2::new(x, y)).unwrap();
    let goes: [(bool, &dyn Fn(&mut Batch)); 7] = [
        (true, &by(0.0, -60.0)),
        (true, &by(30.0, -90.0)),
        (true, &|all| _ = all.restyle(&[line], StyleEdit::Opacity(0.5)).unwrap()),
        (true, &|all| all.reframe(&[till], DRect { x: 430.0, y: -110.0, w: 240.0, h: 200.0 }).unwrap()),
        // Both go, and each by itself.
        (true, &|all| _ = all.run(&[cart, till], Command::AlignMiddle).unwrap()),
        (false, &by(0.0, 400.0)),
        (true, &by(-400.0, 0.0)),
    ];
    let mut p = Paper::new();
    for brought_back in [false, true] {
        if brought_back {
            let (_, drew) = asks(&mut s, thing, json!([{"remove": line.to_string()}]));
            hand(&mut s, &by(0.0, 40.0));
            presses(&mut s, thing, &drew.unwrap(), "Bring back");
            assert!(is_level(&doc(&s), line) && !is_agents(&s), "{:?}", parts(&doc(&s), line));
        }
        let was = shapes(&s, thing);
        for (n, (level, does)) in goes.iter().enumerate() {
            hand(&mut s, does);
            let all = doc(&s);
            assert_eq!(is_level(&all, line), *level, "{n}: {:?}", parts(&all, line));
            assert_eq!(is_agents(&s), !brought_back && n < 2, "{n}");
            goes_as_a_new_one(&mut p, &all, line);
        }
        for _ in &goes {
            view(&s).run(&mut s.window.ui, Command::Undo);
            s.run(20.0);
        }
        assert_eq!(shapes(&s, thing), was);
    }

    // They pull all of it straight up: now they have chosen where it goes.
    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[]));
    s.run(300.0);
    let (was, (a, b)) = (spots(&doc(&s), line), parts(&doc(&s), line)[0]);
    let at = a.lerp(b, 0.25);
    let (from, to) = (seen(&mut s, at.x, at.y), seen(&mut s, at.x, at.y - 25.0));
    s.pulls(from, to);
    let chosen = spots(&doc(&s), line);
    assert!(chosen[0].y < was[0].y && chosen[1].y < was[1].y, "{was:?} {chosen:?}");
    hand(&mut s, &by(60.0, 30.0));
    assert_eq!(spots(&doc(&s), line), chosen);
}

/// It stays as somebody locked it, and is no reason not to move what it leads to.
#[test]
fn a_locked_arrow_is_led_nowhere() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        let (a, b) = (boxed(all, "Cart", 0.0, 0.0, 180.0, 100.0), boxed(all, "Till", 900.0, 0.0, 180.0, 100.0));
        boxed(all, "Tax", 450.0, 300.0, 180.0, 100.0);
        let arrow = Make::Arrow { from: End::Shape(a), to: End::Shape(b), label: String::new() };
        let arrow = all.add(arrow, &[]).unwrap();
        all.lock(&[arrow], true).unwrap();
    });
    p.does(json!([
        {"change": p.id("Till").to_string(), "at": [900, 600]},
        {"add": "box", "at": [850, 450], "size": [400, 400], "words": "Area"},
    ]));
    assert_eq!((p.at("Till"), p.at("Area")), ((900.0, 600.0), (850.0, 450.0)));
    let line = lines(&p.is)[0];
    assert!(parts(&p.is, line).len() == 1 && goes_through(&p.is, line, &p.lies("Tax")), "{:?}", parts(&p.is, line));
}

/// The person led it so. Nova leads it anew when one of its ends goes elsewhere and something is between them then.
#[test]
fn an_arrow_that_was_there_goes_another_way_only_when_it_has_to() {
    let mut p = Paper::new();
    p.by_hand(|all| {
        let (a, b) = (boxed(all, "Cart", 0.0, 0.0, 180.0, 100.0), boxed(all, "Till", 800.0, 0.0, 180.0, 100.0));
        boxed(all, "Tax", 400.0, 0.0, 180.0, 100.0);
        all.add(Make::Arrow { from: End::Shape(a), to: End::Shape(b), label: String::new() }, &[]).unwrap();
    });
    let line = lines(&p.is)[0];
    let led = |p: &Paper| {
        let Kind::Arrow(it) = p.is.shape(line).unwrap().kind.clone() else { panic!("an arrow") };
        (it.route, it.waypoints, it.bend, it.start.point, it.end.point)
    };
    let was = led(&p);
    p.does(json!([{"change": line.to_string(), "words": "pays"}, {"add": "box", "at": [0, 900], "words": "Door"}]));
    assert_eq!(led(&p), was);
    p.does(json!([{"change": p.id("Till").to_string(), "at": [1_000, 0]}]));
    assert!(!goes_through(&p.is, line, &p.lies("Tax")), "{:?}", led(&p));

    // A curve that goes through nothing is still that curve.
    let mut all = p.is.snapshot();
    all.shapes.retain(|it| it.kind.text() != Some("Tax"));
    for it in &mut all.shapes {
        let Kind::Arrow(it) = &mut it.kind else { continue };
        (it.route, it.bend, it.waypoints) = (Route::Curve, Some(DVec2::new(300.0, -200.0)), vec![]);
    }
    p.is = Doc::new(all);
    p.does(json!([{"change": p.id("Till").to_string(), "at": [1_000, 300]}]));
    let (route, corners, bend, ..) = led(&p);
    assert!(route == Route::Curve && corners.is_empty() && bend.is_some(), "{:?}", led(&p));
}

fn shapes(s: &Screen, thing: ThingId) -> BTreeMap<Id, Shape> {
    view_of(s, thing).editor().doc().snapshot().shapes.into_iter().map(|it| (it.id, it)).collect()
}

/// What an agent asks of a drawing, without a talk around it: what it hears, and what the line in its talk would know.
fn asks(s: &mut Screen, page: ThingId, its: Value) -> (String, Option<Drew>) {
    runs(s, page, &json!({"do": its}))
}

pub(super) fn runs(s: &mut Screen, page: ThingId, program: &Value) -> (String, Option<Drew>) {
    let id = uuid::Uuid::now_v7();
    let want = PageWant::Run { program: program.to_string(), folder: String::new() };
    // As it comes from an engine that says no more than it has to.
    let ask: PageAsk =
        serde_json::from_value(json!({"id": id, "page": page, "by": ThingId::new(), "limit": 1_000, "want": want}))
            .unwrap();
    agent::asked(&mut s.window.nova, ask);
    let heard = |s: &Screen| {
        s.window.nova.asked.iter().find_map(|it| match it {
            Up::Paged { id: of, answer } if *of == id => Some((answer.text.clone(), answer.drew.clone())),
            _ => None,
        })
    };
    s.until("an answer", |s| heard(s).is_some());
    s.run(100.0);
    heard(s).unwrap()
}

/// A press on what the line in the talk offers.
fn presses(s: &mut Screen, page: ThingId, it: &Drew, says: &str) {
    assert_eq!(replaced::offers(&s.window.nova, page, it), Some(says));
    replaced::swaps(&mut s.window.nova, page, it.went.unwrap());
    s.run(300.0);
}

/// The way that Nova found is in the same step as the arrow, and it stays level and upright under the person's hand.
#[test]
fn the_way_of_an_arrow_comes_back_with_its_step_and_stays_square() {
    let (mut s, _) = begun();
    let thing = here(&s);
    asks(
        &mut s,
        thing,
        json!([
            {"add": "box", "id": "a", "at": [0, 0], "words": "Cart"},
            {"add": "box", "at": [400, 0], "words": "Tax"},
            {"add": "box", "id": "b", "at": [800, 0], "words": "Till"},
            {"add": "arrow", "from": "a", "to": "b", "words": "pays"},
        ]),
    );
    let was = shapes(&s, thing);
    view(&s).run(&mut s.window.ui, Command::Undo);
    s.run(100.0);
    assert!(shapes(&s, thing).is_empty(), "one step");
    view(&s).run(&mut s.window.ui, Command::Redo);
    s.run(100.0);
    // Its agent would hear that somebody undid it, if any of it were different.
    assert_eq!(shapes(&s, thing), was);
    let till = says(view(&s).editor().doc(), "Till");
    view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).translate(&[till], DVec2::new(60.0, 40.0))).unwrap();
    let view = view(&s);
    let editor = view.editor();
    let ways = parts(editor.doc(), lines(editor.doc())[0]);
    assert!(ways.len() > 2 && ways.iter().all(is_square), "{ways:?}");
}

/// Colours, notes, words and arrows: whatever an agent drew it may clear, also in the next window, and also when agents drew on
/// many other drawings since.
#[test]
fn what_agents_drew_goes_without_a_question() {
    let (mut s, work) = begun();
    let thing = here(&s);
    let its = json!([
        {"add": "frame", "at": [0, 0], "words": "Shop"},
        {"add": "box", "in": "Shop", "id": "a", "words": "Cart", "color": "blue", "fill": "solid"},
        {"add": "note", "in": "Shop", "words": "Later"},
        {"add": "text", "in": "Shop", "words": "By hand"},
        {"add": "box", "in": "Shop", "id": "b", "words": "Till", "color": "yellow", "fill": "thin"},
        {"add": "arrow", "from": "a", "to": "b", "words": "pays"},
    ]);
    asks(&mut s, thing, its);
    let cart = says(view(&s).editor().doc(), "Cart").to_string();
    asks(&mut s, thing, json!([{"change": cart, "words": "Basket", "letters": 24, "size": [260, 140]}]));
    let all = view(&s).editor().doc().snapshot();
    let wrote: Vec<_> = all.shapes.iter().map(|it| (it.id, None, Some(it.clone()))).collect();
    (0..70).for_each(|_| replaced::drew(&mut s.window.nova, ThingId::new(), &wrote, &all));
    holds(&mut s, &work.join("Drawing.canvas.stx"), 8);
    let mut s = s.again();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    ready(&mut s);
    let its = json!([{"replace": "Shop"}, {"add": "box", "in": "Shop", "words": "New"}]);
    let (heard, drew) = asks(&mut s, thing, its);
    assert!(!heard.contains("asked first") && heard.contains("\"New\""), "{heard}");
    assert!(s.window.nova.see::<Proposals>().all.is_empty());
    assert_eq!((shapes(&s, thing).len(), drew.unwrap().went.is_some()), (4, true));
}

/// Neither with a change first, nor by moving it onto a frame of its own, nor with a frame around it, nor through an arrow.
#[test]
fn nobody_gets_around_the_question() {
    let (mut s, _) = begun();
    let thing = here(&s);
    draws(&mut s, "Box", (300.0, 200.0), (480.0, 300.0));
    let mine = view(&s).editor().doc().children(None)[0];
    let id = mine.to_string();
    let asked = |s: &mut Screen, what: Id, its: Value| {
        let (heard, _) = asks(s, thing, its.clone());
        assert!(heard.contains("asked first"), "{its}: {heard}");
        assert!(shapes(s, thing).contains_key(&what), "{its}");
        sketch::leaves(&mut s.window.nova, thing);
        s.run(100.0);
    };
    asked(&mut s, mine, json!([{"change": id, "words": "Mine", "color": "red"}, {"remove": id}]));
    asks(&mut s, thing, json!([{"change": id, "words": "Mine", "color": "red"}]));
    asked(&mut s, mine, json!([{"remove": id}]));
    asks(&mut s, thing, json!([{"add": "frame", "at": [2_000, 0], "words": "Shop"}, {"change": id, "in": "Shop"}]));
    assert!(frames::on(view(&s).editor().doc(), frames::all(view(&s).editor().doc())[0].id).contains(&mine));
    asked(&mut s, mine, json!([{"replace": "Shop"}]));
    asked(&mut s, mine, json!([{"remove": "Shop"}]));
    asked(
        &mut s,
        mine,
        json!([{"change": id, "at": [6_000, 0]}, {"add": "frame", "around": [id], "words": "All"}, {"replace": "All"}]),
    );

    // What it drew itself goes with an arrow of the person's, and is the person's once they moved it.
    asks(
        &mut s,
        thing,
        json!([{"add": "box", "at": [0, 3_000], "words": "Till"}, {"add": "box", "at": [0, 4_000], "words": "Tax"}]),
    );
    let [till, tax] = ["Till", "Tax"].map(|it| says(view(&s).editor().doc(), it));
    let arrow = Make::Arrow { from: End::Shape(mine), to: End::Shape(till), label: String::new() };
    let arrow = view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).add(arrow, &[])).unwrap();
    view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).translate(&[tax], DVec2::new(30.0, 0.0))).unwrap();
    s.run(100.0);
    asked(&mut s, arrow, json!([{"remove": till.to_string()}]));
    asked(&mut s, tax, json!([{"remove": tax.to_string()}]));

    // What came in the same ask is nobody's yet, and an arrow that went with its box is no mistake.
    let before = shapes(&s, thing);
    let (heard, _) = asks(&mut s, thing, json!([{"add": "box", "id": "it", "at": [0, 9_000]}, {"remove": "it"}]));
    assert!(!heard.contains("asked first") && !heard.contains("Nothing was drawn"), "{heard}");
    assert_eq!(shapes(&s, thing), before);
    asks(
        &mut s,
        thing,
        json!([
            {"add": "box", "id": "a", "at": [0, 9_000], "words": "Van"},
            {"add": "box", "id": "b", "at": [500, 9_000], "words": "Door"},
            {"add": "arrow", "from": "a", "to": "b"},
        ]),
    );
    let (van, line) = {
        let view = view(&s);
        let it = view.editor();
        let van = says(it.doc(), "Van");
        (van.to_string(), it.doc().bound_to(van)[0].to_string())
    };
    let (heard, _) = asks(&mut s, thing, json!([{"remove": van}, {"remove": [line]}]));
    assert!(heard.contains("What led there went with it") && !heard.contains("Nothing was drawn"), "{heard}");

    // An arrow that the person bent is theirs, and goes with neither of its boxes.
    asks(
        &mut s,
        thing,
        json!([
            {"add": "box", "id": "a", "at": [0, 12_000], "words": "Key"},
            {"add": "box", "id": "b", "at": [500, 12_000], "words": "Lock"},
            {"add": "arrow", "from": "a", "to": "b"},
        ]),
    );
    let (key, mut arrow) = {
        let view = view(&s);
        let it = view.editor();
        let key = says(it.doc(), "Key");
        (key.to_string(), it.doc().shape(it.doc().bound_to(key)[0]).unwrap().clone())
    };
    let Kind::Arrow(it) = &mut arrow.kind else { panic!("an arrow") };
    (it.route, it.bend) = (Route::Curve, Some(DVec2::new(160.0, -120.0)));
    let line = arrow.id;
    view(&s).receive(&mut s.window.ui, &Change { ops: vec![Op::Put(arrow)] });
    s.run(100.0);
    asked(&mut s, line, json!([{"remove": key}]));
}

/// Two boxes and a frame go in one ask, with what led to them, and one press brings all of it back exactly as it was. The next
/// press takes it away again. In between the new frame may have gone somewhere else, with more on it, or be gone.
#[test]
fn all_that_one_ask_cleared_comes_back_with_one_press() {
    let (mut s, _) = begun();
    let thing = here(&s);
    asks(
        &mut s,
        thing,
        json!([
            {"add": "frame", "at": [0, 0], "size": [600, 300], "words": "Shop"},
            {"add": "box", "in": "Shop", "id": "a", "at": [40, 60], "words": "Cart", "color": "blue", "fill": "thin"},
            {"add": "box", "id": "b", "at": [800, 60], "words": "Door"},
            // Not below the door: the arrow from there comes down when the frame goes down.
            {"add": "box", "id": "c", "at": [1_000, 400], "words": "Till"},
            {"add": "arrow", "from": "a", "to": "b", "words": "opens"},
            {"add": "arrow", "from": "c", "to": "Shop"},
            {"add": "arrow", "from": "b", "to": "Shop"},
        ]),
    );
    let id = |s: &Screen, words: &str| says(view_of(s, thing).editor().doc(), words);
    let (was, cart, till) = (shapes(&s, thing), id(&s, "Cart"), id(&s, "Till"));
    let its = json!([
        {"remove": till.to_string()},
        {"replace": "Shop", "words": "The shop"},
        {"add": "box", "in": "Shop", "words": "Basket"},
        {"add": "box", "at": [1_200, 60], "words": "Sign"},
    ]);
    let (heard, drew) = asks(&mut s, thing, its);
    let (drew, new) = (drew.unwrap(), shapes(&s, thing));
    assert!(!new.contains_key(&cart) && !new.contains_key(&till) && !heard.contains("asked first"), "{heard}");
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    assert_eq!(lines(&doc(&s)).len(), 1, "what led to the frame stays");
    // Whose it is: what the person brought back is theirs, and an arrow that only followed is still the agent's.
    let is_agents = |s: &Screen, id: Id| replaced::is_agents(&s.window.nova, thing, &shapes(s, thing)[&id]);
    let follows = lines(&doc(&s))[0];
    assert!(is_agents(&s, follows) && is_agents(&s, id(&s, "Basket")));
    presses(&mut s, thing, &drew, "Bring back");
    assert_eq!(shapes(&s, thing), was);
    assert_ne!(was[&follows], new[&follows], "or it proves nothing");
    assert_eq!((is_agents(&s, follows), is_agents(&s, cart)), (true, false));
    presses(&mut s, thing, &drew, "Take the new one");
    assert_eq!(shapes(&s, thing), new);
    assert_eq!((is_agents(&s, follows), is_agents(&s, id(&s, "Basket"))), (true, false));

    // The person moves the new one and draws on it.
    let frame = frames::all(&doc(&s))[0];
    let mut ids = frames::on(&doc(&s), frame.id);
    ids.push(frame.id);
    view(&s).edit(&mut s.window.ui, |it, m| {
        let mut all = it.batch(m);
        ids.push(boxed(&mut all, "Mine", frame.lies.x + 40.0, frame.lies.bottom() - 30.0, 40.0, 20.0));
        ids.push(boxed(&mut all, "Slip", frame.lies.x + 5.0, frame.lies.y + 60.0, 30.0, 20.0));
        all.translate(&ids, DVec2::new(0.0, 1_000.0)).unwrap();
        // One that lies over the line of that frame, and over what is on it, and is not on it itself.
        boxed(&mut all, "Desk", frame.lies.x - 170.0, frame.lies.y + 1_040.0, 190.0, 80.0);
        // And what came beside the frame lies over what was there.
        ids.push(says(all.editor().doc(), "Sign"));
        all.translate(&ids[ids.len() - 1..], DVec2::new(-250.0, 70.0)).unwrap();
    });
    s.run(300.0);
    let moved = shapes(&s, thing);
    presses(&mut s, thing, &drew, "Bring back");
    let now = shapes(&s, thing);
    assert_eq!((now[&cart].x, now[&cart].y), (was[&cart].x, was[&cart].y + 1_000.0), "where its frame is now");
    assert_eq!(now[&till], was[&till], "that one was on no frame");
    assert_eq!(now.len(), was.len() + 1, "what somebody drew on the new one went with it, and what is beside it stays");
    arrows_go_round(&doc(&s));
    presses(&mut s, thing, &drew, "Take the new one");
    assert_eq!(shapes(&s, thing), moved);

    // Nothing of the new one is there any more.
    view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).delete(&ids)).unwrap();
    s.run(300.0);
    presses(&mut s, thing, &drew, "Bring back");
    let now = shapes(&s, thing);
    assert!([cart, till].iter().all(|it| now.contains_key(it)) && frames::all(&doc(&s)).len() == 1);
    assert_eq!(replaced::offers(&s.window.nova, thing, &drew), None, "there is nothing to take");
    // It is the person's now.
    let (heard, _) = asks(&mut s, thing, json!([{"replace": "Shop"}]));
    assert!(heard.contains("asked first"), "{heard}");
}

/// Somebody drew there since: it comes back beside that, with its arrow round what is between now. One that the person took
/// comes back in the same way, and of one that they left nothing went.
#[test]
fn what_comes_back_covers_nothing_either() {
    let (mut s, _) = begun();
    let thing = here(&s);
    asks(
        &mut s,
        thing,
        json!([
            {"add": "box", "id": "a", "at": [0, 0], "words": "Cart"},
            {"add": "box", "id": "b", "at": [900, 0], "words": "Door"},
            {"add": "arrow", "from": "a", "to": "b"},
        ]),
    );
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let (door, line) = (says(&doc(&s), "Door"), lines(&doc(&s))[0]);
    let (_, drew) = asks(&mut s, thing, json!([{"remove": door.to_string()}]));
    asks(
        &mut s,
        thing,
        json!([{"add": "box", "at": [900, 0], "words": "Van"}, {"add": "box", "at": [300, 0], "words": "Tax"}]),
    );
    let van = solid(&doc(&s));
    presses(&mut s, thing, &drew.unwrap(), "Bring back");
    let all = doc(&s);
    none_covers(&all);
    arrows_go_round(&all);
    assert!(all.bound_to(door) == [line] && van.iter().all(|it| solid(&all).contains(it)));

    // Now they are the person's, and so is an arrow that they lead through a box, with one that leads back on the same way and a
    // line over the words of both, and a small box with a larger one around it that came later.
    let [cart, van, tax] = ["Cart", "Van", "Tax"].map(|it| says(&all, it));
    let arrow =
        |from: Id, to: Id, words: &str| Make::Arrow { from: End::Shape(from), to: End::Shape(to), label: words.into() };
    let (through, nut, shell) = view(&s).edit(&mut s.window.ui, |it, m| {
        let mut it = it.batch(m);
        let through = it.add(arrow(cart, van, "past"), &[]).unwrap();
        it.add(arrow(van, cart, "back"), &[]).unwrap();
        let (a, b) = parts(it.editor().doc(), through)[0];
        let (middle, by) = ((a + b) / 2.0, DVec2::new(3.0, 60.0));
        it.add(Make::Line { from: middle - by, to: middle + by }, &[]).unwrap();
        let nut = boxed(&mut it, "Nut", 2_020.0, 1_010.0, 60.0, 40.0);
        (through, nut, boxed(&mut it, "Shell", 2_000.0, 1_000.0, 400.0, 300.0))
    });
    s.run(100.0);
    assert!(goes_through(&doc(&s), through, &settle::lies(&all, tax)), "or it proves nothing");
    let was = shapes(&s, thing);
    let gone = [door, van, nut, shell].map(|it| it.to_string());
    let its = json!([{"remove": gone}, {"add": "box", "at": [0, 2_000], "words": "New"}]);
    let (_, left) = asks(&mut s, thing, its.clone());
    sketch::leaves(&mut s.window.nova, thing);
    s.run(100.0);
    assert_eq!(replaced::offers(&s.window.nova, thing, &left.unwrap()), None);
    let (_, taken) = asks(&mut s, thing, its);
    let taken = taken.unwrap();
    assert_eq!((replaced::offers(&s.window.nova, thing, &taken), shapes(&s, thing) == was), (None, true));
    sketch::takes(&mut s.window.nova, thing);
    s.until("it is taken", |s| !shapes(s, thing).contains_key(&door));
    s.run(100.0);
    presses(&mut s, thing, &taken, "Bring back");
    assert_eq!(shapes(&s, thing), was);
}

/// It lies beside a frame that came there since, and beside what was moved there while it went. A frame that went with all that
/// was on it stands there again. Whoever undid it finds nothing to bring back.
#[test]
fn what_comes_back_is_on_nothing_that_came_since() {
    let (mut s, _) = begun();
    let thing = here(&s);
    asks(
        &mut s,
        thing,
        json!([
            {"add": "box", "at": [0, 0], "words": "Cart"},
            {"add": "box", "at": [900, 0], "words": "Door"},
            {"add": "box", "at": [0, 900], "words": "Till"},
        ]),
    );
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let [cart, door, till] = ["Cart", "Door", "Till"].map(|it| says(&doc(&s), it));
    let (_, drew) = asks(&mut s, thing, json!([{"remove": door.to_string()}]));
    let drew = drew.unwrap();
    for (command, says) in [(Command::Undo, None), (Command::Redo, Some("Bring back"))] {
        view(&s).run(&mut s.window.ui, command);
        s.run(100.0);
        assert_eq!(replaced::offers(&s.window.nova, thing, &drew), says);
    }
    let its = json!([
        {"add": "frame", "at": [800, -200], "size": [700, 500], "words": "Delivery"},
        {"add": "frame", "at": [860, -100], "size": [400, 300], "words": "Garage"},
        {"add": "box", "in": "Garage", "words": "Van"},
    ]);
    asks(&mut s, thing, its);
    presses(&mut s, thing, &drew, "Bring back");
    let all = doc(&s);
    none_covers(&all);
    let delivery = frames::all(&all).into_iter().find(|it| frames::called(&all, it) == "Delivery").unwrap();
    let on = frames::on(&all, delivery.id);
    assert!(!on.contains(&door) && on.len() == 2, "{on:?}");

    let (_, drew) =
        asks(&mut s, thing, json!([{"change": till.to_string(), "at": [0, 0]}, {"remove": cart.to_string()}]));
    presses(&mut s, thing, &drew.unwrap(), "Bring back");
    assert_eq!(settle::lies(&doc(&s), till).origin(), DVec2::ZERO);
    none_covers(&doc(&s));

    // The person laid one over another, and then moved that to where the third had been.
    let its = [("Desk", 0), ("Bill", 300), ("Slip", 600)];
    let its: Vec<_> = its.iter().map(|it| json!({"add": "box", "at": [it.1, 3_000], "words": it.0})).collect();
    asks(&mut s, thing, its.into());
    let [desk, bill, slip] = ["Desk", "Bill", "Slip"].map(|it| says(&doc(&s), it));
    let moves = |s: &mut Screen, id: Id, by: f64| {
        view(s).edit(&mut s.window.ui, |it, m| it.batch(m).translate(&[id], DVec2::new(by, 0.0))).unwrap();
        s.run(100.0);
    };
    moves(&mut s, bill, -250.0);
    // As it lay on that it may lie again.
    let before = shapes(&s, thing);
    let (_, drew) = asks(&mut s, thing, json!([{"remove": bill.to_string()}]));
    sketch::takes(&mut s.window.nova, thing);
    s.until("it is taken", |s| !shapes(s, thing).contains_key(&bill));
    s.run(100.0);
    presses(&mut s, thing, &drew.unwrap(), "Bring back");
    assert_eq!(shapes(&s, thing), before);
    let was = settle::lies(&doc(&s), bill);
    let (_, drew) = asks(&mut s, thing, json!([{"remove": [bill.to_string(), slip.to_string()]}]));
    sketch::takes(&mut s.window.nova, thing);
    s.until("it is taken", |s| !shapes(s, thing).contains_key(&bill));
    s.run(100.0);
    moves(&mut s, desk, 610.0);
    presses(&mut s, thing, &drew.unwrap(), "Bring back");
    assert_eq!(settle::lies(&doc(&s), bill), was);
    none_covers(&doc(&s));

    let was = shapes(&s, thing);
    let (heard, drew) = asks(&mut s, thing, json!([{"remove": "Delivery"}]));
    assert!(frames::all(&doc(&s)).is_empty(), "{heard}");
    presses(&mut s, thing, &drew.unwrap(), "Bring back");
    assert_eq!(shapes(&s, thing), was);
}

/// Since they went the boxes were moved, and something stands where they were: the arrow leads to where its boxes are now, also
/// round what it went round before, and neither it nor a line goes through anything.
#[test]
fn an_arrow_that_comes_back_leads_to_where_its_boxes_are_now() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let its = json!([
        {"add": "box", "id": "a", "at": [0, 0], "words": "Cart"},
        {"add": "box", "at": [400, 0], "words": "Tax"},
        {"add": "box", "id": "b", "at": [900, 0], "words": "Door"},
        {"add": "arrow", "from": "a", "to": "b", "words": "opens"},
        {"add": "line", "from": [0, 3_000], "to": [900, 3_000]},
    ]);
    asks(&mut s, thing, its);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let [cart, door] = ["Cart", "Door"].map(|it| says(&doc(&s), it));
    let both: Vec<_> = lines(&doc(&s)).iter().map(ToString::to_string).collect();
    assert_eq!(both.len(), 2);

    // Straight on from where it is now it would go through the one that it goes round.
    let (_, drew) = asks(&mut s, thing, json!([{"remove": door.to_string()}]));
    view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).translate(&[cart], DVec2::new(0.0, 60.0))).unwrap();
    s.run(100.0);
    presses(&mut s, thing, &drew.unwrap(), "Bring back");
    assert_eq!(lines(&doc(&s)).len(), 2);
    arrows_go_round(&doc(&s));

    let (heard, drew) = asks(&mut s, thing, json!([{"remove": both}]));
    assert!(heard.contains("asked first"), "it was brought back: {heard}");
    sketch::takes(&mut s.window.nova, thing);
    s.until("it is taken", |s| lines(&doc(s)).is_empty());
    s.run(100.0);
    let its = json!([
        {"change": cart.to_string(), "at": [0, 1_000]},
        {"change": door.to_string(), "at": [900, 1_000]},
        {"add": "box", "at": [400, 1_000], "words": "Bill"},
        {"add": "box", "at": [400, 2_950], "words": "Van"},
    ]);
    asks(&mut s, thing, its);
    presses(&mut s, thing, &drew.unwrap(), "Bring back");
    let all = doc(&s);
    assert_eq!((lines(&all).len(), all.bound_to(cart).len()), (2, 1));
    arrows_go_round(&all);
}

/// The person moved that frame since, and a frame around it with it.
#[test]
fn what_comes_back_is_on_its_frame_wherever_that_is() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let its = json!([
        {"add": "frame", "at": [0, 0], "size": [1_200, 700], "words": "All"},
        {"add": "frame", "at": [100, 100], "size": [800, 400], "words": "Shop"},
        {"add": "box", "in": "Shop", "id": "a", "at": [40, 60], "words": "Cart"},
        {"add": "box", "in": "Shop", "id": "b", "at": [500, 60], "words": "Till"},
        {"add": "arrow", "from": "a", "to": "b", "words": "pays"},
    ]);
    asks(&mut s, thing, its);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let cart = says(&doc(&s), "Cart");
    // The person laid it close to the line of its frame.
    view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).translate(&[cart], DVec2::new(0.0, 235.0))).unwrap();
    s.run(100.0);
    for what in [cart.to_string(), "Shop".to_owned()] {
        let was = shapes(&s, thing);
        let (_, drew) = asks(&mut s, thing, json!([{"remove": what}]));
        if !s.window.nova.see::<Proposals>().all.is_empty() {
            sketch::takes(&mut s.window.nova, thing);
            s.until("it is taken", |s| !shapes(s, thing).contains_key(&cart));
        }
        s.run(100.0);
        let left: Vec<_> = doc(&s).children(None).to_vec();
        assert!(!left.contains(&cart), "{what}");
        let by = DVec2::new(3_000.0, 500.0);
        view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).translate(&left, by)).unwrap();
        s.run(100.0);
        presses(&mut s, thing, &drew.unwrap(), "Bring back");
        let now = shapes(&s, thing);
        assert_eq!(now.keys().collect::<Vec<_>>(), was.keys().collect::<Vec<_>>(), "{what}");
        let (is, before) = (doc(&s), Doc::new(Snapshot { shapes: was.into_values().collect(), ..Snapshot::default() }));
        for id in before.children(None) {
            let (is, before) = (settle::lies(&is, *id), settle::lies(&before, *id));
            let same = [is.origin() - by - before.origin(), is.max() - by - before.max()];
            assert!(same.iter().all(|it| it.length() < 0.5), "{what}: {is:?} was {before:?}");
        }
        arrows_go_round(&is);
    }
}

/// Its pixels are no part of the shape. They come back too, also when nothing on the drawing knows of them any more.
#[test]
fn a_picture_that_was_cleared_comes_back_with_its_pixels() {
    let (mut s, work) = begun();
    let thing = here(&s);
    let picture = view(&s).edit(&mut s.window.ui, |it, m| {
        boxed(&mut it.batch(&mut *m), "Cart", 0.0, 900.0, 180.0, 100.0);
        let picture = Make::Image { bytes: red_png(), at: DVec2::ZERO, width: Some(400.0) };
        it.batch(m).add(picture, &[]).unwrap()
    });
    s.run(100.0);
    let was = shapes(&s, thing);
    let (_, drew) = asks(&mut s, thing, json!([{"remove": picture.to_string()}]));
    sketch::takes(&mut s.window.nova, thing);
    s.until("it is taken", |s| !shapes(s, thing).contains_key(&picture));
    s.run(100.0);
    // The person takes back that it went, and that it ever came.
    (0..2).for_each(|_| _ = view(&s).run(&mut s.window.ui, Command::Undo));
    let Kind::Image(it) = &was[&picture].kind else { panic!("a picture") };
    let has = |s: &Screen| view_of(s, thing).editor().doc().asset(it.asset).is_some();
    assert!(!shapes(&s, thing).contains_key(&picture) && !has(&s), "or it proves nothing");
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    let mut s = s.again();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    ready(&mut s);
    presses(&mut s, thing, &drew.unwrap(), "Bring back");
    assert_eq!((shapes(&s, thing), has(&s)), (was.clone(), true));
}

/// No pane has it, so all of this happens in its file.
#[test]
fn a_drawing_that_nobody_opened_is_cleared_and_brought_back_in_its_file() {
    let (mut s, work) = begun();
    let (it, _, file) = one_that_just_came(&s, &work);
    let page = it.id;
    s.window.nova.hear(crate::nova::HERE, vec![Down::Rows { rev: 0, rows: vec![Row::Thing(it)], anew: false }]);
    let is = || Doc::new(super::tests::lies(&file).unwrap());
    asks(
        &mut s,
        page,
        json!([
            {"add": "frame", "at": [0, 0], "words": "Shop"},
            {"add": "box", "in": "Shop", "words": "Cart"},
            {"add": "box", "at": [100, 100], "words": "Till"},
        ]),
    );
    none_covers(&is());
    let was = is().snapshot().shapes;
    let its = json!([{"replace": "Shop"}, {"add": "box", "in": "Shop", "words": "Basket"}]);
    let (heard, drew) = asks(&mut s, page, its);
    assert!(!heard.contains("asked first") && by_name(&s.window.ui, page).is_none(), "{heard}");
    assert_eq!(is().snapshot().shapes.iter().filter_map(|it| it.kind.text()).filter(|it| *it == "Cart").count(), 0);
    presses(&mut s, page, &drew.unwrap(), "Bring back");
    s.until("its file has it", |_| is().snapshot().shapes == was);
}

/// Whatever an agent writes, what was there is not covered, and neither is what it drew itself in the same breath.
#[test]
fn what_an_agent_adds_covers_nothing() {
    let (mut s, work) = begun();
    draws(&mut s, "Box", (300.0, 200.0), (480.0, 300.0));
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(300.0);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let mine = solid(&doc(&s))[0];
    let (x, y) = (mine.1.x, mine.1.y);
    let heard = drawn_by_agent(
        &mut s,
        thing,
        json!([
            {"add": "box", "at": [x + 20.0, y + 20.0], "words": "Cart"},
            {"add": "box", "at": [x + 30.0, y + 60.0], "words": "Till"},
            {"add": "note", "words": "Later"},
            {"add": "text", "words": "By hand"},
        ]),
    );
    assert_eq!(solid(&doc(&s)).len(), 5, "{heard}");
    none_covers(&doc(&s));
    assert_eq!(solid(&doc(&s))[0], mine, "what the person drew stays where it is");
    assert!(heard.contains("\"Cart\"") && heard.contains("would lie over"), "{heard}");

    // A frame over all of it goes beside, with what came on it.
    let heard = drawn_by_agent(
        &mut s,
        thing,
        json!([
            {"add": "frame", "at": [x - 100.0, y - 100.0], "size": [900, 700], "words": "Delivery"},
            {"add": "box", "in": "Delivery", "words": "Van"},
            {"add": "box", "at": [x, y], "words": "Driver"},
        ]),
    );
    let all = doc(&s);
    none_covers(&all);
    assert!(heard.contains("\"Delivery\""), "{heard}");
    let is = frames::all(&all)[0];
    let on: Vec<_> = frames::on(&all, is.id).into_iter().filter_map(|it| all.shape(it)?.kind.text()).collect();
    assert!(on.contains(&"Van") && !on.contains(&"Cart"), "{on:?}");

    // A box that gets larger with its words, and one that is put onto another.
    let words = "Every parcel is weighed once more before it leaves the house. ".repeat(6);
    drawn_by_agent(&mut s, thing, json!([{"change": "Delivery", "at": [x, y]}]));
    none_covers(&doc(&s));
    drawn_by_agent(&mut s, thing, json!([{"add": "box", "in": "Delivery", "words": words}]));
    none_covers(&doc(&s));
}

/// What a step says is done, or its agent hears why not. What is about a thing stands under its name, so without one it would be
/// gone. How large the name of a frame is Nova knows itself.
#[test]
fn what_a_step_says_is_done_or_refused() {
    let mut p = Paper::new();
    p.does(json!([
        {"add": "frame", "at": [0, 0], "words": "Shop"},
        {"add": "box", "at": [1_000, 0], "words": "Till", "about": "Takes the card"},
    ]));
    let (till, was) = (p.id("Till\nTakes the card"), p.is.snapshot());
    let id = till.to_string();
    for (steps, why) in [
        (json!([{"add": "box", "about": "Takes the card"}]), "Step 1: about needs words"),
        (json!([{"add": "box", "id": "a"}, {"change": "a", "about": "Takes the card"}]), "Step 2: about needs words"),
        (json!([{"change": id, "words": " "}]), "Step 1: about needs words"),
        (json!([{"change": "Shop", "letters": 28}]), "Step 1: A frame has only"),
    ] {
        let heard = p.tries(steps, &[]).unwrap_err();
        assert!(heard.contains(why), "{heard}");
    }
    assert_eq!(p.is.snapshot(), was);
    p.does(json!([{"change": id, "words": "", "about": ""}]));
    assert_eq!(p.is.shape(till).unwrap().kind.text(), Some(""), "both go when both are named");
}

/// What an agent drew itself another subject may take the place of, and one press brings it back, also in the next window.
/// What the person drew or changed is asked about first.
#[test]
fn a_frame_takes_the_place_of_another_and_the_old_one_comes_back() {
    let (mut s, work) = begun();
    let file = work.join("Drawing.canvas.stx");
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(300.0);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let words = |s: &Screen| {
        let all = doc(s);
        let its = all.snapshot().shapes.into_iter().filter_map(|it| it.kind.text().map(str::to_owned));
        its.filter(|it| !it.is_empty()).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>()
    };
    let shop = |says: &[&str]| {
        let boxes = says.iter().map(|it| json!({"add": "box", "in": "Shop", "words": it}));
        boxes.collect::<Vec<_>>()
    };
    let first = [vec![json!({"add": "frame", "at": [0, 0], "words": "Shop"})], shop(&["Cart", "Till"])];
    drawn_by_agent(&mut s, thing, first.concat().into());
    // The file has it when the agent hears so. The pane may read it from there a moment later.
    s.until("it is drawn", |s| words(s) == ["Cart", "Shop", "Till"]);
    let corner = |s: &Screen| frames::all(&doc(s)).first().map(|it| (it.lies.x, it.lies.y));
    let was = corner(&s);
    let again = |says: &[&str]| [vec![json!({"replace": "Shop"})], shop(says)].concat();
    drawn_by_agent(&mut s, thing, again(&["Basket"]).into());
    s.until("the new one", |s| words(s) == ["Basket", "Shop"]);
    assert_eq!(corner(&s), was);
    assert!(s.window.nova.see::<Proposals>().all.is_empty(), "it was the agent's own");
    holds(&mut s, &file, 4);

    let brings = |s: &Screen| {
        let its = s.all(".work-head .act").into_iter();
        its.filter(|it| s.window.ui.text_content(*it) == "Bring back").collect::<Vec<_>>()
    };
    let mut s = s.again();
    s.until("the button", |s| !brings(s).is_empty());
    let it = brings(&s)[0];
    s.press_with(it, PointerButton::Primary);
    s.until("the old one", |s| by_name(&s.window.ui, thing).is_some() && words(s) == ["Cart", "Shop", "Till"]);
    assert_eq!(corner(&s), was);

    // Now it is not only the agent's any more.
    let pay = says(&doc(&s), "Cart");
    let view = view_of(&s, thing);
    view.edit(&mut s.window.ui, |it, m| it.batch(m).retext(pay, "My cart")).unwrap();
    s.run(600.0);
    let heard = drawn_by_agent(&mut s, thing, again(&["Till 2"]).into());
    assert!(heard.contains("asked first"), "{heard}");
    assert_eq!(words(&s), ["My cart", "Shop", "Till"]);
    s.press(&format!("#take-{thing}"));
    s.until("it is taken", |s| words(s) == ["Shop", "Till 2"]);
}

/// Taking away has the same rule: nobody gets around the question with it, and what only agents drew comes back with a press.
#[test]
fn an_agent_takes_away_only_what_agents_drew() {
    let (mut s, work) = begun();
    draws(&mut s, "Box", (300.0, 200.0), (480.0, 300.0));
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(300.0);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let mine = solid(&doc(&s))[0].0;
    let heard = drawn_by_agent(&mut s, thing, json!([{"remove": [mine.to_string()]}]));
    assert!(heard.contains("asked first") && doc(&s).shape(mine).is_some(), "{heard}");
    assert_eq!(s.says(".also-says"), "to remove a box");
    s.press(&format!("#leave-{thing}"));
    s.run(300.0);

    drawn_by_agent(
        &mut s,
        thing,
        json!([
            {"add": "box", "id": "a", "at": [0, 2000], "words": "Cart"},
            {"add": "box", "id": "b", "at": [500, 2000], "words": "Till"},
            {"add": "arrow", "from": "a", "to": "b"},
        ]),
    );
    let till = says(&doc(&s), "Till");
    let was = doc(&s).bounds(till);
    let holds_on = |s: &Screen| doc(s).bound_to(till).len();
    assert_eq!(holds_on(&s), 1);
    drawn_by_agent(&mut s, thing, json!([{"remove": [till.to_string()]}]));
    assert!(doc(&s).shape(till).is_none());
    let its =
        |s: &Screen| s.all(".work-head .act").into_iter().find(|it| s.window.ui.text_content(*it) == "Bring back");
    s.until("the button", |s| its(s).is_some());
    let it = its(&s).unwrap();
    s.press_with(it, PointerButton::Primary);
    s.until("it is there", |s| doc(s).shape(till).is_some());
    assert_eq!((doc(&s).bounds(till), holds_on(&s)), (was, 1), "where it was, and its arrow holds on again");
    s.run(300.0);
    assert!(its(&s).is_none(), "once");
}

/// A frame around what is there is what somebody asked for, and takes nothing away from where it is.
#[test]
fn an_agent_puts_a_frame_around_what_is_there() {
    let (mut s, work) = begun();
    draws(&mut s, "Box", (300.0, 200.0), (480.0, 300.0));
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(300.0);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let mine = solid(&doc(&s))[0];
    let id = mine.0.to_string();
    drawn_by_agent(&mut s, thing, json!([{"add": "frame", "around": [id], "words": "Shop"}]));
    let all = doc(&s);
    assert_eq!(all.bounds(mine.0), mine.1);
    assert_eq!(frames::on(&all, frames::all(&all)[0].id), [mine.0]);
}

/// Also when a box is between both ends, and one step back takes all of it away.
#[test]
fn an_arrow_of_an_agent_goes_round_what_lies_between() {
    let (mut s, work) = begun();
    draws(&mut s, "Box", (300.0, 200.0), (480.0, 300.0));
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(300.0);
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let heard = drawn_by_agent(
        &mut s,
        thing,
        json!([
            {"add": "box", "id": "a", "at": [0, 2000], "words": "Cart"},
            {"add": "box", "at": [400, 2000], "words": "Tax"},
            {"add": "box", "id": "c", "at": [800, 2000], "words": "Till"},
            {"add": "arrow", "from": "a", "to": "c"},
        ]),
    );
    let all = doc(&s);
    let tax = all.bounds(says(&all, "Tax"));
    let arrow = all.snapshot().shapes.into_iter().find(|it| matches!(it.kind, Kind::Arrow(_))).unwrap();
    let Kind::Arrow(is) = &arrow.kind else { unreachable!() };
    let own = DVec2::new(arrow.x, arrow.y);
    let points: Vec<_> = [vec![is.start.point], is.waypoints.clone(), vec![is.end.point]].concat();
    assert!(points.len() > 2 && is.start.bind.is_some() && is.end.bind.is_some(), "{points:?} {heard}");
    for it in points.windows(2) {
        assert!(!crosses(it[0] + own, it[1] + own, &tax), "{points:?} through {tax:?}");
    }
    assert!((tax.x - 400.0).abs() < 20.0, "its own arrow is not in the way of what it draws: {tax:?}");
    let (x, y) = at(&mut s, 30.0, 500.0);
    s.press_at(x, y, PointerButton::Primary);
    s.key(Key::Char('z'), MAIN);
    assert_eq!(doc(&s).snapshot().shapes.len(), 1, "one step");
}

/// `NOVA_PICTURES=<folder>`: what an agent draws goes beside what is there, its arrows go round, and one subject takes the
/// place of another.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_covers_nothing() {
    let (mut s, work) = begun();
    draws(&mut s, "Box", (300.0, 200.0), (480.0, 300.0));
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(300.0);
    let looks = |s: &mut Screen, name: &str| {
        view_of(s, thing).edit(&mut s.window.ui, |it, _| {
            it.select(&[]);
            it.run(Command::ZoomToFit)
        });
        s.run(3_000.0);
        for frame in ["night", "ultra"] {
            s.window.nova.act(|d| _ = d.set("frame", frame));
            s.run(600.0);
            s.still(&format!("{name}-{frame}"));
        }
    };
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let mine = solid(&doc(&s))[0].1;
    drawn_by_agent(
        &mut s,
        thing,
        json!([
            {"add": "frame", "at": [mine.x - 60.0, mine.y - 60.0], "size": [1000, 520], "words": "How the shop works"},
            {"add": "box", "in": "How the shop works", "id": "a", "at": [40, 60], "words": "Basket"},
            {"add": "box", "in": "How the shop works", "id": "b", "at": [400, 60], "words": "Tax"},
            {"add": "box", "in": "How the shop works", "id": "c", "at": [760, 60], "words": "Payment", "color": "blue"},
            {"add": "box", "in": "How the shop works", "id": "d", "at": [420, 80], "words": "Discount"},
            {"add": "arrow", "from": "a", "to": "c", "words": "pays"},
            {"add": "arrow", "from": "a", "to": "b"},
            {"add": "arrow", "from": "d", "to": "c"},
        ]),
    );
    looks(&mut s, "1-beside-what-is-there");
    let steps = json!([
        {"replace": "How the shop works", "words": "The shop, new"},
        {"add": "box", "in": "The shop, new", "id": "a", "words": "Basket"},
        {"add": "box", "in": "The shop, new", "id": "b", "words": "One press to pay"},
        {"add": "arrow", "from": "a", "to": "b"},
    ]);
    drawn_by_agent(&mut s, thing, steps);
    looks(&mut s, "2-in-its-place");
    let id = solid(&doc(&s)).iter().find(|it| it.1.w == mine.w && it.1.x == mine.x).unwrap().0;
    drawn_by_agent(&mut s, thing, json!([{"remove": [id.to_string()]}]));
    looks(&mut s, "3-the-person-is-asked");
}

/// `NOVA_PICTURES=<folder>`: arrows round the same row beside each other, lines without a head, and all of it in sight in a wide
/// and in a narrow window.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_arrows_beside_each_other() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let names = ["Page", "Shop", "Till", "Bank", "Mail", "Store"];
    let mut its = vec![json!({"add": "frame", "at": [0, 0], "size": [2_000, 560], "words": "How an order goes"})];
    its.extend(names.iter().enumerate().map(
        |(n, it)| json!({"add": "box", "id": it, "in": "How an order goes", "at": [80 + n * 320, 220], "words": it}),
    ));
    let arrows = [("Page", "Bank"), ("Shop", "Mail"), ("Till", "Store"), ("Store", "Shop"), ("Page", "Shop")];
    its.extend(arrows.map(|(from, to)| json!({"add": "arrow", "from": from, "to": to})));
    let rows = ["Orders", "Lines", "Goods", "People", "Places", "Bills"];
    its.push(json!({"add": "frame", "at": [0, 760], "size": [2_000, 700], "words": "What it keeps"}));
    its.extend(rows.iter().enumerate().map(|(n, it)| {
        let at = [160 + n % 3 * 700, 80 + n / 3 * 360];
        json!({"add": "box", "id": it, "in": "What it keeps", "at": at, "words": it})
    }));
    let same = [("Orders", "Lines"), ("Lines", "Goods"), ("Orders", "People"), ("Lines", "Bills"), ("Goods", "Places")];
    its.extend(same.map(|(from, to)| json!({"add": "line", "from": from, "to": to})));
    asks(&mut s, thing, its.into());
    for wide in [1440.0, 860.0] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.window.nova.act(|d| _ = d.set("frame", "night"));
        s.run(600.0);
        let it = view_of(&s, thing);
        it.edit(&mut s.window.ui, |it, _| it.select(&[]));
        super::sight::shows_all(&mut s.window.ui, &it);
        s.run(2_000.0);
        s.still(&format!("beside-{wide}"));
    }
}

/// What Nova itself advises, to put boxes on another frame, can make that one too full. Where a full frame moves with all that
/// is on it, or something moves on it, nothing came.
#[test]
fn boxes_that_come_to_a_full_frame_are_too_much_to_read() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let frame = |name: &str, x: f64| {
        let boxes =
            (0..8).map(|n| json!({"add": "box", "in": name, "size": [240, 100], "words": format!("{name} {n}")}));
        let first = json!({"add": "frame", "at": [x, 0], "size": [1_000, 1_200], "words": name});
        [first].into_iter().chain(boxes).collect::<Vec<_>>()
    };
    let heard = asks(&mut s, thing, [frame("Shop", 0.0), frame("Bank", 1_150.0)].concat().into()).0;
    assert!(!heard.contains("Too much"), "{heard}");
    let doc = |s: &Screen| Doc::new(view_of(s, thing).editor().doc().snapshot());
    let ids: Vec<_> = (0..5).map(|n| says(&doc(&s), &format!("Bank {n}")).to_string()).collect();
    let heard = asks(&mut s, thing, json!([{"change": ids, "in": "Shop"}])).0;
    assert!(heard.contains("\"Shop\" has 13 boxes") && !heard.contains("\"Bank\" has"), "{heard}");
    let heard = asks(&mut s, thing, json!([{"change": "Shop", "at": [0, 3_000]}])).0;
    assert!(!heard.contains("Too much"), "all of it moved: {heard}");
    let heard = asks(&mut s, thing, json!([{"change": ids[4], "in": "Shop", "at": [40, 900]}])).0;
    assert!(!heard.contains("Too much"), "it was there: {heard}");
    // From both frames to where none is.
    let out = (0..8).map(|n| format!("Shop {n}")).chain((0..5).map(|n| format!("Bank {n}"))).enumerate();
    let all = doc(&s);
    let out: Vec<_> = out
        .map(|(n, it)| json!({"change": says(&all, &it).to_string(), "at": [5_000 + n % 4 * 300, n / 4 * 200]}))
        .collect();
    let heard = asks(&mut s, thing, out.into()).0;
    assert!(heard.contains("13 boxes are on no frame"), "{heard}");
}
