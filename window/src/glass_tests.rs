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
    evening_in(&path, 1.0);
    crate::files::Seen::read(&path, WIDE).unwrap()
}

/// Of `warm` 1 it has all of its colours, and below that it is as grey as a day with rain.
fn evening_in(path: &std::path::Path, warm: f32) {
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
        let rain = (ink[0] + ink[1] + ink[2]) / 3.0;
        let ink = mix([rain, rain + 6.0, rain + 14.0], ink, warm);
        Rgba8([ink[0] as u8, ink[1] as u8, ink[2] as u8, 255])
    };
    let dots: Vec<_> =
        (0..WIDE * HIGH).map(|n| dot((n % WIDE) as f32 / WIDE as f32, (n / WIDE) as f32 / HIGH as f32)).collect();
    stencil_image::write_png(path, WIDE, HIGH, &dots).unwrap();
}

/// The three kinds: small pills, what opens, and where one reads for minutes.
const KINDS: [(&str, &str); 3] = [("clear", "glass clear"), ("opens", "glass"), ("deep", "glass deep")];

/// How much colour comes through Settings is one value. What has to hold does so with the amount of now and with four times as
/// much, which was looked at too.
pub const AMOUNTS: [&str; 2] = ["0.3", "1.35"];

pub fn lets_through(s: &mut Screen, deep: &str) {
    let root = s.window.ui.root();
    s.window.ui.style(root).var("--deep-colour", deep);
}

/// How light a grey is to the eye, from 0 to 100 (CIE L*).
fn lightness(it: stencil_ui::color::Rgb8) -> f64 {
    let lit = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let [r, g, b] = it.0.map(lit);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if y <= 0.008856 { 903.3 * y } else { 116.0 * y.cbrt() - 16.0 }
}

/// A sheet of this kind over a ground, with three rows: one at rest, one under the pointer, one that the keyboard chose.
fn sheet_of(s: &mut Screen, kind: &str) -> (NodeId, [NodeId; 3]) {
    let doc = &mut s.window.ui;
    let [behind, menu] = [(); 2].map(|_| doc.create(stencil_ui::Tag::Div));
    let rows = [(); 3].map(|_| doc.create(stencil_ui::Tag::Div));
    kind.split(' ').for_each(|it| doc.add_class(menu, it));
    doc.set_style(menu, "position: absolute; inset: 40px;");
    doc.append(doc.body(), behind);
    doc.append(behind, menu);
    for row in rows {
        doc.add_class(row, "row");
        doc.set_style(row, "width: auto; margin: 80px 40px 0; color: var(--idle)");
        doc.append(menu, row);
    }
    doc.add_class(rows[2], "on");
    (behind, rows)
}

/// "The hover part is a little bit iffy": 4 of 100 white were not seen over white, and hardly over black. The row under the
/// pointer is a fixed step lighter than the one beside it whatever lies behind, and the one the keyboard chose one step more.
#[test]
fn the_row_under_the_pointer_is_a_step_lighter_and_the_chosen_one_a_step_more() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let evening = "linear-gradient(to bottom, #2454d6, #ff8a4c 60%, #d64080)";
    let (mut wrong, mut said) = (vec![], String::new());
    for (kind, class) in KINDS {
        let (behind, rows) = sheet_of(&mut s, class);
        for look in nova_desk::Ground::ALL {
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            for (over, paper) in [("black", "black"), ("white", "white"), ("evening", evening)] {
                doc_background(&mut s, behind, paper);
                s.over(rows[1]);
                s.run(200.0);
                let image = s.image();
                // Beside each row, in the same height: so what lies behind is the same.
                let mut step = |row: NodeId| {
                    let [x, y, _, h] = s.rect(row);
                    let at = |x: f32| lightness(image.pixel(x as u32, (y + h / 2.0) as u32).rgb());
                    (at(x + 60.0) - at(x - 14.0), at(x + 60.0))
                };
                let ((rests, _), (points, _), (chosen, _)) = (step(rows[0]), step(rows[1]), step(rows[2]));
                said.push_str(&format!("{kind}, {look:?}, {over}: {rests:.1}, {points:.1}, {chosen:.1}\n"));
                if rests.abs() > 0.8 || points < 4.5 || chosen < points + 2.5 {
                    wrong.push(format!("{kind}, {look:?} over {over}: {rests:.1}, {points:.1}, {chosen:.1}"));
                }
            }
        }
        s.window.ui.remove(behind);
    }
    crate::tests::notes("rows", &said);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The light of a row comes with the pointer, in the first picture, and goes out in 80 ms while the next one is lit already.
/// Also when a key was the last that one pressed: whoever sends with Enter and opens a list with a letter has the hand there now.
#[test]
fn the_light_of_a_row_is_there_at_once_and_goes_out_in_80_ms() {
    for by_key in [false, true] {
        let mut s = Screen::new();
        s.types("/");
        s.run(400.0);
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "by-key", by_key);
        let [one, next] = [s.all(".name-row")[2], s.all(".name-row")[3]];
        let lit = |s: &Screen, row: NodeId| s.window.ui.node(row).style().computed.color(Property::BackgroundColor).a();
        assert_eq!(lit(&s, one), 0.0);
        s.over(one);
        let whole = lit(&s, one);
        assert!((whole - 0.08).abs() < 0.005, "in the first picture it has {whole}, by key {by_key}");
        s.over(next);
        assert!((lit(&s, next) - whole).abs() < 0.001, "the next one is lit at once, by key {by_key}");
        s.frame();
        let fades = lit(&s, one);
        assert!(fades > 0.0 && fades < whole, "it goes out and does not jump: {fades}, by key {by_key}");
        s.run(80.0);
        assert_eq!(lit(&s, one), 0.0, "after 80 ms it is out, by key {by_key}");
    }
}

/// The owner, who had seen both beside each other: "0.0.10 is good for glass on pop ups, just not settings". So what opens is as
/// clear as the small pills, the box has a ground of its own, and where one reads for minutes the glass is nearly solid. They are
/// the same on both systems.
#[test]
fn decided_everything_that_floats_is_glass() {
    let mut s = Screen::new();
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(400.0);
        let (fill, blur) = glass(&s, s.one(".box"));
        assert!((0.4..=0.8).contains(&fill) && blur, "{look:?}, the box: {fill}, {blur}");
        s.press("button[aria-label^=\"Model\"]");
        s.run(400.0);
        let menu = glass(&s, s.one(".sheet"));
        // "A little bit less transparent" than the 2 to 6 of 100 before.
        assert!((0.2..=0.4).contains(&menu.0) && menu.1, "{look:?}, the models: {menu:?}");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        s.types("/");
        s.run(400.0);
        assert_eq!(glass(&s, s.one(".names")), menu, "{look:?}");
        s.key(Key::Escape, Modifiers::default());
        s.does(InputEvent::Command(EditCommand::DeleteBackward));
        s.run(400.0);
        s.general();
        s.run(400.0);
        let (fill, blur) = glass(&s, s.one(".sheet"));
        assert!((0.8..0.97).contains(&fill) && blur, "{look:?}, the settings: {fill}, {blur}");
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

/// A talk that is busy behind the box, and the dots of an empty part of it: right of the words, between them and its foot.
fn behind_the_box(s: &mut Screen) -> Vec<Rgba8> {
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.say(&format!("say {}\nhold", RECEIPT.repeat(10)));
    s.until("it works", |s| s.says(".answer").len() > 1500 && !s.all(".talk-now").is_empty());
    s.run(900.0);
    s.wheel(".talk-scroll", -330.0);
    s.over_nothing();
    s.window.ui.add_sheet("bare", ".box > * { visibility: hidden; }");
    s.run(600.0);
    empty_part(s)
}

fn empty_part(s: &mut Screen) -> Vec<Rgba8> {
    let [x, y, w, h] = s.rect(s.one(".box"));
    let place = [x + 24.0, y + 6.0, w - 48.0, h - 12.0];
    crate::tests::dots(&s.image(), place)
}

/// Seen in the first pictures of 0.0.11: "Words behind it are smears right under what one types." And of 0.0.11 itself: "You can
/// see some color, text a little bit sometimes too, not too glassy ... and clean blurs" (decided 53). So where words are behind
/// the box it is a little lighter than where none are, by 3 at least and by 14 at most. And it goes over softly: two dots as far
/// apart as a line is thick are alike, so no letter and no line has an edge there. On both systems and in each look.
#[test]
fn a_busy_talk_is_no_shape_behind_the_box() {
    let mut s = Screen::new();
    behind_the_box(&mut s);
    let mut wrong = vec![];
    for (system, look) in ["windows", "mac"].into_iter().flat_map(|it| nova_desk::Ground::ALL.map(|look| (it, look))) {
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "clear", system == "mac");
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(500.0);
        let all: Vec<_> = empty_part(&mut s).iter().map(|it| it.0[1]).collect();
        let (low, high) = (all.iter().min().unwrap(), all.iter().max().unwrap());
        // Four points to the side and four down.
        let wide = ((s.rect(s.one(".box"))[2] - 48.0) * 2.0) as usize;
        assert_eq!(all.len() % wide, 0, "rows of {wide}");
        let step = |from: usize, to: usize| all.get(to).map_or(0, |it| it.abs_diff(all[from]));
        let edge = (0..all.len())
            .map(|n| step(n, n + 8 * wide).max(if n % wide + 8 < wide { step(n, n + 8) } else { 0 }))
            .max();
        if !(3..=14).contains(&(high - low)) || edge > Some(4) {
            wrong.push(format!("{system}, {look:?}: from {low} to {high}, and {edge:?} within four points"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// "Windows doesn't show glass", and "transparent to the point where you can see some color" (decided 53): over a picture one sees its
/// colour in the box at a glance, on both systems and in each look.
#[test]
fn the_box_has_the_colour_of_what_lies_behind_it() {
    let mut s = Screen::new();
    behind_the_box(&mut s);
    s.window.ui.add_sheet("picture", ".answer { background: rgb(36 160 110); } .answer > * { visibility: hidden; }");
    let mut wrong = vec![];
    for (system, look) in ["windows", "mac"].into_iter().flat_map(|it| nova_desk::Ground::ALL.map(|look| (it, look))) {
        let root = s.window.ui.root();
        s.window.ui.toggle_class(root, "clear", system == "mac");
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(500.0);
        let all = empty_part(&mut s);
        let [r, g, _, _] = all[all.len() / 2].0;
        if g < r + 16 {
            wrong.push(format!("{system}, {look:?}: red {r}, green {g}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// "Some type of dark system" (decided 53): over the empty page the box is a dark step above it, a small one, and the same as where
/// it is solid. In 0.0.11 it was a light grey plate there, with 1.37 against the page in Night.
#[test]
fn over_the_empty_page_the_box_is_dark_and_as_where_it_is_solid() {
    let mut s = Screen::new();
    behind_the_box(&mut s);
    s.window.ui.add_sheet("empty", ".answer { visibility: hidden; }");
    let mut wrong = vec![];
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(500.0);
        let all = empty_part(&mut s);
        let is = all[all.len() / 2];
        let style = &s.window.ui.node(s.one(".box")).style().computed;
        let [solid, page] = ["--box-ground", "--page"].map(|it| style.var_color(it).unwrap().to_rgba8());
        let step = is.rgb().contrast(page.rgb());
        if is.0[0].abs_diff(solid.0[0]) > 1 || !(1.2..1.3).contains(&step) {
            wrong.push(format!("{look:?}: {is:?}, solid it is {solid:?}, and it has {step:.2} against the page"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// "The bright edge inside at half of today" is for what opens. A round pill has little else to be seen by: with half of it the way
/// back to the end was gone on an empty page. And Settings stay as the owner had said yes to them.
#[test]
fn what_opens_has_half_of_the_light_on_its_edge_and_a_pill_and_settings_have_all() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let edge = KINDS.map(|(_, class)| {
        let (behind, rows) = sheet_of(&mut s, class);
        rows.iter().for_each(|it| s.window.ui.set_style(*it, "visibility: hidden"));
        doc_background(&mut s, behind, "#111");
        let image = s.image();
        let [rim, inside] = [40, 50].map(|x| image.pixel(x, 350).0[0]);
        s.window.ui.remove(behind);
        rim.abs_diff(inside)
    });
    let [clear, frost, deep] = edge;
    assert!((8..=13).contains(&frost) && clear >= 17 && deep >= 17, "{edge:?}");
}

/// "Less gradient": a long menu goes on under a soft end, and its glass has one tone from the top to the bottom.
#[test]
fn a_long_menu_has_one_tone_from_its_top_to_its_bottom() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let (behind, rows) = sheet_of(&mut s, "glass pop scroll");
    rows.iter().for_each(|it| s.window.ui.set_style(*it, "visibility: hidden; margin-top: 700px"));
    doc_background(&mut s, behind, "#fff");
    let image = s.image();
    let all: Vec<_> = (60..640).map(|y| image.pixel(450, y).0[0]).collect();
    let (low, high) = (all.iter().min().unwrap(), all.iter().max().unwrap());
    // The grain that the kit puts over each colour is one.
    assert!(high - low <= 3, "from {low} to {high}");
}

/// Seen there too: "An empty box looks like a filled one." Its placeholder and quiet words are read over a white picture, and
/// what one types is clearly lighter than they.
#[test]
fn an_empty_box_does_not_look_like_a_filled_one() {
    let mut s = Screen::new();
    behind_the_box(&mut s);
    s.window.ui.add_sheet("picture", ".answer { background: #fff; } .answer > * { visibility: hidden; }");
    let mut wrong = vec![];
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(500.0);
        let all = empty_part(&mut s);
        let paper = *all.iter().max_by_key(|it| it.0[1]).unwrap();
        let style = &s.window.ui.node(s.one(".field")).style().computed;
        let [typed, quiet] = ["--words", "--words3"].map(|it| style.var_color(it).unwrap().to_rgba8().rgb());
        let (reads, tells) = (quiet.contrast(paper.rgb()), typed.contrast(paper.rgb()) / quiet.contrast(paper.rgb()));
        if reads < 4.5 || tells < 1.6 {
            wrong.push(format!("{look:?}: {quiet:?} on {paper:?} has {reads:.2}, typed words are {tells:.2} lighter"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// "What lies behind is a colour and never a shape", where one reads for minutes: lines as those of a talk behind it.
#[test]
fn behind_settings_a_line_of_words_is_no_shape() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let mut hues = vec![];
    for amount in AMOUNTS {
        lets_through(&mut s, amount);
        let (behind, rows) = sheet_of(&mut s, "glass deep");
        rows.iter().for_each(|it| s.window.ui.set_style(*it, "display: none"));
        // White lines of 11 on black, each 22 high.
        doc_background(
            &mut s,
            behind,
            "repeating-linear-gradient(to bottom, #fff 0px, #fff 11px, #000 11px, #000 22px)",
        );
        let image = s.image();
        let all: Vec<_> = (250..450).map(|y| image.pixel(450, y).0[0]).collect();
        let (low, high) = (all.iter().min().unwrap(), all.iter().max().unwrap());
        assert!(high - low <= 2, "{amount}: the lines stand from {low} to {high}");
        // And a colour is one.
        doc_background(&mut s, behind, "rgb(36 84 214)");
        let [r, _, b, _] = s.image().pixel(450, 350).0;
        assert!(b >= r + 3, "{amount}: blue comes through as {r} and {b}");
        hues.push(b - r);
        s.window.ui.remove(behind);
    }
    // One value says how much of it: more of it has more.
    assert!(hues[1] > hues[0] + 5, "{hues:?}");
}

/// The quietest words of each kind over a white page: at rest, under the pointer and on the row that was chosen. And what is
/// dark blue behind a clear one stays that.
#[test]
fn quiet_words_are_read_over_white_on_each_kind_of_glass() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let mut wrong = vec![];
    let mut ratios = String::new();
    for (amount, (kind, class)) in AMOUNTS.into_iter().flat_map(|it| KINDS.map(|kind| (it, kind))) {
        lets_through(&mut s, amount);
        let (behind, rows) = sheet_of(&mut s, class);
        for look in nova_desk::Ground::ALL {
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            doc_background(&mut s, behind, "white");
            s.over(rows[1]);
            s.run(200.0);
            let image = s.image();
            for (state, row) in ["rests", "under the pointer", "chosen"].into_iter().zip(rows) {
                let [x, y, _, h] = s.rect(row);
                let paper = image.pixel((x + 60.0) as u32, (y + h / 2.0) as u32).rgb();
                let ink = s.window.ui.node(row).style().computed.color(Property::Color).to_rgba8().rgb();
                let is = ink.contrast(paper);
                ratios.push_str(&format!("{kind}, {amount:?}, {look:?}, {state}: {is:.2} on {paper:?}\n"));
                if is < 4.5 {
                    wrong.push(format!("{kind}, {amount:?}, {look:?}, {state}: {ink:?} on {paper:?} has {is:.2}"));
                }
            }
            if kind != "deep" {
                doc_background(&mut s, behind, "#101030");
                let plain = s.image().pixel(450, 350).0;
                // 24 before the owner wanted a little less to come through.
                if plain[2].saturating_sub(plain[0]) < 18 {
                    wrong.push(format!("{look:?}: dark blue became {plain:?}"));
                }
            }
        }
        s.window.ui.remove(behind);
    }
    crate::tests::notes("quiet", &ratios);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Every grey that the window has a name for is lighter on what opens, wherever a line of it uses one: at rest, under the
/// pointer and on the row that was chosen.
#[test]
fn each_quiet_ink_is_read_over_white_on_what_opens() {
    const INKS: [&str; 7] = ["words2", "words3", "step", "helps", "row-rests", "idle", "on-glass"];
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    s.window.ui.add_sheet("inks", &INKS.map(|it| format!(".ink-{it} {{ color: var(--{it}); }}")).join("\n"));
    let (mut wrong, mut ratios) = (vec![], String::new());
    for class in ["glass", "glass clear"] {
        let (behind, rows) = sheet_of(&mut s, class);
        let inks = rows.map(|row| {
            INKS.map(|name| {
                let doc = &mut s.window.ui;
                let ink = doc.create(stencil_ui::Tag::Span);
                doc.add_class(ink, &format!("ink-{name}"));
                doc.append(row, ink);
                ink
            })
        });
        for look in nova_desk::Ground::ALL {
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            doc_background(&mut s, behind, "white");
            s.over(rows[1]);
            s.run(200.0);
            let image = s.image();
            for ((state, row), inks) in ["rests", "under the pointer", "chosen"].into_iter().zip(rows).zip(inks) {
                let [x, y, _, h] = s.rect(row);
                let paper = image.pixel((x + 60.0) as u32, (y + h / 2.0) as u32).rgb();
                for (name, node) in INKS.into_iter().zip(inks) {
                    let ink = s.window.ui.node(node).style().computed.color(Property::Color).to_rgba8().rgb();
                    let is = ink.contrast(paper);
                    ratios.push_str(&format!("{class}, {look:?}, {state}, {name}: {is:.2}\n"));
                    if is < 4.5 {
                        wrong.push(format!("{class}, {look:?}, {state}, {name}: {ink:?} on {paper:?} has {is:.2}"));
                    }
                }
            }
        }
        s.window.ui.remove(behind);
    }
    crate::tests::notes("inks", &ratios);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// How the glass can be set, from the clearest to none at all, with the two that have a name.
const TINTS: [&str; 5] = ["0%", "Clear", "50%", "Tinted", "100%"];

/// An empty sheet of this kind over one colour after the other, and what one sees in its middle.
fn through(s: &mut Screen, class: &str, papers: &[String]) -> Vec<stencil_ui::color::Rgb8> {
    let (behind, rows) = sheet_of(s, class);
    rows.iter().for_each(|it| s.window.ui.set_style(*it, "display: none"));
    let all = papers.iter().map(|paper| {
        doc_background(s, behind, paper);
        s.image().pixel(450, 350).rgb()
    });
    let all = all.collect();
    s.window.ui.remove(behind);
    all
}

/// "I'm on dusk but the glass looks a little bit darker than dusk mode." Over the frame, the page and a card of each look what
/// opens is at least as light as that, and so is a pill.
#[test]
fn glass_is_never_darker_than_the_look_it_lies_on() {
    const GROUNDS: [&str; 5] = ["--navigation", "--page", "--window", "--kind", "--raised"];
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let (mut wrong, mut said) = (vec![], String::new());
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(400.0);
        for tint in [None].into_iter().chain(TINTS.map(Some)) {
            if let Some(tint) = tint
                && !s.window.nova.act(|d| d.set("glass", tint))
            {
                wrong.push(format!("the glass cannot be {tint}"));
                continue;
            }
            s.run(100.0);
            let style = &s.window.ui.node(s.one(".window")).style().computed;
            let grounds = GROUNDS.map(|it| style.var_color(it).unwrap().to_rgba8().rgb().0[1]);
            let papers = grounds.map(|it| format!("rgb({it} {it} {it})"));
            for class in ["glass", "glass clear"] {
                let seen = through(&mut s, class, &papers);
                for ((name, ground), is) in GROUNDS.into_iter().zip(grounds).zip(seen) {
                    said.push_str(&format!("{class}, {look:?}, {tint:?}, {name}: {ground} is {}\n", is.0[1]));
                    if is.0[1] < ground {
                        wrong.push(format!("{class}, {look:?}, {tint:?}: over {name}, {ground}, it is {}", is.0[1]));
                    }
                }
            }
        }
        s.window.nova.act(|d| _ = d.set("glass", "Clear"));
    }
    crate::tests::notes("darker", &said);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// "A little bit less transparent, a tad bit less": of the way from black to white 71 of 255 came through in Dusk. And each step
/// from clear to tinted lets less through, until at the end it is solid.
#[test]
fn glass_lets_a_little_less_through_and_less_with_each_step_to_tinted() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let papers = ["black".to_owned(), "white".to_owned()];
    let mut wrong = vec![];
    for (look, was) in nova_desk::Ground::ALL.into_iter().zip([71, 73, 73, 74]) {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(400.0);
        let way = |s: &mut Screen| {
            s.run(100.0);
            let all = through(s, "glass", &papers);
            u16::from(all[1].0[1].saturating_sub(all[0].0[1]))
        };
        let first = way(&mut s);
        if !(was * 6 / 10..=was * 9 / 10).contains(&first) {
            wrong.push(format!("{look:?}: {first} come through, and {was} did"));
        }
        let all = TINTS.map(|tint| (s.window.nova.act(|d| d.set("glass", tint)), way(&mut s)));
        let falls = all.windows(2).all(|it| it[0].1 > it[1].1);
        if !all.iter().all(|it| it.0) || !falls || all[1].1 != first || all[4].1 > 1 {
            wrong.push(format!("{look:?}: {all:?}, and {first} where nobody chose"));
        }
        s.window.nova.act(|d| _ = d.set("glass", "Clear"));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// However it is set, the grey words of a list are read over a white page: at rest, under the pointer and on the chosen row.
#[test]
fn words_are_read_over_white_however_the_glass_is_set() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let (mut wrong, mut said) = (vec![], String::new());
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        for tint in TINTS {
            assert!(s.window.nova.act(|d| d.set("glass", tint)), "the glass cannot be {tint}");
            let (behind, rows) = sheet_of(&mut s, "glass");
            doc_background(&mut s, behind, "white");
            s.over(rows[1]);
            s.run(200.0);
            let image = s.image();
            for (state, row) in ["rests", "under the pointer", "chosen"].into_iter().zip(rows) {
                let [x, y, _, h] = s.rect(row);
                let paper = image.pixel((x + 60.0) as u32, (y + h / 2.0) as u32).rgb();
                let ink = s.window.ui.node(row).style().computed.color(Property::Color).to_rgba8().rgb();
                let is = ink.contrast(paper);
                said.push_str(&format!("{look:?}, {tint}, {state}: {is:.2} on {paper:?}\n"));
                if is < 4.5 {
                    wrong.push(format!("{look:?}, {tint}, {state}: {ink:?} on {paper:?} has {is:.2}"));
                }
            }
            s.window.ui.remove(behind);
        }
    }
    crate::tests::notes("tints", &said);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A page of the web is no part of the picture that the kit blurs, so there what opens has more of its own. It goes by how the
/// glass is set all the same, from there to solid, and is never darker than what it lies on beside the page.
#[test]
fn beside_a_web_page_the_glass_is_as_it_was_set_too() {
    const GROUNDS: [&str; 5] = ["--navigation", "--page", "--window", "--kind", "--raised"];
    // On Windows a ground is never quite solid, for the sake of the letters on it.
    let full = if cfg!(windows) { 0.997 } else { 1.0 };
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let (root, body) = (s.window.ui.root(), s.window.ui.body());
    let (mut wrong, mut said) = (vec![], String::new());
    for (system, look) in ["windows", "mac"].into_iter().flat_map(|it| nova_desk::Ground::ALL.map(|look| (it, look))) {
        s.window.ui.toggle_class(root, "clear", system == "mac");
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(400.0);
        let style = &s.window.ui.node(s.one(".window")).style().computed;
        let grounds = GROUNDS.map(|it| style.var_color(it).unwrap().to_rgba8().rgb().0[1]);
        let papers = grounds.map(|it| format!("rgb({it} {it} {it})"));
        let all = TINTS.map(|tint| {
            assert!(s.window.nova.act(|d| d.set("glass", tint)), "the glass cannot be {tint}");
            s.run(100.0);
            // As `Watch` says it when a page is in the tab.
            s.window.ui.toggle_class(body, "over-web", true);
            s.run(100.0);
            let own = s.window.ui.node(body).style().computed.var_color("--opens-fill").unwrap().a();
            for ((name, ground), is) in GROUNDS.into_iter().zip(grounds).zip(through(&mut s, "glass", &papers)) {
                said.push_str(&format!("{system}, {look:?}, {tint}, {own:.3}, {name}: {ground} is {}\n", is.0[1]));
                if is.0[1] < ground {
                    wrong.push(format!("{system}, {look:?}, {tint}: over {name}, {ground}, it is {}", is.0[1]));
                }
            }
            let ends = through(&mut s, "glass", &["black".into(), "white".into()]);
            (own, ends[1].0[1].saturating_sub(ends[0].0[1]))
        });
        // At nine tenths so little comes through that two steps can be the same light of 255.
        let less = all.windows(2).all(|it| it[0].0 < it[1].0 && it[0].1 >= it[1].1);
        if !less || all[0].0 < 0.69 || all[4].0 < full - 0.001 || all[4].1 > 1 {
            wrong.push(format!("{system}, {look:?}: of its own, and what comes through: {all:?}"));
        }
        s.window.nova.act(|d| _ = d.set("glass", "Clear"));
    }
    crate::tests::notes("beside-web", &said);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What one allows is read before all else: nothing of the talk shows through the ground of a question, one or several.
#[test]
fn a_question_at_the_box_has_the_ground_of_a_question_and_not_that_of_a_menu() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.asks_first();
    s.say("ask rm -r old");
    s.until("its question", |s| !s.all(".question-place .question").is_empty());
    s.run(600.0);
    let place = s.one(".question-place.glass");
    let (own, blurs) = glass(&s, place);
    let style = &s.window.ui.node(s.window.ui.root()).style().computed;
    let menu = style.var_color("--opens-fill").unwrap().a();
    assert!(blurs && own > 0.5 && own > menu * 1.5, "{own} of its own, a menu has {menu}, blurs: {blurs}");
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
                assert_eq!(glass(&s, s.all(".box")[0]), (full, false), "{look:?}");
                s.still(&format!("solid-{look:?}-{width}-{scene}"));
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

/// Equal 32-point changes, one lighter and one darker, in the same sheet. A pill and what opens show both as well as each other,
/// and through Settings there is not a third as much of them.
#[test]
fn each_kind_shows_as_much_over_white_as_over_dark() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let mut said = String::new();
    let mut wrong = vec![];
    for (kind, class) in KINDS {
        let (behind, rows) = sheet_of(&mut s, class);
        rows.iter().for_each(|it| s.window.ui.set_style(*it, "display: none"));
        doc_background(&mut s, behind, "linear-gradient(to right, #101010 50%, white 50%)");
        let doc = &mut s.window.ui;
        let menu = doc.parent(rows[0]).unwrap();
        for (x, ink) in [(200, "#303030"), (660, "#dfdfdf")] {
            let mark = doc.create(stencil_ui::Tag::Div);
            doc.set_style(
                mark,
                format!("position: absolute; top: 0; bottom: 0; left: {x}px; width: 40px; background: {ink}"),
            );
            doc.insert_before(behind, mark, Some(menu));
        }
        s.run(500.0);
        let image = s.image();
        let [dark, light_line, white, dark_line] = [120, 220, 780, 680].map(|x| image.pixel(x, 350).0[0]);
        let (a, b) = (light_line.saturating_sub(dark), white.saturating_sub(dark_line));
        said.push_str(&format!("{kind}: {dark} to {light_line}, {white} to {dark_line}\n"));
        let right = if kind == "deep" { a <= 5 && b <= 5 } else { a >= 16 && b >= 16 };
        if !right || a.abs_diff(b) > 6 {
            wrong.push(format!("{kind}: {dark} to {light_line}, {white} to {dark_line}"));
        }
        s.window.ui.remove(behind);
    }
    crate::tests::notes("detail", &said);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn each_kind_is_solid_for_who_wants_less_transparency() {
    // On Windows a plain ground is a hair less than whole: `letters`.
    let full = if cfg!(windows) { 0.997 } else { 1.0 };
    let mut s = Screen::new();
    s.window.ui.set_reduced_transparency(true);
    s.types("/");
    s.run(400.0);
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(400.0);
        for what in [".names", ".box"] {
            let (fill, blur) = glass(&s, s.all(what)[0]);
            assert!(fill >= full && !blur, "{look:?}, {what}: {fill}, {blur}");
        }
        for (kind, class) in KINDS {
            let (behind, rows) = sheet_of(&mut s, class);
            s.run(32.0);
            let (fill, blur) = glass(&s, s.window.ui.parent(rows[0]).unwrap());
            assert!(fill >= full && !blur, "{look:?}, {kind}: {fill}, {blur}");
            s.window.ui.remove(behind);
        }
    }
    // Where one sets how clear it is, a word says why that changes nothing.
    for solid in [true, false] {
        s.window.ui.set_reduced_transparency(solid);
        s.key(Key::Escape, Modifiers::default());
        s.general();
        s.run(400.0);
        let said = s.sees(".settings-line:has(.glass-row) .glass-none");
        assert_eq!(said, if solid { vec!["This screen shows no glass"] } else { vec![] });
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
    }
}

/// What stands in the place of glass hides what lies under it, to the last of 255: no word of the page is seen through a menu.
#[test]
fn without_glass_nothing_is_seen_through_what_opens() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    s.window.ui.set_reduced_transparency(true);
    let mut wrong = vec![];
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        for (kind, class) in KINDS {
            let (behind, rows) = sheet_of(&mut s, class);
            rows.iter().for_each(|it| s.window.ui.set_style(*it, "display: none"));
            doc_background(&mut s, behind, "linear-gradient(to right, black 50%, white 50%)");
            let image = s.image();
            let [dark, white] = [220, 680].map(|x| image.pixel(x, 350).0);
            if dark != white {
                wrong.push(format!("{look:?}, {kind}: {dark:?} over black, {white:?} over white"));
            }
            s.window.ui.remove(behind);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// "Solid, all three": somebody wants less transparency, no graphics card draws it, or it is seen over Remote Desktop. While
/// words stream there nothing in the window blurs, so a picture costs what it cost with the solid box of 0.0.10. And when that
/// is over the glass is there again.
#[test]
fn all_glass_is_solid_where_nothing_may_blur_and_comes_back() {
    let card = |software| stencil_ui::gfx::GpuInfo {
        name: "a card".into(),
        backend: "Direct3D 11",
        driver: String::new(),
        software,
        cpu: false,
        cpu_missing: false,
    };
    // On Windows a plain ground is a hair less than whole: `letters`.
    let full = if cfg!(windows) { 0.997 } else { 1.0 };
    for why in ["somebody wants it", "no graphics card", "from afar"] {
        let mut s = Screen::new();
        s.say("say The till takes the order once now.\nhold");
        s.until("it works", |s| s.says(".answer").contains("once now") && !s.all(".talk-now").is_empty());
        s.types("/");
        for on in [true, false] {
            match why {
                "somebody wants it" => {
                    let says = stencil_ui::Preferences { reduce_transparency: on, ..Default::default() };
                    let follows = stencil_window::Doc::preferences(&mut s.window, says);
                    s.window.ui.set_preferences(follows);
                }
                "no graphics card" => stencil_window::GpuPolicy::opened(&mut s.window.lost, &card(on)),
                _ => s.window.rate.far = on,
            }
            s.run(400.0);
            let blur = s.all(".window *").into_iter().filter(|it| glass(&s, *it).1).count();
            assert_eq!(blur == 0, on, "{why}, {on}: {blur} things blur what lies behind them");
            for (kind, class) in KINDS {
                let (behind, rows) = sheet_of(&mut s, class);
                s.run(32.0);
                let (fill, blur) = glass(&s, s.window.ui.parent(rows[0]).unwrap());
                assert_eq!(fill >= full && !blur, on, "{why}, {on}, {kind}: {fill}, {blur}");
                s.window.ui.remove(behind);
            }
        }
    }
}

#[test]
fn each_kind_keeps_the_hue_at_a_picture_edge() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    for (kind, class) in KINDS {
        let (behind, rows) = sheet_of(&mut s, class);
        rows.iter().for_each(|it| s.window.ui.set_style(*it, "display: none"));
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
                        "{kind}: {left:?} to {right:?} at {x}: {rgb:?}"
                    );
                }
                let (a, b) = hue(rgb);
                assert!(
                    a * u + b * v >= -3 * (u.abs() + v.abs()) && (a * v - b * u).abs() <= 4 * (u.abs() + v.abs()),
                    "{kind}: hue at {x}: {rgb:?}"
                );
            }
        }
        s.window.ui.remove(behind);
    }
}

fn doc_background(s: &mut Screen, node: NodeId, paper: &str) {
    s.window.ui.set_style(node, format!("position: fixed; inset: 0; z-index: 99; background: {paper}"));
    s.run(500.0);
}

/// The same with the amount between 0.0.10 and now, and then as it was.
fn in_the_middle(s: &mut Screen, name: &str) {
    for (amount, seen) in [(AMOUNTS[1], true), (AMOUNTS[0], false)] {
        lets_through(s, amount);
        s.run(100.0);
        if seen {
            s.still(name);
        }
    }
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
            if name == "settings" {
                in_the_middle(&mut s, &format!("{look}-{size}-settings-middle"));
            }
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
        s.general();
        s.run(600.0);
        shot(&mut s, "evening-settings");
        in_the_middle(&mut s, &format!("{look}-{size}-evening-settings-middle"));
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
        for node in s.all("*").into_iter().filter(|it| {
            glass(s, *it).1 && s.window.ui.node(*it).style().computed.number(Property::Opacity) != Some(0.0)
        }) {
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

/// `NOVA_PICTURES=<folder>`: the pointer goes down the names over the box and away from them, 60 a second.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_light_of_a_row() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (look, key) in [("night", "night"), ("ultra-black", "black")] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(860.0, 700.0, 2.0);
        s.window.nova.act(|d| _ = d.set("frame", key));
        s.say(&format!("say {}\nhold", RECEIPT.repeat(6)));
        s.until("it works", |s| s.says(".answer").len() > 1000 && !s.all(".talk-now").is_empty());
        s.wheel(".talk-scroll", -330.0);
        s.types("/");
        s.run(600.0);
        let rows = s.all(".name-row");
        for n in 0..90 {
            // A row each 10 pictures, then away.
            let (row, begins) = (n / 10, n % 10 == 0);
            if begins && row < 6 {
                s.over(rows[row + 1]);
            } else if begins && row == 6 {
                s.over_nothing();
            } else {
                s.frame();
            }
            s.picture(&folder.join(format!("film-{look}-{n:04}.png")));
        }
    }
}

/// What a picture costs while a list or Settings is open and the talk behind it moves, three times by turns. `NOVA_AMOUNT=1.35`
/// lets more colour through Settings.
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
    if let Ok(amount) = std::env::var("NOVA_AMOUNT") {
        lets_through(&mut s, &amount);
    }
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

/// What opens over words, a picture, a white page and the list, in each look and however the glass is set, and the page on which
/// one sets it: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_how_the_glass_is_set() {
    let picture = evening();
    for look in nova_desk::Ground::ALL {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.say(&format!("say {}", RECEIPT.repeat(10)));
        s.until("code", |s| !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty());
        s.run(600.0);
        s.wheel(".talk-scroll", -480.0);
        let name = look.name().replace(' ', "-").to_lowercase();
        let pops = |s: &mut Screen, over: &str, open: &str, tint: &str| {
            s.press(open);
            s.run(600.0);
            s.still(&format!("glass-{name}-{over}-{tint}"));
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
        };
        for tint in ["0", "clear", "tinted", "100"] {
            s.window.nova.act(|d| _ = d.set("glass", tint));
            pops(&mut s, "list", "#list-more", tint);
            pops(&mut s, "words", ".model", tint);
        }
        s.window.nova.act(|d| _ = d.set("glass", "clear"));
        for (wide, high) in [(480.0, 800.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(wide, high, 1.0);
            s.run(400.0);
            pops(&mut s, "words", ".model", &format!("clear-{wide}"));
            s.general();
            s.run(600.0);
            s.still(&format!("glass-{name}-settings-{wide}"));
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
        }
        // Later than those above: the ribbon of the first page that opens is still being made then.
        for tint in ["0", "clear", "tinted", "100"] {
            s.window.nova.act(|d| _ = d.set("glass", tint));
            s.general();
            s.run(600.0);
            s.still(&format!("glass-{name}-settings-at-{tint}"));
            s.key(Key::Escape, Modifiers::default());
            s.run(400.0);
        }
        let row = s.one(".answer");
        for over in ["white", "picture"] {
            if over == "picture" {
                crate::talk::sees::paint(&mut s.window.ui, row, "evening", &picture);
            }
            let sheet = ".answer { background: white; } .answer > * { visibility: hidden; }";
            s.window
                .ui
                .replace_sheet("behind", if over == "white" { sheet } else { ".answer > * { visibility: hidden; }" });
            for tint in ["0", "clear", "tinted", "100"] {
                s.window.nova.act(|d| _ = d.set("glass", tint));
                pops(&mut s, over, ".model", tint);
            }
        }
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
            s.say(&format!("plan Read the code, Mend it, Run the checks\nsay {}\nrun npm test\nhold", part.repeat(9)));
            s.until("it works", |s| {
                !s.window.nova.desk.running().is_empty()
                    && !s.all(".talk-now").is_empty()
                    && !s.all(".step-now").is_empty()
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

/// `NOVA_PICTURES=<folder>`: what pops up, over words and over a picture, in a talk that somebody could have. `NOVA_PHOTO=<file>`
/// lies there instead of the painted evening.
#[test]
#[ignore = "pictures"]
fn pictures_of_what_pops_up() {
    let photo = std::env::var_os("NOVA_PHOTO");
    let photo = photo.map_or_else(evening, |it| crate::files::Seen::read(std::path::Path::new(&it), 1360).unwrap());
    let says = "The second press on Pay takes no money any more. It gives back the receipt of the first one.\\n\\n```rust\\nfn pay(order: \
                &Order) -> Result<Paid> {\\n    if let Some(paid) = seen.get(order.id) {\\n        return Ok(paid);\\n    }\\n    \
                charge(order)\\n}\\n```\\n\\nAll 24 tests pass, two of them are new:\\n\\n- pressed twice, paid once\\n- pressed \
                again a day later, paid once\\n\\nThe receipt stands in the talk of the order now, so nobody has to look for it.";
    let ask = "Why was the order paid twice?";
    let plays = serde_json::json!({ ask: format!("say {says}") });
    for look in ["night", "black"] {
        for over in ["words", "picture"] {
            let mut s = crate::six::with("claude");
            std::fs::write(s.folder().join("plays.json"), plays.to_string()).unwrap();
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.window.ui.set_viewport(1440.0, 900.0, 2.0);
            s.say(ask);
            s.until("it answered", |s| !s.all(".answer").is_empty() && s.window.nova.desk.running().is_empty());
            if over == "picture" {
                let row = s.one(".answer");
                crate::talk::sees::paint(&mut s.window.ui, row, "photo", &photo);
                s.window.ui.add_sheet("photo", ".answer > * { visibility: hidden; }");
            }
            s.over_nothing();
            s.run(600.0);
            for (name, open) in [
                ("slash", "/"),
                ("at", "@"),
                ("models", ".model"),
                ("plus", "[id^=\"plus-\"]"),
                ("menu", "[id^=\"more-\"][title=\"More\"]"),
            ] {
                if open.len() == 1 {
                    s.types(open);
                } else if s.all(open).is_empty() {
                    continue;
                } else {
                    s.press(open);
                }
                s.run(600.0);
                s.still(&format!("pops-{look}-{over}-{name}"));
                s.key(Key::Escape, Modifiers::default());
                if open.len() == 1 {
                    s.does(InputEvent::Command(EditCommand::DeleteBackward));
                }
                s.run(500.0);
            }
            s.window.nova.tell_undo("Session settled", |_| ());
            s.run(600.0);
            s.still(&format!("pops-{look}-{over}-note"));
        }
    }
}

/// The box over words, over a picture and over a white page (decided 53), in a talk that somebody could have, in the two looks that
/// the owner looks at: `NOVA_PICTURES=<folder>`. In `NOVA_PAGES=<folder>` lie `before.png` and `after.png` of a white page. Over a
/// command that runs it is in `film_of_a_long_command_behind_the_box`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_box_one_sees_through() {
    let paid = "The till sent the order again when somebody pressed Pay a second time. The first answer was still on its way, so the \
                shop saw two orders and took the money for both.\\n\\n## What I changed\\n\\nEach order has a number now before it goes \
                out. A second press sends the same number, and the shop gives back the receipt of the first one.\\n\\n## How I \
                checked it\\n\\nI pressed Pay twice, and then ten times, with a slow line and with none at all. Each time there was one \
                order and one receipt. All 24 tests pass, and two of them are new.\\n\\n## Who paid twice\\n\\nFour customers did, all of \
                them last Friday between six and seven, when the line was slow. Their orders stand in the list of the shop, and the \
                second payment can go back to them from there.\\n\\n## What it does not change\\n\\nWhoever really wants the same \
                things a second time begins a new order, as before. That one has a number of its own and is paid like any \
                other.\\n\\n## What is left\\n\\nThe four payments are not back yet, because that is money and nobody has said yes \
                to it. The mail to these customers is written and waits in your drafts.\\n\\n## Where it is\\n\\nThe change is small and \
                stands in one place, where the till sends the order. The two new tests stand beside it.";
    let picture = "Yes. The old one was grey all over, because it was taken at noon on a day with rain. I took the same \
                   hill again, an hour before the sun goes down.\\n\\n## What is new\\n\\nThe sky goes from blue to orange \
                   now, and the sun stands to the right, where no word lies over it. The hills in front are the green and \
                   the red of the shop.\\n\\n## What stays\\n\\nIt is as large as the old one, so nothing on the page \
                   moves, and the file weighs less than before. On a phone it is cut from the left, and the sun stays in \
                   sight.\\n\\n## Before and after\\n\\nPull the line to see both.\\n\\n```compare\\nbefore.png | \
                   Before\\nafter.png | After\\n```\\n\\n## Where it shows\\n\\nIt stands at the top of the first page and \
                   in the mail that goes out on Monday. The old picture is still in the folder, in case you want it back.";
    let page = "Each line of a receipt was rounded first, and then all of them were added. On most days that is the \
                   same. On Tuesday three lines ended in half a cent, and together they made one cent too much.\\n\\n## \
                   What I changed\\n\\nThe lines are added first now, and only the sum is rounded. The till, the page and \
                   the mail take that sum from one place, so they cannot differ any more.\\n\\n## How I checked it\\n\\nI \
                   counted all of the receipts of the last month again, and each day is right to the cent. Whoever got a \
                   wrong receipt has a new one in the mail.\\n\\n## The page\\n\\nThis is the week as it was, and as it \
                   is.\\n\\n```compare\\nbefore.png | Before\\nafter.png | After\\n```\\n\\nThe other days were right \
                   already and stay as they are.";
    let asks = [
        ("words", "Why was the order paid twice?", paid),
        ("picture", "Can the picture on the first page be warmer?", picture),
        ("white", "Tuesday is one cent off. Can you find out why?", page),
    ];
    for (look, key) in [("night", "night"), ("ultra-black", "black")] {
        for (over, ask, says) in asks {
            let mut s = crate::six::with("claude");
            std::fs::write(
                s.folder().join("plays.json"),
                serde_json::json!({ ask: format!("say {says}") }).to_string(),
            )
            .unwrap();
            s.window.ui.set_viewport(1440.0, 900.0, 2.0);
            let work = s.folder().join("shop");
            std::fs::create_dir_all(&work).unwrap();
            let work = nova_model::files::real(work).unwrap();
            for (name, warm) in [("before.png", 0.0), ("after.png", 1.0)] {
                match std::env::var_os("NOVA_PAGES") {
                    _ if over == "picture" => evening_in(&work.join(name), warm),
                    Some(pages) => _ = std::fs::copy(std::path::Path::new(&pages).join(name), work.join(name)).unwrap(),
                    None => {
                        stencil_image::write_png(&work.join(name), 1200, 750, &vec![Rgba8([255; 4]); 900_000]).unwrap()
                    }
                }
            }
            let folder = work.to_string_lossy().into_owned();
            let thing = s.window.nova.here().unwrap();
            s.window.nova.act(|d| {
                _ = d.set("frame", key);
                let project = d.make_project(0, "Shop", Some(folder));
                d.choose_project(thing, project);
            });
            s.run(400.0);
            s.say(ask);
            s.until("it answered", |s| {
                !s.all(".answer").is_empty()
                    && s.window.nova.desk.running().is_empty()
                    && (over == "words" || !s.all(".part-both").is_empty())
                    && s.all(".part-shot").iter().all(|it| s.window.ui.painted::<crate::files::Stage>(*it).is_some())
            });
            s.run(1_500.0);
            // What it shows goes behind the box.
            let what = if over == "words" { ".answer" } else { ".part-both" };
            let [it, dock] = [s.one(what), s.one(".dock .box")].map(|it| s.rect(it));
            let part = if over == "words" { 0.84 } else { 0.55 };
            s.wheel(".talk-scroll", (it[1] + it[3] * part) - (dock[1] + dock[3] / 2.0));
            s.over_nothing();
            s.run(900.0);
            s.still(&format!("box-{look}-{over}"));
        }
    }
}

/// What the box costs beside that of 0.0.11, by turns in one program: words stream behind it, and one scrolls through a talk.
/// How long a picture takes, how many take longer than a screen of 60 waits, and what the processors do for all of them. A machine
/// without a graphics card draws on its processor, so there the two can be compared and no more; one with a card says what a
/// person waits. `cargo test -- --ignored --exact --nocapture glass_tests::what_the_box_costs_beside_the_one_before`
#[test]
#[ignore = "a measurement, for a machine that is still"]
fn what_the_box_costs_beside_the_one_before() {
    // The time of all threads of this program, in hundredths of a second. Only Linux tells it without a library.
    let worked = || {
        let all = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
        let after =
            all.rsplit(')').next().unwrap_or_default().split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        [11, 12].iter().filter_map(|n| after.get(*n)?.parse::<u64>().ok()).sum::<u64>()
    };
    const BEFORE: &str = ".box { box-shadow: none; } .box.glass { --pop-fill: rgb(56 56 56 / 78%); --pop-filter: blur(12px) saturate(1.6) brightness(0.35); }";
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.say(&format!("say {}\nhold", RECEIPT.repeat(12)));
    s.until("it works", |s| s.says(".answer").len() > 2000 && !s.all(".talk-now").is_empty());
    s.run(900.0);
    s.window.ui.add_sheet("box", "");
    let mut took: std::collections::BTreeMap<String, (Vec<f64>, u64)> = Default::default();
    // The first turn only warms up.
    for turn in 0..7 {
        let boxes = [("the box of 0.0.11", BEFORE), ("this box", "")];
        for (name, css) in if turn % 2 == 0 { boxes } else { [boxes[1], boxes[0]] } {
            s.window.ui.replace_sheet("box", css);
            s.wheel(".talk-scroll", 100_000.0);
            s.run(600.0);
            for does in ["words stream", "one scrolls"] {
                let answer = s.one(".answer");
                let (mut all, before) = (vec![], worked());
                for n in 0..40 {
                    if does == "words stream" {
                        s.window.ui.set_style(answer, &format!("transform: translateY({}px)", n % 2 * 4));
                        s.frame();
                    } else {
                        s.wheel(".talk-scroll", if n < 20 { -31.0 } else { 31.0 });
                    }
                    let start = std::time::Instant::now();
                    std::hint::black_box(s.image());
                    all.push(start.elapsed().as_secs_f64() * 1000.0);
                }
                if turn > 0 {
                    let to = took.entry(format!("{does}, {name}")).or_default();
                    to.0.extend(all);
                    to.1 += worked() - before;
                }
            }
        }
    }
    for (name, (mut all, worked)) in took {
        all.sort_by(f64::total_cmp);
        let (many, late) = (all.len(), all.iter().filter(|it| **it > 16.7).count());
        println!(
            "{name}: {:.2} ms in the middle of {many}, {:.2} at 95 of 100, {late} late, and {:.1} ms of the processors for each",
            all[many / 2],
            all[many * 95 / 100],
            worked as f64 * 10.0 / many as f64
        );
    }
}
