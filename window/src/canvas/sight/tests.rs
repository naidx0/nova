//! What one sees of a drawing from afar and close up, and the way to one part of it.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use nova_desk::View;
use nova_model::{Down, FilePiece, Get, Got, No, NoCode, Up};
use serde_json::{Value, json};
use stencil_canvas::editor::{Command, End, Make, StyleEdit};
use stencil_canvas::export;
use stencil_canvas::model::{Align, Form};
use stencil_canvas::text::LINE_HEIGHT;
use stencil_ui::{InputEvent, Key, Modifiers, Pointer, PointerButton, ScrollPhase};

use super::super::placed_tests::{drawn_by_agent, red_png, runs};
use super::super::tests::{MAIN, at, begun, chooses, count, draws, far_drawing, here, holds, view, view_of};
use super::super::{Visits, agent, by_name, out, sees};
use super::bakery::{self, BAKERY};
use super::*;
use crate::tests::Screen;

const NONE: Modifiers = Modifiers { shift: false, alt: false, primary: false, secondary: false, alt_right: false };
const ALL: (Key, Modifiers) = (Key::Char('1'), Modifiers { shift: true, ..NONE });

fn its(s: &Screen) -> Rc<RefCell<Sight>> {
    of(&s.window.ui, &view(s)).unwrap()
}

/// What an agent does on the drawing in front, and its hand has gone.
fn does(s: &mut Screen, steps: Vec<Value>) {
    let thing = here(s);
    let steps: Vec<_> = steps.into_iter().map(|it| it.as_object().unwrap().clone()).collect();
    let done = agent::draws(&mut s.window.ui, &s.window.nova, thing, &steps);
    done.unwrap_or_else(|why| panic!("{why}"));
    s.window.nova.see::<Visits>().0.borrow_mut().clear();
    s.run(500.0);
}

/// So many pictures, 120 of them in a second.
fn moments(s: &mut Screen, many: usize) {
    for _ in 0..many {
        s.pictures.invalidate();
        s.moment();
    }
}

/// All of it is in sight, and nothing is on its way.
fn all_of_it(s: &mut Screen) {
    view(s).edit(&mut s.window.ui, |it, _| it.select(&[]));
    s.key(ALL.0, ALL.1);
    moments(s, 60);
}

fn camera(s: &Screen) -> Camera {
    view(s).editor().camera()
}

fn puts(s: &mut Screen, camera: Camera) {
    view(s).edit(&mut s.window.ui, |it, _| it.set_camera(camera));
    s.pictures.invalidate();
    s.moment();
}

fn size(s: &Screen) -> DVec2 {
    view(s).editor().view()
}

fn frame(s: &Screen, name: &str) -> Frame {
    let it = view(s);
    let it = it.editor();
    frames::all(it.doc()).into_iter().find(|is| frames::called(it.doc(), is) == name).unwrap()
}

/// Where the name of this frame is seen, in the window.
fn on_name(s: &mut Screen, name: &str) -> (f32, f32) {
    let id = frame(s, name).id;
    let place = its(s).borrow().names.iter().find(|it| it.0.id == id).unwrap_or_else(|| panic!("no {name}")).1;
    let middle = place.center();
    at(s, middle.x as f32, middle.y as f32)
}

fn chosen(s: &Screen) -> Option<String> {
    let it = view(s);
    let it = it.editor();
    frames::chosen(&it).map(|is| frames::called(it.doc(), &is))
}

/// What a box shows from afar: its words, how high they are and whether they are bold.
fn from_afar(s: &Screen, id: Id) -> Option<(String, f64, bool)> {
    let sight = its(s);
    let sight = sight.borrow();
    let label = names::label(&sight.far.doc.shape(id)?.kind)?;
    Some((label.text.clone(), f64::from(label.style.size), label.style.bold))
}

fn boxes(s: &Screen) -> Vec<(Id, String, DRect)> {
    let it = view(s);
    let it = it.editor();
    let all = it.doc();
    let its = all.paint_order().iter().filter_map(|id| {
        let words = &names::label(&all.shape(*id)?.kind)?.text;
        (!words.is_empty()).then(|| (*id, words.clone(), all.bounds(*id)))
    });
    its.collect()
}

/// So large what is chosen of it is seen, in parts of the pane.
fn filled(s: &Screen, lies: &DRect) -> DVec2 {
    DVec2::new(lies.w, lies.h) * camera(s).zoom / size(s)
}

/// "It can be read from afar": with all of it in sight one reads what is where, and close up what there is to say about it.
#[test]
fn from_afar_one_sees_names_and_close_up_all_of_it() {
    let (mut s, _) = begun();
    does(&mut s, bakery::now());
    all_of_it(&mut s);
    let zoom = camera(&s).zoom;
    assert!(zoom * 18.0 < READS, "or it proves nothing: {zoom}");
    {
        let sight = its(&s);
        let sight = sight.borrow();
        assert_eq!((sight.is, sight.light), (Some(true), 1.0));
        assert_eq!(sight.names.len(), 6, "each part has its name over it");
    }
    let seen = filled(&s, &view(&s).editor().doc().content().unwrap());
    assert!(seen.max_element() > 0.7, "the pane is as good as empty: {seen}");
    let all = boxes(&s);
    assert_eq!(all.len(), 41);
    let mut sizes = vec![];
    for (id, words, lies) in &all {
        let name = words.split('\n').next().unwrap();
        let (says, high, bold) = from_afar(&s, *id).unwrap();
        assert_eq!((says.as_str(), bold), (name, true));
        assert!(high >= 1.2 * 18.0 * 1.4, "{name} is hardly larger than close up: {high}");
        // The kit itself says that it has room, in as many lines as it has words at most.
        let shape = { its(&s).borrow().far.doc.shape(*id).unwrap().clone() };
        let room = geom::text_box(&shape).unwrap();
        let label = names::label(&shape.kind).unwrap();
        let laid = layout(&mut s.window.ui.fonts, &label.text, &label.style, Look::Clean, Some(room.w));
        let longest =
            name.split(' ').map(|word| layout(&mut s.window.ui.fonts, word, &label.style, Look::Clean, None).width);
        let longest = longest.fold(0.0, f64::max);
        assert!(laid.height <= room.h && longest <= room.w, "{name}: {} of {room:?}, and {lies:?}", laid.height);
        sizes.push(high);
    }
    for (n, (_, part)) in BAKERY.iter().flat_map(|it| it.1).enumerate() {
        let from = BAKERY.iter().flat_map(|it| it.1).take(n).map(|it| it.1.len()).sum::<usize>();
        let its = &sizes[from..from + part.len()];
        assert!(its.iter().all(|it| *it == its[0]), "all names on one frame are equally large: {its:?}");
    }
    sizes.sort_by(f64::total_cmp);
    let largest = sizes[sizes.len() - 1];
    assert!(largest <= 1.4 * sizes[0], "boxes that are alike look alike: {sizes:?}");
    {
        let (sight, high) = (its(&s), largest * zoom * f64::from(LINE_HEIGHT));
        let sight = sight.borrow();
        let least = sight.names.iter().map(|it| it.1.h).fold(f64::MAX, f64::min);
        assert!(least > high, "a part is called before what is in it: {least} and {high}");
        assert!(
            least >= 18.0 * f64::from(LINE_HEIGHT) - 0.1,
            "each has room for larger letters than close up: {least}"
        );
    }

    // Close up both are there, and nothing of what is about it is cut off.
    let (id, words, lies) = all.iter().find(|it| it.1.starts_with("Ovens")).unwrap();
    let to = Camera { origin: lies.center() - size(&s) / 2.0, zoom: 1.0 };
    puts(&mut s, to);
    moments(&mut s, 40);
    let sight = its(&s);
    let sight = sight.borrow();
    assert_eq!((sight.is, sight.light), (Some(false), 0.0));
    let near = &sight.near.doc;
    let [name, about] = names::texts(*id).map(|it| {
        let Kind::Text(it) = &near.shape(it).unwrap().kind else { panic!() };
        (it.text.clone(), it.style.size, it.style.bold)
    });
    let (is, rest) = words.split_once('\n').unwrap();
    assert_eq!((name, about), ((is.into(), 22.0, true), (rest.into(), 18.0, false)));
    let [name, about] = names::texts(*id).map(|it| near.bounds(it));
    assert!(name.bottom() < about.y && lies.contains_rect(&name) && lies.contains_rect(&about), "{name:?} {about:?}");
}

/// "So that it can be read whole beside a talk": there a frame fills the pane, and one reads all that is said in it. Nova would
/// say so if it were not so.
#[test]
fn one_frame_is_read_whole_beside_a_talk() {
    let (mut s, _) = begun();
    does(&mut s, bakery::now());
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(1_000.0);
    let it = view_of(&s, thing);
    let room = it.editor().view();
    assert!(room.x < 600.0, "or it proves nothing: {room}");
    sight_all(&mut s, &it);
    let sight = of(&s.window.ui, &it).unwrap();
    assert_eq!(sight.borrow().is, Some(true));
    let (parts, mut low) = ({ frames::in_order(it.editor().doc()) }, 0);
    for frame in &parts {
        frames::goes(&mut s.window.ui, &it, frame.id);
        moments(&mut s, 30);
        let zoom = it.editor().camera().zoom;
        assert!(sees(&frame.lies, &it.editor().camera(), room) && 18.0 * zoom >= READS, "{zoom}");
        assert_eq!((sight.borrow().is, sight.borrow().light), (Some(false), 0.0), "{zoom}");
        // In a low box as in a high one, so that names in a row stand in one line.
        let seen = sight.borrow();
        let near = &seen.near;
        for id in frames::on(it.editor().doc(), frame.id).into_iter().filter(|it| near.laid.contains_key(it)) {
            let [is, name] = [id, names::texts(id)[0]].map(|it| settle::lies(&near.doc, it));
            assert!((name.origin() - is.origin()).distance(DVec2::splat(12.0)) < 0.01, "{name:?} in {is:?}");
            low += usize::from(is.h < 140.0);
        }
    }
    assert!(low > 3, "or it proves nothing: {low}");
    let all = Doc::new(it.editor().doc().snapshot());
    let own = all.paint_order().iter().copied().collect();
    assert_eq!(reads::says(Some(room), &all, &reads::New::all(&own), &own), "");
}

/// One whose words are a little too small, from afar and from close up: it is the same place, so one sees the same.
#[test]
fn a_frame_looks_the_same_whichever_way_one_came() {
    let (mut s, _) = begun();
    let wide = frames::space(size(&s)).x * 18.0 / 8.7;
    let steps = vec![
        json!({"add": "frame", "at": [0, 0], "size": [wide.round(), 400], "words": "Order"}),
        json!({"add": "box", "in": "Order", "words": "Till", "about": "Takes the card"}),
        json!({"add": "box", "at": [9_000, 0], "words": "Garden"}),
    ];
    does(&mut s, steps);
    let is = frame(&s, "Order");
    let to = frames::fills(&is.lies, size(&s));
    assert!((GOES..READS).contains(&(18.0 * to.zoom)), "or it proves nothing: {to:?}");
    let (all, close) = ({ view(&s).editor().doc().content().unwrap() }, Camera { origin: DVec2::ZERO, zoom: 1.0 });
    for (from, was) in [(in_sight(&all, size(&s)), true), (close, false)] {
        puts(&mut s, from);
        moments(&mut s, 40);
        assert_eq!(its(&s).borrow().is, Some(was));
        let view = view(&s);
        frames::goes(&mut s.window.ui, &view, is.id);
        moments(&mut s, 40);
        assert_eq!((camera(&s), its(&s).borrow().is), (to, Some(true)), "from {from:?}");
    }
}

/// One that is there keeps its letters and its places. From afar it is seen by its names too, though nobody wrote any.
#[test]
fn an_old_drawing_stays_as_it_is_and_is_seen_by_names_from_afar() {
    let (mut s, work) = begun();
    let old = old_one(&mut s, &work);
    assert_eq!(old.shapes.len(), 86);
    all_of_it(&mut s);
    assert_eq!(view(&s).editor().doc().snapshot(), old, "nothing of it is different");
    assert_eq!(old.meta.look, Look::Sketch);
    let names: Vec<_> = BAKERY.iter().flat_map(|it| it.1).flat_map(|it| it.1).map(|it| it.0.to_owned()).collect();
    let seen: Vec<_> = boxes(&s).iter().map(|it| from_afar(&s, it.0).unwrap().0).collect();
    assert_eq!(seen, names);
    let close = Camera { origin: DVec2::ZERO, zoom: 1.0 };
    puts(&mut s, close);
    moments(&mut s, 40);
    let sight = its(&s);
    let sight = sight.borrow();
    for id in &sight.seen.ids {
        assert_eq!(sight.near.doc.shape(*id), view(&s).editor().doc().shape(*id), "close up the kit has it as it is");
    }
}

/// What has other things on it says its name above them, also from afar.
#[test]
fn a_box_around_others_keeps_its_name_above_them() {
    let (mut s, _) = begun();
    let steps = vec![
        json!({"add": "box", "at": [0, 0], "size": [900, 500], "words": "Kitchen", "about": "All that is hot"}),
        json!({"add": "box", "at": [60, 200], "size": [300, 240], "words": "Oven"}),
        json!({"add": "box", "at": [500, 200], "size": [300, 240], "words": "Stove"}),
        json!({"add": "box", "at": [4000, 0], "words": "Garden"}),
    ];
    does(&mut s, steps);
    all_of_it(&mut s);
    let all = boxes(&s);
    let of = |name: &str| all.iter().find(|it| it.1.starts_with(name)).unwrap();
    let (kitchen, oven) = (of("Kitchen"), of("Oven"));
    let (says, high, _) = from_afar(&s, kitchen.0).unwrap();
    assert_eq!(says, "Kitchen");
    let shape = { its(&s).borrow().far.doc.shape(kitchen.0).unwrap().clone() };
    let top = geom::text_box(&shape).unwrap().y;
    assert!(high > 22.0 && kitchen.2.y + top + high * 1.25 <= oven.2.y, "{high} from {top}: {kitchen:?} {oven:?}");
}

/// One size for a frame, and the one with the least room says which. Who has no room for one that can be read is smaller alone,
/// and so is a box around others, whose name stands over these. That stays so where not all of the frame is in sight.
#[test]
fn all_names_on_a_frame_are_equally_large_from_afar() {
    let (mut s, _) = begun();
    let on = |frame: &str, at: [i32; 2], size: [i32; 2], words: &str| json!({"add": "box", "in": frame, "at": at, "size": size, "words": words});
    let steps = vec![
        json!({"add": "frame", "at": [0, 0], "size": [2800, 700], "words": "Shop"}),
        on("Shop", [40, 60], [240, 160], "Till"),
        on("Shop", [380, 60], [240, 160], "Card"),
        on("Shop", [2500, 60], [240, 160], "Something is wrong"),
        json!({"add": "frame", "at": [0, 900], "size": [1040, 700], "words": "House"}),
        on("House", [40, 60], [240, 160], "Oven"),
        on("House", [380, 60], [240, 160], "Incomprehensibilities"),
        on("House", [40, 360], [600, 260], "Kitchen"),
        on("House", [80, 430], [200, 160], "Stove"),
        json!({"add": "box", "at": [1400, 900], "size": [240, 160], "words": "Garden"}),
    ];
    does(&mut s, steps);
    all_of_it(&mut s);
    let all = boxes(&s);
    let high = |s: &Screen, name: &str| from_afar(s, all.iter().find(|it| it.1 == name).unwrap().0).unwrap().1;
    let least = high(&s, "Something is wrong");
    assert!(least >= 33.0 && high(&s, "Garden") > least, "{least}");
    assert_eq!([high(&s, "Till"), high(&s, "Card")], [least; 2]);
    let read = high(&s, "Oven");
    assert_eq!((read, high(&s, "Stove")), (33.0, 33.0), "as large as can be read");
    assert!(high(&s, "Incomprehensibilities") < read && high(&s, "Kitchen") <= read);

    // Another name counts at once, also where only a part of its frame is in sight.
    let at = all.iter().find(|it| it.1 == "Something is wrong").unwrap();
    let zoom = 0.45;
    let origin = DVec2::new(700.0 - size(&s).x / zoom, 0.0);
    puts(&mut s, Camera { origin, zoom });
    view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).retext(at.0, "Bill").unwrap());
    moments(&mut s, 5);
    assert!(!its(&s).borrow().seen.ids.contains(&at.0), "or it proves nothing");
    let large = high(&s, "Till");
    assert!(large > least, "{large} and {least}");
    all_of_it(&mut s);
    assert_eq!([high(&s, "Till"), high(&s, "Card"), from_afar(&s, at.0).unwrap().1], [large; 3]);

    // One that somebody pulled half off its frame, and of that frame nothing is in sight.
    let steps = vec![
        json!({"add": "frame", "at": [5000, 0], "size": [600, 400], "words": "Attic"}),
        on("Attic", [40, 60], [240, 160], "Something is wrong"),
        on("Attic", [330, 60], [240, 160], "Roof"),
    ];
    does(&mut s, steps);
    let roof = boxes(&s).into_iter().find(|it| it.1 == "Roof").unwrap().0;
    view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).translate(&[roof], DVec2::new(140.0, 0.0)).unwrap());
    all_of_it(&mut s);
    assert_eq!(from_afar(&s, roof).unwrap().1, least);
    let origin = DVec2::new(5_650.0 + size(&s).x / zoom / 4.0, 0.0);
    puts(&mut s, Camera { origin, zoom });
    moments(&mut s, 5);
    let edge = frame(&s, "Attic").edge;
    let is_seen = |id: Id| its(&s).borrow().seen.ids.contains(&id);
    assert!(is_seen(roof) && !is_seen(edge), "or it proves nothing");
    assert_eq!(from_afar(&s, roof).unwrap().1, least);
}

/// Many hands on it, one after the other: what is painted is always what a painter would make of it who sees it for the first
/// time, from afar and close up.
#[test]
fn what_is_painted_is_always_the_drawing_as_it_is() {
    let (mut s, _) = begun();
    does(&mut s, bakery::now());
    let mut luck = 7_u64;
    let mut next = |below: usize| {
        luck = luck.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (luck >> 33) as usize % below
    };
    let mut looked = [0, 0];
    for n in 0..240 {
        // Most of what changes is in sight, as under a hand.
        let (all, seen): (Vec<Id>, Vec<Id>) = {
            let (it, sees) = (view(&s), camera(&s).visible(size(&s)));
            let it = it.editor();
            let all = it.doc().children(None);
            (all.to_vec(), all.iter().copied().filter(|id| sees.intersects(&it.doc().bounds(*id))).collect())
        };
        let from = if n % 4 > 0 && !seen.is_empty() { &seen } else { &all };
        let (one, other) = (from[next(from.len())], all[next(all.len())]);
        let (by, what) = (DVec2::new(next(300) as f64 - 150.0, next(300) as f64 - 150.0), next(9));
        view(&s).edit(&mut s.window.ui, |it, m| {
            let is_box = |it: &Editor, id| it.doc().shape(id).is_some_and(|it| names::label(&it.kind).is_some());
            let can = is_box(it, one);
            let lies = it.doc().bounds(one);
            let mut step = it.batch(m);
            match what {
                0 | 1 => _ = step.translate(&[one], by),
                2 if can => _ = step.retext(one, &format!("Name {n}\nWhat there is to say about number {n}")),
                3 if can => _ = step.retext(one, "Only words"),
                4 if can => _ = step.restyle(&[one], StyleEdit::Bold(n % 2 == 0)),
                5 => _ = step.delete(&[one]),
                6 => {
                    let rect = DRect::new(lies.x + 20.0, lies.y + 40.0, 90.0, 50.0);
                    _ = step.add(Make::Geo { form: Form::Ellipse, rect, label: format!("New {n}") }, &[]);
                }
                7 if one != other => {
                    let (from, to) = (End::Shape(one), End::Shape(other));
                    _ = step.add(Make::Arrow { from, to, label: "goes".into() }, &[]);
                }
                _ => _ = step.reframe(&[one], DRect::new(lies.x, lies.y, 200.0 + by.x, 200.0 + by.y)),
            }
        });
        if n % 9 == 0 {
            view(&s).run(&mut s.window.ui, Command::Undo);
        }
        // From afar, near its edge and close up, for a while at one place and then at another.
        let (all, room, place) = (view(&s).editor().doc().content().unwrap(), size(&s), n / 10);
        let zoom = [0.12, 1.0, 0.3, 1.0, 0.5, 1.0][place % 6];
        let middle = DVec2::new(all.x + all.w * 0.3 + (n % 10) as f64 * 9.0, all.y + all.h * (place % 8) as f64 / 8.0);
        puts(&mut s, Camera { origin: middle - room / zoom / 2.0, zoom });
        moments(&mut s, next(4));
        let (sight, it) = (its(&s), view(&s));
        let (sight, it) = (sight.borrow(), it.editor());
        for (n, side) in [&sight.near, &sight.far].into_iter().enumerate() {
            if side.round != sight.seen.round {
                continue;
            }
            looked[n] += 1;
            let new = whole(it.doc(), side.far, &mut Letters(&mut s.window.ui.fonts));
            for id in sight.seen.ids.iter().flat_map(|id| [vec![*id], names::texts(*id).to_vec()].concat()) {
                assert_eq!(side.doc.shape(id), new.shape(id), "far {}, after {what}", side.far);
            }
            let mut there = vec![];
            side.doc.query(sight.seen.area, &mut there);
            let lost = there.iter().find(|id| new.shape(**id).is_none());
            assert_eq!(lost, None, "far {}: it is not there any more, after {what}", side.far);
        }
    }
    assert!(looked.iter().all(|it| *it > 50), "{looked:?}");
}

/// Picture by picture through the place where one goes over into the other: the light only rises or only falls, never at once,
/// what it falls on is there before, and a hand that is not quite still turns nothing round.
#[test]
fn nothing_jumps_and_nothing_flickers_while_one_zooms() {
    let (mut s, _) = begun();
    does(&mut s, bakery::now());
    all_of_it(&mut s);
    let middle = frame(&s, "Bake").lies.center();
    let zooms = |s: &mut Screen, zoom: f64| {
        let camera = Camera { origin: middle - size(s) / zoom / 2.0, zoom };
        view(s).edit(&mut s.window.ui, |it, _| it.set_camera(camera));
        s.pictures.invalidate();
        s.moment();
        let sight = its(s);
        let sight = sight.borrow();
        let (near, far) = (sight.near.round == sight.seen.round, sight.far.round == sight.seen.round);
        assert!(sight.light == 1.0 || near, "one sees through to nothing at {zoom}");
        assert!(sight.light == 0.0 || far, "a picture is missing at {zoom}");
        (sight.is, sight.light)
    };
    let least = camera(&s).zoom;
    for falls in [true, false] {
        let (mut lights, mut zoom) = (vec![], if falls { least } else { 1.0 });
        while (least..=1.0).contains(&zoom) {
            lights.push(zooms(&mut s, zoom).1);
            zoom *= if falls { 1.02 } else { 1.0 / 1.02 };
        }
        (0..30).for_each(|_| lights.push(zooms(&mut s, zoom.clamp(least, 1.0)).1));
        let steps: Vec<_> = lights.windows(2).map(|it| if falls { it[0] - it[1] } else { it[1] - it[0] }).collect();
        assert!(steps.iter().all(|it| (0.0..0.45).contains(it)), "{lights:?}");
        let on_its_way = lights.iter().filter(|it| **it > 0.0 && **it < 1.0).count();
        assert!((8..=20).contains(&on_its_way), "{on_its_way} pictures between both: {lights:?}");
        assert_eq!([lights[0], *lights.last().unwrap()], if falls { [1.0, 0.0] } else { [0.0, 1.0] });
    }
    // Between both it stays whatever it was.
    let edge = (READS + GOES) / 2.0 / 18.0;
    for (from, is) in [(least, true), (1.0, false)] {
        (0..30).for_each(|_| _ = zooms(&mut s, from));
        for n in 0..60 {
            assert_eq!(
                zooms(&mut s, edge * (1.0 + 0.01 * f64::from(n % 5 - 2))).0,
                Some(is),
                "picture {n} from {from}"
            );
        }
    }
}

/// In a large window much is in sight at once, and the kit reads one photo for each picture. So the other way to see it is made
/// a part at a time, one goes over once all of it is there, and nobody has to ask for that. Then all is quiet.
#[test]
fn one_goes_over_once_all_of_it_is_there() {
    const PHOTOS: usize = 6;
    for falls in [true, false] {
        let (mut s, _) = begun();
        s.window.ui.set_viewport(2560.0, 1440.0, 1.0);
        s.run(100.0);
        let all = super::super::measures::field(&mut s, 1_000);
        let (it, middle) = (view(&s), Doc::new(all.clone()).content().unwrap().center());
        it.reset(&mut s.window.ui, all);
        it.edit(&mut s.window.ui, |it, m| {
            let mut step = it.batch(m);
            for n in 0..PHOTOS {
                // Each is another file.
                let bytes = [red_png(), vec![n as u8]].concat();
                let at = middle + DVec2::new(n as f64 * 200.0 - 600.0, 0.0);
                step.add(Make::Image { bytes, at, width: Some(120.0) }, &[]).unwrap();
            }
        });
        let letters = {
            puts(&mut s, Camera { origin: middle, zoom: 1.0 });
            its(&s).borrow().seen.letters
        };
        let goes = |s: &mut Screen, high: f64| {
            let zoom = high / letters;
            let origin = middle - size(s) / zoom / 2.0;
            view(s).edit(&mut s.window.ui, |it, _| it.set_camera(Camera { origin, zoom }));
            s.pictures.invalidate();
        };
        let (from, to) = if falls { (READS * 1.05, GOES * 0.95) } else { (GOES * 0.95, READS * 1.05) };
        // As a drawing that was opened there: of the other way there is nothing yet.
        *its(&s).borrow_mut() = Sight::new(view(&s));
        goes(&mut s, from);
        moments(&mut s, 60);
        let new = |s: &Screen| {
            let sight = its(s);
            let sight = sight.borrow();
            let other = if falls { &sight.far } else { &sight.near };
            (other.has.len(), other.late, sight.light, sight.is)
        };
        assert_eq!((new(&s).0, new(&s).3), (0, Some(!falls)), "or it proves nothing");
        goes(&mut s, to);
        let (mut had, mut waited, mut many) = (0, 0, 0);
        while s.moment().drawn {
            let (has, late, light, is) = new(&s);
            assert!(has - had <= AT_ONCE, "{} new ones in one picture", has - had);
            assert!(late == 0 || is == Some(!falls), "{late} photos are missing, and one sees it at {light}");
            waited += usize::from(is == Some(!falls));
            (had, many) = (has, many + 1);
            assert!(waited < 60 && many < 400, "it never goes over");
        }
        assert!(waited >= PHOTOS && had > 3 * AT_ONCE, "or it proves nothing: {waited} {had}");
        assert_eq!((new(&s).2, new(&s).3), (f32::from(falls), Some(falls)));
        // Nobody touches it. The kit makes what stands still sharp, a part at a time, and then it paints no more.
        s.run(3_000.0);
        moments(&mut s, 60);
        assert_eq!((0..20).filter(|_| s.moment().drawn).count(), 0, "it goes on for nobody");
    }
}

/// None is too small to read, none goes over the side of its frame, and none is where there is no room for it.
#[test]
fn a_frame_has_its_name_over_it_at_every_distance() {
    let (mut s, _) = begun();
    let steps = [
        ("Order", 0, 700),
        ("All that has to be ready before the shop opens in the morning", 900, 500),
        ("Tax", 1600, 40),
    ];
    let steps = steps.map(|(name, x, wide)| json!({"add": "frame", "at": [x, 0], "size": [wide, 400], "words": name}));
    does(&mut s, steps.to_vec());
    let mut met = 0;
    for zoom in [0.05, 0.1, 0.2, 0.5, 0.9, 1.5, 3.0] {
        for name in ["Order", "All that has to be ready before the shop opens in the morning", "Tax"] {
            let lies = frame(&s, name).lies;
            let room = size(&s);
            puts(&mut s, Camera { origin: DVec2::new(lies.center().x, lies.y) - room / zoom / 2.0, zoom });
            let to =
                Camera { origin: DVec2::new(lies.center().x, lies.y) - room / zoom / 2.0, zoom }.to_view(lies.origin());
            let place = its(&s).borrow().names.iter().find(|it| it.0.lies == lies).map(|it| it.1);
            let has_room = lies.w * zoom >= NARROW.x && lies.h * zoom >= NARROW.y;
            assert_eq!(place.is_some(), has_room, "{name} at {zoom}");
            let Some(is) = place else { continue };
            met += 1;
            let letters = (18.0 * zoom).max(NAME);
            assert!((is.h - letters * f64::from(LINE_HEIGHT)).abs() < 2.0, "{name} at {zoom}: {is:?}");
            assert!((is.x - to.x).abs() < 0.01 && is.w <= lies.w * zoom + 0.01, "{name} at {zoom}: {is:?}");
            assert!(
                is.bottom() <= to.y - OVER + 0.01 && is.bottom() > to.y - OVER.max(6.0 * zoom) - 1.0,
                "{is:?} {to}"
            );
        }
    }
    assert_eq!(met, 13);
}

/// In a narrow pane these bars stand above, and a name under them could be neither read nor pressed. The frame is as wide and as
/// high as the pane, so its name comes to the very corner.
#[test]
fn no_name_of_a_frame_is_under_a_bar_with_all_in_sight() {
    let (mut s, _) = begun();
    for (n, wide) in [860.0, 1440.0].into_iter().enumerate() {
        s.window.ui.set_viewport(wide, 700.0, 1.0);
        s.run(400.0);
        let old = { view(&s).editor().doc().children(None).to_vec() };
        view(&s).edit(&mut s.window.ui, |it, m| it.batch(m).delete(&old).unwrap());
        let is = (size(&s) - DVec2::new(100.0, 200.0)) * 3.0;
        let name = ["Order", "Tax"][n];
        does(&mut s, vec![json!({"add": "frame", "at": [0, 0], "size": [is.x.round(), is.y.round()], "words": name})]);
        all_of_it(&mut s);
        let bars = [".canvas-steps", ".canvas-sight", ".canvas-bar"].map(|it| s.rect(s.one(it)));
        let id = frame(&s, name).id;
        let is = its(&s).borrow().names.iter().find(|it| it.0.id == id).unwrap().1;
        let ((x, y), w, h) = (at(&mut s, is.x as f32, is.y as f32), is.w as f32, is.h as f32);
        let clear = |[a, b, c, d]: &[f32; 4]| x + w <= *a || a + c <= x || y + h <= *b || b + d <= y;
        assert!(bars.iter().all(clear), "{name} at {wide}: {:?} and {bars:?}", [x, y, w, h]);
        let [_, high, _, tall] = bars[0];
        assert!(wide > 960.0 || y >= high + tall, "{name} at {wide} is not below them: {y} and {bars:?}");
    }
}

/// "One part at a time": a press on its name fills the pane with it, softly and on a straight line, and one key goes to the
/// next and back. Then all of it again, by the same way.
#[test]
fn a_press_on_the_name_of_a_frame_fills_the_pane_with_it() {
    let (mut s, _) = begun();
    does(&mut s, bakery::now());
    all_of_it(&mut s);
    let from = camera(&s);
    let (x, y) = on_name(&mut s, "Pay");
    let (pointer, mods, button) = (Pointer::default(), NONE, PointerButton::Primary);
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    moments(&mut s, 1);
    assert_eq!(camera(&s), from, "nothing moves while it is down");
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    // From here on it asks for each picture by itself.
    s.pictures.invalidate();
    let is = frame(&s, "Pay");
    let to = frames::fills(&is.lies, size(&s));
    let (since, mut way) = (s.now, vec![from]);
    while camera(&s) != to {
        assert!(s.now - since < SLIDES + 30.0, "it is still not there: {way:?}");
        s.moment();
        way.push(camera(&s));
    }
    assert!(way.len() > 14, "at once: {way:?}");
    assert_eq!(chosen(&s).as_deref(), Some("Pay"));
    // It is all in sight, and as large as the pane has room.
    assert!(sees(&is.lies, &to, size(&s)) && to.zoom > 2.0 * from.zoom, "{to:?}");
    let filled = (is.lies.w * to.zoom / size(&s).x).max(is.lies.h * to.zoom / size(&s).y);
    assert!(filled > 0.75, "{filled}");
    // Each corner goes there on a straight line, and never back.
    for corner in [is.lies.origin(), is.lies.max(), frame(&s, "Bake").lies.origin()] {
        let at: Vec<_> = way.iter().map(|it| it.to_view(corner)).collect();
        let (first, all) = (at[0], *at.last().unwrap() - at[0]);
        let part = |it: DVec2| (it - first).dot(all) / all.length_squared();
        assert!(at.windows(2).all(|it| part(it[1]) >= part(it[0]) - 1e-9), "{corner} goes back: {at:?}");
        assert!(
            at.iter().all(|it| ((*it - first).perp_dot(all) / all.length()).abs() < 0.5),
            "{corner} swings: {at:?}"
        );
    }
    let zooms: Vec<_> = way.windows(2).map(|it| (it[1].zoom / it[0].zoom).ln()).collect();
    assert!(zooms.iter().all(|it| *it >= 0.0), "{zooms:?}");
    assert!(zooms.iter().skip(1).zip(zooms.iter().skip(2)).all(|(a, b)| b <= &(a + 1e-6)), "only slower: {zooms:?}");
    // From one to the next nothing else moves that would ask for a picture.
    for (key, name) in [(Key::PageDown, "Bake"), (Key::PageDown, "Pack"), (Key::PageUp, "Bake"), (Key::PageUp, "Pay")] {
        s.run(1_000.0);
        s.key(key, NONE);
        s.pictures.invalidate();
        for _ in 0..24 {
            s.moment();
            let is_there = camera(&s) == frames::fills(&frame(&s, name).lies, size(&s));
            assert!(is_there || s.window.ui.needs_paint(), "a window would wait here for somebody");
        }
        assert_eq!(chosen(&s).as_deref(), Some(name));
        assert_eq!(camera(&s), frames::fills(&frame(&s, name).lies, size(&s)));
    }
    s.key(ALL.0, ALL.1);
    moments(&mut s, 24);
    assert_eq!(camera(&s), in_sight(&view(&s).editor().doc().content().unwrap(), size(&s)));
}

/// From afar as close up: the second press of two writes the name, wherever the first one led.
#[test]
fn two_presses_on_a_name_from_afar_write_it() {
    let (mut s, _) = begun();
    does(&mut s, bakery::now());
    all_of_it(&mut s);
    let (x, y) = on_name(&mut s, "Arrive");
    let (pointer, mods, button) = (Pointer::default(), NONE, PointerButton::Primary);
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    for clicks in 1..=2 {
        s.does(InputEvent::PointerDown { x, y, button, clicks, pointer, mods });
        moments(&mut s, 1);
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        moments(&mut s, 8);
    }
    let is = frame(&s, "Arrive");
    assert_eq!(view(&s).editor().editing().map(|it| it.id), is.name);
    s.takes_all();
    s.types("At the door");
    s.key(Key::Escape, NONE);
    s.run(100.0);
    assert_eq!(frame(&s, "At the door").id, is.id);
}

/// Its name is larger than it is, and still it is in the hand: it goes where the hand goes, with all that lies on it, and
/// nothing flies.
#[test]
fn a_frame_is_pulled_by_its_name_from_afar() {
    let (mut s, _) = begun();
    does(&mut s, bakery::now());
    all_of_it(&mut s);
    let (now, was) = (camera(&s), frame(&s, "Arrive").lies);
    let thanks = boxes(&s).into_iter().find(|it| it.1.starts_with("Thanks")).unwrap();
    let (x, y) = on_name(&mut s, "Arrive");
    s.pulls((x, y), (x + 60.0, y + 90.0));
    moments(&mut s, 30);
    let by = frame(&s, "Arrive").lies.origin() - was.origin();
    let hand = DVec2::new(60.0, 90.0) / now.zoom;
    // The kit lays it in line with what is near.
    assert!((by - hand).abs().max_element() < 9.0 / now.zoom, "{by} and not {hand}");
    let its = view(&s).editor().doc().bounds(thanks.0).origin() - thanks.2.origin();
    assert!((its - by).length() < 0.01, "what lies on it: {its} and not {by}");
    assert_eq!(camera(&s), now);
}

/// Who has all of it in sight already chooses it, and has the drawing where they had it.
#[test]
fn a_press_on_a_name_moves_nothing_that_one_sees_well() {
    let (mut s, _) = begun();
    does(&mut s, vec![json!({"add": "frame", "at": [0, 0], "size": [500, 300], "words": "Order"})]);
    let to = Camera { origin: DVec2::new(-300.0, -200.0), zoom: 1.0 };
    puts(&mut s, to);
    let (x, y) = on_name(&mut s, "Order");
    s.press_at(x, y, PointerButton::Primary);
    s.run(300.0);
    assert_eq!((camera(&s), chosen(&s).as_deref()), (to, Some("Order")));
    // One that is half out of sight comes.
    let to = Camera { origin: DVec2::new(200.0 - size(&s).x, -200.0), zoom: 1.0 };
    view(&s).edit(&mut s.window.ui, |it, _| it.select(&[]));
    puts(&mut s, to);
    let (x, y) = on_name(&mut s, "Order");
    s.press_at(x, y, PointerButton::Primary);
    s.run(300.0);
    assert_eq!(camera(&s), frames::fills(&frame(&s, "Order").lies, size(&s)));
}

/// The hand of the person comes first: what they do on the way ends it there.
#[test]
fn whoever_moves_it_on_its_way_has_it() {
    let (mut s, _) = begun();
    does(&mut s, bakery::now());
    all_of_it(&mut s);
    let [x, y, w, h] = s.rect(s.one(".canvas-place"));
    let (x, y, mods, phase) = (x + w / 2.0, y + h / 2.0, NONE, ScrollPhase::default());
    for precise in [true, false] {
        s.key(Key::PageDown, NONE);
        moments(&mut s, 5);
        assert!(is_on_its_way(&s.window.ui, &view(&s)));
        s.does(InputEvent::Wheel { x, y, dx: 0.0, dy: 40.0, precise, phase, momentum: phase, mods });
        let zoom = camera(&s).zoom;
        moments(&mut s, 60);
        assert!(!is_on_its_way(&s.window.ui, &view(&s)));
        assert!((camera(&s).zoom - zoom).abs() < 1e-6, "it went on: {zoom} {:?}", camera(&s));
        all_of_it(&mut s);
    }
}

/// Who wants nothing to move is there at once.
#[test]
fn without_movement_one_is_there_at_once() {
    let (mut s, _) = begun();
    does(&mut s, bakery::now());
    all_of_it(&mut s);
    s.window.ui.set_reduced_motion(true);
    s.key(Key::PageDown, NONE);
    moments(&mut s, 3);
    let to = frames::fills(&frame(&s, "Order").lies, size(&s));
    assert_eq!(camera(&s), to);
    assert_eq!(its(&s).borrow().light, 0.0);
}

/// A change that is proposed is read as any drawing, also a part of it that is only there: by its name, and by the key.
#[test]
fn the_parts_of_a_change_that_is_proposed_are_gone_to_as_well() {
    let (mut s, work) = begun();
    draws(&mut s, "Rectangle", (300.0, 200.0), (480.0, 300.0));
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(300.0);
    // A small one: it is typed letter by letter here.
    let part = |(n, name): (usize, &str)| {
        [
            json!({"add": "frame", "at": [n * 1_150, 0], "size": [1_000, 940], "words": name}),
            json!({"add": "box", "in": name, "at": [40, 50], "words": "Bread", "about": "Warm, and in paper."}),
        ]
    };
    let its: Vec<_> = ["Pack", "Ride", "Arrive"].into_iter().enumerate().flat_map(part).collect();
    let program = json!({"propose": true, "do": its}).to_string();
    s.say(&format!("tool run {}", json!({"page": "Drawing", "program": program})));
    s.until("a sketch", |s| s.all(".canvas-decides").len() == 1);
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    s.run(4_000.0);
    let (pane, over) = (view_of(&s, thing), s.all(".canvas-sketch .cv")[0]);
    let over = CanvasView::from_node(&s.window.ui, over).unwrap();
    sight_all(&mut s, &pane);
    let sight = of(&s.window.ui, &over).unwrap();
    let (frame, place) = {
        let sight = sight.borrow();
        *sight.names.iter().find(|it| frames::called(over.editor().doc(), &it.0) == "Ride").expect("its name is seen")
    };
    let middle = place.center();
    let (x, y) = at(&mut s, middle.x as f32, middle.y as f32);
    s.press_at(x, y, PointerButton::Primary);
    moments(&mut s, 30);
    let to = |it: &Frame| (pane.editor().camera(), frames::fills(&it.lies, pane.editor().view()));
    let (is, wanted) = to(&frame);
    assert_eq!(is, wanted);
    assert_eq!(over.editor().camera(), is, "the sketch goes along");
    s.key(Key::PageDown, NONE);
    moments(&mut s, 30);
    let next = { frames::in_order(over.editor().doc()) };
    let next = next.iter().find(|it| frames::called(over.editor().doc(), it) == "Arrive").unwrap();
    let (is, wanted) = to(next);
    assert_eq!(is, wanted);
}

fn sight_all(s: &mut Screen, view: &CanvasView) {
    shows_all(&mut s.window.ui, view);
    moments(s, 40);
}

/// A drawing on another computer is in front, with all that lies there on it.
fn far_one(s: &mut Screen, work: &Path, all: &Snapshot) -> CanvasView {
    let far = far_drawing(s, work);
    s.window.nova.act(|d| {
        // Its list is whole once the question behind it has an answer.
        let no = || No { code: NoCode::Missing, words: String::new() };
        (1..99).for_each(|id| d.hear("other", Down::Got { id, got: Err(no()) }));
        d.go(View::Thing(far));
    });
    let asked = |s: &Screen| {
        s.window.nova.asked.iter().rev().find_map(|it| match it {
            Up::Get { id, get: Get::File { thing, .. } } if *thing == far => Some(*id),
            _ => None,
        })
    };
    s.until("its file is asked for", |s| asked(s).is_some());
    let file = export::file(&Doc::new(all.clone()));
    let path = work.join("Far.canvas.stx").to_string_lossy().into_owned();
    let piece = FilePiece { path, written: 7, size: file.len() as u64, at: 0, piece: STANDARD.encode(&file) };
    let id = asked(s).unwrap();
    crate::files::far::hear(&mut s.window.nova, "other", id, Ok(Got::File(piece)));
    s.until("its pane", |s| s.all(".canvas-looks .canvas-place").len() == 1 && by_name(&s.window.ui, far).is_some());
    let it = view_of(s, far);
    s.until("all of it", |_| it.editor().doc().snapshot().shapes.len() == all.shapes.len());
    it
}

/// There nobody can choose or move anything, and it is read all the same.
#[test]
fn one_goes_to_a_frame_of_a_drawing_on_another_computer() {
    let (mut s, work) = begun();
    let old = bakery::before(&mut Letters(&mut s.window.ui.fonts));
    let all = frames::all(&Doc::new(old.clone()));
    let it = far_one(&mut s, &work, &old);
    let old = it.editor().doc().snapshot();
    sight_all(&mut s, &it);
    let place = {
        let sight = of(&s.window.ui, &it).unwrap();
        let sight = sight.borrow();
        sight.names.iter().find(|it| it.0.id == all[1].id).expect("its name").1.center()
    };
    let (x, y) = at(&mut s, place.x as f32, place.y as f32);
    s.press_at(x, y, PointerButton::Primary);
    moments(&mut s, 30);
    assert_eq!(it.editor().camera(), frames::fills(&all[1].lies, it.editor().view()));
    assert!(it.editor().selection().is_empty() && it.editor().doc().snapshot() == old);
}

/// Where a frame itself would change, the old one is faint under the new one. One goes on from there to the next frame, and not
/// to the old one.
#[test]
fn the_faint_copy_of_a_frame_is_no_frame_to_go_to() {
    let (mut s, _) = begun();
    let thing = here(&s);
    let part = |name: &str, x: f64| json!({"add": "frame", "at": [x, 0], "size": [1_000, 600], "words": name});
    does(&mut s, vec![part("Shop", 0.0), part("Bank", 1_150.0)]);
    let size = size(&s);
    let fills = ["Shop", "Bank"].map(|it| frames::fills(&frame(&s, it).lies, size));
    runs(&mut s, thing, &json!({"propose": true, "do": [{"change": "Shop", "words": "Store"}]}));
    s.until("it stands there", |s| s.all(".canvas-decides").len() == 1);
    let mut went = vec![];
    for _ in 0..4 {
        s.key(Key::PageDown, NONE);
        moments(&mut s, 30);
        went.push(camera(&s));
    }
    let first = usize::from(went[0] != fills[0]);
    assert_eq!(went, [0, 1, 0, 1].map(|n| fills[(first + n) % 2]));
    let over = CanvasView::from_node(&s.window.ui, s.all(".canvas-sketch .cv")[0]).unwrap();
    assert_eq!(frames::all(over.editor().doc()).len(), 2);
}

/// While a change that is proposed stands over it, and on another computer, one only looks: no press gives it other letters,
/// and nothing is put on it.
#[test]
fn where_one_only_looks_the_letters_stay_and_nothing_is_pasted() {
    fn letters(s: &mut Screen) -> Vec<NodeId> {
        s.press(".canvas-zoom");
        s.run(100.0);
        let all = s.all(".pop:not(.closing) .mi");
        assert!(all.len() >= 5, "how large one sees it");
        let says = |it: &NodeId| s.window.ui.text_content(*it);
        all.into_iter().filter(|it| ["Handwritten font", "Normal font"].contains(&says(it).trim())).collect()
    }
    let words = stencil_ui::ClipboardData { text: Some("Later".into()), ..Default::default() };
    let (mut s, work) = begun();
    draws(&mut s, "Rectangle", (300.0, 200.0), (480.0, 300.0));
    let (thing, it) = (here(&s), view(&s));
    let was = it.editor().doc().snapshot();
    // The list was open already when it came.
    let [line] = letters(&mut s)[..] else { panic!("one line for the letters") };
    let steps = json!({"propose": true, "do": [{"add": "box", "at": [0, 2_000], "words": "Till"}]});
    runs(&mut s, thing, &steps);
    s.until("it stands there", |s| s.all(".canvas-decides").len() == 1);
    s.press_with(line, PointerButton::Primary);
    s.run(300.0);
    assert_eq!(it.editor().doc().snapshot(), was);
    assert!(letters(&mut s).is_empty());
    s.key(Key::Escape, NONE);

    let far = far_one(&mut s, &work, &was);
    let was = far.editor().doc().snapshot();
    assert!(letters(&mut s).is_empty());
    s.key(Key::Escape, NONE);
    let (x, y) = at(&mut s, 300.0, 300.0);
    s.press_at(x, y, PointerButton::Primary);
    assert!(super::super::front(&s.window.ui).is_some(), "or it proves nothing");
    stencil_window::Doc::paste(&mut s.window, &words);
    s.run(300.0);
    assert_eq!(far.editor().doc().snapshot(), was);
}

/// A name, and what there is to say about it: in one box, so that one hand holds both. A step changes only what it names.
#[test]
fn an_agent_says_what_a_thing_is_called_and_what_there_is_about_it() {
    let (mut s, work) = begun();
    draws(&mut s, "Rectangle", (300.0, 200.0), (480.0, 300.0));
    holds(&mut s, &work.join("Drawing.canvas.stx"), 1);
    let thing = here(&s);
    s.press(".canvas-ask");
    s.run(300.0);
    let about = "Takes the card, asks the bank and tells the one who sells it. ".repeat(3);
    let steps = json!([{"add": "box", "at": [0, 2000], "words": "Till", "about": about.trim()}]);
    let heard = drawn_by_agent(&mut s, thing, steps);
    assert!(heard.contains(&format!("\"Till\" about \"{}", &about[..30])), "{heard}");
    let its = |s: &Screen| {
        let all = Doc::new(view_of(s, thing).editor().doc().snapshot());
        let id = all
            .paint_order()
            .iter()
            .copied()
            .find(|id| all.shape(*id).unwrap().kind.text().is_some_and(|it| it.starts_with("Till")));
        let id = id.expect("the box");
        (id, all.shape(id).unwrap().clone(), geom::frame(all.shape(id).unwrap()))
    };
    let (id, shape, lies) = its(&s);
    let label = names::label(&shape.kind).unwrap();
    assert_eq!(
        (label.text.as_str(), label.style.align, label.style.bold),
        (&*format!("Till\n{}", about.trim()), Align::Start, true)
    );
    let room = geom::text_box(&shape).unwrap();
    let needs = names::AsSeen(&mut Letters(&mut s.window.ui.fonts)).measure(
        &label.text,
        &label.style,
        Look::Clean,
        Some(room.w),
    );
    assert!(needs.y <= room.h + 0.5 && room.h - needs.y < 40.0, "as high as its words need: {needs} in {room:?}");
    assert_eq!(lies.w, 240.0);
    drawn_by_agent(&mut s, thing, json!([{"change": id.to_string(), "about": "Cash only"}]));
    let (_, shape, now) = its(&s);
    assert_eq!(shape.kind.text(), Some("Till\nCash only"));
    assert!(now.h < lies.h && now.h >= 100.0, "it needs less room: {now:?}");
    drawn_by_agent(&mut s, thing, json!([{"change": id.to_string(), "words": "Till 2"}]));
    assert_eq!(its(&s).1.kind.text(), Some("Till 2\nCash only"));
    let heard = drawn_by_agent(&mut s, thing, json!([{"add": "text", "words": "Till", "about": "x"}]));
    assert!(heard.contains("There is no \"about\" here"), "{heard}");
    // Who points at it says its name, and so does the line in the talk.
    assert!(s.text().contains("Till 2"), "{}", s.text());
    let all = Doc::new(view_of(&s, thing).editor().doc().snapshot());
    assert_eq!(agent::called(&all, id), Some(("box".into(), "Till 2".into())));
}

/// What an agent draws stands in the letters of Nova. By hand is a choice of the drawing, one press and one step, and each box
/// still has room for its words.
#[test]
fn by_hand_is_a_choice_of_the_drawing() {
    let (mut s, _) = begun();
    does(&mut s, bakery::now());
    let look = |s: &Screen| view(s).editor().doc().meta().look;
    assert_eq!(look(&s), Look::Clean);
    let was = view(&s).editor().doc().snapshot();
    for (says, to) in [("Handwritten font", Look::Sketch), ("Normal font", Look::Clean)] {
        let zoom = s.one(".canvas-zoom");
        s.press_with(zoom, PointerButton::Primary);
        s.run(100.0);
        chooses(&mut s, says);
        s.run(100.0);
        assert_eq!(look(&s), to);
        let all: Vec<_> =
            boxes(&s).into_iter().map(|it| view(&s).editor().doc().shape(it.0).unwrap().clone()).collect();
        for it in all {
            let (label, room) = (names::label(&it.kind).unwrap(), geom::text_box(&it).unwrap());
            let mut fonts = Letters(&mut s.window.ui.fonts);
            let needs = names::AsSeen(&mut fonts).measure(&label.text, &label.style, to, Some(room.w));
            assert!(needs.y <= room.h + 0.5, "{}: {needs} in {room:?}", label.text);
        }
        if to == Look::Sketch {
            s.key(Key::Char('z'), MAIN);
            s.run(100.0);
            assert_eq!(view(&s).editor().doc().snapshot(), was, "one step");
            view(&s).run(&mut s.window.ui, Command::Redo);
            s.run(100.0);
            assert_eq!(look(&s), to);
        }
    }
}

/// What goes out is what one sees close up: a name in larger letters, and below it the rest.
#[test]
fn a_picture_that_goes_out_has_names_and_what_is_about_them() {
    let (mut s, _) = begun();
    does(&mut s, vec![json!({"add": "box", "at": [0, 0], "words": "Till", "about": "Takes the card"})]);
    all_of_it(&mut s);
    let it = view(&s);
    for chosen in [vec![], vec![boxes(&s)[0].0]] {
        it.edit(&mut s.window.ui, |it, _| it.select(&chosen));
        let svg = out::svg(&mut s.window.ui, &it).unwrap();
        // Each text is said once, by itself.
        assert_eq!(["Till", "Takes the card"].map(|it| svg.matches(&format!(">{it}<")).count()), [1, 1], "{svg}");
    }
    let all = Doc::new(it.editor().doc().snapshot());
    let far = whole(&all, true, &mut Letters(&mut s.window.ui.fonts));
    let words: Vec<_> =
        far.paint_order().iter().filter_map(|id| far.shape(*id)?.kind.text().map(str::to_owned)).collect();
    assert_eq!(words, ["Till"], "a small picture has only names");
}

/// `NOVA_PICTURES=<folder>`: the made-up bakery as agents drew it before and as they do now, all of it, one frame and close up,
/// beside a talk and by itself.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_can_be_read() {
    for old in [true, false] {
        let (mut s, work) = begun();
        if old {
            old_one(&mut s, &work);
        } else {
            does(&mut s, bakery::now());
        }
        let thing = here(&s);
        let part = if old { "How the bakery sells" } else { "Pay" };
        for beside in [false, true] {
            if beside {
                s.press(".canvas-ask");
                s.run(600.0);
            }
            for ground in ["gray", "black"] {
                s.window.nova.act(|d| _ = d.set("frame", ground));
                s.window.ui.set_viewport(1440.0, 900.0, 2.0);
                s.run(600.0);
                let it = view_of(&s, thing);
                for plain in [true, false] {
                    if plain && !old {
                        continue;
                    }
                    paints_plain(&mut s, &it, plain);
                    let kind = ["now", "old-seen-now", "before"][usize::from(old) + usize::from(plain)];
                    let place = if beside { "beside" } else { "whole" };
                    let mut shot = |s: &mut Screen, what: &str| {
                        it.edit(&mut s.window.ui, |it, _| it.select(&[]));
                        moments(s, 60);
                        s.still(&format!("{kind}-{place}-{what}-{ground}"));
                    };
                    shows_all(&mut s.window.ui, &it);
                    shot(&mut s, "1-all");
                    let its = frames::all(it.editor().doc());
                    let its = its.into_iter().find(|is| frames::called(it.editor().doc(), is) == part).unwrap();
                    let to = frames::fills(&its.lies, it.editor().view());
                    it.edit(&mut s.window.ui, |it, _| it.set_camera(to));
                    shot(&mut s, "2-one-frame");
                    let close = Camera { origin: its.lies.origin() - DVec2::splat(20.0), zoom: 1.0 };
                    it.edit(&mut s.window.ui, |it, _| it.set_camera(close));
                    shot(&mut s, "3-close-up");
                }
            }
        }
    }
}

/// The drawing as it was before lies in the file of the one in front, and that shows it.
fn old_one(s: &mut Screen, work: &Path) -> Snapshot {
    let file = work.join("Drawing.canvas.stx");
    draws(s, "Rectangle", (300.0, 200.0), (480.0, 300.0));
    holds(s, &file, 1);
    let all = bakery::before(&mut Letters(&mut s.window.ui.fonts));
    std::fs::write(&file, export::file(&Doc::new(all.clone()))).unwrap();
    s.until("it is there", |s| count(s) == all.shapes.len());
    s.run(1_000.0);
    all
}

/// The kit's own painter, as it was before there was one of ours.
fn paints_plain(s: &mut Screen, view: &CanvasView, is: bool) {
    let surface = view.surface();
    let beats = s.window.ui.query_all_in(surface, ".canvas-beats").unwrap()[0];
    if is {
        s.window.ui.share_painted(beats, surface);
        s.window.ui.add_sheet("plain", ".canvas-seen { visibility: hidden; }");
    } else {
        s.window.ui.clear_painted(surface);
        s.window.ui.remove_sheet("plain");
    }
}

/// `NOVA_PICTURES=<folder>`: 120 pictures a second beside a talk: from afar to close up and back, to a frame by its name, to the
/// next ones, and all of it again.
#[test]
#[ignore = "a film to look at"]
fn film_of_zooming_in_and_from_frame_to_frame() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else { return };
    let (mut s, _) = begun();
    does(&mut s, bakery::now());
    let thing = here(&s);
    s.press(".canvas-ask");
    s.window.ui.set_viewport(1440.0, 900.0, 1.5);
    s.run(1_000.0);
    let it = view_of(&s, thing);
    sight_all(&mut s, &it);
    let mut n = 0;
    let mut films = |s: &mut Screen, many: usize, mut each: Box<dyn FnMut(&mut Screen, usize)>| {
        for at in 0..many {
            each(s, at);
            s.pictures.invalidate();
            s.moment();
            s.picture(&folder.join(format!("{n:04}.png")));
            n += 1;
        }
    };
    let rests = |_: &mut Screen, _: usize| ();
    std::fs::create_dir_all(&folder).unwrap();
    films(&mut s, 30, Box::new(rests));
    let to = { it.editor().camera().to_view(frame_of(&it, "Bake").lies.center()) };
    let (x, y) = at(&mut s, to.x as f32, to.y as f32);
    for scale in [1.016_f32, 1.0 / 1.016] {
        let pinches = move |s: &mut Screen, _: usize| {
            s.does(InputEvent::Magnify { x, y, scale, phase: ScrollPhase::default() });
        };
        films(&mut s, 120, Box::new(pinches));
        films(&mut s, 60, Box::new(rests));
    }
    sight_all(&mut s, &it);
    films(&mut s, 30, Box::new(rests));
    let place = {
        let sight = of(&s.window.ui, &it).unwrap();
        let sight = sight.borrow();
        let id = frame_of(&it, "Order").id;
        sight.names.iter().find(|it| it.0.id == id).unwrap().1.center()
    };
    let (x, y) = at(&mut s, place.x as f32, place.y as f32);
    let (pointer, mods, button) = (Pointer::default(), NONE, PointerButton::Primary);
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    films(&mut s, 6, Box::new(rests));
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    films(&mut s, 90, Box::new(rests));
    for key in [Key::PageDown, Key::PageDown, Key::PageDown, Key::PageUp] {
        s.key(key, NONE);
        films(&mut s, 84, Box::new(rests));
    }
    s.key(ALL.0, ALL.1);
    films(&mut s, 90, Box::new(rests));
}

fn frame_of(view: &CanvasView, name: &str) -> Frame {
    let it = view.editor();
    frames::all(it.doc()).into_iter().find(|is| frames::called(it.doc(), is) == name).unwrap()
}
