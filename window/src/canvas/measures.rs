//! What a picture of a drawing costs, small and large. For a quiet computer and a release build:
//! `NOVA_CANVAS=<file> cargo test --release --features harness -- --ignored --exact canvas::measures::how_long_a_picture_takes`
//! and `NOVA_CANVAS_ARROWS=<file> .. canvas::measures::how_long_arrows_and_frames_take`.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::Instant;

use nova_model::{Kind as Page, PageAsk, PageWant, Profile, ThingId, files};
use serde_json::{Value, json};
use stencil_canvas::camera::Camera;
use stencil_canvas::doc::Doc;
use stencil_canvas::editor::{Command, Editor, Make, StyleEdit, Tool};
use stencil_canvas::export;
use stencil_canvas::geom::DRect;
use stencil_canvas::model::{Color, Form, Id, Ids, Pen, Shape, Snapshot, Swatch, ZIndex};
use stencil_canvas::view::CanvasView;
use stencil_math::DVec2;
use stencil_ui::{InputEvent, Modifiers, Pointer, PointerButton, ScrollPhase};

use super::tests::{begun, ready, view};
use crate::tests::Screen;

const APART: DVec2 = DVec2::new(240.0, 180.0);
/// What moves, and a stroke from the pointer to its picture, in ms.
const MOVES: f64 = 8.0;
const STROKE: f64 = 16.0;

/// A field of so many: of ten, seven boxes with words, two strokes by hand and a text. As many are in sight of each.
pub(super) fn field(s: &mut Screen, many: usize) -> Snapshot {
    let ten: Vec<Shape> = view(s).edit(&mut s.window.ui, |_, m| {
        let mut it = Editor::new(Snapshot::default(), 1);
        let mut step = it.batch(m);
        let thin = [StyleEdit::Fill(Some(Color::Swatch(Swatch::PALE)))];
        let rect = DRect { x: 0.0, y: 0.0, w: 160.0, h: 100.0 };
        let made: Vec<Id> = (0..10)
            .map(|n| match n {
                3 | 7 => {
                    let at = |n: i32| DVec2::new(f64::from(n) * 4.0, 50.0 + 40.0 * (f64::from(n) / 5.0).sin());
                    step.add(Make::Ink { points: (0..40).map(at).collect(), pen: Pen::Ink }, &[])
                }
                5 => step.add(Make::Text { at: DVec2::ZERO, text: "Some words here".into(), width: None }, &[]),
                _ => step.add(Make::Geo { form: Form::Rect, rect, label: format!("Part {n}") }, &thin),
            })
            .map(Result::unwrap)
            .collect();
        drop(step);
        made.iter().map(|id| it.doc().shape(*id).unwrap().clone()).collect()
    });
    let (mut ids, wide) = (Ids::new(7), (many as f64 * 1.2).sqrt().ceil() as usize);
    let places = ZIndex::n_between(None, None, many);
    let one = |(n, index): (usize, ZIndex)| {
        let it = ten[n % 10].clone();
        let (x, y) = (it.x + (n % wide) as f64 * APART.x, it.y + (n / wide) as f64 * APART.y);
        Shape { id: ids.mint(), index, x, y, ..it }
    };
    let mut shapes: Vec<_> = places.into_iter().enumerate().map(one).collect();
    shapes.sort_by_key(|it| it.id);
    Snapshot { shapes, ..Snapshot::default() }
}

/// All that this program worked until now, whatever else runs beside it.
fn worked() -> u64 {
    #[cfg(target_os = "macos")]
    {
        let mut it: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
        // SAFETY: this program, and as much room as that kind of answer needs.
        let said = unsafe { libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, (&raw mut it).cast()) };
        assert_eq!(said, 0);
        it.ri_instructions
    }
    #[cfg(not(target_os = "macos"))]
    0
}

#[derive(Default)]
struct Took {
    /// What is worked out before it and what drawing it takes, together.
    ms: Vec<f64>,
    draws: Vec<f64>,
    work: Vec<f64>,
    through: Vec<f64>,
}

impl Took {
    fn picture(&mut self, s: &mut Screen, does: impl FnOnce(&mut Screen)) {
        let (work, through, since) = (worked(), super::gone_through(), Instant::now());
        does(s);
        s.pictures.invalidate();
        let it = s.moment();
        self.draws.push(it.draws);
        self.ms.push(since.elapsed().as_secs_f64() * 1_000.0);
        self.work.push((worked() - work) as f64 / 1e6);
        self.through.push((super::gone_through() - through) as f64);
    }

    fn says(mut self, many: usize, what: &str, sight: usize, limit: f64) -> String {
        let mut of = |part: fn(&mut Self) -> &mut Vec<f64>| {
            let all = part(&mut self);
            all.sort_by(f64::total_cmp);
            let at = |of: usize| all[(all.len() * of / 100).min(all.len() - 1)];
            (at(50), at(95), all[all.len() - 1])
        };
        let (ms, draws) = (of(|it| &mut it.ms), of(|it| &mut it.draws));
        let (work, through) = (of(|it| &mut it.work), of(|it| &mut it.through));
        let over = if ms.1 > limit { "OVER" } else { "under" };
        format!(
            "canvas {many} {what}: p50 {:.2} p95 {:.2} most {:.2} ms, p95 {over} {limit} ms; of it drawing p50 {:.2} p95 {:.2}; million instructions p50 {:.1} \
             p95 {:.1}; shapes gone through here p50 {} p95 {} most {}, in sight {sight}",
            ms.0, ms.1, ms.2, draws.0, draws.1, work.0, work.1, through.0, through.1, through.2
        )
    }
}

fn sight(view: &CanvasView) -> Vec<Id> {
    let (it, mut there) = (view.editor(), vec![]);
    it.doc().query(it.camera().visible(it.view()), &mut there);
    there
}

fn turns(s: &mut Screen, (x, y): (f32, f32), by: f32) {
    let (phase, mods) = (ScrollPhase::default(), Modifiers::default());
    s.does(InputEvent::Wheel { x, y, dx: by, dy: by * 0.75, precise: true, phase, momentum: phase, mods });
}

/// Opened from its file, moved, seen larger and smaller, from afar and close up, drawn on, pulled at, and moved while an agent
/// draws on it.
#[test]
#[ignore = "measures, on an idle computer"]
fn how_long_a_picture_takes() {
    let (mut s, work) = begun();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let mut said = String::new();
    for many in [100, 1_000, 5_000] {
        let all = field(&mut s, many);
        let bytes = export::file(&Doc::new(all));
        let mut opening = Took::default();
        for n in 0..5 {
            let file = work.join(format!("Field {many} {n}.canvas.stx"));
            std::fs::write(&file, &bytes).unwrap();
            s.press("#new-tab");
            s.run(48.0);
            let thing = s.window.nova.here().unwrap();
            let kind = Page::Page { url: files::file_url(&file.to_string_lossy()), profile: Profile::Mine };
            s.window.nova.act(|d| d.start(thing, kind, "Field"));
            // The dearest picture until all of it stands there, and not the time that the disk takes.
            let mut its = Took::default();
            let end = Instant::now() + std::time::Duration::from_secs(20);
            while !super::by_name(&s.window.ui, thing).is_some_and(|it| it.editor().doc().paint_order().len() == many) {
                assert!(Instant::now() < end, "it never came");
                its.picture(&mut s, |_| ());
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            (0..10).for_each(|_| its.picture(&mut s, |_| ()));
            let most = |all: &[f64]| all.iter().copied().fold(0.0, f64::max);
            opening.ms.push(most(&its.ms));
            opening.draws.push(most(&its.draws));
            opening.work.push(most(&its.work));
            opening.through.push(most(&its.through));
        }
        let mut says = |s: &Screen, took: Took, what: &str, limit: f64| {
            writeln!(said, "{}", took.says(many, what, sight(&view(s)).len(), limit)).unwrap();
        };
        says(&s, opening, "opening, its dearest picture", MOVES);
        ready(&mut s);
        let (thing, it) = (s.window.nova.desk.front().thing().unwrap(), view(&s));
        let middle = it.editor().doc().content().unwrap().center();
        it.edit(&mut s.window.ui, |it, _| {
            let view = it.view();
            it.set_camera(Camera { origin: middle - view / 2.0, zoom: 1.0 });
        });
        s.run(1_500.0);
        let [x, y, w, h] = s.rect(s.one(".canvas-place"));
        let at = (x + w / 2.0, y + h / 2.0);

        let mut took = Took::default();
        (0..120).for_each(|_| took.picture(&mut s, |_| ()));
        says(&s, took, "at rest", MOVES);

        let was = it.editor().camera().origin;
        let mut took = Took::default();
        (0..60).for_each(|_| took.picture(&mut s, |s| turns(s, at, 12.0)));
        assert_ne!(it.editor().camera().origin, was, "it moved");
        (0..60).for_each(|_| took.picture(&mut s, |s| turns(s, at, -12.0)));
        says(&s, took, "moving", MOVES);

        let mut took = Took::default();
        let mut zooms = vec![];
        for n in 0..120 {
            let scale = if (30..90).contains(&n) { 1.02 } else { 1.0 / 1.02 };
            let phase = ScrollPhase::default();
            took.picture(&mut s, |s| s.does(InputEvent::Magnify { x: at.0, y: at.1, scale, phase }));
            zooms.push(it.editor().camera().zoom);
        }
        let (least, most) = zooms.iter().fold((f64::MAX, 0.0f64), |(a, b), it| (a.min(*it), b.max(*it)));
        assert!(least < 0.8 && most > 1.2, "it went smaller and larger: {least} {most}");
        says(&s, took, "zooming", MOVES);

        // Through the place where names go over into all there is to read, and with every shape in sight at first.
        it.edit(&mut s.window.ui, |it, _| {
            let all = super::in_sight(&it.doc().content().unwrap(), it.view());
            it.set_camera(all);
        });
        s.run(1_500.0);
        let (mut took, mut zoom) = (Took::default(), it.editor().camera().zoom);
        let steps = (zoom.recip().ln() / 1.02_f64.ln()).ceil() as usize;
        for n in 0..2 * steps {
            let scale = if n < steps { 1.02 } else { 1.0 / 1.02 };
            let phase = ScrollPhase::default();
            took.picture(&mut s, |s| s.does(InputEvent::Magnify { x: at.0, y: at.1, scale, phase }));
            zoom = zoom.max(it.editor().camera().zoom);
        }
        assert!(zoom > 0.9, "one came close: {zoom}");
        says(&s, took, "from all of it to close up and back", MOVES);
        it.edit(&mut s.window.ui, |it, _| {
            let view = it.view();
            it.set_camera(Camera { origin: middle - view / 2.0, zoom: 1.0 });
        });
        s.run(1_500.0);

        let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
        let goes = |s: &mut Screen, (x, y): (f32, f32)| s.does(InputEvent::PointerMove { x, y, pointer, mods });
        let presses = |s: &mut Screen, (x, y): (f32, f32)| {
            s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        };
        let lets = |s: &mut Screen, (x, y): (f32, f32)| s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
        // A pen that goes down on a shape takes hold of it. Between two rows there is none.
        let free = {
            let it = it.editor();
            let row = ((middle.y / APART.y).floor() * APART.y) + 140.0;
            it.camera().to_view(DVec2::new(middle.x - 160.0, row))
        };
        let mut took = Took::default();
        for n in 0..4 {
            // The bar of what is chosen would lie where the next one begins.
            it.edit(&mut s.window.ui, |it, _| it.select(&[]));
            s.press(".canvas-bar [aria-label=\"Pen\"]");
            s.run(400.0);
            let from = (x + free.x as f32 - 20.0 * n as f32, y + free.y as f32 - 15.0 + 10.0 * n as f32);
            goes(&mut s, from);
            took.picture(&mut s, |s| presses(s, from));
            let to = |n: usize| (from.0 + 12.0 * n as f32, from.1 + 20.0 * (n as f32 / 4.0).sin());
            (1..30).for_each(|n| took.picture(&mut s, |s| goes(s, to(n))));
            took.picture(&mut s, |s| lets(s, to(29)));
            (0..3).for_each(|_| took.picture(&mut s, |_| ()));
            assert_eq!(it.editor().doc().paint_order().len(), many + n + 1, "stroke {n} with {:?}", it.editor().tool());
        }
        says(&s, took, "one stroke", STROKE);

        s.run(800.0);
        it.run(&mut s.window.ui, Command::Tool(Tool::Select));
        let pulled = {
            let it = it.editor();
            let is_box =
                |id: &Id| it.doc().shape(*id).is_some_and(|it| it.kind.text().is_some_and(|it| it.starts_with("Part")));
            let far = |id: &Id| (it.doc().bounds(*id).center() - middle).length();
            sight(&view(&s)).into_iter().filter(is_box).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap()
        };
        let lies = |it: &CanvasView| it.editor().doc().bounds(pulled);
        let was = lies(&it);
        it.edit(&mut s.window.ui, |it, _| it.select(&[pulled]));
        s.run(600.0);
        let grip = it.editor().camera().to_view(was.center());
        let grip = (x + grip.x as f32, y + grip.y as f32);
        let mut took = Took::default();
        goes(&mut s, grip);
        took.picture(&mut s, |s| presses(s, grip));
        (1..100).for_each(|n| took.picture(&mut s, |s| goes(s, (grip.0 + 2.0 * n as f32, grip.1 + n as f32))));
        took.picture(&mut s, |s| lets(s, (grip.0 + 198.0, grip.1 + 99.0)));
        (0..19).for_each(|_| took.picture(&mut s, |_| ()));
        assert!((lies(&it).x - was.x).abs() > 100.0, "it was pulled: {was:?} {:?}", lies(&it));
        says(&s, took, "pulling one", MOVES);

        s.run(1_500.0);
        let before = it.editor().doc().paint_order().len();
        let mut took = Took::default();
        for n in 0..240 {
            took.picture(&mut s, |s| {
                turns(s, at, if n < 120 { 6.0 } else { -6.0 });
                // Each 100 ms, at 120 pictures a second.
                if n % 12 == 0 {
                    let to = [middle.x + 40.0 * n as f64 / 12.0 - 400.0, middle.y];
                    let program = serde_json::json!({"do": [{"add": "box", "at": to, "size": [30, 30]}]});
                    let want = PageWant::Run { program: program.to_string(), folder: String::new() };
                    let id = uuid::Uuid::now_v7();
                    let ask = PageAsk {
                        id,
                        page: thing,
                        by: ThingId::new(),
                        limit: 1_000,
                        want,
                        given: vec![],
                        person: true,
                        alone: None,
                        signs_in: None,
                    };
                    super::agent::asked(&mut s.window.nova, ask);
                }
            });
        }
        s.run(100.0);
        assert_eq!(it.editor().doc().paint_order().len(), before + 20, "the agent drew");
        says(&s, took, "moving while an agent draws", MOVES);
        // Else the last drawings go on writing into the next numbers.
        s.run(3_000.0);
    }
    print!("{said}");
    if let Some(to) = std::env::var_os("NOVA_CANVAS") {
        std::fs::write(to, said).unwrap();
    }
}

/// What one ask of an agent may take, however large it is, in ms.
const ASK: f64 = 100.0;

/// 1,000 boxes on 20 frames, ten in a row, and 1,000 arrows by the numbers of what they lead from and to: 400 to the next row,
/// 100 to a frame far below or above, where nothing is free between the rows, and the others to the box beside.
fn framed() -> (Vec<Value>, Vec<(usize, usize)>) {
    let mut steps = vec![];
    for frame in 0..20 {
        let (at, name) = ([frame % 5 * 3_600, frame / 5 * 1_500], format!("Part {frame}"));
        steps.push(json!({"add": "frame", "at": at, "size": [3_440, 1_340], "words": name}));
        for n in 0..50 {
            let (at, words) = ([40 + n % 10 * 340, 50 + n / 10 * 250], format!("Box {}", frame * 50 + n));
            let about = "What there is to say about it";
            steps.push(json!({"add": "box", "in": name, "at": at, "size": [240, 120], "words": words, "about": about}));
        }
    }
    let to = |n: usize| match (n / 50, n % 50 / 10, n % 10) {
        (frame, row, 7) => (frame + 10) % 20 * 50 + row * 10,
        (frame, row, column @ (0 | 1 | 3 | 5 | 9)) if row < 4 => frame * 50 + (row + 1) * 10 + (column + 3) % 10,
        (.., 9) => n - 1,
        _ => n + 1,
    };
    (steps, (0..1_000).map(|n| (n, to(n))).collect())
}

/// Where the names of all that is on a frame are looked at for each of them, and an arrow finds its way past all that lies there.
#[test]
#[ignore = "measures, on an idle computer"]
fn how_long_arrows_and_frames_take() {
    let (mut s, _) = begun();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let (thing, it, mut said) = (s.window.nova.here().unwrap(), view(&s), String::new());
    let mut says = |took: Took, what: &str, limit: f64| {
        writeln!(said, "{}", took.says(1_000, what, sight(&it).len(), limit)).unwrap();
    };
    let draws = |s: &mut Screen, steps: &[Value]| {
        let steps: Vec<_> = steps.iter().map(|it| it.as_object().unwrap().clone()).collect();
        super::agent::draws(&mut s.window.ui, &s.window.nova, thing, &steps).unwrap_or_else(|why| panic!("{why}"));
    };
    let rests = |s: &mut Screen| {
        s.window.nova.see::<super::Visits>().0.borrow_mut().clear();
        s.run(1_500.0);
    };
    let (boxes, arrows) = framed();
    let mut took = Took::default();
    took.picture(&mut s, |s| draws(s, &boxes));
    says(took, "boxes on 20 frames in one ask", ASK);
    rests(&mut s);
    let ids: HashMap<String, Id> = {
        let it = it.editor();
        let named = |id: &Id| Some((super::names::name(&it.doc().shape(*id)?.kind)?.to_owned(), *id));
        it.doc().paint_order().iter().filter_map(named).collect()
    };
    let id = |n: usize| ids[&format!("Box {n}")];
    let arrow =
        |(from, to): (usize, usize)| json!({"add": "arrow", "from": id(from).to_string(), "to": id(to).to_string()});
    let arrows: Vec<_> = arrows.into_iter().map(arrow).collect();
    let mut took = Took::default();
    for n in 0..5 {
        if n > 0 {
            it.run(&mut s.window.ui, Command::Undo);
        }
        rests(&mut s);
        took.picture(&mut s, |s| draws(s, &arrows));
    }
    says(took, "arrows in one ask", ASK);
    rests(&mut s);

    let mut took = Took::default();
    for n in 0..30 {
        let new = json!({"add": "box", "id": "new", "in": format!("Part {}", n % 20), "words": "One more"});
        let [from, to] = [n * 31, n * 31 + 12].map(|n| id(n).to_string());
        let its =
            [json!({"add": "arrow", "from": from, "to": "new"}), json!({"add": "arrow", "from": "new", "to": to})];
        took.picture(&mut s, |s| draws(s, &[&[new][..], &its].concat()));
        it.run(&mut s.window.ui, Command::Undo);
        rests(&mut s);
    }
    says(took, "a box with two arrows by an agent", STROKE);

    let [x, y, ..] = s.rect(s.one(".canvas-place"));
    let pulls = |s: &mut Screen, id: Id, zoom: f64| {
        let was = it.editor().doc().bounds(id);
        it.edit(&mut s.window.ui, |it, _| {
            let view = it.view();
            it.set_camera(Camera { origin: was.center() - view / zoom / 2.0, zoom });
            it.select(&[id]);
        });
        s.run(1_500.0);
        let grip = it.editor().camera().to_view(was.center());
        let grip = (x + grip.x as f32, y + grip.y as f32);
        let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
        let mut took = Took::default();
        s.does(InputEvent::PointerMove { x: grip.0, y: grip.1, pointer, mods });
        s.does(InputEvent::PointerDown { x: grip.0, y: grip.1, button, clicks: 1, pointer, mods });
        for n in 1..=120 {
            let (x, y) = (grip.0 + n as f32, grip.1 + n as f32 / 2.0);
            took.picture(s, |s| s.does(InputEvent::PointerMove { x, y, pointer, mods }));
        }
        s.does(InputEvent::PointerUp { x: grip.0 + 120.0, y: grip.1 + 60.0, button, pointer, mods });
        assert!((it.editor().doc().bounds(id).x - was.x).abs() > 100.0 / zoom, "it was pulled");
        s.run(1_500.0);
        it.run(&mut s.window.ui, Command::Undo);
        rests(s);
        took
    };
    let took = pulls(&mut s, id(324), 1.0);
    says(took, "pulling one with its arrows", MOVES);
    // To others on its frame and to those beside, above and below.
    let to = (0..40).map(|n| [300, 250, 350, 50, 550][n % 5] + (n * 7 + 3) % 50).filter(|it| *it != 324);
    let its: Vec<_> = to.map(|to| arrow((324, to))).collect();
    draws(&mut s, &its);
    rests(&mut s);
    assert!(it.editor().doc().bound_to(id(324)).len() >= 40);
    for (zoom, what) in [(1.0, "pulling one with 40 arrows"), (0.3, "pulling one with 40 arrows, from afar")] {
        let took = pulls(&mut s, id(324), zoom);
        says(took, what, MOVES);
    }

    it.edit(&mut s.window.ui, |it, _| {
        it.select(&[]);
        let all = super::in_sight(&it.doc().content().unwrap(), it.view());
        it.set_camera(all);
    });
    s.run(1_500.0);
    let [x, y, w, h] = s.rect(s.one(".canvas-place"));
    let at = (x + w / 2.0, y + h / 2.0);
    let mut took = Took::default();
    (0..240).for_each(|n| took.picture(&mut s, |s| turns(s, at, if n % 120 < 60 { 24.0 } else { -24.0 })));
    says(took, "moving from afar over frames", MOVES);
    let mut took = Took::default();
    for n in 0..240 {
        let (scale, phase) = (if n % 120 < 60 { 1.02 } else { 1.0 / 1.02 }, ScrollPhase::default());
        took.picture(&mut s, |s| s.does(InputEvent::Magnify { x: at.0, y: at.1, scale, phase }));
    }
    says(took, "zooming from afar over frames", MOVES);
    print!("{said}");
    if let Some(to) = std::env::var_os("NOVA_CANVAS_ARROWS") {
        std::fs::write(to, said).unwrap();
    }
}

/// So many boxes, fifty on a frame, and an arrow from each: most to the next one, four of ten to the next row, some far.
fn asked_steps(many: usize) -> Vec<Value> {
    let frames = many / 50;
    let mut steps = vec![];
    for frame in 0..frames {
        let (at, name) = ([frame % 5 * 3_600, frame / 5 * 1_500], format!("Part {frame}"));
        steps.push(json!({"add": "frame", "at": at, "size": [3_440, 1_340], "words": name}));
        for n in 0..50 {
            let at = [40 + n % 10 * 340, 50 + n / 10 * 250];
            let id = frame * 50 + n;
            steps.push(json!({"add": "box", "id": format!("b{id}"), "in": name, "at": at, "size": [240, 120], "words": format!("Box {id}")}));
        }
    }
    for n in 0..many {
        let to = match (n / 50, n % 50 / 10, n % 10) {
            (frame, row, 7) => (frame + frames / 2) % frames * 50 + row * 10,
            (frame, row, column @ (0 | 1 | 3 | 5 | 9)) if row < 4 => frame * 50 + (row + 1) * 10 + (column + 3) % 10,
            (.., 9) => n - 1,
            _ => n + 1,
        };
        steps.push(json!({"add": "arrow", "from": format!("b{n}"), "to": format!("b{to}")}));
    }
    steps
}

/// How long the window stands still when an agent draws all of it in one ask. `NOVA_SIZES=200,1000 NOVA_TIMES=3
/// NOVA_CANVAS_STILL=<file>`.
#[test]
#[ignore = "measures, on an idle computer"]
fn how_long_the_window_stands_still() {
    let of = |name: &str| std::env::var(name).ok();
    let (sizes, times) =
        (of("NOVA_SIZES").unwrap_or("300".into()), of("NOVA_TIMES").map_or(1, |it| it.parse().unwrap()));
    let mut said = String::new();
    for many in sizes.split(',').map(|it| it.parse::<usize>().unwrap()) {
        for _ in 0..times {
            let (mut s, _) = begun();
            s.window.ui.set_viewport(1440.0, 900.0, 2.0);
            s.run(1_000.0);
            let thing = s.window.nova.here().unwrap();
            // The first picture of any drawing makes ready what all of them need.
            let first = json!([{"add": "box", "id": "a", "at": [0, -900], "words": "A"},
                {"add": "box", "id": "b", "at": [400, -900], "words": "B"}, {"add": "arrow", "from": "a", "to": "b"}]);
            let first: Vec<_> = first.as_array().unwrap().iter().map(|it| it.as_object().unwrap().clone()).collect();
            super::agent::draws(&mut s.window.ui, &s.window.nova, thing, &first).unwrap_or_else(|why| panic!("{why}"));
            s.run(2_000.0);
            for _ in 0..10 {
                s.pictures.invalidate();
                s.moment();
            }
            let steps = asked_steps(many);
            let own: Vec<_> = steps.iter().map(|it| it.as_object().unwrap().clone()).collect();
            let from = Instant::now();
            super::agent::on(&mut s.window.ui, &Snapshot::default(), &own, &[]).unwrap_or_else(|why| panic!("{why}"));
            let alone = from.elapsed().as_secs_f64() * 1e3;
            let want = PageWant::Run { program: json!({"do": steps}).to_string(), folder: String::new() };
            let (id, by) = (uuid::Uuid::now_v7(), ThingId::new());
            let ask = PageAsk {
                id,
                page: thing,
                by,
                limit: 1_000,
                want,
                given: vec![],
                person: true,
                alone: None,
                signs_in: None,
            };
            super::agent::asked(&mut s.window.nova, ask);
            let arrows = |s: &Screen| {
                let it = view(s);
                let it = it.editor();
                let doc = it.doc();
                let is =
                    |id: &Id| matches!(doc.shape(*id).map(|it| &it.kind), Some(stencil_canvas::model::Kind::Arrow(_)));
                doc.paint_order().iter().filter(|id| is(id)).count()
            };
            let (mut longest, mut draws, from) = (0.0_f64, 0.0_f64, Instant::now());
            for _ in 0..200 {
                let one = Instant::now();
                s.pictures.invalidate();
                draws = draws.max(s.moment().draws);
                longest = longest.max(one.elapsed().as_secs_f64() * 1e3);
                if arrows(&s) == many + 1 {
                    break;
                }
            }
            assert_eq!(arrows(&s), many + 1);
            writeln!(said, "STILL {many} boxes and arrows: steps alone {alone:.0} ms, longest picture {longest:.0} ms, of it drawing {draws:.0} ms, all there after {:.0} ms", from.elapsed().as_secs_f64() * 1e3).unwrap();
        }
    }
    print!("{said}");
    if let Some(to) = of("NOVA_CANVAS_STILL") {
        std::fs::write(to, said).unwrap();
    }
}
