//! The box floats: the talk goes on behind it and out at the foot of the pane.

use stencil_ui::color::Rgba8;
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Key, Modifiers, NodeId};

use crate::tests::Screen;

fn send(s: &mut Screen, words: String) {
    s.does(InputEvent::Text(words));
    s.run(32.0);
    s.for_an_agent();
    s.key(Key::Enter, Modifiers::default());
}

/// A long talk at 900 by 700, and one stands in the middle of it.
fn middle(then: &str) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let line = "The till takes the order once now, and a second press while it is on its way does nothing.\\n\\n";
    send(&mut s, format!("say {}{then}", line.repeat(80)));
    s.until("the whole answer", |s| {
        s.says(".answer").len() > 6000 && (!then.is_empty() || s.window.nova.desk.running().is_empty())
    });
    s.run(600.0);
    s.wheel(".talk-scroll", -900.0);
    s.over_nothing();
    s.run(600.0);
    s
}

/// One long talk of Nova's own, in its glass or in the pane beside.
fn novas(hold: bool) -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1280.0, 800.0, 1.0);
    s.until("Nova", |s| s.window.nova.desk.nova().is_some());
    crate::reach::come(&mut s.window.nova);
    s.run(300.0);
    let line = "Two people paid twice, both on Monday.\\n\\n";
    let then = if hold { "\nhold" } else { "" };
    send(&mut s, format!("say {}{then}", line.repeat(60)));
    s.until("its answer", |s| {
        s.says(".from-nova .answer").len() > 2000 && s.window.nova.desk.running().is_empty() != hold
    });
    s.run(600.0);
    s.wheel(".from-nova .talk-scroll", -500.0);
    s.run(600.0);
    s
}

fn is_over(s: &mut Screen, x: f32, y: f32, what: &str) -> bool {
    let hit = s.window.ui.hit_test(x, y).unwrap();
    s.window.ui.closest(hit, what).is_some()
}

/// What is drawn at a place with all words of `less` away.
fn grounds(s: &mut Screen, less: &str, places: &[(f32, f32)]) -> Vec<Rgba8> {
    let away: Vec<NodeId> = s.all(less);
    away.iter().for_each(|it| s.window.ui.set_style(*it, "visibility: hidden"));
    s.run(50.0);
    let image = s.image();
    away.iter().for_each(|it| s.window.ui.set_style(*it, ""));
    let scale = s.window.ui.scale;
    places
        .iter()
        .map(|(x, y)| image.pixels[(y * scale) as usize * image.width as usize + (x * scale) as usize])
        .collect()
}

/// How well the words of the first `what` are read there, over a talk that is one white picture.
fn read(s: &mut Screen, what: &str) -> f64 {
    let node = s.all(what)[0];
    // The light is drawn as a background clipped to transparent letters. Use its dimmest ink.
    if what == ".talk-says" {
        s.window.ui.set_style(node, "color: var(--calm)");
        s.run(50.0);
    }
    let ink = s.window.ui.node(node).style().computed.color(Property::Color).to_rgba8();
    let at = s.middle(node);
    let ground = grounds(s, what, &[at])[0];
    ink.rgb().contrast(ground.rgb())
}

fn white(s: &mut Screen) {
    let rows = s.one(".talk-rows");
    s.window.ui.set_style(rows, "background: white");
    s.run(100.0);
}

#[test]
fn the_talk_goes_on_behind_the_box_and_takes_no_press_there() {
    let mut s = middle("");
    let [x, y, _, h] = s.rect(s.one(".box"));
    let [_, from, _, high] = s.rect(s.one(".answer"));
    assert!(from < y && from + high > y + h, "words behind all of it");
    assert!(
        is_over(&mut s, x + 100.0, y - 3.0, ".answer") && !is_over(&mut s, x + 100.0, y - 3.0, ".box"),
        "just above it one is at the words"
    );
    assert!(
        is_over(&mut s, x + 100.0, y + h / 2.0, ".box") && !is_over(&mut s, x + 100.0, y + h / 2.0, ".answer"),
        "on it at the box"
    );
    s.pulls((x + 100.0, y - 3.0), (x + 32.0, y - 52.0));
    assert!(!stencil_ui::input::selection_text(&s.window.ui).is_empty());
    white(&mut s);
    // Beside the box nothing of it fades before its lower corners.
    let [_, top, _, height] = s.rect(s.one(".talk-scroll"));
    let dots = grounds(&mut s, ".none", &[(x - 4.0, top + height - 66.0)]);
    assert!(dots[0].0[0] == 255, "{dots:?}");
}

/// The owner, of what stood there: "Under the chat box, below it, the MacBook and the context area shouldn't be solid. It should be
/// kind of faded, like the top part", and of the line over it: "just blur it out nicely. It should be a very nice clean blur around
/// that area, not some sectioned-off part" (decided 134). So the talk goes on there, as light and not as letters, it ends at the foot
/// of the pane as it does at its head, and nothing of that has a side.
#[test]
fn round_the_box_the_talk_goes_on_softly_and_nothing_there_is_solid() {
    let steps = |all: &[u8]| all.windows(2).map(|it| it[0].abs_diff(it[1])).max().unwrap();
    let mut wrong = vec![];
    for then in ["", "\nplan Read the code, Mend it\nhold"] {
        let mut s = middle(then);
        if !then.is_empty() {
            s.until("its step", |s| !s.all(".step-now").is_empty());
        }
        s.window.ui.set_viewport(900.0, 700.0, 2.0);
        for look in nova_desk::Ground::ALL {
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            let page = crate::start::page_ground(look);
            // A picture that is as wide as the words and all white, and the words themselves.
            let white = ".answer { visibility: visible; background: white; } .answer * { visibility: hidden; }";
            for (over, bare) in [("white", white), ("words", "")] {
                let foot = ".foot-under-box > * { visibility: hidden; }";
                s.window.ui.replace_sheet("bare", &format!("{BARE}{bare}{foot}"));
                s.run(500.0);
                let ([x, y, w, h], [left, top, wide, high]) = (s.rect(s.one(".box")), s.rect(s.one(".talk-scroll")));
                let (image, below) = (s.image(), y + h + 1.0);
                // From one side of the pane to the other. Its line at the left is 1, and at the right is the bar one scrolls with.
                let along = |at: f32| -> Vec<u8> {
                    let dots = (((left + 2.0) * 2.0) as u32)..(((left + wide - 12.0) * 2.0) as u32);
                    dots.map(|n| image.pixel(n, (at * 2.0) as u32).0[0]).collect()
                };
                let mut lines = vec![("under it", below + 6.0)];
                if let Some(line) = s.all(".talk-now").first() {
                    let [_, y, _, h] = s.rect(*line);
                    lines.push(("over it", y + h - 6.0));
                }
                for (name, at) in lines {
                    let dots = along(at);
                    if steps(&dots) > 8 {
                        wrong.push(format!("{look:?} {then:?}, {name} over {over} something has an edge: {dots:?}"));
                    }
                    let most = *dots.iter().max().unwrap();
                    if over == "white" && !(page + 20..=page + 62).contains(&most) {
                        wrong
                            .push(format!("{look:?} {then:?}, {name} the page is {page} and the most of white {most}"));
                    }
                }
                let under = downwards(&image, x + w / 2.0, below, (top + high - below) as usize - 1);
                if over == "white" && (!is_soft(&under) || *under.last().unwrap() > page + 14) {
                    wrong.push(format!("{look:?} {then:?}, it does not go out to the foot: {under:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn at_the_end_the_last_words_stand_free_above_the_box() {
    for then in ["", "\nhold", "\nchoose Refund both, Only tell me"] {
        let mut s = middle(then);
        let above = match then {
            "" => ".box",
            "\nhold" => ".talk-now",
            _ => ".question",
        };
        s.until("what stands at the box", |s| !s.all(above).is_empty());
        s.press(".to-end");
        s.run(900.0);
        let [_, y, _, h] = s.rect(s.one(".row-answer"));
        let [_, end, ..] = s.rect(s.one(".talk-end"));
        let [_, paper, ..] = s.rect(s.one(above));
        // Over the line the last words stand as far as that does over the box (decided 64): `beat_tests`.
        let air = if above == ".talk-now" { 1.0 } else { 24.0 };
        assert!(y + h <= end + 0.5 && end <= paper - air, "{above}: {y} and {h} before {end} over {paper}");
        let scroll = s.one(".talk-scroll");
        assert!((s.window.ui.max_scroll(scroll).y - s.window.ui.node(scroll).scroll.y).abs() < 1.0);
    }
}

/// The full and floating composers share one material: clear glass on both systems, as the owner of 0.0.10 wants it ("Windows
/// doesn't show glass").
#[test]
fn a_session_and_nova_share_the_same_ground_of_the_box() {
    // Nova can float over a new tab that has a composer of its own.
    for (s, selector) in [(middle(""), ".box"), (novas(false), ".messenger .box")] {
        let ground = s.window.ui.node(s.one(selector)).style().computed.color(Property::BackgroundColor);
        assert!(crate::glass_tests::glass(&s, s.one(selector)).1, "{selector}");
        assert!((0.55..=0.8).contains(&ground.a()), "{selector}: {ground:?}");
    }
}

/// The blurred lines can show through. A letter must not leave a sharp edge in the glass.
#[test]
fn no_letter_of_the_talk_comes_through_what_stands_at_the_box() {
    let mut said = String::new();
    for (name, then) in [("rests", ""), ("works", "\nhold"), ("nova", "")] {
        let nova = name == "nova";
        let mut s = if nova { novas(false) } else { middle(then) };
        let (wide, high) = (s.window.ui.viewport.w, s.window.ui.viewport.h);
        s.window.ui.set_viewport(wide, high, 2.0);
        for look in ["night", "ultra"] {
            s.window.ui.replace_sheet("bare", "");
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.run(600.0);
            s.shot(&format!("box-{name}-{look}"));
            let [paper, rows] =
                if nova { [".messenger .box", ".messenger .talk-rows"] } else { [".box", ".talk-rows"] };
            let [x, y, w, h] = s.rect(s.one(paper));
            s.window.ui.replace_sheet("bare", ".box > * { visibility: hidden; }");
            s.run(100.0);
            let place = [x + 22.0, y + 6.0, w - 44.0, h - 12.0];
            let with = crate::tests::dots(&s.image(), place);
            let words = s.one(rows);
            s.window.ui.set_style(words, "visibility: hidden");
            s.run(100.0);
            let without = crate::tests::dots(&s.image(), place);
            s.window.ui.set_style(words, "");
            let width = (place[2] * s.window.ui.scale) as usize;
            let off = with.chunks(width).zip(without.chunks(width)).flat_map(|(a, b)| {
                a.windows(2).zip(b.windows(2)).map(|(a, b)| {
                    let delta = |p: &[Rgba8]| i16::from(p[0].0[0]) - i16::from(p[1].0[0]);
                    delta(a).abs_diff(delta(b))
                })
            });
            let (many, most) = (off.clone().filter(|it| *it > 4).count(), off.max().unwrap());
            let all = with.len();
            said.push_str(&format!("{name}, {look}: {many} of {all} dots show a letter, by {most} of 255 at most\n"));
        }
    }
    crate::tests::notes("box-letters", &said);
    assert!(said.lines().all(|it| it.contains(": 0 of ")), "{said}");
}

/// All that is said over the box, the light along its edge and the way back to the end are out of sight. What lies behind them
/// stays.
const BARE: &str = ".box-above *, .over-lines *, .edge-light, .talk .to-end.to-end { visibility: hidden; }";
/// And the words of the talk, which stand on white then.
const BLANK: &str = ".talk-rows > * { visibility: hidden; }";

/// What is drawn from there down, two dots for each point.
fn downwards(image: &stencil_ui::gfx::Image, x: f32, y: f32, high: usize) -> Vec<u8> {
    (0..high * 2).map(|n| image.pixel((x * 2.0) as u32, (y * 2.0) as u32 + n as u32).0[0]).collect()
}

/// It comes from the talk to what it goes out into in small steps, and never back.
fn is_soft(dots: &[u8]) -> bool {
    // Two steps are the grain of what is drawn here without a graphics card.
    dots.windows(2).all(|it| (-2..=10).contains(&(i16::from(it[0]) - i16::from(it[1]))))
}

/// The owner, of the pieces of glass around those words: "I don't want you doing glass at the foot of the talk. Just clean
/// fading." The page itself stood behind them then, and was too hard: "just blur it out nicely" (decided 134). So behind all that is
/// said there stands one soft ground, from the words down to the box and from one side of the talk to the other, whatever goes by.
/// It holds no letter, and little of the light of a page that is white.
#[test]
fn what_is_said_over_the_box_stands_on_one_soft_ground() {
    let mut s = middle("\nplan Read the code, Mend it\nhold");
    s.until("its step", |s| !s.all(".step-now").is_empty());
    s.window.ui.add_sheet("bare", BARE);
    let mut wrong = vec![];
    for (wide, look) in [900.0, 480.0].into_iter().flat_map(|it| nova_desk::Ground::ALL.map(|look| (it, look))) {
        s.window.ui.set_viewport(wide, 700.0, 2.0);
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        for over in ["", "background: white"] {
            let rows = s.one(".talk-rows");
            s.window.ui.set_style(rows, over);
            // The talk moves behind it by some lines.
            for step in [0.0, 7.0, 7.0] {
                s.wheel(".talk-scroll", step);
                s.run(400.0);
                let ([x, _, w, _], [_, y, ..]) = (s.rect(s.one(".answer")), s.rect(s.one(".talk-now")));
                let [_, paper, ..] = s.rect(s.one(".box"));
                let page = crate::start::page_ground(look);
                let dots = crate::tests::dots(&s.image(), [x, y + 7.0, w, paper - y - 7.0]);
                let most = if over.is_empty() { page + 16 } else { page + 44 };
                let seen = dots.iter().filter(|it| !(page - 1..=most).contains(&it.0[0])).count();
                let sharp = dots.chunks((w * 2.0) as usize).flat_map(|it| it.windows(2));
                let sharp = sharp.filter(|it| it[0].0[0].abs_diff(it[1].0[0]) > 4).count();
                if seen + sharp > 0 {
                    let light = dots.iter().map(|it| it.0[0]).max().unwrap();
                    wrong.push(format!("{look:?} at {wide}, {over}: {seen} of {} dots are no ground, up to {light} on {page}, and {sharp} are an edge", dots.len()));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// So slowly that no eye finds where it begins or ends: in none of these half points more than five of 255.
fn has_no_edge(dots: &[u8]) -> bool {
    dots.windows(2).all(|it| (-2..=5).contains(&(i16::from(it[0]) - i16::from(it[1]))))
}

/// "It should just be a fluid transition": over a talk that is all white the ground comes in small steps, at every place of its
/// width the same. Within one line of the talk that was still an edge for the owner, "aka blur, still looks like a hard cutoff"
/// (decided 156): it takes four lines now, and further up nothing fades.
#[test]
fn over_the_box_the_talk_goes_out_in_one_soft_curve() {
    let mut s = middle("\nplan Read the code, Mend it\nhold");
    s.until("its step", |s| !s.all(".step-now").is_empty());
    s.window.ui.set_viewport(900.0, 700.0, 2.0);
    white(&mut s);
    s.window.ui.add_sheet("bare", &format!("{BARE}{BLANK}"));
    s.run(400.0);
    s.shot("curve");
    let ([x, _, w, _], [_, y, ..]) = (s.rect(s.one(".answer")), s.rect(s.one(".talk-now")));
    let image = s.image();
    let all = [0.0, 0.2, 0.5, 0.8, 1.0].map(|part| downwards(&image, x + w * part, y - 104.0, 111));
    for one in &all {
        assert!(one.iter().zip(&all[0]).all(|(a, b)| a.abs_diff(*b) <= 2), "at each place the same: {all:?}");
    }
    let (one, page) = (&all[0], crate::start::page_ground(nova_desk::Ground::Night));
    assert!(one[..12].iter().all(|it| *it > 250) && (page..=page + 30).contains(one.last().unwrap()), "{one:?}");
    assert!(has_no_edge(one), "{one:?}");
    // The first third of the way is hardly seen, and a line before what is said there only a shadow of the talk is left.
    assert!(one[80] > 190 && one[160] < 110, "{one:?}");
    // Whoever is at the end reads until right over what is said there.
    let (scroll, far) = (s.one(".talk-scroll"), s.window.ui.max_scroll(s.one(".talk-scroll")).y);
    s.window.ui.set_scroll(scroll, 0.0, far);
    s.run(600.0);
    let [_, y, ..] = s.rect(s.one(".talk-now"));
    let one = downwards(&s.image(), x + w / 2.0, y - 104.0, 96);
    assert!(one.iter().all(|it| *it > 250), "{one:?}");
}

/// Also what stands there by itself, as that a session is settled: the words of the talk ran through it.
#[test]
fn a_line_that_stands_alone_over_the_box_is_on_that_ground_too() {
    let mut s = middle("");
    let thing = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.settle(thing, true));
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(thing)));
    s.until("its line", |s| !s.all(".talk-settled").is_empty());
    s.window.ui.set_viewport(900.0, 700.0, 2.0);
    s.run(600.0);
    s.wheel(".talk-scroll", -900.0);
    s.over_nothing();
    s.run(600.0);
    for step in [0.0, 7.0, 7.0] {
        s.wheel(".talk-scroll", step);
        s.run(400.0);
        // Over its words the talk still goes out.
        let [x, y, w, h] = s.rect(s.one(".talk-settled"));
        let (off, all) = through(&mut s, [x, y + 7.0, w, h - 7.0], ".talk-rows");
        assert!(off == 0, "{off} of {all} dots of the line are words of the talk");
    }
    s.shot("line-alone");
    white(&mut s);
    s.window.ui.add_sheet("bare", &format!("{BARE}{BLANK}"));
    s.run(400.0);
    let ([x, _, w, _], [_, y, ..]) = (s.rect(s.one(".answer")), s.rect(s.one(".talk-settled")));
    let one = downwards(&s.image(), x + w / 2.0, y - 104.0, 111);
    assert!(one[0] > 250 && has_no_edge(&one), "{one:?}");
    // With nothing there the talk goes on up to the box, and goes out as softly before that.
    s.window.nova.act(|d| d.settle(thing, false));
    s.until("nothing", |s| s.all(".talk-settled").is_empty());
    s.run(400.0);
    let [_, paper, ..] = s.rect(s.one(".box"));
    let one = downwards(&s.image(), x + w / 2.0, paper - 104.0, 103);
    assert!(one[..12].iter().all(|it| *it > 250) && has_no_edge(&one), "{one:?}");
}

/// "It should just be a fluid transition": also with nothing said over the box, and over a question, no line of the talk is cut in
/// half. It goes out over four lines before that, and the last words of the talk stand 24 above it.
#[test]
fn before_the_box_and_before_a_question_the_talk_goes_out_softly_too() {
    for (then, on) in [("", ".box"), ("\nchoose Refund both, Only tell me", ".question")] {
        let mut s = middle(then);
        s.until("what stands there", |s| !s.all(on).is_empty());
        s.window.ui.set_viewport(900.0, 700.0, 2.0);
        white(&mut s);
        s.window.ui.add_sheet("bare", &format!("{BARE}{BLANK}"));
        s.run(400.0);
        let ([x, _, w, _], [_, y, ..], image) = (s.rect(s.one(".answer")), s.rect(s.one(on)), s.image());
        let all = [0.0, 0.2, 0.5, 0.8, 1.0].map(|part| downwards(&image, x + w * part, y - 104.0, 103));
        for one in &all {
            assert!(one.iter().zip(&all[0]).all(|(a, b)| a.abs_diff(*b) <= 2), "{on}, at each place the same: {all:?}");
        }
        let one = &all[0];
        assert!(one[..12].iter().all(|it| *it > 250) && has_no_edge(one), "{on}: {one:?}");
        assert!(*one.last().unwrap() < 60, "{on}: what goes on there is cut in half, {one:?}");
    }
}

/// On Nova's own page the sign of a helper or a command can stand alone over the box, and then the talk was cut there: its soft edge
/// came and went with that sign, and with the work itself. The talk goes on beside the sign, and goes out where it does without one.
#[test]
fn a_lone_sign_over_novas_box_changes_nothing_of_how_the_talk_goes_out() {
    // Its page, and not its glass, through which one sees what lies behind it.
    let page = |then: &str| {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1280.0, 800.0, 2.0);
        s.until("Nova", |s| s.window.nova.desk.nova().is_some());
        s.press("#nova-tile");
        s.run(300.0);
        let line = "Two people paid twice, both on Monday.\\n\\n";
        send(&mut s, format!("say {}{then}", line.repeat(60)));
        s.until("its answer", |s| {
            s.says(".messenger .answer").len() > 2000 && s.window.nova.desk.running().is_empty() == then.is_empty()
        });
        s.run(600.0);
        s.wheel(".messenger .talk-scroll", -500.0);
        s.over_nothing();
        s.run(600.0);
        let rows = s.one(".messenger .talk-rows");
        s.window.ui.set_style(rows, "background: white");
        s.window.ui.add_sheet("bare", &format!("{BARE}{BLANK}"));
        s.run(400.0);
        s
    };
    let goes_out = |s: &mut Screen| {
        let ([x, _, w, _], [_, y, ..]) = (s.rect(s.one(".messenger .talk-rows")), s.rect(s.one(".messenger .box")));
        let image = s.image();
        [0.2, 0.5, 0.8].map(|part| downwards(&image, x + w * part, y - 24.0, 23))
    };
    let rests = goes_out(&mut page(""));
    assert!(is_soft(&rests[0]) && *rests[0].last().unwrap() < 120, "at rest: {rests:?}");
    let mut s = page("\nhold");
    for signs in [0, 1] {
        if signs == 1 {
            let thing = s.window.nova.desk.nova().unwrap();
            let page = crate::pages::tests::left_there(&mut s, thing, &["https://shop.example/"])[0];
            s.window.nova.act(|d| d.put_behind(page));
            s.run(600.0);
        }
        assert_eq!(s.all(".messenger .only-signs .over-signs").len(), signs);
        for (one, was) in goes_out(&mut s).iter().zip(&rests) {
            assert!(one.iter().zip(was).all(|(a, b)| a.abs_diff(*b) <= 2), "{signs}: {one:?}, and at rest {was:?}");
        }
    }
}

/// A small page that needs the room goes past the words on both sides. Over the box it went out with them, and beside the box it stood
/// there to the foot of the pane, with a hard step where the one met the other. It goes on there as softly as over the box and under
/// it, and out at the foot (decided 134).
#[test]
fn a_wide_page_goes_out_beside_the_box_where_it_does_over_it() {
    let mut wrong = vec![];
    for (wide, then) in [(1740.0, ""), (1740.0, "\nhold"), (1400.0, "")] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        let page = "```page\\ntitle Rooms\\n<body><div class=three>Here</div>\\n```\\n\\n";
        let line = "The till takes the order once now.\\n\\n".repeat(20);
        send(&mut s, format!("say {line}{page}{line}{then}"));
        s.until("the whole answer", |s| {
            s.says(".answer").matches("The till").count() == 40 && !s.all(".inlay.goes-wide").is_empty()
        });
        s.window.ui.add_sheet(
            "white",
            ".inlay.inlay { height: 1600px; background: white; } .inlay > * { visibility: hidden; }",
        );
        s.window.ui.add_sheet("bare", BARE);
        s.run(600.0);
        let high = s.rect(s.one(".inlay"))[1];
        s.wheel(".talk-scroll", high);
        s.over_nothing();
        s.run(600.0);
        s.shot(&format!("wide-page-{wide}{}", then.replace('\n', "-")));
        let [[x, _, w, _], [left, paper, across, _], [_, y, _, h]] =
            [".inlay", ".box", ".talk"].map(|it| s.rect(s.one(it)));
        assert!(x + 60.0 < left && x + w - 60.0 > left + across, "it goes past the box on both sides");
        let (image, from) = (s.image(), paper - 150.0);
        let page = crate::start::page_ground(nova_desk::Ground::Night);
        // Where half of it is gone, in points from the first.
        let half = |dots: &[u8]| dots.iter().position(|it| *it < 128).map_or(f32::MAX, |it| it as f32 / 2.0);
        let over = half(&downwards(&image, left + across / 2.0, from, 152));
        // Outside the round corners of the box nothing of it is left either.
        for (name, at) in [("left", left + 1.0), ("right", left + across - 1.5)] {
            let one = downwards(&image, at, paper + 6.0, 2);
            if one.iter().any(|it| it.abs_diff(page) > 40) {
                wrong.push(format!("{wide}{then:?}, the {name} corner shows it: {one:?}"));
            }
        }
        for (name, at) in
            [("far left", x + 4.0), ("left", left - 8.0), ("right", left + across + 8.0), ("far right", x + w - 4.0)]
        {
            let one = downwards(&image, at, from, (y + h - from) as usize - 1);
            let below = one[310..].iter().max().unwrap();
            let left = one.last().unwrap();
            if one[0] != 255
                || !has_no_edge(&one)
                || (half(&one) - over).abs() > 3.0
                || !(page + 20..=page + 62).contains(below)
                || *left > page + 14
            {
                let gone = half(&one);
                wrong.push(format!("{wide}{then:?}, {name}: half gone at {gone}, over the box at {over}; beside the box up to {below}, at the foot {left}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// "Just clean fading around that whole top part": in the pane and in Nova's glass, and at the very begin of a talk nothing is
/// out of sight, so nothing fades.
#[test]
fn at_its_upper_edge_the_talk_goes_out_in_the_same_soft_curve() {
    for (mut s, talk) in [(middle(""), ".talk"), (novas(false), ".messenger")] {
        let (wide, high) = (s.window.ui.viewport.w, s.window.ui.viewport.h);
        s.window.ui.set_viewport(wide, high, 2.0);
        let (rows, scroll) = (s.one(&format!("{talk} .talk-rows")), s.one(&format!("{talk} .talk-scroll")));
        s.window.ui.set_style(rows, "background: white");
        s.window.ui.add_sheet("bare", BLANK);
        s.run(400.0);
        s.shot(&format!("upper{talk}"));
        let [x, y, w, _] = s.rect(rows).map(f32::round);
        // Below the thin light at the edge of the pane.
        let top = s.rect(scroll)[1] + 1.0;
        assert!(y < top - 30.0, "{talk}: one is in the middle of it, {y} over {top}");
        let image = s.image();
        // At the right the buttons of the pane lie over it.
        let all = [0.1, 0.4, 0.7].map(|part| downwards(&image, x + w * part, top, 39));
        for one in &all {
            let up: Vec<_> = one.iter().rev().copied().collect();
            assert!(one[0] < 90 && one[2 * 24..].iter().all(|it| *it >= 253), "{talk}: {one:?}");
            assert!(is_soft(&up), "{talk}: {one:?}");
        }
        s.window.ui.set_scroll(scroll, 0.0, 0.0);
        s.run(400.0);
        let one = downwards(&s.image(), x + w / 2.0, top, 30);
        assert!(one.iter().all(|it| *it >= 253), "{talk}, at its begin: {one:?}");
    }
}

/// The head of a long table stays in sight: whole, below where the talk goes out, and none of its rows comes out over it.
#[test]
fn the_head_of_a_long_table_stands_below_where_the_talk_goes_out() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 2.0);
    let rows = "| Monday | 214 | 14:32 |\\n".repeat(60);
    send(&mut s, format!("say | Day | Orders | When |\\n|---|---|---|\\n{rows}"));
    s.until("all of it", |s| s.all(".answer td").len() == 180 && s.window.nova.desk.running().is_empty());
    s.run(600.0);
    s.wheel(".talk-scroll", -500.0);
    s.over_nothing();
    s.run(600.0);
    let ([x, _, w, _], [_, head, _, high]) = (s.rect(s.one(".answer")), s.rect(s.one(".answer thead")));
    // Below the thin light at the edge of the pane.
    let top = s.rect(s.one(".talk-scroll"))[1] + 1.0;
    assert!((10.0..24.0).contains(&(head - top)), "its head is at {head} under {top}");
    let bright = |s: &mut Screen| {
        crate::tests::dots(&s.image(), [x, head, w, high]).iter().map(|it| u32::from(it.0[0])).sum::<u32>()
    };
    let seen = bright(&mut s);
    let page = crate::start::page_ground(nova_desk::Ground::Night);
    // At the right the buttons of the pane lie over it.
    let over = crate::tests::dots(&s.image(), [x, top, w * 0.7, head - top - 1.0]);
    let over = over.iter().filter(|it| it.0[0].abs_diff(page) > 2).count();
    assert!(over == 0, "{over} dots of its rows stand over it");
    s.shot("table-head");
    s.window.ui.add_sheet("bare", ".talk-fades { display: none; }");
    s.stands();
    let whole = bright(&mut s);
    assert!(whole.abs_diff(seen) * 100 < whole, "it is as bright as without a fade: {seen} of {whole}");
}

/// What leads to a table, words or a heading, stands whole over its head. What covers the rows that go under the head cut the
/// feet of the line before it.
#[test]
fn the_line_before_a_table_is_whole() {
    for before in ["Every jug, query by query:", "### Every jug, query by query"] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(900.0, 700.0, 2.0);
        send(&mut s, format!("say {before}\\n\\n| Day | Orders |\\n|---|---|\\n| Monday | 214 |"));
        s.until("all of it", |s| s.all(".answer td").len() == 2 && s.window.nova.desk.running().is_empty());
        s.over_nothing();
        s.run(600.0);
        let line = s.one(".answer :is(p, h3)");
        assert!(s.rect(line)[1] < s.rect(s.one(".answer thead"))[1]);
        let place = s.rect(line);
        let seen = crate::tests::dots(&s.image(), place);
        let head = ".reads:not(.messenger) .talk-scroll .md .even:not(.broad) thead";
        s.window.ui.add_sheet("bare", &format!("{head} {{ box-shadow: none; }}"));
        s.stands();
        let whole = crate::tests::dots(&s.image(), place);
        let cut = seen.iter().zip(&whole).filter(|(a, b)| a.0[0].abs_diff(b.0[0]) > 2).count();
        assert!(cut == 0, "{before}: {cut} dots of it are cut off");
    }
}

/// The arrow behind the word of the last column stands beside the table, and the ring of a head cell that has the keyboard goes
/// around it. What ends the cover of the rows cut both.
#[test]
fn the_arrow_and_the_ring_at_the_head_of_a_table_are_whole() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 2.0);
    let rows = [("Monday", 214), ("Tuesday", 187), ("Friday", 342)].map(|it| format!("\\n| {} | {} |", it.0, it.1));
    send(&mut s, format!("say Every day:\\n\\n| Day | Orders |\\n|---|---|{}", rows.concat()));
    s.until("all of it", |s| s.all(".answer th.sorts").len() == 2 && s.window.nova.desk.running().is_empty());
    s.over_nothing();
    s.run(600.0);
    let last = s.all(".answer th.sorts")[1];
    let [x, y, w, h] = s.rect(last);
    let place = [x - 6.0, y - 5.0, w + 20.0, h + 10.0];
    let looks = |s: &mut Screen| {
        s.stands();
        crate::tests::dots(&s.image(), place)
    };
    let bare = looks(&mut s);
    s.window.ui.focus(last);
    s.key(Key::Enter, Modifiers::default());
    s.run(600.0);
    let seen = looks(&mut s);
    let table = ".reads:not(.messenger) .talk-scroll .md .even:not(.broad)";
    s.window.ui.add_sheet("bare", &format!("{table} {{ clip-path: none; }} {table} thead {{ box-shadow: none; }}"));
    let whole = looks(&mut s);
    let other = |a: &[Rgba8], b: &[Rgba8]| a.iter().zip(b).filter(|(a, b)| a.0[0].abs_diff(b.0[0]) > 2).count();
    assert!(other(&bare, &whole) > 100, "there is a ring, and an arrow");
    let cut = other(&seen, &whole);
    assert!(cut == 0, "{cut} dots of them are cut off");
}

/// In a narrow pane the groups stand close to each other, and no scrap of a word is left between or beside them.
#[test]
fn in_a_narrow_pane_no_scrap_of_a_word_stands_in_the_row_over_the_box() {
    let mut s = middle("\nplan Read the code, Mend it\nhold");
    s.window.ui.set_viewport(480.0, 700.0, 2.0);
    s.until("its step", |s| !s.all(".step-now").is_empty());
    s.window.ui.add_sheet("bare", ".talk-now > * > *, .talk-now .ico, .talk .to-end.to-end { visibility: hidden; }");
    let mut wrong = vec![];
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        for step in [0.0, 7.0, 7.0] {
            s.wheel(".talk-scroll", step);
            s.run(1500.0);
            let [x, y, w, h] = s.rect(s.one(".talk-now"));
            let wide = ((w + 40.0) * 2.0) as usize;
            let dots = crate::tests::dots(&s.image(), [x - 20.0, y + 6.0, w + 40.0, h - 6.0]);
            let edge = |it: &[Rgba8]| it[0].0[0].abs_diff(it[1].0[0]) > 12;
            let sharp = dots.chunks(wide).flat_map(|it| it.windows(2)).filter(|it| edge(it)).count();
            if sharp > 0 {
                wrong.push(format!("{look:?} after {step}: {sharp} sharp dots"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The words of a talk stand in one column, with the row and the box over them. Whoever presses along the row, also between
/// two things in it, is at none of what lies behind: "its Copy button least of all".
#[test]
fn a_press_along_the_row_over_the_box_reaches_nothing_that_lies_behind_it() {
    let works = {
        let mut s = Screen::new();
        s.window.ui.set_viewport(900.0, 700.0, 1.0);
        let lines = "One line of an answer.\\n\\n";
        send(&mut s, format!("say {}The first receipt comes back.", lines.repeat(20)));
        s.until("the first answer", |s| {
            s.says(".answer").contains("comes back") && s.window.nova.desk.running().is_empty()
        });
        send(&mut s, format!("say {}\nhold", lines.repeat(12)));
        s.until("the second one", |s| s.all(".answer").len() == 2 && !s.all(".talk-now").is_empty());
        s
    };
    let nova = {
        let mut s = novas(false);
        send(&mut s, format!("say {}\nhold", "And the till is mended.\\n\\n".repeat(12)));
        s.until("its second answer", |s| {
            s.all(".messenger .answer").len() > 1 && !s.window.nova.desk.running().is_empty()
        });
        let nova = s.window.nova.desk.nova().unwrap();
        let page = crate::pages::tests::left_there(&mut s, nova, &["https://shop.example/"])[0];
        s.window.nova.act(|d| d.put_behind(page));
        s.until("the sign of the page", |s| !s.all(".messenger .talk-now").is_empty());
        s
    };
    for (name, mut s, talk) in [("works", works, ".talk"), ("nova", nova, ".messenger")] {
        s.run(900.0);
        let row = s.one(&format!("{talk} .talk-now"));
        // The Copy of an answer comes right behind the row.
        let (_, to) = s.middle(row);
        let mut copy = s.all(&format!("{talk} .told-copy"))[0];
        for _ in 0..4 {
            copy = s.all(&format!("{talk} .told-copy"))[0];
            let (_, from) = s.middle(copy);
            s.wheel(&format!("{talk} .talk-scroll"), from - to);
            s.run(600.0);
        }
        let ((x, at), [left, y, wide, high]) = (s.middle(copy), s.rect(s.one(&format!("{talk} .box-above"))));
        assert!((at - to).abs() < 4.0, "{name}: Copy at {at}, the row at {to}");
        while s.clipboard().is_some() {}
        let mut lit = vec![];
        let steps = (0..(wide / 9.0) as usize).map(|n| left + 2.0 + n as f32 * 9.0).chain([x]);
        for (x, y) in steps.flat_map(|x| [y + 1.0, at, y + high + 4.0].map(|y| (x, y))) {
            let hit = s.window.ui.hit_test(x, y).unwrap();
            if s.window.ui.closest(hit, ".talk-scroll").is_some() {
                lit.push((x as i32, y as i32));
            }
            // What is in the row does what it says. All between is for nothing.
            if s.window.ui.closest(hit, "button, .box").is_none() {
                s.press_at(x, y, stencil_ui::PointerButton::Primary);
                assert_eq!(s.clipboard(), None, "{name}: copied at {x}, {y}");
            }
        }
        assert!(lit.is_empty(), "{name}: the talk behind takes the pointer at {lit:?}");
    }
}

/// "Not behind its signs": the sign of a page that stands there alone lay in a dark oval. It is a small piece of glass like
/// every other, and right beside it is what was there.
#[test]
fn a_lone_sign_over_novas_box_is_a_small_piece_of_glass_without_a_cloud() {
    let mut s = novas(true);
    let nova = s.window.nova.desk.nova().unwrap();
    let page = crate::pages::tests::left_there(&mut s, nova, &["https://shop.example/"])[0];
    s.window.nova.act(|d| d.put_behind(page));
    let mut wrong = vec![];
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(500.0);
        let row = s.one(".messenger .talk-rows");
        s.window.ui.set_style(row, "background: white");
        s.run(300.0);
        let sign = s.one(".messenger .over-signs");
        if !crate::glass_tests::glass(&s, sign).1 {
            wrong.push(format!("{look:?}: the sign is not on glass"));
        }
        let [x, y, _, h] = s.rect(sign);
        let beside = grounds(&mut s, ".messenger .talk-row", &[(x - 5.0, y + h / 2.0), (x - 40.0, y + h / 2.0)]);
        if beside[0].0[0].abs_diff(beside[1].0[0]) > 6 {
            wrong.push(format!("{look:?}: {beside:?} right beside the sign and further away"));
        }
        s.shot(&format!("lone-sign-{}", look.key()));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// At Nova's own box, where nothing fades before it, it lay half on the box.
#[test]
fn the_way_back_to_the_end_stands_right_over_the_box() {
    for (mut s, talk) in [(middle(""), ".talk"), (novas(false), ".messenger")] {
        let [_, y, _, h] = s.rect(s.one(&format!("{talk} .to-end")));
        let [_, top, ..] = s.rect(s.one(&format!("{talk} .box")));
        assert!((4.0..12.0).contains(&(top - y - h)), "{talk}: {y} and {h} over {top}");
    }
}

#[test]
fn what_stands_at_the_box_is_read_over_a_white_picture() {
    let both = ["", "\nplan Read the code, Mend it\nhold"];
    for (then, look) in
        both.into_iter().flat_map(|then| ["night", "dusk", "ultra", "black"].map(move |look| (then, look)))
    {
        let mut s = middle(then);
        assert!(s.window.nova.act(|d| d.set("frame", look)));
        if then.ends_with("hold") {
            s.until("its step", |s| !s.all(".step-now").is_empty());
        }
        white(&mut s);
        let style = &s.window.ui.node(s.one(".field")).style().computed;
        let ink = style.var_color("--words3").unwrap().to_rgba8().rgb();
        let at = s.middle(s.one(".field"));
        let ground = grounds(&mut s, ".writes", &[at])[0].rgb();
        assert!(ink.contrast(ground) >= 4.5, "{look} placeholder {ink:?} on {ground:?}");
        let line = [".talk-says", ".talk-since", ".step-now .fades"];
        let line = line.into_iter().filter(|_| then.ends_with("hold"));
        for what in [".foot-under-box .fades", ".foot-under-box", ".box .model", ".box .effort"].into_iter().chain(line)
        {
            let is = read(&mut s, what);
            assert!(is >= 4.5, "{look} {then} {what}: {is}");
        }
    }
}

/// Read the actual row colours over a picture, including the highlight under the chosen row.
#[test]
fn clear_glass_menu_words_are_read_over_a_white_image() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("white.png");
    stencil_image::write_png(&path, 64, 64, &[Rgba8([255; 4]); 4096]).unwrap();
    let picture = crate::files::Seen::read(&path, 64).unwrap();
    let mut wrong = vec![];
    for look in nova_desk::Ground::ALL {
        let mut s = middle("");
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        let row = s.one(".answer");
        super::sees::paint(&mut s.window.ui, row, "white", &picture);
        s.window.ui.add_sheet("picture", ".answer > * { visibility: hidden; }");
        s.run(400.0);
        let [x, y, w, _] = s.rect(s.one(".box"));
        let behind = grounds(&mut s, ".none", &[(x + w / 2.0, y - 180.0)])[0];
        assert!(behind.0[..3].iter().all(|it| *it > 220), "{behind:?}");
        s.types("/");
        s.run(400.0);
        let mut check = |s: &mut Screen, what: &str| {
            let ratio = read(s, what);
            if ratio < 4.5 {
                wrong.push(format!("{look:?} {what}: {ratio:.2}"));
            }
        };
        for row in [".name-row.on", ".name-row:not(.on)"] {
            for part in [".is", ".tells", ".whose"] {
                check(&mut s, &format!("{row} {part}"));
            }
        }
        s.key(Key::Escape, Modifiers::default());
        s.key(Key::Backspace, Modifiers::default());
        s.press("button[aria-label^=\"Model\"]");
        s.run(400.0);
        for what in [".sheet .model-row:not(.on) .models-name", ".sheet .model-row.on .models-name"] {
            check(&mut s, what);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The same for a menu of the kit: its words and its keys, at rest, under the pointer and on the line that the keyboard chose.
#[test]
fn the_words_of_a_menu_are_read_over_a_white_image() {
    let (mut wrong, mut said) = (vec![], String::new());
    for look in nova_desk::Ground::ALL {
        let mut s = middle("");
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.window.ui.add_sheet("white", ".talk { background: white; } .talk > * { visibility: hidden; }");
        s.run(400.0);
        s.press("button[id^=\"more-\"]");
        s.run(400.0);
        let rows = s.all(".pop .mi");
        let [x, y, w, h] = s.rect(rows[0]);
        let paper = |s: &mut Screen, row: NodeId| {
            let [x, y, _, h] = s.rect(row);
            grounds(s, ".none", &[(x + 4.0, y + h / 2.0)])[0].rgb()
        };
        for state in ["rests", "under the pointer", "chosen by key"] {
            match state {
                "rests" => s.over_nothing(),
                "under the pointer" => s.over(rows[0]),
                _ => {
                    s.over_nothing();
                    s.key(Key::Down, Modifiers::default());
                }
            }
            s.run(300.0);
            let row = s.all(".pop .mi.sel").first().copied().unwrap_or(rows[0]);
            let paper = paper(&mut s, row);
            let keys = s.window.ui.query_all_in(row, ".sub, .sub .kbd").unwrap();
            for (what, node) in [("words", Some(row)), ("keys", keys.last().copied())] {
                let Some(node) = node else { continue };
                let ink = s.window.ui.node(node).style().computed.color(Property::Color).to_rgba8().rgb();
                let is = ink.contrast(paper);
                said.push_str(&format!("{look:?}, {state}, {what}: {is:.2}, {ink:?} on {paper:?}\n"));
                if is < 4.5 {
                    wrong.push(format!("{look:?}, {state}, {what}: {ink:?} on {paper:?} has {is:.2}"));
                }
            }
        }
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        let behind = grounds(&mut s, ".none", &[(x + w / 4.0, y + h / 2.0)])[0];
        assert!(behind.0[..3].iter().all(|it| *it > 220), "the picture lies behind the menu: {behind:?}");
    }
    crate::tests::notes("menu", &said);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A lone earlier-page button must not dim the whole conversation.
#[test]
fn an_earlier_page_leaves_novas_words_visible_to_the_box() {
    let mut s = novas(true);
    let nova = s.window.nova.desk.nova().unwrap();
    // A page opened from the floating window starts in front until the person puts it away.
    let page = crate::pages::tests::left_there(&mut s, nova, &["https://shop.example/"])[0];
    s.window.nova.act(|d| d.put_behind(page));
    for beside in [false, true] {
        if beside {
            s.press("#reach-beside");
            s.run(900.0);
            s.wheel(".messenger .talk-scroll", -500.0);
        }
        s.run(500.0);
        s.shot(&format!("nova-page-{beside}"));
        let sign = s.one(".messenger .over-sign.past");
        let (sx, sy) = s.middle(sign);
        assert!(is_over(&mut s, sx, sy, ".over-sign"));
        let [x, y, ..] = s.rect(s.one(".messenger .box"));
        let row = s.one(".messenger .talk-rows");
        s.window.ui.set_style(row, "background: white");
        s.run(300.0);
        // On its page it goes out over four lines before the box, as it does with nothing there, and beside the sign one still
        // sees it.
        let (last, least) = if beside { (y - 100.0, 70) } else { (y - 4.0, 140) };
        let light = grounds(&mut s, ".messenger .talk-row", &[(x + 56.0, last), (x + 56.0, sy)]);
        assert!(light[0].0[0] > 140 && light[1].0[0] > least, "beside {beside}: {light:?}");
        s.window.ui.set_style(row, "");
        s.run(200.0);
    }
    s.press(".messenger .over-sign.past");
    s.until("the page can still be opened", |s| s.says(".going").contains("shop.example"));
}

/// In its glass and beside another page. There it ran out before the box.
#[test]
fn novas_talk_goes_on_behind_its_box_too() {
    let mut s = novas(false);
    for beside in [false, true] {
        if beside {
            s.press("#reach-beside");
            s.run(900.0);
            s.wheel(".from-nova .talk-scroll, .messenger .talk-scroll", -500.0);
            s.run(600.0);
        }
        let row = s.one(".messenger .talk-rows");
        s.window.ui.set_style(row, "background: white");
        let paper = s.window.ui.query_all_in(s.one(".messenger"), ".box").unwrap()[0];
        let [x, y, _, h] = s.rect(paper);
        // Before the soft ground over the box begins, and beside it between that and the one under it.
        let over = if beside { y - 100.0 } else { y - 22.0 };
        let at = grounds(&mut s, ".messenger .talk-row", &[(x + 60.0, over), (x - 3.0, y + h / 2.0)]);
        assert!(at.iter().all(|it| it.0[0] > 110), "beside {beside}: {at:?}");
        assert!(is_over(&mut s, x + 60.0, y + h / 2.0, ".box"));
        assert!(read(&mut s, ".messenger .model") >= 4.5, "beside {beside}");
    }
}

/// A question was narrower than the box by 22 at each side, and there a bar in the colour of the page hid the letters beside it.
/// Over anything bright that was a hard upright edge. What comes out of the box is as wide as the box, so nothing is beside it.
#[test]
fn no_bar_stands_beside_what_comes_out_of_the_box() {
    let line =
        "The till takes the order once now, and a second press while it is on its way does nothing at all there.";
    for (what, panel, open) in [
        (format!("say {line}\nchoose Refund both, Only tell me"), ".question-place", ""),
        (format!("say {line}\npicks Which ones? Refund both, Only tell me"), ".question-place", ""),
        (format!("say {line}\nask rm -r old"), ".question-place", ""),
        (format!("say {line}\nalso Which ones? Both, One\nfree By when? Today, Monday"), ".over-card", ""),
        (format!("plan Read the code, Mend it\nsay {line}\nhold"), ".over-view.open", ".step-now"),
        (format!("behind npm run dev => Ready on port 3000\nsay {line}"), ".over-view.open", ".over-sign"),
    ] {
        let mut s = Screen::new();
        s.asks_first();
        send(&mut s, what.clone());
        // The place of a question is there without one too.
        s.until("it", |s| {
            !s.all(if open.is_empty() { ".question-place .question, .over-card" } else { open }).is_empty()
        });
        s.run(600.0);
        s.no_side();
        if !open.is_empty() {
            s.press(open);
        }
        for wide in [1440.0, 480.0] {
            s.window.ui.set_viewport(wide, 700.0, 2.0);
            let talk = s.one(".talk-scroll");
            s.window.ui.set_style(talk, "background: white");
            s.over_nothing();
            s.run(600.0);
            let ([x, y, w, h], [left, _, all, _]) = (s.rect(s.one(panel)), s.rect(s.one(".box")));
            let image = s.image();
            // From one dot to the next nothing changes at once, where there is any talk beside it.
            for side in [x - 40.0..x - 2.0, x + w + 2.0..x + w + 40.0] {
                let talk = s.rect(talk);
                let (from, to) = (side.start.max(talk[0] + 1.0), side.end.min(talk[0] + talk[2] - 14.0));
                let row = ((y + h / 2.0) * 2.0) as u32;
                let all: Vec<_> = ((from * 2.0) as u32..(to * 2.0) as u32).map(|x| image.pixel(x, row).0[0]).collect();
                let jump = all.windows(2).map(|it| it[0].abs_diff(it[1])).max().unwrap_or(0);
                assert!(jump < 40, "{what} {wide}: one dot is {jump} brighter than the next: {all:?}");
            }
            assert!(x <= left + 0.5 && x + w >= left + all - 0.5, "{what} {wide}: {x} and {w} over {left} and {all}");
        }
    }
}

/// Nothing that comes out of the box is narrower than the words behind it, so no first or last letter of them stands beside it.
#[test]
fn no_letters_stand_beside_what_comes_out_of_the_box() {
    let line =
        "The till takes the order once now, and a second press while it is on its way does nothing at all there.\\n\\n";
    for (what, panel, open) in [
        ("plan Read the code, Mend it, Run the checks", ".over-view.open", true),
        ("choose Refund both, Only tell me", ".question-place", false),
    ] {
        let (plan, asks) = if open { (what, "run npm test\nhold") } else { ("sleep 1", what) };
        let mut s = Screen::new();
        send(&mut s, format!("{plan}\nsay {}\n{asks}", line.repeat(30).trim_end_matches("\\n")));
        s.until("it", |s| {
            !s.all(".answer").is_empty() && !s.all(if open { ".step-now" } else { ".question" }).is_empty()
        });
        s.run(600.0);
        for wide in [1440.0, 900.0, 480.0, 400.0] {
            if open {
                // Who turns the wheel beside it closes it, so one goes up before. In a wide window it opens at the side.
                s.no_side();
                if !s.all(panel).is_empty() {
                    s.press(".step-now");
                    s.run(600.0);
                }
                s.wheel(".talk-scroll", -480.0);
                s.press(".step-now");
            }
            s.window.ui.set_viewport(wide, 700.0, 2.0);
            s.run(600.0);
            if !open {
                s.wheel(".talk-scroll", -480.0);
            }
            s.over_nothing();
            s.run(600.0);
            let [x, y, w, _] = s.rect(s.one(panel));
            // Behind the box goes the light of who works.
            let h = s.rect(s.one(".box"))[1] - y;
            let [words, ..] = s.rect(s.all(".answer .md p")[0]);
            assert!(x <= words, "{panel} {wide}: the words begin at {words}, the panel at {x}");
            let image = s.image();
            for side in [[x - 6.0, y + 8.0, 5.0, h - 16.0], [x + w + 1.0, y + 8.0, 5.0, h - 16.0]] {
                if side[0] < 0.0 {
                    continue;
                }
                let all = crate::tests::dots(&image, side);
                let light = all.iter().map(|it| it.0[0]).max().unwrap();
                assert!(light < 48, "{panel} {wide}: letters as light as {light} beside it");
            }
        }
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_box_that_floats() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("white.png");
    stencil_image::write_png(&path, 64, 64, &[Rgba8([255; 4]); 4096]).unwrap();
    let picture = crate::files::Seen::read(&path, 64).unwrap();
    let code = "```rust\npub fn pay(order: &Order) -> Result<Paid> {\n    let once = seen.insert(order.id);\n    if !once { return Ok(Paid::Before); }\n    charge(order)\n}\n```\n\n".repeat(8);
    let line = "The till takes the order **once** now, and a second press while it is on its way does nothing. I tried it with 12 orders.\n\n".repeat(30);
    let table = format!(
        "| Day | Orders | Double | Paid back | Who looked | What it was | When |\n|---|---|---|---|---|---|---|\n{}\n",
        "| Monday | 214 | 2 | 2 | The shop | A second press | 14:32 |\n".repeat(40)
    );
    for (name, action) in [("rests", ""), ("works", "\nhold"), ("asks", "\nchoose Refund both, Only tell me")] {
        for (of, text) in [("text", &line), ("code", &code), ("table", &table), ("white", &line)] {
            let mut s = Screen::new();
            send(&mut s, format!("say {}{action}", text.trim().replace('\n', "\\n")));
            s.until("the answer", |s| {
                !s.all(".answer").is_empty()
                    && match name {
                        "asks" => !s.all(".question").is_empty(),
                        "works" => !s.all(".talk-now").is_empty(),
                        _ => s.window.nova.desk.running().is_empty(),
                    }
            });
            for (wide, high) in [(1440.0, 900.0), (900.0, 700.0), (480.0, 700.0)] {
                s.window.ui.set_viewport(wide, high, 2.0);
                s.run(600.0);
                s.wheel(".talk-scroll", 100_000.0);
                s.run(500.0);
                if of == "text" {
                    s.still(&format!("{name}-end-{wide}"));
                }
                s.wheel(".talk-scroll", -480.0);
                s.over_nothing();
                s.run(500.0);
                if of == "white" {
                    let row = s.one(".answer");
                    super::sees::paint(&mut s.window.ui, row, "white", &picture);
                    s.window.ui.add_sheet("picture", ".answer > * { visibility: hidden; }");
                    s.run(100.0);
                    let [x, y, ..] = s.rect(s.one(".box"));
                    let ink = grounds(&mut s, ".none", &[(x + 80.0, y - 180.0)])[0];
                    assert!(ink.0[0] > 220, "{name} {wide}: {ink:?}");
                }
                s.still(&format!("{name}-{of}-{wide}"));
            }
        }
    }
    let mut s = Screen::new();
    send(
        &mut s,
        format!(
            "plan Read the code, Mend it, Run the checks\nsay {}\nrun npm test\nhold",
            line.trim().replace('\n', "\\n")
        ),
    );
    s.until("the plan", |s| !s.all(".step-now").is_empty() && !s.all(".answer").is_empty());
    s.run(600.0);
    s.wheel(".talk-scroll", -480.0);
    s.press(".step-now");
    s.still("plan");
    let mut s = novas(false);
    s.window.ui.set_viewport(1280.0, 800.0, 2.0);
    s.run(500.0);
    s.still("nova-glass");
    s.press("#reach-beside");
    s.run(900.0);
    s.wheel(".messenger .talk-scroll", -500.0);
    s.run(500.0);
    s.still("nova-beside");
    let mut s = middle("");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.types(&"One more thing about the till, before you go on with it. ".repeat(12));
    s.run(400.0);
    s.still("grown");
}

/// What lies round the box while an agent writes, as the owner has it: with the names of real models, over words, code and a table
/// (decided 53 and 134). `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_ground_round_the_box() {
    let ask = "Why is the receipt one cent less than the till?";
    let words = "The till rounds once at the end, and the receipt rounded every line by itself. Three lines of 0.335 become 1.01 on the receipt and 1.005 at the till, which it writes as 1.00.\n\n";
    let code = "```ts\nexport function total(cart: Cart) {\n  const sum = cart.lines.reduce((all, it) => all + it.price * it.count, 0)\n  return Math.round(sum * 100) / 100\n}\n```\n\n";
    let table = "| Basket | Till | Receipt | Now |\n|---|---|---|---|\n| Monday | 41.20 | 41.19 | 41.20 |\n| Tuesday | 18.05 | 18.05 | 18.05 |\n| Wednesday | 77.60 | 77.58 | 77.60 |\n| Thursday | 12.95 | 12.94 | 12.95 |\n| Friday | 63.40 | 63.40 | 63.40 |\n\n";
    let answer = format!("{words}{code}{words}{table}{words}{words}").repeat(2).replace('\n', "\\n");
    let mut s = crate::six::with("claude");
    std::fs::write(
        s.folder().join("plays.json"),
        serde_json::json!({ask: format!("full 16\nsay {answer}\nhold")}).to_string(),
    )
    .unwrap();
    s.say(ask);
    s.until("it writes", |s| s.says(".answer").len() > 1500 && !s.all(".talk-now").is_empty());
    for (wide, high) in [(1440.0, 900.0), (480.0, 760.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        for look in ["black", "night"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.run(600.0);
            s.wheel(".talk-scroll", 100_000.0);
            s.over_nothing();
            s.run(600.0);
            s.still(&format!("round-{look}-{wide}-end"));
            for (n, by) in [-150.0, -210.0, -230.0].into_iter().enumerate() {
                s.wheel(".talk-scroll", by);
                s.over_nothing();
                s.run(500.0);
                s.still(&format!("round-{look}-{wide}-{n}"));
            }
        }
    }
}

#[test]
fn box_glass_shows_colour_and_has_one_thin_edge() {
    let mut s = middle("");
    let rows = s.one(".talk-rows");
    s.window.ui.add_sheet("bare", ".talk-rows > *, .box > * { visibility: hidden; }");
    s.window.ui.set_style(rows, "background: linear-gradient(to right, #783acc 50%, #111 50%)");
    s.run(500.0);
    let [x, y, w, h] = s.rect(s.one(".box"));
    let image = s.image();
    let sample = |dx: f32, dy: f32| image.pixel((x + dx) as u32, (y + dy) as u32).rgb().0;
    let (a, b) = (sample(w * 0.25, h * 0.5), sample(w * 0.75, h * 0.5));
    let side: Vec<_> = (0..h as usize).map(|at| sample(-4.0, at as f32)[2]).collect();
    // At its round corners stands what goes on under it, and no more.
    for dx in [12.0, w - 13.0] {
        let (corner, under) = (sample(dx, h - 1.0)[2], sample(dx, h + 3.0)[2]);
        assert!(corner < 80 && corner.abs_diff(under) < 10, "picture sticks out at {dx}: {corner} over {under}");
    }
    let left = sample(0.0, h * 0.5);
    let [next, inner] = [1.0, 4.0].map(|dx| sample(dx, h * 0.5));
    // "Transparent to the point where you can see some color" (decided 53).
    assert!(a[2] > b[2] + 10 && a[2] > a[1] + 10, "{a:?} beside {b:?}");
    // One hard stop inside the corners. The edge is one point wide, and beside it there is no other tint on either side.
    // Beside it only the foot of the talk fades.
    let dock = s.one(".dock");
    let is_foot = |it: &&NodeId| s.window.ui.node(**it).pseudo == Some(stencil_ui::css::PseudoElement::Before);
    let foot = *s.window.ui.children(dock).iter().find(is_foot).unwrap();
    let (picture, footer) = side.split_at((s.rect(foot)[1] - y) as usize);
    // The first 30 are the end of the ground before the box.
    let picture = &picture[30..];
    assert!((20..60).contains(&picture.len()), "{}", picture.len());
    // Two steps are the grain of what is drawn here without a graphics card.
    assert!(picture.iter().all(|it| *it == 204) && footer.is_sorted_by(|a, b| a + 2 >= *b), "{side:?}");
    assert!(next.iter().zip(inner).all(|(x, y)| x.abs_diff(y) < 6), "{next:?} beside {inner:?}");
    assert!(
        left.iter().zip(inner).all(|(x, y)| (8..=45).contains(&(i16::from(*x) - i16::from(y)))),
        "{left:?} beside {inner:?}"
    );
}

// Of the second reader.

/// Files over the talk: the box says where they will be.
#[test]
fn reader_the_box_lights_up_while_files_are_over_the_talk() {
    use stencil_ui::{DragKinds, DragOps};
    let mut s = Screen::new();
    s.run(400.0);
    let ground =
        |s: &Screen| s.window.ui.node(s.one(".box")).style().computed.color(Property::BackgroundColor).to_rgba8();
    let before = ground(&s);
    let (x, y) = s.middle(s.one(".talk"));
    let (allowed, mods) = (DragOps::COPY, Modifiers::default());
    let kinds = DragKinds { files: 1, text: false, urls: false };
    s.does(InputEvent::DragEnter { x, y, kinds, allowed, mods });
    s.does(InputEvent::DragOver { x, y, allowed, mods });
    s.run(600.0);
    assert_eq!(s.all(".talk-takes").len(), 1);
    assert_ne!(ground(&s), before, "the box looks the same with files over it");
}

/// A session of an agent that works, before it has said how full it is, and one that is hardly used.
#[test]
fn reader_the_light_along_the_box_runs_in_a_new_talk_too() {
    let mut s = Screen::new();
    s.say("say It begins.\nhold");
    s.until("it works", |s| s.says(".answer").contains("It begins."));
    s.run(500.0);
    assert_eq!(s.all(".edge-light").len(), 1);
    let seen = s.window.ui.node(s.one(".edge")).style().computed.number(Property::Opacity).unwrap_or(1.0);
    assert!(seen > 0.0, "the light is there and nobody sees it");
}

/// How many dots of a place change when the words of the talk go away: those that stand behind what is there.
fn come_through(s: &mut Screen, what: &str, rows: &str) -> (usize, usize) {
    let place = s.rect(s.one(what));
    through(s, place, rows)
}

fn through(s: &mut Screen, place: [f32; 4], rows: &str) -> (usize, usize) {
    // How long a helper is at work follows the clock at the wall, which goes on between the two pictures.
    let times = s.all(".clock");
    times.iter().for_each(|it| s.window.ui.set_style(*it, "visibility: hidden"));
    s.stands();
    let with = crate::tests::dots(&s.image(), place);
    let rows = s.one(rows);
    s.window.ui.set_style(rows, "visibility: hidden");
    s.stands();
    let without = crate::tests::dots(&s.image(), place);
    times.into_iter().chain([rows]).for_each(|it| s.window.ui.set_style(it, ""));
    s.stands();
    let off = with.iter().zip(&without).filter(|(a, b)| a.0[0].abs_diff(b.0[0]) > 40).count();
    (off, with.len())
}

/// Over the box of a helper stands what it does, and under it goes its talk.
#[test]
fn reader_no_words_of_a_helpers_talk_stand_behind_what_it_does() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1280.0, 800.0, 2.0);
    let line = "The till takes the order once now, and a second press while it is on its way does nothing. ";
    s.say("help a asks Explore | Check the prices | Read all of them.\nwait");
    s.watch();
    s.until("one works", |s| s.all(".helps").len() == 1);
    let session = s.window.nova.here().unwrap();
    s.goes_to(s.one(".helper"));
    s.until("its talk", |s| !s.all(".looks-on .field").is_empty() && s.says(".bubble").contains("Read all of them."));
    let helper = s.window.nova.desk.helping(session)[0].thing.unwrap();
    let said = nova_model::Body::Words { text: format!("{line}\n\n").repeat(80), done: true };
    super::tests::hears_in(&mut s, helper, [said]);
    s.run(600.0);
    // A line of words goes out over the first 6 of the line, before this change too. Here none stands right there.
    s.wheel(".talk:has(.looks-on) .talk-scroll", -604.0);
    s.over_nothing();
    s.run(600.0);
    s.shot("helper-line");
    let (off, all) = come_through(&mut s, ".looks-now", ".talk:has(.looks-on) .talk-rows");
    assert!(off == 0, "{off} of {all} dots of the line over its box are words of the talk");
    // The line has no ground of its own since #729 ("no slab"): the talk ends above it.
    s.window.ui.add_sheet("goes-on", ".box-above::before, .box-above::after { display: none; }");
    s.stands();
    let (off, _) = come_through(&mut s, ".looks-now", ".talk:has(.looks-on) .talk-rows");
    assert!(off > 0, "where the talk goes on behind it the words are seen, so this would see them");
}

/// What Nova asks has no ground of its own. In its glass its talk ends before it. Beside another page nothing does that.
#[test]
fn reader_no_words_of_novas_talk_stand_behind_what_it_asks() {
    let mut wrong = vec![];
    for beside in [false, true] {
        let mut s = novas(false);
        s.window.ui.set_viewport(1280.0, 800.0, 2.0);
        s.say("choose Refund both, Only tell me");
        s.until("it asks", |s| !s.all(".messenger .question .pill").is_empty());
        if beside {
            s.press("#reach-beside");
            s.run(900.0);
        }
        s.wheel(".messenger .talk-scroll", -500.0);
        s.over_nothing();
        s.run(600.0);
        s.shot(&format!("nova-asks-{beside}"));
        let (off, all) = come_through(&mut s, ".messenger .question-place", ".messenger .talk-rows");
        if off > 0 {
            wrong.push(format!("beside {beside}: {off} of {all} dots of what it asks are its talk"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Less transparency: solid glass, and one still sees where a box ends and which row is chosen.
#[test]
#[cfg(target_os = "macos")]
fn reader_a_solid_box_is_seen_with_less_transparency() {
    let mut said = vec![];
    for (name, mut s, paper) in [("talk", middle(""), ".box"), ("nova", novas(false), ".from-nova .box")] {
        s.window.ui.set_reduced_transparency(true);
        for look in nova_desk::Ground::ALL {
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            s.run(400.0);
            let [x, y, w, h] = s.rect(s.one(paper));
            let at = [(x + w / 2.0, y + 6.0), (x - 5.0, y + h / 2.0)];
            let all = grounds(&mut s, ".talk-scroll", &at);
            said.push((name, look, all[0].rgb().contrast(all[1].rgb()), all));
        }
    }
    let mut s = middle("");
    s.window.ui.set_reduced_transparency(true);
    s.types("/");
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.run(400.0);
        let at = [".name-row.on", ".name-row:not(.on)"].map(|it| {
            let [x, y, _, h] = s.rect(s.all(it)[0]);
            (x + 5.0, y + h / 2.0)
        });
        let all = grounds(&mut s, ".none", &at);
        said.push(("row", look, all[0].rgb().contrast(all[1].rgb()), all));
    }
    assert!(said.iter().all(|it| it.2 >= 1.15), "{said:#.3?}");
}

#[test]
fn solid_composer_stands_out_from_the_sheet_and_page() {
    for (mut s, selector) in [(middle(""), ".box"), (novas(false), ".from-nova .box")] {
        s.window.ui.set_reduced_transparency(true);
        for look in nova_desk::Ground::ALL {
            s.window.nova.act(|d| _ = d.set("frame", look.key()));
            s.run(400.0);
            let [x, y, w, h] = s.rect(s.one(selector));
            let at = [(x + w / 2.0, y + 6.0), (x - 5.0, y + h / 2.0)];
            let dots = grounds(&mut s, ".talk-scroll", &at);
            let ratio = dots[0].rgb().contrast(dots[1].rgb());
            assert!(ratio >= 1.2, "{selector} {look:?} {ratio} {dots:?}");
            if selector == ".from-nova .box" {
                s.shot(&format!("sheet-{look:?}"));
            }
        }
    }
}

/// Of the second reader: in Nova's own glass, what it asks and what it does stand on that glass, and are no solid slab in it.
#[test]
fn reader_what_nova_asks_is_no_slab_in_its_glass() {
    let mut said = vec![];
    for look in nova_desk::Ground::ALL {
        let mut s = novas(false);
        s.window.ui.set_viewport(1280.0, 800.0, 2.0);
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        s.say("choose Refund both, Only tell me");
        s.until("it asks", |s| !s.all(".messenger .question .pill").is_empty());
        s.over_nothing();
        s.run(600.0);
        let [x, y, w, h] = s.rect(s.one(".from-nova .question-place"));
        let sheet = s.rect(s.one(".from-nova"));
        let at = [(x + 2.0, y + h / 2.0), ((sheet[0] + x) / 2.0, y + h / 2.0), (x + w / 2.0, y + 2.0)];
        let dots = grounds(&mut s, ".none", &at);
        s.shot(&format!("slab-{look:?}"));
        println!("READER {look:?} sheet {sheet:?} question {:?} dots {dots:?}", [x, y, w, h]);
        said.push((look, dots[0].rgb().contrast(dots[1].rgb()), dots));
    }
    assert!(said.iter().all(|it| it.1 < 1.03), "{said:#?}");
}

/// Nova's own talk with the sign of one page over its box, in every version: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_novas_lone_sign() {
    let mut s = novas(true);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let nova = s.window.nova.desk.nova().unwrap();
    let page = crate::pages::tests::left_there(&mut s, nova, &["https://shop.example/"])[0];
    s.window.nova.act(|d| d.put_behind(page));
    for (look, key) in [("night", "night"), ("ultra-black", "black")] {
        s.window.nova.act(|d| _ = d.set("frame", key));
        s.over_nothing();
        s.run(500.0);
        s.still(&format!("{look}-lone-sign"));
    }
}

/// A frame is what the eye goes to, and what one reads and types there is not seen first. So the line round the box is one pixel
/// of the screen in every look, also where a point has two of them (decided 142).
#[test]
fn the_line_round_the_box_is_one_pixel_of_the_screen() {
    let mut s = Screen::new();
    let mut fat = vec![];
    for look in nova_desk::Ground::ALL {
        s.window.nova.act(|d| _ = d.set("frame", look.key()));
        for scale in [1.0, 2.0] {
            s.window.ui.set_viewport(1000.0, 700.0, scale);
            s.run(600.0);
            let [x, y, _, h] = s.rect(s.one(".box")).map(|it| (it * scale) as usize);
            let image = s.image();
            let grey = |x: usize| {
                let [r, g, b] = image.pixels[(y + h / 2) * image.width as usize + x].rgb().0;
                (i32::from(r) + i32::from(g) + i32::from(b)) / 3
            };
            // Inside, clear of its edge, the box has one tone.
            let inside = grey(x + 8);
            let wide = (x.saturating_sub(2)..x + 6).filter(|x| grey(*x) > inside + 3).count();
            if wide != 1 {
                let greys = (x - 2..x + 6).map(grey).collect::<Vec<_>>();
                fat.push(format!("{} at {scale}: {wide} pixels of {greys:?}, inside {inside}", look.key()));
            }
        }
    }
    assert!(fat.is_empty(), "{}", fat.join("\n"));
}
