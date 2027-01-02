//! The four looks: each can be read, one press puts it on, and its sample is what one gets.

use nova_desk::Ground;
use stencil_ui::color::Rgb8;
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Key, Modifiers};

use crate::start::{first_ground, page_ground};
use crate::tests::Screen;

pub fn wears(s: &mut Screen, ground: Ground) {
    assert!(s.window.nova.act(|d| d.set("frame", ground.key())));
    s.run(400.0);
    assert_eq!(s.window.nova.desk.ground(), ground);
}

/// A value as the window has it.
fn value(s: &Screen, name: &str) -> Rgb8 {
    let style = &s.window.ui.node(s.one(".window")).style().computed;
    style.var_color(name).unwrap_or_else(|| panic!("{name} is no colour")).to_rgba8().rgb()
}

/// The one of the frame, which has colours of its own.
fn framed(s: &Screen, name: &str) -> Rgb8 {
    let style = &s.window.ui.node(s.one(".window > .top")).style().computed;
    style.var_color(name).unwrap_or_else(|| panic!("{name} is no colour")).to_rgba8().rgb()
}

fn corner(s: &mut Screen) -> u8 {
    s.image().pixel(2, 2).rgb().0[0]
}

/// 4.5 to 1 for what is read, 3 to 1 for a sign (WCAG 2, 1.4.3 and 1.4.11), on all grounds on which they stand.
#[test]
fn every_look_can_be_read() {
    let mut s = Screen::new();
    let words = [
        "words",
        "words2",
        "words3",
        "step",
        "helps",
        "idle",
        "output",
        "on-surface",
        "row-rests",
        "row-read",
        "link",
        "good",
        "ask-words",
        "stopped",
        "learned-sign",
        "plan-done",
    ];
    let signs =
        ["ask", "gauge", "gauge-all", "gauge-line", "claude", "codex", "gemini", "grok", "xai", "google", "meta"];
    let mut seen = 0;
    let mut wrong = vec![];
    for ground in Ground::ALL {
        wears(&mut s, ground);
        let mut can = |what: &str, ink: Rgb8, on: &str, paper: Rgb8, least: f64| {
            seen += 1;
            let is = ink.contrast(paper);
            if is < least {
                wrong.push(format!("{}: {what} on {on} has {is:.2}", ground.name()));
            }
        };
        for on in ["window", "page", "raised", "kind", "chosen", "surface", "box-ground", "under-output"] {
            let paper = value(&s, &format!("--{on}"));
            words.iter().for_each(|it| can(it, value(&s, &format!("--{it}")), on, paper, 4.5));
            signs.iter().for_each(|it| can(it, value(&s, &format!("--{it}")), on, paper, 3.0));
        }
        for on in ["window", "raised", "chosen"] {
            let paper = framed(&s, &format!("--{on}"));
            for it in ["nav-quiet", "nav-meta", "nav-name", "nav-working", "good", "ask-words", "stopped"] {
                can(it, value(&s, &format!("--{it}")), &format!("the {on} of the frame"), paper, 4.5);
            }
        }
        // Where an agent is, on a page, and its name on that.
        can("hand", value(&s, "--hand"), "page", value(&s, "--page"), 3.0);
        can("send", value(&s, "--send"), "hand", value(&s, "--hand"), 4.5);
    }
    // What lies on another ground is seen there: by as much as in Night, in every look. Contrast counts the light of a room.
    let mut steps = vec![];
    for ground in Ground::ALL {
        wears(&mut s, ground);
        let [page, bubble, own, mine] = ["page", "edge", "chosen", "raised"].map(|it| value(&s, &format!("--{it}")));
        let [x, y, w, h] = s.rect(s.all(".box")[0]);
        let image = s.image();
        let scale = s.window.ui.scale;
        let paper = image.pixel(((x + w / 2.0) * scale) as u32, ((y + h - 6.0) * scale) as u32).rgb();
        let placeholder =
            s.window.ui.node(s.all(".field")[0]).style().computed.var_color("--words3").unwrap().to_rgba8().rgb();
        assert!(placeholder.contrast(paper) >= 4.5, "{}: {placeholder:?} on {paper:?}", ground.name());
        let contrast = paper.contrast(page);
        steps.push((
            ground.name(),
            [
                bubble.contrast(page),
                own.contrast(bubble),
                mine.contrast(page),
                contrast,
                // What one can press in a bubble lies between the two bubbles.
                mine.contrast(bubble),
                own.contrast(mine),
            ],
        ));
    }
    let night = steps.iter().find(|it| it.0 == Ground::Night.name()).unwrap().1;
    for (name, has) in &steps {
        let mut least = night;
        // The box has an edge in each of them, the same on both systems.
        assert!(has[3] >= 1.2, "{name}: the box has {:.3} against the page", has[3]);
        if *name == Ground::Black.name() {
            least[3] = 1.2;
        }
        assert!(
            has.iter().zip(least).all(|(it, least)| *it >= least - 0.02),
            "{name}: {has:.3?}, at least {least:.3?}"
        );
    }
    // The box of Nova's own talk is seen on its glass too, and what is written in it is read.
    let mut n = Screen::new();
    n.until("Nova is known", |n| n.window.nova.desk.nova().is_some());
    crate::reach::come(&mut n.window.nova);
    n.run(400.0);
    for ground in Ground::ALL {
        wears(&mut n, ground);
        let [x, y, w, h] = n.rect(n.one(".from-nova .box"));
        let (image, scale) = (n.image(), n.window.ui.scale);
        let at = |x: f32, y: f32| image.pixel((x * scale) as u32, (y * scale) as u32).rgb();
        let paper = at(x + w / 2.0, y + 5.0);
        let field = n.window.ui.node(n.one(".from-nova .field")).style().computed.var_color("--words3");
        let (is, tells) = (field.unwrap().to_rgba8().rgb().contrast(paper), paper.contrast(at(x - 4.0, y + h / 2.0)));
        assert!(is >= 4.5 && tells >= 1.2, "{} on glass: {is:.3}, against its sheet {tells:.3}", ground.name());
    }
    // And in the small window, whose ground is one for all looks.
    for ground in Ground::ALL {
        wears(&mut n, ground);
        let fill =
            n.window.ui.node(n.one(".from-nova .box")).style().computed.color(Property::BackgroundColor).to_rgba8();
        let part = f64::from(fill.0[3]) / 255.0;
        let on = |tone: u8| (f64::from(tone) * part + 20.0 * 0.3 * (1.0 - part)).round() as u8;
        let small = Rgb8([on(fill.0[0]), on(fill.0[1]), on(fill.0[2])]).contrast(Rgb8([20, 20, 20]));
        assert!(small >= 1.15, "{}: the box of the small window has {small:.3}", ground.name());
    }
    // Code in a bubble is seen on it.
    let mut t = talk();
    for ground in Ground::ALL {
        wears(&mut t, ground);
        t.run(400.0);
        let on = |what: &str| {
            let node = *t.all(what).last().unwrap();
            t.window.ui.node(node).style().computed.color(Property::BackgroundColor).to_rgba8().rgb()
        };
        let is = on(".messenger .code").contrast(on(".messenger .row-answer .bubble"));
        assert!(is >= 1.1, "{}: code on its bubble has {is:.3}", ground.name());
    }
    assert!(seen > 800, "all of it was measured: {seen}");
    assert!(wrong.is_empty(), "{wrong:#?}");
    // It finds what cannot be read.
    assert!(value(&s, "--twig").contrast(value(&s, "--page")) < 3.0);
}

/// As an eye sees it that has no cones for red, or none for green (Vienot, Brettel and Mollon, 1999).
fn without(ink: Rgb8, green: bool) -> Rgb8 {
    let [r, g, b] = ink.0.map(|it| (f64::from(it) / 255.0).powf(2.2));
    let (long, blue) = if green {
        (0.29275 * r + 0.70725 * g, -0.02234 * r + 0.02234 * g + b)
    } else {
        (0.11238 * r + 0.88762 * g, 0.00401 * r - 0.00401 * g + b)
    };
    Rgb8([long, long, blue].map(|it| (it.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8))
}

/// What is done in a plan is blue, what runs is white and what comes next is pale. So they are told apart by their light alone,
/// and by their colour also in eyes that see red and green alike. That blue is not the one that calls the person.
#[test]
fn what_is_done_in_a_plan_is_told_from_what_runs_and_what_comes_by_every_eye() {
    let mut s = Screen::new();
    for ground in Ground::ALL {
        wears(&mut s, ground);
        let all = ["--plan-done", "--words", "--to-come", "--ask"].map(|it| value(&s, it));
        for (eye, all) in
            [("all", all), ("no red", all.map(|it| without(it, false))), ("no green", all.map(|it| without(it, true)))]
        {
            let [done, runs, comes, asks] = all;
            let at = format!("{}, {eye}: {all:?}", ground.name());
            let blue = |it: Rgb8| i32::from(it.0[2]) - i32::from(it.0[0]);
            assert!(runs.contrast(done) >= 1.3 && done.contrast(comes) >= 3.0 && done.contrast(asks) >= 1.2, "{at}");
            assert!(blue(done) >= 40 && blue(runs).abs() < 8 && blue(comes).abs() < 8, "{at}");
        }
    }
}

/// "Still a clean border ... it needs some type of border, some type of dark system" (decided 53): one thin edge that is seen, as
/// light at the top as at the sides and below, and the page goes up to it in its own tone. A light only along the top and a
/// shadow beside it made a gradient of both.
#[test]
fn the_box_has_one_edge_all_round_and_no_shadow() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.say("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    let mut wrong = vec![];
    for typed in [false, true] {
        if typed {
            s.types("Two words");
        }
        for ground in Ground::ALL {
            wears(&mut s, ground);
            s.over_nothing();
            s.run(400.0);
            let [x, y, w, h] = s.rect(s.one(".dock .box"));
            let image = s.image();
            s.shot(&format!("box-{}-{typed}", ground.key()));
            let at = |x: f32, y: f32| i16::from(image.pixel((x * 2.0) as u32, (y * 2.0) as u32).rgb().0[0]);
            // The edge is one dot of the screen, so the outermost one is asked. The dots of what is free lie on the upper edge: the
            // edge is what is between them.
            let mut top: Vec<_> = (0..200_u8).map(|n| at(x + w * 0.6 + f32::from(n) * 0.5, y + 0.25)).collect();
            top.sort_unstable();
            let (middle, half) = (x + w / 2.0, y + h / 2.0);
            let edge = [top[100], at(x + 0.25, half), at(x + w - 0.25, half), at(middle, y + h - 0.25)];
            let inside = at(middle, y + h - 3.0);
            let even = edge.iter().max().unwrap() - edge.iter().min().unwrap() <= 3;
            if !even || edge.iter().any(|it| !(12..=40).contains(&(it - inside))) {
                wrong.push(format!("{}, {typed}: top, sides and bottom are {edge:?} on {inside}", ground.name()));
            }
            // Under it there are 16 points of page.
            let page = i16::from(page_ground(ground));
            let beside = [1.0, 8.0, 24.0].map(|far| [at(x - far, half), at(x + w + far, half)]);
            let under = [1.0, 8.0, 15.0].map(|far| at(middle, y + h + far));
            if beside.as_flattened().iter().chain(&under).any(|it| (it - page).abs() > 1) {
                wrong.push(format!(
                    "{}, {typed}: the page is {page}, beside {beside:?}, under {under:?}",
                    ground.name()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// One step to the light and one to the dark, for everything at once: what lies over something else still does.
#[test]
fn the_grounds_keep_their_order_in_every_look() {
    let mut s = Screen::new();
    let mut all = vec![];
    for ground in Ground::ALL {
        wears(&mut s, ground);
        let grounds = ["page", "window", "kind", "raised", "chosen", "pressed"];
        let has = grounds.map(|it| value(&s, &format!("--{it}")).0[0]);
        assert!(has.is_sorted_by(|a, b| a < b), "{}: {has:?}", ground.name());
        assert_eq!(framed(&s, "--window").0[0], first_ground(ground), "{}", ground.name());
        assert_eq!(value(&s, "--page").0, [page_ground(ground); 3], "{}", ground.name());
        assert_eq!(nova_pages::ground(), page_ground(ground), "what lies behind a page goes along: {}", ground.name());
        all.push(has);
    }
    let [dusk, night, ultra, black] = &all[..] else { panic!("four") };
    assert_eq!(night, ultra, "only the frame is another");
    for n in 0..night.len() {
        // The page and the frame of Ultra black are far down. What lies on them has to be seen there, so it is nearer to Night.
        let least = if n < 2 { 12 } else { 5 };
        assert!(dusk[n] >= night[n] + 14 && night[n] >= black[n] + least, "{dusk:?} {night:?} {black:?}");
    }
}

#[test]
fn a_press_on_a_sample_puts_its_look_on_and_pointing_at_it_does_not() {
    let mut s = Screen::new();
    s.general();
    s.run(400.0);
    assert_eq!(s.each(".look-row > button"), ["Dusk", "Night", "Black", "Ultra black"]);
    assert_eq!(s.says(".settings-line:has(.look-row) > span"), "Theme", "the heading over it is called Look already");
    let heard = s.window.ui.attr(s.one(".look-row"), "aria-label").and_then(|it| it.text().map(|it| it.into_owned()));
    assert_eq!(heard.as_deref(), Some("Theme"), "who hears it is told the same");
    for wide in [480.0, 1440.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        let [line, of] = [".settings-line:has(.look-row)", ".look-row"].map(|it| {
            let it = s.one(it);
            s.rect(it)
        });
        let all: Vec<_> = s.all(".look-row > button").into_iter().map(|it| s.rect(it)).collect();
        assert!(all.windows(2).all(|it| it[0][1] == it[1][1] && it[0][0] + it[0][2] <= it[1][0]), "one row: {all:?}");
        assert!(of[0] >= line[0] && of[0] + of[2] <= line[0] + line[2], "{of:?} in {line:?}");
    }
    for ground in [Ground::Black, Ground::Dusk, Ground::Ultra, Ground::Night] {
        let was = s.window.nova.desk.ground();
        let one = s.one(&format!("#frame-{}", ground.key()));
        let colours = |s: &mut Screen| {
            ["", " > i", " > i > i"].map(|part| {
                let it = s.one(&format!(".look-of.{}{part}", ground.key()));
                s.window.ui.node(it).style().computed.color(Property::BackgroundColor).to_rgba8().rgb()
            })
        };
        let sample = colours(&mut s);
        s.over(one);
        s.run(1000.0);
        assert_eq!(s.window.nova.desk.ground(), was, "it is only pointed at");
        s.press(&format!("#frame-{}", ground.key()));
        s.run(400.0);
        assert_eq!(s.window.nova.desk.ground(), ground);
        assert_eq!(s.says(".look-row > .on"), ground.name());
        assert_eq!(colours(&mut s), sample, "a sample looks the same in every look");
        assert_eq!(
            sample,
            [framed(&s, "--window"), value(&s, "--page"), value(&s, "--raised")],
            "and is what one gets"
        );
    }
}

#[test]
fn another_look_comes_over_the_one_before_and_the_first_is_there_at_once() {
    let mut s = Screen::new();
    s.frame();
    assert!(s.all(":root.changes-look").is_empty(), "nothing goes over into the first one");
    s.run(300.0);
    let from = corner(&mut s);
    assert_eq!(from, first_ground(Ground::Night));
    s.window.nova.act(|d| _ = d.set("frame", "dusk"));
    let mut seen = vec![];
    for _ in 0..16 {
        s.frame();
        seen.push(corner(&mut s));
    }
    let to = first_ground(Ground::Dusk);
    assert!(seen.is_sorted() && seen.iter().filter(|it| (from + 1..to).contains(it)).count() >= 3, "{seen:?}");
    assert_eq!(seen.last(), Some(&to));
    assert!(s.all(":root.changes-look").is_empty(), "nothing is left of it");
    let mut s = s.again();
    s.frame();
    assert_eq!(corner(&mut s), to, "it opens in it");
}

#[test]
fn the_keys_go_along_the_samples_and_enter_takes_one() {
    let mut s = Screen::new();
    s.general();
    s.run(400.0);
    let now = s.one("#frame-night");
    s.window.ui.focus(now);
    s.key(Key::Right, Modifiers::default());
    s.key(Key::Right, Modifiers::default());
    assert_eq!(s.window.nova.desk.ground(), Ground::Night);
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert_eq!(s.window.nova.desk.ground(), Ground::Black);
}

/// On Windows the colours stand at the root itself, and no sheet reaches them there.
#[cfg(windows)]
#[test]
fn a_look_has_its_colours_where_they_stand_at_the_root() {
    for ground in Ground::ALL {
        let mut ui = crate::start::paper();
        crate::start::stands_on(&mut ui, ground);
        ui.set_viewport(200.0, 200.0, 1.0);
        ui.update(0.0);
        let has = ui.node(ui.root()).style().computed.var_color("--window").unwrap().to_rgba8().0[0];
        let want = match ground {
            Ground::Dusk => 43,
            Ground::Black => 11,
            _ => 26,
        };
        assert_eq!(has, want, "{ground:?}");
    }
}

/// A session with a popup and a card that asks, in this look.
fn lively(ground: Ground) -> Screen {
    let mut s = Screen::new();
    for words in
        ["say The old receipts are in one folder now.", "choose Send it, Not yet", "say Three prices were wrong."]
    {
        s.press("#new-tab");
        s.say(words);
        s.run(300.0);
    }
    s.press("#new-tab");
    let answer = [
        "The till rounds **twice**: once in `pay.ts` and once more when the receipt is written.",
        "- The sum is right in all currencies\\n- The old receipts stay as they were",
        "```rust\\nlet sum: Cents = prices.iter().sum();\\n```",
    ];
    s.say(&format!("read pay.ts\nrun npm test\nsay {}", answer.join("\\n\\n")));
    s.until("an answer", |s| s.says(".pane.on .answer").contains("old receipts stay"));
    s.until("it rests", |s| s.window.nova.desk.running().len() <= 1);
    wears(&mut s, ground);
    s
}

#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_the_four_looks() {
    for ground in Ground::ALL {
        let mut s = lively(ground);
        let name = ground.key();
        let sizes = [(480.0, 800.0), (860.0, 800.0), (1440.0, 900.0), (1800.0, 1091.0)];
        s.over_nothing();
        s.shots(&format!("look-{name}-session"), &sizes, 800.0);
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.press(".model");
        s.run(600.0);
        s.shot(&format!("look-{name}-models"));
        s.key(Key::Escape, Modifiers::default());
        s.general();
        s.over_nothing();
        s.shots(&format!("look-{name}-settings"), &sizes, 800.0);
    }
}

/// 120 pictures a second: each look by a press, one after the other.
#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn film_of_the_four_looks() {
    let mut s = lively(Ground::Night);
    s.window.ui.set_viewport(1200.0, 760.0, 1.5);
    s.general();
    s.run(600.0);
    let mut n = 0;
    let mut takes = |s: &mut Screen, pictures: usize| {
        for _ in 0..pictures {
            s.pictures.invalidate();
            s.frame_at(s.now + 1_000.0 / 120.0);
            s.shot(&format!("looks-{n:04}"));
            n += 1;
        }
    };
    takes(&mut s, 24);
    for ground in [Ground::Dusk, Ground::Black, Ground::Ultra, Ground::Night] {
        let (x, y) = {
            let one = s.one(&format!("#frame-{}", ground.key()));
            s.middle(one)
        };
        s.does(InputEvent::PointerMove { x, y, pointer: Default::default(), mods: Modifiers::default() });
        takes(&mut s, 24);
        s.press_at(x, y, stencil_ui::PointerButton::Primary);
        takes(&mut s, 60);
    }
}

/// A talk with Nova beside the page: what the person said, a call, words, a table and code.
fn talk() -> Screen {
    use nova_model::{Body, Call, CallState, Tool};
    let mut s = Screen::new();
    s.window.ui.set_viewport(1100.0, 760.0, 2.0);
    s.until("Nova", |s| s.window.nova.desk.nova().is_some());
    crate::reach::come(&mut s.window.nova);
    s.run(300.0);
    s.press("#reach-beside");
    s.run(600.0);
    s.say("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good") && s.window.nova.desk.running().is_empty());
    let nova = s.window.nova.desk.nova().unwrap();
    let said = |text: &str| {
        Body::Said(nova_model::Said {
            by: nova_model::Who::Me,
            text: text.into(),
            files: vec![],
            pick: None,
            sent: nova_model::Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let call = Call {
        tool: Tool::Agent,
        target: "Check the bookings".into(),
        kind: "Explore".into(),
        state: CallState::Done,
        took: Some(14_000),
        ..Call::default()
    };
    let table = "### Bookings this week\n\n| Day | Table | Note |\n|---|---|---|\n| Monday | 4 | `window` |\n| Friday | 2 | Late |\n\nTwo are open, and `npm test` is green:\n\n```sh\nnpm test\n```";
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let all = [
        said("Look at the bookings of this week and tell me which ones are still open"),
        Body::Call(call),
        words("I am checking the bookings and will bring back what I find."),
        words(table),
        said("Thank you"),
    ];
    crate::talk::tests::hears_in(&mut s, nova, all);
    s
}

/// The same talk with Nova in every look: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_talk_in_every_look() {
    let mut s = talk();
    for ground in Ground::ALL {
        wears(&mut s, ground);
        s.wheel(".messenger .talk-scroll", 10_000.0);
        s.over_nothing();
        s.run(400.0);
        s.still(&format!("talk-{}", ground.key()));
    }
}
