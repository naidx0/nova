//! What a picture of a drawing costs, small and large. For a quiet computer and a release build:
//! `NOVA_CANVAS=<file> cargo test --release --features harness -- --ignored --exact canvas::measures::how_long_a_picture_takes`

use std::fmt::Write as _;
use std::time::Instant;

use nova_model::{Kind as Page, PageAsk, PageWant, Profile, ThingId, files};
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

/// Opened from its file, moved, seen larger and smaller, drawn on, pulled at, and moved while an agent draws on it.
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
