//! The four looks: each can be read, one press puts it on, and its sample is what one gets.

use nova_desk::Ground;
use stencil_ui::color::Rgb8;
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Key, Modifiers};

use crate::start::{first_ground, page_ground};
use crate::tests::Screen;

fn wears(s: &mut Screen, ground: Ground) {
    assert!(s.window.nova.act(|d| d.set("frame", ground.key())));
    s.run(400.0);
    assert_eq!(s.window.nova.desk.ground(), ground);
}

/// A value as the window has it, over the page where light comes through it.
fn value(s: &Screen, name: &str) -> Rgb8 {
    if name == "--box-glass" {
        let paper = &s.window.ui.node(s.all(".box")[0]).style().computed;
        return paper.color(Property::BackgroundColor).to_rgba8().rgb();
    }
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
        for on in ["window", "page", "raised", "kind", "chosen", "surface", "box-glass", "under-output"] {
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
    assert!(seen > 800, "all of it was measured: {seen}");
    assert!(wrong.is_empty(), "{wrong:#?}");
    // It finds what cannot be read.
    assert!(value(&s, "--twig").contrast(value(&s, "--page")) < 3.0);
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
        assert!(dusk[n] >= night[n] + 14 && night[n] >= black[n] + 12, "{dusk:?} {night:?} {black:?}");
    }
}

#[test]
fn a_press_on_a_sample_puts_its_look_on_and_pointing_at_it_does_not() {
    let mut s = Screen::new();
    s.press("#settings");
    s.run(400.0);
    assert_eq!(s.each(".look-row > button"), ["Dusk", "Night", "Ultra dark", "Black"]);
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
    s.press("#settings");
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
        s.press("#settings");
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
    s.press("#settings");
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
