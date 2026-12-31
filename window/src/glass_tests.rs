//! What one sees through menus and what one can read on them.

use stencil_ui::color::Rgba8;
use stencil_ui::css::{Property, Value};
use stencil_ui::{EditCommand, InputEvent, Key, Modifiers, NodeId};

use crate::tests::Screen;

/// How much of its own ground a thing has, from 0 to 1, and whether it blurs what lies behind it.
pub fn glass(s: &Screen, node: NodeId) -> (f32, bool) {
    let style = &s.window.ui.node(node).style().computed;
    let blurs = matches!(style.get(Property::BackdropFilter), Value::Filters(it) if !it.is_empty());
    (style.color(Property::BackgroundColor).a(), blurs)
}

const WIDE: u32 = 1600;
const HIGH: u32 = 1000;

/// A picture full of colour: a sky in the evening, hills and a sun.
fn evening() -> crate::files::Seen {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("evening.png");
    let mix = |a: [f32; 3], b: [f32; 3], part: f32| [0, 1, 2].map(|n| a[n] + (b[n] - a[n]) * part.clamp(0.0, 1.0));
    let dot = |x: f32, y: f32| {
        let mut ink = mix([36.0, 84.0, 214.0], [255.0, 138.0, 76.0], y * 1.7);
        let sun = ((x - 0.64) * 1.6).hypot(y - 0.42);
        ink = mix([255.0, 236.0, 150.0], ink, (sun - 0.09) * 40.0);
        for (n, tone) in [[214.0, 64.0, 128.0], [124.0, 58.0, 200.0], [22.0, 160.0, 140.0]].into_iter().enumerate() {
            let n = n as f32;
            let edge = 0.52 + n * 0.14 + 0.06 * ((x * (5.0 + n * 2.0)) + n * 1.9).sin();
            ink = mix(ink, tone, (y - edge) * 300.0);
        }
        Rgba8([ink[0] as u8, ink[1] as u8, ink[2] as u8, 255])
    };
    let dots: Vec<_> =
        (0..WIDE * HIGH).map(|n| dot((n % WIDE) as f32 / WIDE as f32, (n / WIDE) as f32 / HIGH as f32)).collect();
    stencil_image::write_png(&path, WIDE, HIGH, &dots).unwrap();
    crate::files::Seen::read(&path, WIDE).unwrap()
}

#[test]
#[cfg(target_os = "macos")]
fn decided_everything_that_floats_is_glass() {
    let mut s = Screen::new();
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(400.0);
        s.press("button[aria-label^=\"Model\"]");
        s.run(400.0);
        let (fill, blur) = glass(&s, s.one(".sheet"));
        assert!(fill <= 0.15 && blur, "{look:?}: {fill}, {blur}");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        s.types("/");
        s.run(400.0);
        assert_eq!(glass(&s, s.one(".names")), (fill, blur));
        s.key(Key::Escape, Modifiers::default());
        s.does(InputEvent::Command(EditCommand::DeleteBackward));
        s.run(400.0);
    }
}

#[test]
#[cfg(target_os = "macos")]
fn clear_glass_keeps_dark_colours_and_quiet_words_over_white() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let doc = &mut s.window.ui;
    let [behind, menu, row] = [(); 3].map(|_| doc.create(stencil_ui::Tag::Div));
    doc.add_class(menu, "glass");
    doc.add_class(row, "row");
    doc.add_class(row, "on");
    doc.set_style(menu, "position: absolute; inset: 40px;");
    doc.set_style(row, "margin-top: 80px; color: var(--idle)");
    doc.append(doc.body(), behind);
    doc.append(behind, menu);
    doc.append(menu, row);
    let mut wrong = vec![];
    let mut ratios = String::new();
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        for paper in ["#101030", "white"] {
            doc_background(&mut s, behind, paper);
            let (x, y) = s.middle(row);
            let image = s.image();
            let plain = image.pixel(x as u32, y as u32 + 80).rgb();
            let picked = image.pixel(x as u32, y as u32).rgb();
            let ink = s.window.ui.node(row).style().computed.color(Property::Color).to_rgba8().rgb();
            if paper == "white" {
                ratios.push_str(&format!(
                    "{look:?} plain {:.3}, selected {:.3}\n",
                    ink.contrast(plain),
                    ink.contrast(picked)
                ));
                if ink.contrast(picked) < 4.5 || ink.contrast(plain) < 4.5 {
                    wrong.push(format!("{look:?} {ink:?} on {plain:?}, {picked:?}: {}", ink.contrast(picked)));
                }
            } else if plain.0[2].saturating_sub(plain.0[0]) < 24 {
                wrong.push(format!("{look:?} dark blue became {plain:?}"));
            }
        }
    }
    crate::tests::notes("quiet", &ratios);
    assert!(wrong.is_empty(), "{wrong:?}");
}

const RECEIPT: &str = "The second press now returns the first receipt.\\n\\n```rust\\nfn pay(order: &Order) -> Result<Paid> {\\n    if !seen.insert(order.id) { return Ok(Paid::Before); }\\n    charge(order)\\n}\\n```\\n\\n";

#[test]
fn solid_box_pictures() {
    if std::env::var_os("NOVA_PICTURES").is_none() {
        return;
    }
    // On Windows a plain ground is a hair less than whole: `letters`.
    let full = if cfg!(windows) { 0.997 } else { 1.0 };
    for look in nova_desk::Ground::ALL {
        for width in [1440, 860] {
            let mut s = Screen::new();
            s.window.ui.set_reduced_transparency(true);
            s.window.ui.set_viewport(width as f32, 900.0, 1.0);
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            for scene in ["empty", "code"] {
                if scene == "code" {
                    s.say(&format!("say {}", RECEIPT.repeat(10)));
                    s.until("code", |s| !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty());
                    s.run(600.0);
                    s.wheel(".talk-scroll", -480.0);
                }
                s.over_nothing();
                s.run(500.0);
                let root = s.window.ui.root();
                let clear = cfg!(target_os = "macos");
                for (mode, enabled) in [("solid", clear), ("fallback", false)] {
                    s.window.ui.toggle_class(root, "clear", enabled);
                    s.run(400.0);
                    assert_eq!(glass(&s, s.all(".box")[0]), (full, false), "{look:?}");
                    s.still(&format!("{mode}-{look:?}-{width}-{scene}"));
                }
                s.window.ui.toggle_class(root, "clear", clear);
            }
        }
    }
}

#[test]
fn clear_glass_pictures() {
    if std::env::var_os("NOVA_PICTURES").is_none() {
        return;
    }
    let picture = evening();
    for (look, key) in [("night", "night"), ("black", "ultra"), ("dusk", "dusk"), ("ultra-black", "black")] {
        for ground in ["code", "picture", "white"] {
            if matches!(look, "dusk" | "ultra-black") && ground != "picture" {
                continue;
            }
            let mut s = Screen::new();
            s.window.ui.set_viewport(1440.0, 900.0, 1.0);
            s.window.nova.act(|d| _ = d.set("frame", key));
            s.run(400.0);
            s.say(&format!("say {}", RECEIPT.repeat(10)));
            s.until("code", |s| !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty());
            s.run(600.0);
            s.wheel(".talk-scroll", -480.0);
            if ground == "white" {
                s.window.ui.add_sheet("white", ".talk-rows, .answer, .answer * { background: white; color: #111; }");
            } else if ground == "picture" {
                let row = s.one(".answer");
                crate::talk::sees::paint(&mut s.window.ui, row, "evening", &picture);
                s.window.ui.add_sheet("picture", ".answer > * { visibility: hidden; }");
            }
            s.over_nothing();
            s.run(500.0);
            if matches!(look, "night" | "black") && ground != "white" {
                for wide in [860, 1440] {
                    s.window.ui.set_viewport(wide as f32, 900.0, 1.0);
                    s.run(500.0);
                    s.wheel(".talk-scroll", -360.0);
                    s.over_nothing();
                    for (variant, css) in [
                        ("A", ""),
                        ("B", ".box.glass { box-shadow: inset 0 0 0 1px rgb(255 255 255 / 2%); }"),
                        ("C", ".box.glass { background: rgb(0 0 0 / 9%); }"),
                    ] {
                        s.window.ui.replace_sheet("variant", css);
                        s.still(&format!("box-{variant}-{look}-{ground}-{wide}"));
                    }
                    s.window.ui.replace_sheet("variant", "");
                }
            }
            let shot = |s: &mut Screen, name: &str| s.still(&format!("{look}-{ground}-{name}"));
            for (name, open) in [
                ("at", "@"),
                ("slash", "/"),
                ("models", ".model"),
                ("more", "#list-more"),
                ("connections", "#connections"),
            ] {
                if open.len() == 1 {
                    s.types(open);
                } else {
                    s.press(open);
                }
                s.run(600.0);
                if open.len() == 1 {
                    assert_eq!(s.all(".names").len(), 1, "{name}");
                }
                shot(&mut s, name);
                s.key(Key::Escape, Modifiers::default());
                if open.len() == 1 {
                    s.does(InputEvent::Command(EditCommand::DeleteBackward));
                }
                s.run(500.0);
            }
            s.over(s.all(".session")[0]);
            s.run(1200.0);
            shot(&mut s, "card");
            s.over_nothing();
            s.run(500.0);
            s.window.nova.tell("The file was saved.");
            shot(&mut s, "note");
        }
    }
}

/// Equal 32-point changes, one lighter and one darker, in the same sheet.
#[test]
#[cfg(target_os = "macos")]
fn clear_glass_preserves_as_much_detail_over_white_as_over_dark() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let doc = &mut s.window.ui;
    let [behind, menu] = [(); 2].map(|_| doc.create(stencil_ui::Tag::Div));
    doc.set_style(
        behind,
        "position: fixed; inset: 0; z-index: 99; background: linear-gradient(to right, #101010 50%, white 50%)",
    );
    doc.append(doc.body(), behind);
    for (x, ink) in [(200, "#303030"), (660, "#dfdfdf")] {
        let mark = doc.create(stencil_ui::Tag::Div);
        doc.set_style(
            mark,
            format!("position: absolute; top: 0; bottom: 0; left: {x}px; width: 40px; background: {ink}"),
        );
        doc.append(behind, mark);
    }
    doc.set_style(menu, "position: absolute; inset: 40px;");
    doc.add_class(menu, "glass");
    doc.append(behind, menu);
    s.run(500.0);
    let image = s.image();
    let [dark, light_line, white, dark_line] = [120, 220, 780, 680].map(|x| image.pixel(x, 350).0[0]);
    let a = light_line.saturating_sub(dark);
    let b = white.saturating_sub(dark_line);
    crate::tests::notes("detail", &format!("{dark} to {light_line}, {white} to {dark_line}"));
    assert!(a >= 16 && b >= 16 && a.abs_diff(b) <= 6, "{dark} to {light_line}, {white} to {dark_line}");
}

#[test]
#[cfg(target_os = "macos")]
fn clear_glass_respects_reduced_transparency() {
    let mut s = Screen::new();
    s.window.ui.set_reduced_transparency(true);
    s.types("/");
    s.run(400.0);
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(400.0);
        assert_eq!(glass(&s, s.one(".names")), (1.0, false), "{look:?}");
        assert_eq!(glass(&s, s.all(".box")[0]), (1.0, false), "{look:?}");
    }
}

#[test]
#[cfg(target_os = "macos")]
fn clear_glass_keeps_the_hue_at_a_picture_edge() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let doc = &mut s.window.ui;
    let [behind, menu] = [(); 2].map(|_| doc.create(stencil_ui::Tag::Div));
    doc.append(doc.body(), behind);
    doc.set_style(menu, "position: absolute; inset: 40px;");
    doc.add_class(menu, "glass");
    doc.append(behind, menu);
    for [r, g, b] in [[124, 58, 200], [214, 64, 128], [22, 160, 140]] {
        doc_background(&mut s, behind, &format!("linear-gradient(to right, rgb({r} {g} {b}) 50%, #111 50%)"));
        let image = s.image();
        let at = |x| image.pixel(x, 350).rgb().0.map(i32::from);
        let (left, right) = (at(180), at(720));
        let hue = |[r, g, b]: [i32; 3]| (r - g, b - g);
        let (u, v) = hue([r, g, b]);
        for x in 180..=720 {
            let rgb = at(x);
            for c in 0..3 {
                assert!(
                    (left[c].min(right[c]) - 6..=left[c].max(right[c]) + 6).contains(&rgb[c]),
                    "{left:?} to {right:?} at {x}: {rgb:?}"
                );
            }
            let (a, b) = hue(rgb);
            assert!(
                a * u + b * v >= -3 * (u.abs() + v.abs()) && (a * v - b * u).abs() <= 4 * (u.abs() + v.abs()),
                "hue at {x}: {rgb:?}"
            );
        }
    }
}

fn doc_background(s: &mut Screen, node: NodeId, paper: &str) {
    s.window.ui.set_style(node, format!("position: fixed; inset: 0; z-index: 99; background: {paper}"));
    s.run(500.0);
}

/// The same screens in every version, so that one can lay them side by side: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_kinds_of_glass() {
    let picture = evening();
    let looks = [("night", "night"), ("ultra-black", "black")];
    let sizes = [("wide", 1440.0, 900.0), ("narrow", 860.0, 700.0)];
    for ((look, key), (size, wide, high)) in looks.into_iter().flat_map(|it| sizes.map(|size| (it, size))) {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, high, 2.0);
        s.window.nova.act(|d| _ = d.set("frame", key));
        s.run(400.0);
        // A turn before it, and this one goes on, with helpers and a command at the end of the line.
        s.say(&format!("say {}", RECEIPT.repeat(6)));
        s.until("the first answer", |s| !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty());
        s.say(&format!("plan Read the code, Mend it, Run the checks\nsay {}\nrun npm test\nhold", RECEIPT.repeat(5)));
        s.until("it works", |s| {
            s.all(".answer").len() > 1 && !s.all(".talk-now").is_empty() && !s.all(".step-now").is_empty()
        });
        s.run(900.0);
        let shot = |s: &mut Screen, name: &str| s.still(&format!("{look}-{size}-{name}"));
        s.over_nothing();
        shot(&mut s, "end");
        s.wheel(".talk-scroll", -330.0);
        s.over_nothing();
        s.run(600.0);
        shot(&mut s, "row");
        s.press(".step-now");
        s.run(500.0);
        shot(&mut s, "row-open");
        s.key(Key::Escape, Modifiers::default());
        s.run(500.0);
        s.types("/");
        s.run(500.0);
        let second = s.all(".name-row")[2];
        s.over(second);
        s.run(200.0);
        shot(&mut s, "names");
        s.key(Key::Escape, Modifiers::default());
        s.does(InputEvent::Command(EditCommand::DeleteBackward));
        s.run(400.0);
        for (name, open, row) in [
            ("models", ".model", ".sheet .model-row:not(.on)"),
            ("connections", "#connections", ""),
            ("settings", "#settings", ""),
        ] {
            s.press(open);
            s.run(600.0);
            if !row.is_empty() {
                let row = s.all(row)[1];
                s.over(row);
                s.run(200.0);
            }
            shot(&mut s, name);
            s.key(Key::Escape, Modifiers::default());
            s.run(500.0);
        }
        let row = *s.all(".answer").last().unwrap();
        crate::talk::sees::paint(&mut s.window.ui, row, "evening", &picture);
        s.window.ui.add_sheet("picture", ".answer > * { visibility: hidden; }");
        s.over_nothing();
        s.run(400.0);
        shot(&mut s, "evening-row");
        s.press(".model");
        s.run(600.0);
        let row = s.all(".sheet .model-row:not(.on)")[1];
        s.over(row);
        s.run(200.0);
        shot(&mut s, "evening-models");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        s.press("#settings");
        s.run(600.0);
        shot(&mut s, "evening-settings");
    }
}

/// How much is blurred in one picture: what a graphics card pays for glass, counted and not timed.
/// `cargo test -- --ignored --exact --nocapture glass_tests::how_much_is_blurred_in_one_picture`
#[test]
#[ignore = "a measurement"]
fn how_much_is_blurred_in_one_picture() {
    let counts = |s: &Screen, name: &str| {
        let [wide, high] = [s.window.ui.viewport.w, s.window.ui.viewport.h];
        let (mut many, mut dots, mut who) = (0, 0.0, vec![]);
        for node in s.all("*").into_iter().filter(|it| glass(s, *it).1) {
            let [x, y, w, h] = s.seen(node);
            let [w, h] = [(x + w).min(wide) - x.max(0.0), (y + h).min(high) - y.max(0.0)];
            if w > 0.0 && h > 0.0 {
                many += 1;
                dots += w * h * 4.0;
                who.push(format!("{w:.0}x{h:.0}"));
            }
        }
        println!("{name}: {many} blurred, {:.2} million dots ({})", dots / 1e6, who.join(", "));
    };
    for system in ["windows", "mac"] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "clear", system == "mac");
        s.say(&format!("say {}", RECEIPT.repeat(6)));
        s.until("the first answer", |s| !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty());
        s.run(900.0);
        s.over_nothing();
        counts(&s, &format!("{system}, the talk at rest"));
        s.say(&format!("say {}\nhold", RECEIPT.repeat(5)));
        s.until("it works", |s| s.all(".answer").len() > 1 && !s.all(".talk-now").is_empty());
        s.run(900.0);
        counts(&s, &format!("{system}, words come"));
        for (name, open) in [("the model list", ".model"), ("Settings", "#settings")] {
            s.press(open);
            s.run(600.0);
            counts(&s, &format!("{system}, words come and {name} is open"));
            s.key(Key::Escape, Modifiers::default());
            s.run(500.0);
        }
    }
}

/// What a picture costs while a list or Settings is open and the talk behind it moves, three times by turns.
/// `cargo test -- --ignored --exact --nocapture glass_tests::what_a_picture_costs_with_something_open`
#[test]
#[ignore = "a measurement, for a machine that is still"]
fn what_a_picture_costs_with_something_open() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let root = s.window.ui.root();
    s.say(&format!("say {}\nhold", RECEIPT.repeat(12)));
    s.until("it works", |s| s.says(".answer").len() > 2000 && !s.all(".talk-now").is_empty());
    let states = [("nothing", None), ("the model list", Some(".model")), ("Settings", Some("#settings"))];
    let mut took: std::collections::BTreeMap<String, Vec<f64>> = Default::default();
    // The first turn only warms up.
    for turn in 0..4 {
        for system in ["windows", "mac"] {
            s.window.ui.toggle_class(root, "clear", system == "mac");
            for (name, opens) in states {
                if let Some(it) = opens {
                    s.press(it);
                }
                s.run(600.0);
                let answer = s.one(".answer");
                for n in 0..30 {
                    // Something behind it is another each time, or the blur of before is kept.
                    s.window.ui.set_style(answer, &format!("transform: translateY({}px)", n % 2 * 4));
                    s.frame();
                    let start = std::time::Instant::now();
                    std::hint::black_box(s.image());
                    if turn > 0 {
                        let all = took.entry(format!("{system}, {name} open")).or_default();
                        all.push(start.elapsed().as_secs_f64() * 1000.0);
                    }
                }
                if opens.is_some() {
                    s.key(Key::Escape, Modifiers::default());
                    s.run(500.0);
                }
            }
        }
    }
    for (name, mut all) in took {
        all.sort_by(f64::total_cmp);
        println!("{name}: {:.2} ms in the middle of {}, {:.2} at 95 of 100", all[45], all.len(), all[85]);
    }
}

/// The foot of the talk over words, over code and over a picture, while it rests and while it works: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_foot_of_the_talk() {
    let picture = evening();
    let words = "The till takes the order once now, and a second press while it is on its way does nothing. Whoever presses twice gets the first receipt again, and nobody pays for it a second time.\\n\\n";
    let looks = [("night", "night"), ("ultra-black", "black")];
    let sizes = [("wide", 1440.0, 900.0), ("480", 480.0, 700.0)];
    for ((look, key), (size, wide, high)) in looks.into_iter().flat_map(|it| sizes.map(|size| (it, size))) {
        for (over, part) in [("words", words), ("code", RECEIPT)] {
            let mut s = Screen::new();
            s.window.ui.set_viewport(wide, high, 2.0);
            s.window.nova.act(|d| _ = d.set("frame", key));
            s.run(400.0);
            s.say(&format!("say {}", part.repeat(9)));
            s.until("the first answer", |s| !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty());
            s.run(900.0);
            s.wheel(".talk-scroll", -250.0);
            s.over_nothing();
            s.run(600.0);
            s.still(&format!("{look}-{size}-foot-rests-{over}"));
            s.say(&format!(
                "plan Read the code, Mend it, Run the checks\nsay {}\nrun npm test\nhold",
                part.repeat(9)
            ));
            s.until("it works", |s| {
                !s.window.nova.desk.running().is_empty() && !s.all(".talk-now").is_empty() && !s.all(".step-now").is_empty()
            });
            s.run(900.0);
            s.wheel(".talk-scroll", -330.0);
            s.over_nothing();
            s.run(600.0);
            s.still(&format!("{look}-{size}-foot-works-{over}"));
            if over == "words" {
                let row = *s.all(".answer").last().unwrap();
                crate::talk::sees::paint(&mut s.window.ui, row, "evening", &picture);
                s.window.ui.add_sheet("picture", ".answer > * { visibility: hidden; }");
                s.run(400.0);
                s.still(&format!("{look}-{size}-foot-works-picture"));
            }
        }
    }
}

/// Four seconds in which a talk goes by under the row and the box, 30 pictures in each: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_foot_of_the_talk() {
    for (look, key) in [("night", "night"), ("ultra-black", "black")] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(860.0, 700.0, 2.0);
        s.window.nova.act(|d| _ = d.set("frame", key));
        s.say(&format!("plan Read the code, Mend it, Run the checks\nsay {}\nrun npm test\nhold", RECEIPT.repeat(9)));
        s.until("it works", |s| {
            s.says(".answer").len() > 1500 && !s.all(".talk-now").is_empty() && !s.all(".step-now").is_empty()
        });
        s.run(900.0);
        s.over_nothing();
        for n in 0..120 {
            s.wheel(".talk-scroll", if n < 60 { -7.0 } else { 7.0 });
            s.run(33.0);
            s.still(&format!("film-foot-{look}-{n:04}"));
        }
    }
}
