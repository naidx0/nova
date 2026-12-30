use super::*;
use stencil_effects::glyph::DocumentGlyphEffects;
use stencil_ui::{
    Plugin,
    gfx::{Gpu, Image, Renderer},
};

struct Count {
    doc: Document,
    gpu: Gpu,
    renderer: Renderer,
    width: u32,
}

impl Count {
    fn new(width: u32) -> Self {
        stencil_effects::Effects::register();
        let mut doc = Document::new();
        doc.set_viewport(width as f32, 100.0, 1.0);
        stencil_kit::install(&mut doc, &[&crate::start::THEME]);
        doc.add_style(crate::start::LOOK);
        let body = doc.body();
        doc.set_style(body, "background:black;color:white;font:32px/44px monospace;display:flex;align-items:center");
        let gpu = crate::tests::gpu();
        Self { doc, renderer: Renderer::new(&gpu), gpu, width }
    }

    fn set(&mut self, value: &str) {
        let doc = &mut self.doc;
        let body = doc.body();
        // A layer of its own: Windows colours the edges of still words on a solid ground (ClearType), never of moving ones.
        // It is as large as the picture and has an edge there. Else it grows while a digit is on its way, and a card that is
        // made up lays a layer of another size down with other last bits: the still digits were one grey of 255 off.
        ui!(retain doc, body => <div style="display:flex;align-items:center;opacity:.99;box-sizing:border-box;width:100%;height:100px;border:1px solid #111">
            {|doc: &mut Document, at| draw(doc, at, value)}<span id="next">"x"</span>
        </div>);
    }

    fn active(&self) -> bool {
        self.doc.query_all(".rolling, .rolling *").unwrap().into_iter().any(|id| {
            self.doc.glyph_effects_active(id)
                || self.doc.children(id).iter().any(|&text| self.doc.glyph_effects_active(text))
        })
    }

    fn image(&mut self, ms: f64) -> Image {
        self.doc.update(ms);
        let ground = self.doc.canvas_color();
        let (scene, fonts) = self.doc.frame(&self.gpu, &mut self.renderer);
        self.renderer.render_to_image(&self.gpu, scene, fonts, self.width, 100, 1.0, ground)
    }

    fn next(&mut self) -> f32 {
        let next = self.doc.get_element_by_id("next").unwrap();
        self.doc.rect(next).raw().x
    }
}

#[test]
fn room_for_the_longest_count_from_the_start() {
    let mut c = Count::new(320);
    c.set("9");
    c.image(0.0);
    let x = c.next();
    for value in ["10", "111", "888", "1"] {
        c.set(value);
        c.image(c.doc.now + 250.0);
        assert!((c.next() - x).abs() <= 0.5, "{value}: {} and {x}", c.next());
    }
}

#[test]
fn the_first_number_is_still_and_only_a_real_change_wakes_it_for_one_move() {
    let mut c = Count::new(320);
    c.set("17");
    c.image(0.0);
    assert!(!c.active());
    c.set("17");
    c.image(40.0);
    assert!(!c.active());
    c.set("18");
    c.image(50.0);
    assert!(c.active());
    c.image(229.0);
    assert!(c.active());
    c.image(290.0);
    assert!(!c.active());
    c.doc.update(299.0);
    assert!(!c.doc.needs_paint());
}

#[test]
fn changes_out_of_sight_and_reduced_motion_do_not_ask_for_another_frame() {
    for mode in ["reduced", "covered", "below", "hidden"] {
        let mut c = Count::new(320);
        c.set("12");
        c.image(0.0);
        c.set("13");
        c.image(10.0);
        assert!(c.active());
        let body = c.doc.body();
        match mode {
            "reduced" => c.doc.reduced_motion = true,
            "covered" => c.doc.set_occluded(true),
            "below" => c.doc.set_style(body, "position:absolute;top:500px"),
            _ => c.doc.set_style(body, "display:none"),
        }
        c.image(20.0);
        c.set("14");
        c.image(30.0);
        assert!(!c.active(), "{mode}");
        assert_eq!(c.doc.text_content(body), "14x");
        c.doc.update(40.0);
        assert!(!c.doc.needs_paint(), "{mode}");
    }
}

fn column(image: &Image, lo: usize, hi: usize) -> Vec<u8> {
    image.pixels.chunks(image.width as usize).flat_map(|row| row[lo..hi].iter().map(|p| p.0[0])).collect()
}

#[test]
fn only_the_changed_place_rolls_up_or_down_and_a_reversal_picks_up_its_picture() {
    for (from, to, up) in [("121", "128", true), ("128", "121", false)] {
        let mut c = Count::new(320);
        c.set(from);
        let first = c.image(0.0);
        let end = c.next() as usize;
        let digit = (end as f32 / 3.0).round() as usize;
        let split = end - digit;
        c.set(to);
        c.image(10.0);
        let mid = c.image(15.0);
        let before = column(&first, 0, split);
        assert!(before.iter().any(|v| *v > 128));
        {
            let off = |what: &str, one: &Image, two: &Image| {
                let all: Vec<_> = column(one, 0, split).into_iter().zip(column(two, 0, split)).enumerate().filter(|(_, (a, b))| a != b).map(|(i, (a, b))| (i % split, i / split, a, b)).collect();
                println!("PROBE {from} {to} {what}: {} off, {:?}", all.len(), &all[..all.len().min(8)]);
            };
            for ground in ["opacity:.99", "opacity:1", "opacity:1;background:#000", "opacity:.99;background:#000"] {
                let mut d = Count::new(320);
                let look = |d: &mut Count, ms: f64| {
                    let it = d.doc.children(d.doc.body())[0];
                    d.doc.set_style(it, &format!("display:flex;align-items:center;box-sizing:border-box;width:100%;height:100px;border:1px solid #111;{ground}"));
                    d.image(ms)
                };
                d.set(from);
                let one = look(&mut d, 0.0);
                let again = look(&mut d, 1.0);
                off(&format!("{ground}, twice"), &one, &again);
                d.renderer = Renderer::new(&d.gpu);
                let other = look(&mut d, 2.0);
                off(&format!("{ground}, another renderer"), &one, &other);
                d.set(to);
                let ten = look(&mut d, 10.0);
                off(&format!("{ground}, at 10"), &one, &ten);
                let mid = look(&mut d, 15.0);
                off(&format!("{ground}, 10 and 15"), &ten, &mid);
                let more = look(&mut d, 60.0);
                off(&format!("{ground}, 15 and 60"), &mid, &more);
                let last = look(&mut d, 400.0);
                off(&format!("{ground}, at the end"), &one, &last);
            }
        }
        assert_eq!(before, column(&mid, 0, split));
        let centre = |pic: &Image| {
            // Only the brighter, outgoing digit. The incoming digit starts on the other side.
            let ink: Vec<_> = column(pic, split, end).into_iter().map(|v| v.saturating_sub(145)).collect();
            let mass: f64 = ink.iter().map(|&v| f64::from(v)).sum();
            ink.iter().enumerate().map(|(i, &v)| f64::from(v) * (i / digit) as f64).sum::<f64>() / mass
        };
        let shift = centre(&mid) - centre(&first);
        assert!(if up { shift < -0.1 } else { shift > 0.1 }, "{from} -> {to} moved {shift}");
        c.set(from);
        let turn = c.image(15.0);
        let delta = |a: &Image, b: &Image| {
            column(a, split, end).iter().zip(column(b, split, end)).map(|(&x, y)| u64::from(x.abs_diff(y))).sum::<u64>()
        };
        assert!(delta(&mid, &turn) < delta(&mid, &first), "jumped to the end");
        let last = c.image(300.0);
        assert_eq!(column(&first, 0, end), column(&last, 0, end));
    }
}

#[test]
fn one_roll_ends_without_a_wakeup() {
    use stencil_window::perf::thread_cpu_ms;
    for width in [1440, 900] {
        let mut c = Count::new(width);
        c.set("16%");
        c.image(500.0);
        let (mut draws, mut cpu) = (0, 0.0);
        for i in 0..60 {
            let start = thread_cpu_ms();
            if i == 0 {
                c.set("18%");
            }
            c.doc.update(500.0 + f64::from(i) * 1000.0 / 120.0);
            let draw = c.doc.needs_paint();
            if draw {
                let ground = c.doc.canvas_color();
                let (scene, fonts) = c.doc.frame(&c.gpu, &mut c.renderer);
                c.renderer.render_offscreen(&c.gpu, scene, fonts, width, 100, 1.0, ground);
                draws += 1;
                assert!(i <= 29, "late picture {i}");
            }
            cpu += thread_cpu_ms() - start;
            if draw {
                c.gpu.wait_idle();
            }
        }
        println!("{width} {draws} pictures {cpu:.3} ms CPU");
        assert!((22..=30).contains(&draws), "{draws} pictures");
    }
}

#[test]
fn the_context_count_rolls_in_the_box() {
    for (width, height) in [(1440, 900), (900, 700)] {
        let mut s = crate::tests::Screen::new();
        s.window.ui.set_viewport(width as f32, height as f32, 2.0);
        s.run(300.0);
        s.say("full 16\nsay Done");
        s.until("first count", |s| s.says(".says-context") == "Context16%" && s.all(".talk-does").is_empty());
        s.run(300.0);
        s.say("full 18\nwait");
        s.until("second count", |s| s.says(".says-context") == "Context18%");
        let place = s.one(".says-context .rolling-value");
        assert!(s.window.ui.glyph_effects_active(place));
        let rect = s.rect(place);
        println!("{width} {rect:?}");
        for i in 0..8 {
            if let Some(dir) = std::env::var_os("NOVA_COUNT_SHOTS") {
                s.picture(&std::path::PathBuf::from(dir).join(format!("count-{width}-{i}.png")));
            }
            assert_eq!(s.rect(place), rect);
            s.run(32.0);
        }
        assert!(!s.window.ui.glyph_effects_active(place));
    }
}

#[test]
fn signs_units_and_the_second_part_of_a_duration_stay_in_their_places() {
    let mut c = Count::new(400);
    for (short, long) in [("9%", "100%"), ("+9", "+9999"), ("1.2 GB", "99.8 GB"), ("9 min 9 s", "59 min 59 s")] {
        c.set(short);
        c.image(c.doc.now + 400.0);
        let x = c.next();
        c.set(long);
        c.image(c.doc.now + 10.0);
        assert!((c.next() - x).abs() <= 0.5, "{short} to {long}: {} and {x}", c.next());
        if long.contains("min") {
            assert_eq!(c.doc.query_all(".rolling-value").unwrap().len(), 2);
        }
    }
}

#[test]
fn a_roll_that_leaves_the_view_stops_even_if_the_number_did_not_change_again() {
    let mut c = Count::new(320);
    c.set("10");
    c.image(0.0);
    c.set("11");
    c.image(16.0);
    assert!(c.active());
    c.doc.set_occluded(true);
    c.set("11");
    c.image(32.0);
    assert!(!c.active());
    c.doc.update(48.0);
    assert!(!c.doc.needs_paint());
}

#[test]
fn a_count_of_two_numbers_rolls_only_the_one_that_changed() {
    let mut c = Count::new(400);
    c.set("3 of 7");
    c.image(0.0);
    c.set("4 of 7");
    c.image(10.0);
    let rolls = c.doc.query_all(".rolling-value").unwrap();
    assert_eq!([0, 1].map(|n| c.doc.glyph_effects_active(rolls[n])), [true, false]);
    assert_eq!(c.doc.text_content(c.doc.body()), "4 of 7x");
}

/// The processor under the window, 120 pictures a second, one under the other in one file.
/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact count::tests::a_film_of_the_numbers`
#[test]
#[ignore = "pictures"]
fn a_film_of_the_numbers() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    let mut s = crate::tests::Screen::new();
    s.window.ui.set_viewport(1100.0, 700.0, 2.0);
    s.until("the computer was looked at", |s| !s.all("#says-processor").is_empty());
    s.over_nothing();
    s.run(400.0);
    let (from, wide, mut strip, mut seen, mut high) = (s.now, 90, vec![], 0, 0);
    for n in 1..=90 {
        // In each picture, as its engine says how much this computer has to do.
        let load = nova_model::health::Load {
            busy: if n < 60 { 0.41 } else { 0.58 },
            cores: 8,
            used: 8.0,
            all: 16.0,
            net: [0.0; 2],
            disk: None,
        };
        s.window.nova.my::<crate::foot::Busy>().all.insert(nova_desk::HERE.into(), (0.0, load));
        s.pictures.invalidate();
        s.frame_at(from + f64::from(n) * 1000.0 / 120.0);
        // What goes out has to have been painted.
        let image = s.image();
        if n >= 59 && seen < 28 {
            let [x, y, _, h] = s.rect(s.one("#says-processor")).map(|it| (it * 2.0) as usize);
            (seen, high) = (seen + 1, high + h);
            for row in y..y + h {
                let at = row * image.width as usize + x;
                strip.extend_from_slice(&image.pixels[at..at + wide * 2]);
            }
        }
    }
    std::fs::create_dir_all(&folder).unwrap();
    stencil_image::write_png(&folder.join("foot.png"), wide as u32 * 2, high as u32, &strip).unwrap();
}
