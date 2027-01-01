use stencil_ui::color::{Rgb8, Rgba, Rgba8};
use stencil_ui::css::Property;
use stencil_ui::gfx::{FrameTimings, Gpu, Image, Radii, Rect, Renderer, Scene};
use stencil_ui::{Document, NodeId, Plugin, Tag};

use super::numbers::{Ask, Hand, MEMBERS, Member, Words, record};
use super::{GROUND, RESTS, Ribbon, drawn_by, filled};
use crate::start::Icon;

/// Sixty rows that the drawing wrote down: every member as a sign, a card, a head, and with a name of its own.
#[test]
fn the_numbers_are_those_of_the_drawing() {
    let all = include_str!("rows.json");
    let mut seen = 0;
    for (name, member) in MEMBERS {
        let mut part = all.split_once(&format!("\"{name}\": {{")).unwrap().1.lines().skip(1);
        let card = Ask {
            wide: 232.0,
            high: 148.0,
            scale: 1.0,
            ground: 0x0b0b0c,
            words: Words::Below(52.0),
            turned: 0.0,
            samples: 3.0,
            own: None,
            whole: 1.0,
        };
        for ask in [
            Ask { wide: 96.0, high: 96.0, scale: 2.0, words: Words::Nowhere, ..card },
            Ask { scale: 2.0, turned: 1.0, samples: 2.0, ..card },
            Ask { wide: 764.0, scale: 1.5, words: Words::Beside, ..card },
            Ask { own: Some("labels"), ..card },
            Ask { own: Some("labels \u{1f9f5}"), ..card },
        ] {
            let line = part.next().unwrap();
            let numbers = line.rsplit_once("\": ").unwrap().1.split(|c| "[], ".contains(c)).filter(|it| !it.is_empty());
            let wants: Vec<f32> = numbers.map(|it| it.parse().unwrap()).collect();
            let is = record(member, &ask).concat();
            assert_eq!(is.len(), wants.len());
            for (at, (a, b)) in is.iter().zip(wants).enumerate() {
                assert!((a - b).abs() < 2e-5 * b.abs().max(1.0), "{line}: number {at} is {a} and not {b}");
            }
            seen += 1;
        }
    }
    assert_eq!(seen, 60);
}

/// The three kinds of place, as the drawing has pictures of them: what the sheet says, and how large.
const PLACES: [(&str, [u32; 2]); 3] = [("\"beside\"", [764, 148]), ("52", [232, 148]), ("", [96, 96])];

struct Alone {
    ui: Document,
    gpu: Gpu,
    draws: Renderer,
}

impl Alone {
    fn new() -> Self {
        let gpu = crate::tests::gpu();
        <Ribbon as Plugin>::register();
        let mut draws = Renderer::new(&gpu);
        made(&gpu, &mut draws);
        let mut ui = Document::new();
        let body = ui.body();
        ui.set_style(body, "margin: 0; background: #000");
        Self { ui, draws, gpu }
    }

    /// A place of this size in a sheet that has come so far, with a ribbon in it as the window lays it there.
    fn sheet(&mut self, [wide, high]: [u32; 2], scale: f64) -> NodeId {
        let sheet = match self.ui.query_all(".sheet").unwrap()[..] {
            [] => {
                let (sheet, place, body) = (self.ui.create(Tag::Div), self.ui.create(Tag::Div), self.ui.body());
                self.ui.toggle_class(sheet, "sheet", true);
                self.ui.append(body, sheet);
                self.ui.append(sheet, place);
                super::lies(&mut self.ui, place, "looks", Words::Beside);
                sheet
            }
            [sheet, ..] => sheet,
        };
        let place = self.ui.children(sheet)[0];
        self.ui
            .set_style(sheet, format!("position: absolute; inset: 0 auto auto 0; transform: scale({scale})").as_str());
        self.ui.set_style(place, format!("position: relative; width: {wide}px; height: {high}px").as_str());
        self.ui.children(place)[0]
    }

    /// Whether the processor draws, as the kit says it.
    fn slow(&self, software: bool) {
        let mut card = (*self.gpu.info).clone();
        card.software = software;
        drawn_by(&card);
    }

    fn lays(&mut self, member: &str, words: &str, size: [u32; 2]) -> NodeId {
        let (it, body) = (self.ui.create(Tag::Div), self.ui.body());
        self.stands(it, 0, member, words, size);
        self.ui.append(body, it);
        it
    }

    fn stands(&mut self, it: NodeId, top: usize, member: &str, words: &str, [wide, high]: [u32; 2]) {
        let words = if words.is_empty() { String::new() } else { format!(", {words}") };
        let style = format!(
            "position: absolute; left: 0; top: {top}px; width: {wide}px; height: {high}px; \
             background: #0b0b0c paint(ribbon, \"{member}\"{words})"
        );
        self.ui.set_style(it, style.as_str());
    }

    fn drawn(&mut self, [wide, high]: [u32; 2], scale: f32) -> Image {
        self.ui.set_viewport(wide as f32, high as f32, scale);
        self.ui.update(0.0);
        crate::tests::drawn(&mut self.ui, &self.gpu, &mut self.draws)
    }
}

impl Alone {
    /// One picture as a window makes it, at this time in ms. Whether it asks for another one, and what was drawn for it.
    fn goes_on(&mut self, now: f64) -> (bool, FrameTimings) {
        // As a window does it: what is due, and who watches a size hears of it before it is drawn.
        self.ui.begin_layout_batch();
        let more = self.ui.update(now);
        self.ui.run_callbacks();
        self.ui.finish_layout(|_| ());
        self.ui.scene(&self.gpu, &mut self.draws);
        let (size, scale, ground) = (self.ui.viewport, self.ui.scale, self.ui.canvas_color());
        let (scene, fonts) = self.ui.last_frame();
        let [w, h] = [size.w, size.h].map(|it| (it * scale) as u32);
        self.draws.render_offscreen(&self.gpu, scene, fonts, w, h, scale, ground);
        (more || self.ui.animating(), self.draws.frame_timings())
    }

    /// How many ribbons are kept, seen or not, and their bytes.
    fn keeps(&self) -> (u32, u64) {
        let it = self.draws.memory(0);
        (it.shown.count + it.hidden.count, it.shown.total() + it.hidden.total())
    }
}

/// Its program is made beside the window. This waits until this card has it.
pub fn made(gpu: &Gpu, draws: &mut Renderer) {
    super::knows();
    let its = super::numbers::member("looks").unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let image = lies((gpu, draws), its, [96.0, 96.0], 1.0, Words::Nowhere, 0.0);
        if coloured(&image) > 500 {
            return;
        }
        assert!(std::time::Instant::now() < end, "its program never came");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The same for a window, whose head of the settings has it then.
pub fn comes(s: &mut crate::tests::Screen) {
    comes_to(s, ".set-head > .ribbon");
}

pub fn comes_to(s: &mut crate::tests::Screen, place: &str) {
    super::knows();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        s.frame();
        let [x, y, wide, high] = s.rect(s.one(place)).map(|it| (it * s.window.ui.scale) as u32);
        let image = s.image();
        let all = (y..y + high).flat_map(|y| (x..x + wide).map(move |x| (x, y)));
        if all.filter(|(x, y)| colour(image.pixel(*x, *y))).count() > 2_000 {
            return s.run(300.0);
        }
        assert!(std::time::Instant::now() < end, "it never came");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn colour(it: Rgba8) -> bool {
    let it = it.rgb().0;
    it.iter().max().unwrap() - it.iter().min().unwrap() > 40
}

/// How many dots are no grey.
fn coloured(image: &Image) -> usize {
    image.pixels.iter().filter(|it| colour(**it)).count()
}

/// The mean of each eight by eight dots.
fn coarse(image: &Image) -> (usize, Vec<[f32; 3]>) {
    let (wide, high) = (image.width / 8, image.height / 8);
    let mean = |n: u32| {
        let dots = (0..64).map(|k| image.pixel(n % wide * 8 + k % 8, n / wide * 8 + k / 8).rgb().0);
        dots.fold([0.0; 3], |all, it| std::array::from_fn(|c| all[c] + f32::from(it[c]) / 64.0))
    };
    (wide as usize, (0..wide * high).map(mean).collect())
}

/// `members.png` is the 36 pictures of the drawing, each eight by eight dots of them as one: a head, a card and a sign in a
/// row, and a row for each member. Of the lines each has a beginning and a light of its own from `sin` of something large, and
/// that is another number on another card. So those may be further away, and still nearer than any other member is.
#[test]
fn every_ribbon_is_that_of_the_drawing() {
    use stencil_image::{Format, Limits, decode};
    let drawing = decode(Format::Png, include_bytes!("members.png"), Limits::EMBEDDED).unwrap();
    let mut it = Alone::new();
    let mut wrong = vec![];
    for (row, (member, its)) in MEMBERS.iter().enumerate() {
        let mut left = 0;
        for (words, size) in PLACES {
            let node = it.lays(member, words, size);
            let image = it.drawn(size, 1.0);
            it.ui.remove(node);
            keeps(&format!("ribbon-{member}-{}", size[0]), &image);
            let (wide, is) = coarse(&image);
            let far = |row: usize| {
                let far = is.iter().enumerate().map(|(n, is)| {
                    let at = (row * 18 + n / wide) * drawing.width as usize + left + n % wide;
                    let wants = drawing.pixels[at].rgb().0;
                    (0..3).map(|c| (is[c] - f32::from(wants[c])).abs()).fold(0.0, f32::max)
                });
                let far: Vec<f32> = far.collect();
                (far.iter().sum::<f32>() / far.len() as f32, far.iter().copied().fold(0.0, f32::max))
            };
            let (mean, most) = far(row);
            let next = far((row + 1) % MEMBERS.len()).0;
            let says =
                format!("{member} {}: {mean:.2} in the mean, {most:.0} at the most, {next:.0} to the next", size[0]);
            println!("{says}");
            let may = if its.hand == Hand::Lines { (8.0, 128.0) } else { (1.0, 16.0) };
            if mean > may.0 || most > may.1 || next < mean * 2.0 {
                wrong.push(says);
            }
            left += wide;
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `NOVA_PICTURES=<folder>`.
fn keeps(name: &str, image: &Image) {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    stencil_image::write_png(&folder.join(format!("{name}.png")), image.width, image.height, &image.pixels).unwrap();
}

/// A ribbon comes with its colours, and not the plain ground that stands there while its program is made.
#[cfg_attr(not(windows), expect(dead_code, reason = "for the test of the finished shaders"))]
pub fn has_its_colours() {
    <Ribbon as Plugin>::register();
    let gpu = Gpu::new().unwrap();
    let mut draws = Renderer::new(&gpu);
    made(&gpu, &mut draws);
    let mut it = Alone { ui: Document::new(), draws, gpu };
    it.lays("files", "", [96, 96]);
    let image = it.drawn([96, 96], 1.0);
    let green = image.pixels.iter().filter(|it| it.rgb().0[1] > it.rgb().0[0].saturating_add(40)).count();
    assert!(green > 500, "{green} dots of its colour");
}

/// The longest row of dots of one and the same colour, of all rows where the ribbon goes over into the ground.
fn longest_run(image: &Image, rows: std::ops::Range<u32>) -> u32 {
    let mut most = 0;
    for y in rows {
        let mut run = 1;
        for x in 1..image.width {
            run = if image.pixel(x, y) == image.pixel(x - 1, y) { run + 1 } else { 1 };
            most = most.max(run);
        }
    }
    most
}

/// The dark looks have few steps between two greys, and a slow change shows each of them as an edge. Grain hides them: no two
/// steps are far from each other, and none is large. The control is the same ribbon without its grain.
#[test]
fn a_ribbon_that_fades_shows_no_steps() {
    let gpu = crate::tests::gpu();
    let mut draws = Renderer::new(&gpu);
    made(&gpu, &mut draws);
    let mut wrong = vec![];
    for (name, member) in MEMBERS {
        for scale in [1.0, 2.0] {
            let mut run = |grain: f64| {
                let member = Member { grain: member.grain * grain, ..member };
                let image = lies((&gpu, &mut draws), member, [764.0, 148.0], scale, Words::Beside, 0.0);
                (longest_run(&image, 0..image.height), image)
            };
            let (with, image) = run(1.0);
            let (without, _) = run(0.0);
            println!("{name} at {scale}: {with} dots of one colour in a row, {without} without its grain");
            if with > 24 || without < 100 {
                wrong.push(format!("{name} at {scale}: {with}, and {without} without its grain"));
            }
            // Where words stand the ground is even: no dot is more than so many steps from the one beside it.
            let step = |x: u32, y: u32| {
                let (a, b) = (image.pixel(x, y).rgb().0, image.pixel(x + 1, y).rgb().0);
                a.iter().zip(b).map(|(a, b)| a.abs_diff(b)).max().unwrap()
            };
            let most = (0..image.height).flat_map(|y| (0..image.width / 6).map(move |x| (x, y)));
            let most = most.map(|(x, y)| step(x, y)).max().unwrap();
            println!("{name} at {scale}: a step of {most} where words stand");
            if most > 20 {
                wrong.push(format!("{name} at {scale}: a step of {most} beside another dot where words stand"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What lies on it changes, it moves by whole dots, and time goes by: nothing of it is drawn again, and it asks for nothing.
#[test]
fn a_ribbon_is_drawn_once_and_then_kept() {
    let mut it = Alone::new();
    let ribbon = it.lays("looks", "\"beside\"", [764, 148]);
    // Not at 0: from there to anywhere else the kit draws it once more, for it tells 0 from -0.
    it.stands(ribbon, 5, "looks", "\"beside\"", [764, 148]);
    let (words, body) = (it.ui.create(Tag::Div), it.ui.body());
    it.ui.append(body, words);
    let says = |it: &mut Alone, n: usize| {
        let style = format!("position: absolute; left: {n}px; top: 90px; width: 40px; height: 20px; background: white");
        it.ui.set_style(words, style.as_str());
    };
    says(&mut it, 0);
    it.ui.set_viewport(1000.0, 400.0, 2.0);
    let (_, first) = it.goes_on(0.0);
    assert_eq!(first.canvases, 1, "the ribbon alone has a picture of its own");
    it.goes_on(16.0);
    for n in 1..20 {
        let now = 16.0 + n as f64 * 16.0;
        says(&mut it, n * 3);
        if n > 10 {
            it.stands(ribbon, n, "looks", "\"beside\"", [764, 148]);
        }
        let (_, after) = it.goes_on(now);
        assert_eq!(after.canvases, 0, "picture {n} drew the ribbon again");
        assert!(after.passes > 0 && !after.unchanged, "picture {n} drew nothing, so it says nothing");
    }
    for n in 1..6 {
        let (more, after) = it.goes_on(1_000.0 * n as f64);
        assert!(!more, "it asks for another picture");
        assert_eq!(after.canvases, 0);
    }
    assert_eq!(it.ui.next_timer_due(), None, "nor for one later");
}

/// The settings open for the first time, and nothing that makes a program has its turn yet: each picture comes without it, and
/// the head has its plain ground. Then the ribbon comes over that ground, slowly, and at once for who wants less motion.
#[test]
fn no_picture_waits_for_the_first_ribbon() {
    first(false);
}

#[test]
fn the_first_ribbon_comes_at_once_for_who_wants_less_motion() {
    first(true);
}

fn first(less: bool) {
    let pool = stencil_thread::pool(stencil_thread::Qos::User);
    let (open, gate) = std::sync::mpsc::sync_channel::<()>(0);
    let gate = std::sync::Arc::new(std::sync::Mutex::new(gate));
    let mut s = crate::tests::Screen::new();
    s.image();
    for _ in 0..pool.current_num_threads() {
        let gate = gate.clone();
        pool.spawn(move || drop(gate.lock().map(|it| it.recv())));
    }
    s.window.ui.set_reduced_motion(less);
    s.general();
    let head = |s: &mut crate::tests::Screen| {
        let [x, y, wide, high] = s.rect(s.one(".set-head > .ribbon")).map(|it| it as u32);
        let image = s.image();
        // Without its edge and its corners, and without the cross.
        let all = (y + 40..y + high - 16).flat_map(|y| (x + wide / 2..x + wide - 16).map(move |x| (x, y)));
        all.map(|(x, y)| image.pixel(x, y).rgb().0).collect::<Vec<_>>()
    };
    let far =
        |all: &[[u8; 3]]| all.iter().filter(|it| it.iter().max().unwrap() - it.iter().min().unwrap() > 40).count();
    for n in 0..40 {
        s.frame();
        assert_eq!(far(&head(&mut s)), 0, "picture {n} made it");
    }
    assert!(head(&mut s).iter().all(|it| *it == [0x0b, 0x0b, 0x0c]), "it has not its plain ground");
    drop(open);
    let mut seen = vec![];
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while seen.len() < 20 {
        assert!(std::time::Instant::now() < end, "it never came");
        s.frame();
        let light = head(&mut s).iter().map(|it| u64::from(it[0])).sum::<u64>();
        if !seen.is_empty() || light > 0x0b * head(&mut s).len() as u64 {
            seen.push(light);
        } else {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    println!("{seen:?}");
    assert!(far(&head(&mut s)) > 2_000);
    assert_eq!(seen[0] == seen[19], less, "slowly, and at once for who wants less motion: {seen:?}");
}

/// It has a node of its own, and what is kept goes with that: also when what it lay in stays.
#[test]
fn what_is_kept_of_a_ribbon_goes_with_it() {
    let mut it = Alone::new();
    let ribbon = it.lays("looks", "\"beside\"", [764, 148]);
    it.ui.set_viewport(1000.0, 400.0, 2.0);
    it.goes_on(0.0);
    it.goes_on(16.0);
    let (many, bytes) = it.keeps();
    println!("one head at 2 keeps {} KB, {:?}", bytes / 1024, it.draws.memory(4).largest);
    assert_eq!(many, 1);
    let dots = 764 * 148 * 4 * 4;
    assert!(bytes <= dots * 5 / 4, "{bytes} bytes for {dots}");
    it.ui.remove(ribbon);
    it.goes_on(32.0);
    it.goes_on(48.0);
    assert_eq!(it.keeps(), (0, 0));
}

/// A window that is pulled larger draws it anew for each size, and not finely before it rests. Then once more, and no more.
#[test]
fn while_it_is_pulled_larger_it_is_drawn_less_finely() {
    let mut it = Alone::new();
    let ribbon = it.lays("web", "", [400, 148]);
    it.ui.set_viewport(1000.0, 400.0, 1.0);
    it.goes_on(0.0);
    let mut now = 0.0;
    for wide in [410, 420, 430] {
        now += 16.0;
        it.stands(ribbon, 0, "web", "", [wide, 148]);
        assert_eq!(it.goes_on(now).1.canvases, 1, "at {wide}");
    }
    assert_eq!(it.goes_on(now + 16.0).1.canvases, 0);
    let mut finely = 0;
    while let Some(due) = it.ui.next_timer_due() {
        assert!(due < now + 2.0 * RESTS, "it asks and asks");
        finely += it.goes_on(due + 1.0).1.canvases;
    }
    assert_eq!(finely, 1, "once it rests, and never again");
}

/// Without a graphics card, and seen over Remote Desktop, each drawing takes long or has to be sent. While the window is pulled it
/// keeps the picture that it has, as large as its place is, and is drawn once when that is over.
#[test]
fn without_a_card_it_keeps_its_picture_while_it_is_pulled() {
    for (what, software) in [("no card", true), ("from afar", false)] {
        let mut it = Alone::new();
        it.slow(software);
        it.ui.set_reduced_transparency(!software);
        it.ui.set_viewport(1000.0, 400.0, 1.0);
        let ribbon = it.sheet([700, 148], 1.0);
        assert_eq!(it.goes_on(0.0).1.canvases, 1);
        let mut now = 16.0;
        it.goes_on(now);
        for (n, wide) in (710..=800).step_by(10).chain((640..=790).rev().step_by(10)).enumerate() {
            now += 16.0;
            it.sheet([wide, 140 + n as u32], 1.0);
            assert_eq!(it.goes_on(now).1.canvases, 0, "{what}: drawn at {wide}");
            let at = it.ui.rect(ribbon).raw();
            let off = (at.w - wide as f32).abs() + (at.h - 140.0 - n as f32).abs() + at.x.abs() + at.y.abs();
            assert!(off < 0.1, "{what}: {at:?} at {wide}");
        }
        let mut once = 0;
        while let Some(due) = it.ui.next_timer_due() {
            assert!(due < now + 2.0 * RESTS, "{what}: it asks and asks");
            once += it.goes_on(due + 1.0).1.canvases;
        }
        assert_eq!(once, 1, "{what}: once it rests, and never again");
        let size = it.ui.box_size(ribbon);
        assert_eq!([size.w, size.h], [640.0, 165.0], "{what}: drawn for the size that it has now");
        assert_eq!(it.goes_on(now + 5_000.0).1.canvases, 0);
    }
}

/// A sheet that is opened by the pointer grows by a hair until it is there. The ribbon in it is drawn for the size that it ends at,
/// once.
#[test]
fn a_ribbon_in_a_sheet_that_opens_is_drawn_once() {
    for software in [true, false] {
        let mut it = Alone::new();
        it.slow(software);
        it.ui.set_viewport(1000.0, 400.0, 1.0);
        let mut drawn = vec![];
        for (n, scale) in [0.997, 0.998, 0.9987, 0.9994, 0.9999, 1.0, 1.0].into_iter().enumerate() {
            it.sheet([733, 148], scale);
            drawn.push(it.goes_on(n as f64 * 16.0).1.canvases);
        }
        while let Some(due) = it.ui.next_timer_due() {
            drawn.push(it.goes_on(due + 1.0).1.canvases);
        }
        assert_eq!(drawn.iter().sum::<u32>(), 1, "without a card {software}: {drawn:?}");
    }
}

/// White words, and the grey ones of a second line in a head and on a card.
const INKS: [(&str, [u8; 3]); 3] = [("white", [0xf5; 3]), ("second", [0xcd; 3]), ("on a card", [0xb4; 3])];

fn against(ink: [u8; 3], paper: Rgba8) -> f64 {
    Rgb8(ink).contrast(paper.rgb())
}

/// The worst single dot of a box, in dots: x, y, wide, high.
fn worst(image: &Image, ink: [u8; 3], [x, y, wide, high]: [f64; 4]) -> f64 {
    let all = (y as u32..(y + high) as u32).flat_map(|y| (x as u32..(x + wide) as u32).map(move |x| (x, y)));
    all.map(|(x, y)| against(ink, image.pixel(x, y))).fold(f64::MAX, f64::min)
}

/// 4.5 to 1 at the worst single dot, at rest and turned under the pointer: at the left of a head and below on a card.
/// The control: on a card whose ribbon knows of no words it is less. On the plain ground it is 17 and more.
#[test]
fn words_can_be_read_on_every_ribbon() {
    let gpu = crate::tests::gpu();
    let mut draws = Renderer::new(&gpu);
    made(&gpu, &mut draws);
    let mut wrong = vec![];
    let mut nowhere = f64::MAX;
    for (name, member) in MEMBERS {
        for turned in [0.0, 1.0] {
            let mut image = |size: [f64; 2], words| lies((&gpu, &mut draws), member, size, 2.0, words, turned);
            let head = image([764.0, 148.0], Words::Beside);
            let narrow = image([440.0, 148.0], Words::Below(64.0));
            let card = image([232.0, 148.0], Words::Below(52.0));
            let invites = image([712.0, 260.0], Words::Below(76.0));
            let bare = image([232.0, 148.0], Words::Nowhere);
            for (what, image, ink, at) in [
                ("a head", &head, 1, [48.0, 168.0, 560.0, 96.0]),
                ("a narrow head", &narrow, 1, [48.0, 168.0, 784.0, 96.0]),
                ("a card", &card, 2, [28.0, 192.0, 408.0, 80.0]),
                ("a card that invites", &invites, 1, [48.0, 368.0, 1328.0, 108.0]),
            ] {
                let is = worst(image, INKS[ink].1, at);
                println!("{name}, {what}, turned {turned}: {is:.2} for the {} words", INKS[ink].0);
                if is < 4.5 {
                    wrong.push(format!("{name}, {what}, turned {turned}: {is:.2}"));
                }
            }
            nowhere = nowhere.min(worst(&bare, INKS[2].1, [28.0, 192.0, 408.0, 80.0]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(
        nowhere < 4.5,
        "without a place for words they can be read as well ({nowhere:.2}), so this test sees nothing"
    );
    assert!(against(INKS[0].1, Rgba8([0x0b, 0x0b, 0x0c, 255])) >= 17.0);
}

/// One ribbon without a window around it.
fn lies(
    (gpu, draws): (&Gpu, &mut Renderer),
    member: Member,
    [wide, high]: [f64; 2],
    scale: f64,
    words: Words,
    turned: f64,
) -> Image {
    let rows =
        record(member, &Ask { wide, high, scale, ground: GROUND, words, turned, samples: 2.0, own: None, whole: 1.0 });
    let mut scene = Scene::new(Rgba8([0, 0, 0, 255]));
    scene.fill(Rect::new(0.0, 0.0, wide as f32, high as f32), Radii::ZERO, &filled(&rows));
    let [w, h] = [wide, high].map(|it| (it * scale) as u32);
    draws.render_to_image(gpu, &scene, &mut Document::new().fonts, w, h, scale as f32, Rgba::BLACK)
}

/// Not a test: what the first ribbon of all takes, and what each takes that is drawn anew, with one, two and three samples along
/// each edge of a dot, and what the same picture takes without it. `Look: windows:window:test(what_a_ribbon_takes)` writes it down.
#[test]
#[ignore = "it only measures"]
fn what_a_ribbon_takes() {
    let gpu = crate::tests::gpu();
    // A green test at GitHub keeps no words, only pictures and what lies beside them.
    let mut told = String::new();
    let mut says = |it: String| {
        println!("{it}");
        told.push_str(&it);
        told.push('\n');
    };
    says(format!("{} over {}, by the processor: {}", gpu.info.name, gpu.info.backend, gpu.info.software));
    let mut draws = Renderer::new(&gpu);
    let mut fonts = Document::new().fonts;
    let its = super::numbers::member("looks").unwrap();
    for what in ["with its program", "after that"] {
        let begins = std::time::Instant::now();
        lies((&gpu, &mut draws), its, [96.0, 96.0], 1.0, Words::Nowhere, 0.0);
        says(format!("the first ribbon {what}: {:.1} ms", begins.elapsed().as_secs_f64() * 1000.0));
    }
    // It is made beside the window, and until then nothing is drawn.
    made(&gpu, &mut draws);
    for (name, [wide, high]) in [("card", [232.0, 148.0]), ("head", [764.0, 148.0]), ("first start", [1160.0, 320.0])] {
        for scale in [1.0, 2.0] {
            let mut ms = |fills: Option<(Member, f64, f64)>| {
                let mut all: Vec<f64> = (0..7)
                    .map(|n| {
                        let mut scene = Scene::new(Rgba8([n, 0, 0, 255]));
                        if let Some((member, samples, whole)) = fills {
                            // Each a hair further turned, or the kit sees that it has it already.
                            let turned = f64::from(n) / 1000.0;
                            let words = Words::Beside;
                            let ask =
                                Ask { wide, high, scale, ground: GROUND, words, turned, samples, own: None, whole };
                            let ribbon = filled(&record(member, &ask));
                            scene.fill(Rect::new(0.0, 0.0, wide as f32, high as f32), Radii::ZERO, &ribbon);
                        }
                        let [w, h] = [wide, high].map(|it| (it * scale) as u32);
                        let begins = std::time::Instant::now();
                        draws.render_to_image(&gpu, &scene, &mut fonts, w, h, scale as f32, Rgba::BLACK);
                        begins.elapsed().as_secs_f64() * 1000.0
                    })
                    .collect();
                all.sort_by(f64::total_cmp);
                all[3]
            };
            let without = ms(None);
            for (member, its) in MEMBERS.iter().filter(|it| ["looks", "files", "services", "passwords"].contains(&it.0))
            {
                let takes = [1.0, 2.0, 3.0].map(|samples| ms(Some((*its, samples, 1.0))) - without);
                says(format!("{name} at {scale}, {member}: {takes:.1?} ms, and the picture without it {without:.1}"));
                let half = ms(Some((*its, 3.0, 0.5))) - without;
                says(format!("  half of it, with three: {half:.1} ms"));
            }
        }
    }
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        std::fs::write(std::path::Path::new(&folder).join("what-a-ribbon-takes.txt"), told).unwrap();
    }
}

/// Not a test: the settings open for the first time after a start, on a screen of two dots for a px. How long the longest picture
/// takes the thread of the windows with the program made in it, as it was (`before`), beside it (`now`), and with a plain ground in
/// place of the ribbon (`without`), by turns; when the ribbon is there; and how long the pictures take while the window is pulled. On
/// a Mac setup ran `nova-window shaders` before, and Windows brings the finished ones.
/// `Look: windows:window:test(what_the_first_ribbon_takes)`.
#[test]
#[ignore = "it only measures"]
fn what_the_first_ribbon_takes() {
    // The folder of the kit can be named once in a program, so each is a program of its own.
    const DOES: &str = "NOVA_TEST_FIRST_RIBBON";
    if let Ok(does) = std::env::var(DOES) {
        let (does, dir) = does.split_once(' ').unwrap();
        return opens_once(does, std::path::Path::new(dir).join("this"));
    }
    let dir = tempfile::tempdir().unwrap();
    let runs = |does: &str| {
        let mut me = std::process::Command::new(std::env::current_exe().unwrap());
        me.args(["--exact", "ribbon::tests::what_the_first_ribbon_takes", "--ignored", "--nocapture"]);
        let said = me.env(DOES, format!("{does} {}", dir.path().display())).output().unwrap();
        let words = String::from_utf8_lossy(&said.stdout).into_owned();
        assert!(said.status.success(), "{words}{}", String::from_utf8_lossy(&said.stderr));
        words
            .lines()
            .filter_map(|it| it.split_once("took "))
            .map(|it| format!("{does}: {}\n", it.1))
            .collect::<String>()
    };
    if cfg!(target_os = "macos") {
        runs("makes");
    }
    let told: String = ["before", "now", "without"].repeat(4).into_iter().map(runs).collect();
    println!("{told}");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(std::path::Path::new(&folder).join("what-the-first-ribbon-takes.txt"), told).unwrap();
    }
}

fn opens_once(does: &str, dir: std::path::PathBuf) {
    use std::time::{Duration, Instant};
    #[cfg(windows)]
    assert!(std::fs::create_dir_all(&dir).is_ok() && crate::shaders::give(&dir));
    stencil_ui::gfx::set_shader_cache(dir);
    let wishes = stencil_ui::gfx::GpuOptions { never_msaa: true, ..Default::default() };
    if does == "makes" {
        return crate::shaders::make(wishes, true).unwrap();
    }
    if does == "without" {
        let plain = "fn paint_main(pr: Prim, p: vec2f, fp: vec2f) -> vec4f { return vec4f(0.0, 0.0, 0.0, 1.0); }";
        stencil_ui::gfx::register_paint(stencil_ui::gfx::PaintDesc { wgsl: plain.into(), ..super::program() });
    }
    let gpu = Gpu::with_options(wishes).unwrap();
    gpu.warm();
    gpu.warm_background();
    drawn_by(&gpu.info);
    let mut draws = Renderer::new(&gpu);
    let mut s = crate::tests::Screen::new();
    s.window.ui.set_viewport(1000.0, 800.0, 2.0);
    // One picture after the other as a screen shows them, and the ms that each took this thread.
    let mut picture = |s: &mut crate::tests::Screen| {
        let begins = Instant::now();
        s.frame();
        let ui = &mut s.window.ui;
        ui.scene(&gpu, &mut draws);
        let (size, scale, ground) = (ui.viewport, ui.scale, ui.canvas_color());
        let (scene, fonts) = ui.last_frame();
        let [w, h] = [size.w, size.h].map(|it| (it * scale) as u32);
        draws.render_offscreen(&gpu, scene, fonts, w, h, scale, ground);
        let takes = begins.elapsed();
        std::thread::sleep(Duration::from_millis(16).saturating_sub(takes));
        takes.as_secs_f64() * 1000.0
    };
    let longest = |all: &[f64]| all.iter().copied().fold(0.0, f64::max);
    (0..20).for_each(|_| _ = picture(&mut s));
    if does == "before" {
        stencil_ui::gfx::register_paint(super::program());
    }
    s.general();
    let (begins, mut all, mut there) = (Instant::now(), vec![], None);
    while begins.elapsed() < Duration::from_secs(3) {
        all.push(picture(&mut s));
        if super::ready() {
            there.get_or_insert(begins.elapsed().as_secs_f64() * 1000.0);
        }
    }
    println!(
        "took {:.1} ms for the longest picture, and the ribbon was there after {:.0} ms",
        longest(&all),
        there.unwrap()
    );
    let ribbon = s.one(".set-head > .ribbon");
    if does == "before" {
        s.window.ui.unobserve_size(ribbon);
    }
    let (begins, mut all) = (Instant::now(), vec![]);
    for n in 1..=30 {
        s.window.ui.set_viewport(1000.0 - 6.0 * n as f32, 800.0, 2.0);
        all.push(picture(&mut s));
    }
    // What the graphics still have to do is waited for here.
    s.window.ui.scene(&gpu, &mut draws);
    let (scene, fonts) = s.window.ui.last_frame();
    draws.render_to_image(&gpu, scene, fonts, 820 * 2, 1600, 2.0, Rgba::BLACK);
    let pulled = begins.elapsed().as_secs_f64() * 1000.0;
    println!(
        "took {:.1} ms for the longest picture while it is pulled, and {pulled:.0} ms for 30 of them",
        longest(&all)
    );
}

/// The head of the settings, as it stands in the window: in all four looks, narrow and wide, its words and its cross.
#[test]
fn the_head_of_the_settings_can_be_read_in_every_look() {
    let mut s = crate::tests::Screen::new();
    let mut wrong = vec![];
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| d.set("frame", look.key()));
        for (wide, high) in [(480.0, 660.0), (860.0, 900.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.general();
            s.run(600.0);
            comes(&mut s);
            let ribbon = s.one(".set-head > .ribbon");
            let [_, _, across, tall] = s.rect(ribbon);
            assert!(across > 400.0 && tall == 148.0, "{across} by {tall} at {wide}");
            s.shot(&format!("settings-head-{}-{wide}", look.key()));
            let ink = |s: &crate::tests::Screen, what: &str| {
                let style = &s.window.ui.node(s.one(what)).style().computed;
                style.color(Property::Color).to_rgba8().rgb().0
            };
            let (words, sign) = (ink(&s, ".set-head h2"), ink(&s, "#settings-close"));
            let places = [(".set-head h2", words, 4.5), ("#settings-close", sign, 3.0)];
            let boxes = places.map(|(what, ..)| s.rect(s.one(what)).map(|it| f64::from(it) * 2.0));
            let hidden = places.map(|(what, ..)| s.one(what));
            hidden.iter().for_each(|it| s.window.ui.set_style(*it, "visibility: hidden"));
            s.run(100.0);
            let image = s.image();
            for ((what, ink, least), at) in places.into_iter().zip(boxes) {
                let is = worst(&image, ink, at);
                println!("{} at {wide}: {what} has {is:.2}", look.name());
                if is < least {
                    wrong.push(format!("{} at {wide}: {what} has {is:.2}", look.name()));
                }
            }
            s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
            s.run(400.0);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Only what the drawing gave one has a ribbon, and a window too low for it and the page has a head as before.
#[test]
fn a_low_window_and_the_other_pages_keep_their_plain_head() {
    let mut s = crate::tests::Screen::new();
    s.window.ui.set_viewport(860.0, 900.0, 2.0);
    s.general();
    s.run(600.0);
    let tall = |s: &mut crate::tests::Screen| s.rect(s.one(".set-head"))[3];
    assert_eq!(tall(&mut s), 148.0);
    s.window.ui.set_viewport(860.0, 440.0, 2.0);
    s.run(600.0);
    assert!(tall(&mut s) < 64.0, "{}", tall(&mut s));
    assert!(s.all(".set-head > .ribbon").iter().all(|it| s.rect(*it)[3] == 0.0));
    s.window.ui.set_viewport(860.0, 900.0, 2.0);
    crate::control::open(&mut s.window.nova, crate::control::List::Connected);
    s.run(600.0);
    assert!(s.all(".set-head > .ribbon").is_empty() && tall(&mut s) < 64.0);
}

/// The middle of what one sees of the white sign on this picture, in px of the window: between the outermost edges, each as far
/// as its last dot is covered.
fn seen_middle(image: &Image, scale: f32) -> [f32; 2] {
    let light = |x: u32, y: u32| f32::from(image.pixel(x, y).rgb().0[1]) / 245.0;
    let side = |long: u32, wide: u32, at: &dyn Fn(u32, u32) -> f32| {
        let line = |n: u32| (0..wide).map(|k| at(n, k)).fold(0.0, f32::max);
        let first = (0..long).find(|n| line(*n) > 0.1).expect("a sign");
        let last = (0..long).rev().find(|n| line(*n) > 0.1).unwrap();
        ((first + 1) as f32 - line(first).min(1.0) + last as f32 + line(last).min(1.0)) / 2.0 / scale
    };
    [side(image.width, image.height, &light), side(image.height, image.width, &|y, x| light(x, y))]
}

/// The sign of each member in the drawing. That of the start is Nova's own face, which is no drawing of the set.
const SIGNS: [(&str, Option<Icon>); 12] = [
    ("start", None),
    ("looks", Some(Icon::Half)),
    ("agents", Some(Icon::Cell)),
    ("skills", Some(Icon::Zap)),
    ("routines", Some(Icon::Clock)),
    ("files", Some(Icon::Folder)),
    ("web", Some(Icon::Globe)),
    ("computers", Some(Icon::Macbook)),
    ("services", Some(Icon::Plug)),
    ("letters", Some(Icon::Inbox)),
    ("passwords", Some(Icon::Key)),
    ("memory", Some(Icon::Brain)),
];

/// Where a sign floats: how large the card is, how large the sign, and how far down its middle.
const CARDS: [([f32; 2], f32, f32); 2] = [([232.0, 148.0], 40.0, 42.0), ([712.0, 260.0], 72.0, 88.0)];

/// A card over all of the window with this sign on it, and with the ribbon where one is wanted.
fn carries(s: &mut crate::tests::Screen, (member, sign): (&str, Option<Icon>), card: usize, ribbon: bool) -> NodeId {
    use crate::signs::{self, Form, Mood};
    let ([wide, high], size, down) = CARDS[card];
    let ui = &mut s.window.ui;
    let (place, body) = (ui.create(Tag::Div), ui.body());
    let style = format!(
        "position: fixed; z-index: 99; inset: 0 auto auto 0; width: {wide}px; height: {high}px; \
         background: #0b0b0c; --face-white: #f5f5f5; --ground: #0b0b0c"
    );
    ui.set_style(place, style.as_str());
    ui.toggle_class(place, "alone-on-it", true);
    ui.append(body, place);
    if ribbon {
        let under = ui.create(Tag::Div);
        ui.set_style(under, "position: absolute; inset: 0");
        ui.append(place, under);
        super::lies(ui, under, member, Words::Below([52.0, 76.0][card]));
    }
    let over = ui.create(Tag::Div);
    ui.append(place, over);
    match sign {
        Some(sign) => _ = super::floats(ui, over, sign, size, down),
        None => {
            let at = super::floating(ui, over, size, down, [0.0; 2]);
            signs::face(ui, at, Mood::Rest, ("white", Form::Soft), size as u32);
        }
    }
    place
}

/// Each of the twelve signs of the drawing, at 100, 125 and 200 percent, on a card and on one that invites: what one sees of it
/// stands with its middle at 73% of the width and as far down as it is to be, at most half a point off.
#[test]
fn a_sign_stands_over_its_ribbon_with_the_middle_of_what_one_sees() {
    assert_eq!(SIGNS.map(|it| it.0), MEMBERS.map(|it| it.0), "each member has its sign");
    let mut s = crate::tests::Screen::new();
    let mut wrong = vec![];
    for of in SIGNS {
        for (card, ([wide, high], size, down)) in CARDS.into_iter().enumerate() {
            let place = carries(&mut s, of, card, false);
            for scale in [1.0, 1.25, 2.0] {
                s.window.ui.set_viewport(wide, high, scale);
                s.run(300.0);
                let image = s.image();
                keeps(&format!("floats-{}-{size}-{scale}", of.0), &image);
                let [x, y] = seen_middle(&image, scale);
                let off = [x - wide * 0.73, y - down];
                println!("{}, {size} at {scale}: {off:.2?}", of.0);
                if off.iter().any(|it| it.abs() > 0.5) {
                    wrong.push(format!("{}, {size} at {scale}: {off:.2?}", of.0));
                }
            }
            s.window.ui.remove(place);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Each sign stands out from its own ribbon, 3 to 1 or more along 80% of its edge.
#[test]
fn a_sign_stands_out_from_its_ribbon() {
    let mut s = crate::tests::Screen::new();
    let first = carries(&mut s, SIGNS[5], 1, true);
    comes_to(&mut s, ".alone-on-it");
    s.window.ui.remove(first);
    // The control: without its shadow the brightest silk swallows much of an edge.
    let bare = carries(&mut s, SIGNS[0], 1, true);
    s.window.ui.set_viewport(712.0, 260.0, 2.0);
    s.window.ui.style(s.one(".over-ribbon")).text(Property::Filter, "none");
    s.run(600.0);
    let share = stands_out(&mut s) * 100.0;
    println!("start without its shadow: {share:.0}%");
    assert!(share < 80.0, "{share:.0}% without its shadow, so this test sees nothing");
    s.window.ui.remove(bare);
    let mut wrong = vec![];
    for of in SIGNS {
        for (card, ([wide, high], size, _)) in CARDS.into_iter().enumerate() {
            let place = carries(&mut s, of, card, true);
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(600.0);
            s.shot(&format!("over-{}-{size}", of.0));
            assert!(coloured(&s.image()) > 500 || ["computers", "passwords", "memory"].contains(&of.0), "no ribbon");
            let share = stands_out(&mut s) * 100.0;
            println!("{}, {size}: {share:.0}%", of.0);
            if share < 80.0 {
                wrong.push(format!("{}, {size}: {share:.0}%", of.0));
            }
            s.window.ui.remove(place);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// How much of the edge of the sign stands out 3 to 1 or more from the dots just beside it, its shadow among them.
fn stands_out(s: &mut crate::tests::Screen) -> f64 {
    let sign = s.one(".over-ribbon");
    let [x, y, wide, high] = s.rect(sign).map(|it| (it * 2.0) as u32);
    let is = s.image();
    // In another colour one sees which dots are the sign's.
    let drawing = s.window.ui.children(sign)[0];
    s.window.ui.style(drawing).text(Property::Color, "#ff00ff");
    s.run(100.0);
    let marked = s.image();
    s.window.ui.style(drawing).text(Property::Color, "#f5f5f5");
    let its = |x: u32, y: u32| {
        let (is, marked) = (is.pixel(x, y).rgb().0, marked.pixel(x, y).rgb().0);
        (0..3).any(|c| is[c].abs_diff(marked[c]) > 24)
    };
    let (mut all, mut clear) = (0, 0);
    for (x, y) in (y - 4..y + high + 4).flat_map(|y| (x - 4..x + wide + 4).map(move |x| (x, y))) {
        if !its(x, y) && [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)].iter().any(|it| its(it.0, it.1)) {
            all += 1;
            clear += u32::from(against(INKS[0].1, is.pixel(x, y)) >= 3.0);
        }
    }
    assert!(all > 100, "{all} dots of an edge");
    f64::from(clear) / f64::from(all)
}

/// An empty Library invites: one card on the ribbon of files with its sign over it, in all four looks, narrow and wide. Its words
/// can be read, its sign stands out along 80% of its edge, and it takes no more room than there is. One press begins something.
#[test]
fn an_empty_library_invites_on_its_ribbon() {
    let mut s = crate::tests::Screen::new();
    crate::control::to(&mut s.window.nova, nova_desk::Where::Library);
    s.until("it is known that there is nothing", |s| !s.all(".invites").is_empty());
    let mut wrong = vec![];
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| d.set("frame", look.key()));
        for (wide, high) in [(480.0, 660.0), (860.0, 900.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.over_nothing();
            s.run(600.0);
            comes_to(&mut s, ".invites > .ribbon");
            assert_eq!(s.all(".ribbon").len(), 1, "one page, one ribbon");
            s.shot(&format!("invites-library-{}-{wide}", look.key()));
            assert!(!s.window.ui.animating(), "it asks for pictures at rest");
            let [left, top, across, tall] = s.rect(s.one(".invites"));
            assert!(tall == 260.0 && left >= 0.0 && left + across <= wide, "{left}, {across} by {tall} at {wide}");
            let sign = s.rect(s.one(".over-ribbon"));
            assert!((sign[1] + 36.0 - top - 88.0).abs() < 3.0, "its sign at {} in a card at {top}", sign[1]);
            let share = stands_out(&mut s);
            println!("{} at {wide}: the sign along {:.0}%", look.name(), share * 100.0);
            if share < 0.8 {
                wrong.push(format!("{} at {wide}: the sign along {:.0}%", look.name(), share * 100.0));
            }
            let words = [".invites h2", ".invites p"].map(|what| {
                let node = s.one(what);
                let ink = s.window.ui.node(node).style().computed.color(Property::Color).to_rgba8().rgb().0;
                (what, node, ink, s.rect(node).map(|it| f64::from(it) * 2.0))
            });
            assert!(words.iter().all(|it| it.3[1] / 2.0 > f64::from(sign[1] + sign[3])), "words under the sign");
            words.iter().for_each(|it| s.window.ui.set_style(it.1, "visibility: hidden"));
            s.run(100.0);
            let image = s.image();
            for (what, node, ink, at) in words {
                let is = worst(&image, ink, at);
                println!("{} at {wide}: {what} has {is:.2}", look.name());
                if is < 4.5 {
                    wrong.push(format!("{} at {wide}: {what} has {is:.2}", look.name()));
                }
                s.window.ui.set_style(node, "");
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    s.press(".invites .act");
    s.run(300.0);
    let is = s.window.nova.desk.front();
    assert!(matches!(is, nova_desk::View::New(_)), "{is:?}");
}

/// How bright it is over its ground, all dots together.
fn light(image: &Image) -> f64 {
    let ground = f64::from(super::GROUND & 255);
    image.pixels.iter().map(|it| it.rgb().0.iter().map(|c| (f64::from(*c) - ground).max(0.0)).sum::<f64>()).sum()
}

/// In the first set up one sees by it how far one is. In every hand strand after strand comes, and at the end it is the ribbon
/// that it is everywhere, to the dot.
#[test]
fn a_ribbon_grows_strand_by_strand_until_it_is_whole() {
    for of in ["start", "files", "services", "memory"] {
        let mut it = Alone::new();
        let place = it.lays(of, "", [1160, 320]);
        let whole = it.drawn([1160, 320], 1.0);
        let all = light(&whole);
        let mut had = 0.0;
        for step in 0..=5 {
            it.stands(place, 0, of, &format!("\"\", {}", f64::from(step) / 5.0), [1160, 320]);
            let image = it.drawn([1160, 320], 1.0);
            keeps(&format!("grows-{of}-{step}"), &image);
            let is = light(&image) / all;
            println!("{of}, {step} of 5: {:.0}% of its light", is * 100.0);
            match step {
                0 => assert!((0.03..0.35).contains(&is), "{of} begins with {is}"),
                5 => assert!(image.pixels == whole.pixels, "{of} is not whole at the end"),
                _ => assert!(is > had + 0.09, "{of}: nothing came with step {step}, {had} and then {is}"),
            }
            had = is;
        }
    }
}

/// A step draws it once, and then it rests as it does everywhere. Only one of its pictures is kept.
#[test]
fn a_ribbon_that_grows_is_drawn_once_for_each_step() {
    let mut it = Alone::new();
    let ribbon = it.lays("start", "\"\", 0", [1160, 320]);
    it.ui.set_viewport(1160.0, 400.0, 2.0);
    let mut now = 0.0;
    for step in 0..=5 {
        it.stands(ribbon, 5, "start", &format!("\"\", {}", f64::from(step) / 5.0), [1160, 320]);
        let mut drawn = 0;
        for _ in 0..8 {
            now += 16.0;
            drawn += it.goes_on(now).1.canvases;
        }
        assert_eq!(drawn, 1, "step {step}");
        let (more, _) = it.goes_on(now + 1_000.0);
        assert!(!more && it.ui.next_timer_due().is_none(), "it runs on after step {step}");
        assert_eq!(it.keeps().0, 1, "step {step}");
    }
}

/// Its program is made, and it has faded in. In the first set up there are only threads, too few to be counted.
fn there(s: &mut crate::tests::Screen) {
    super::knows();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !super::ready() {
        assert!(std::time::Instant::now() < end, "it never came");
        s.frame();
        s.image();
    }
    // Each window of a test has a card of its own, and that makes it once more.
    for _ in 0..40 {
        s.frame();
        s.image();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    s.run(900.0);
}

/// Each place that has one, with the page around it: the set up and the looks in the settings, a new tab, the first question, and an
/// empty Library.
fn each_place(mut does: impl FnMut(&mut crate::tests::Screen, &str, &str)) {
    use crate::tests::Screen;
    let mut s = Screen::new();
    s.until("the set up is known", |s| !s.all(".start-card").is_empty());
    does(&mut s, "1-a-new-tab", ".start-card > .ribbon");
    s.press("#settings");
    s.run(600.0);
    does(&mut s, "2-set-up", ".set-head > .ribbon");
    s.press("#list-general");
    s.run(600.0);
    does(&mut s, "3-appearance", ".set-head > .ribbon");
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        std::fs::write(data.join("agents.json"), "[]").unwrap();
    });
    s.until("the first question", |s| !s.all(".minute-ribbon > .ribbon > .pull").is_empty());
    does(&mut s, "4-first-question", ".minute-ribbon > .ribbon");
    let mut s = Screen::new();
    crate::control::to(&mut s.window.nova, nova_desk::Where::Library);
    s.until("it is known that there is nothing", |s| !s.all(".invites").is_empty());
    does(&mut s, "5-library", ".invites > .ribbon");
}

/// "Make sure it matches the color they're on": in each look the dark end of a ribbon is what it lies on. No dot is darker than it is
/// without the ribbon, and along the edge of its place nothing changes, so nowhere a rectangle stands out.
#[test]
fn the_dark_end_of_a_ribbon_is_what_it_lies_on_in_every_look() {
    let mut wrong = vec![];
    each_place(|s, name, place| {
        for look in nova_desk::Ground::ALL {
            s.window.nova.act(|d| d.set("frame", look.key()));
            for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
                s.window.ui.set_viewport(wide, high, 1.0);
                s.over_nothing();
                s.run(900.0);
                there(s);
                let [x, y, across, tall] = s.rect(s.one(place)).map(|it| it.round() as u32);
                let with = s.image();
                s.window.ui.set_style(s.one(place), "visibility: hidden");
                s.run(200.0);
                let without = s.image();
                s.window.ui.set_style(s.one(place), "");
                let change = |x: u32, y: u32| {
                    let (a, b) = (with.pixel(x, y).rgb().0, without.pixel(x, y).rgb().0);
                    std::array::from_fn::<_, 3, _>(|c| i16::from(a[c]) - i16::from(b[c]))
                };
                let all = || (y..y + tall).flat_map(|y| (x..x + across).map(move |x| (x, y)));
                let darker = all().filter(|(x, y)| change(*x, *y).iter().any(|it| *it < -3)).count();
                let edge = all().filter(|(a, b)| *a == x || *a == x + across - 1 || *b == y || *b == y + tall - 1);
                let edge = edge.flat_map(|(x, y)| change(x, y)).map(i16::abs).max().unwrap();
                println!("{name}, {} at {wide}: {darker} dots are darker, its edge by {edge}", look.name());
                if darker > 0 || edge > 6 {
                    wrong.push(format!("{name}, {} at {wide}: {darker} darker, {edge} at its edge", look.name()));
                }
            }
        }
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
