//! What is not set up yet stands on one page of the settings, and at the gear one sees that there is something.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use stencil_window::Doc;

use crate::pages::set_up_tests::{at_home, browser};
use crate::tests::Screen;

/// A computer on which these agents are, and the pretended one is not.
fn with(all: &Value) -> Screen {
    let s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        write(data, all);
    });
    knows(s)
}

fn write(data: &Path, all: &Value) {
    std::fs::write(data.join("agents.new"), all.to_string()).unwrap();
    std::fs::rename(data.join("agents.new"), data.join("agents.json")).unwrap();
}

fn knows(mut s: Screen) -> Screen {
    s.until("the agents are known", |s| s.window.nova.desk.agents_at(0).is_some());
    s.window.nova.my::<crate::over::rights::Page>().pretend = [true; 4];
    s.run(300.0);
    s
}

fn codex(signed_in: bool) -> Value {
    json!([{"name": "codex", "label": "Codex", "version": "0.179.0", "signed_in": signed_in}])
}

fn gear(s: &mut Screen) {
    s.press("#settings");
    s.run(400.0);
}

/// What the wide card is about, and the names of the small ones.
fn cards(s: &Screen) -> (String, Vec<String>) {
    // What a Mac has to allow has a test of its own.
    let small = s.each(".card-small .card-title").into_iter().filter(|it| it != "What this Mac allows");
    (s.says(".card-wide .card-head"), small.collect())
}

fn mark(s: &Screen) -> &'static str {
    match (s.all("#settings .step-mark.open").len(), s.all("#settings .step-mark.calls").len()) {
        (1, 0) => "a ring",
        (0, 1) => "blue",
        (0, 0) => "",
        it => panic!("{it:?}"),
    }
}

fn name(s: &Screen) -> String {
    s.window.ui.attr(s.one("#settings"), "aria-label").unwrap().text().unwrap().into_owned()
}

/// A new Nova in a home with Chrome and Edge.
fn at_home_with_two() -> (Screen, PathBuf) {
    let mut s = knows(Screen::new());
    let home = at_home(&mut s, |home| {
        browser(home, "Chrome", &["Default"], &["https://bread.example/"], &["https://news.example/"]);
        browser(home, "Edge", &["Default"], &["https://work.example/"], &[]);
    });
    (s, home)
}

/// One sees at the gear that there is something, comes to it with one press, and what one does not want is out of the count
/// for good. Its card stays.
#[test]
fn a_ring_at_the_gear_leads_to_what_is_not_set_up_until_i_say_not_now() {
    let mut s = knows(Screen::new());
    assert_eq!((mark(&s), name(&s)), ("a ring", "Settings, not all is set up".into()));
    gear(&mut s);
    assert_eq!(s.says(".set-head h2"), "Set up");
    assert_eq!(s.says("#list-set-up .set-count"), "3");
    let all = ["Pretend", "Services", "Computers", "First piece of work"];
    assert_eq!(cards(&s), ("Your other computer".into(), vec![all[0].into(), all[1].into(), all[3].into()]));
    assert_eq!(s.all("#card-agent .card-tick").len(), 1, "who can answer is here");
    assert_eq!(s.all(".card-wide .act.main").len(), 1, "one white button");
    for (next, left) in [("What you work with", "2"), ("What shall it do first?", "1")] {
        s.press("#card-later");
        s.run(400.0);
        assert_eq!((s.says(".card-wide .card-head"), s.says("#list-set-up .set-count")), (next.into(), left.into()));
    }
    s.press("#card-later");
    s.run(400.0);
    assert_eq!((s.says(".set-head h2"), cards(&s)), ("All set".into(), (String::new(), all.map(Into::into).to_vec())));
    assert!(s.all("#list-set-up .set-count").is_empty());
    assert_eq!((mark(&s), name(&s)), ("", "Settings".into()));
    // The settings are as they were for who has nothing left to do there.
    let file = s.window.nova.data.join("window/first-start");
    s.until("it is written down", |_| file.exists());
    let mut s = knows(s.again());
    assert_eq!(mark(&s), "");
    gear(&mut s);
    assert_eq!(s.says(".set-head h2"), "General");
    s.press("#list-set-up");
    s.run(400.0);
    // What was put off is still one press away.
    s.press("#card-computer .act");
    s.until("where one adds it", |s| s.says(".set-head h2") == "Connections" && !s.all("#add-device").is_empty());
}

/// A press on a card that lacks something makes it the wide one, and one on what is done leads to its page.
#[test]
fn the_card_that_i_press_is_the_wide_one() {
    let mut s = knows(Screen::new());
    gear(&mut s);
    s.press("#card-services .card-whole");
    s.run(400.0);
    assert_eq!(
        cards(&s),
        ("What you work with".into(), vec!["Pretend".into(), "Computers".into(), "First piece of work".into()])
    );
    s.press("#card-agent .card-whole");
    s.run(400.0);
    assert_eq!(s.says(".set-head h2"), "Connections");
}

/// The buttons on the cards that lead further do it from here, also when the card is not the wide one.
#[test]
fn passwords_and_services_begin_at_the_button_of_their_card() {
    let (mut s, _) = at_home_with_two();
    for wide in [false, true] {
        s.window.nova.shut();
        s.run(400.0);
        gear(&mut s);
        s.until("the browsers", |s| !s.all("#card-passwords").is_empty());
        if wide {
            s.press("#card-passwords .card-whole");
            s.run(400.0);
            assert_eq!(s.says(".card-wide .card-head"), "Your passwords");
        }
        s.press(if wide { "#card-do" } else { "#card-passwords .act" });
        s.until("the way to them", |s| s.text().contains("Paste the address in Chrome. It is copied"));
        s.still(&format!("cards-passwords-{wide}"));
        s.key(stencil_ui::Key::Escape, Default::default());
        s.run(400.0);
    }
    gear(&mut s);
    s.window.nova.shut();
    s.run(400.0);
    gear(&mut s);
    s.press("#card-services .act");
    s.run(400.0);
    assert_eq!(s.says(".set-head h2"), "Connections");
    let field = s.window.ui.focused().expect("one can write at once");
    assert_eq!(s.window.ui.attr(field, "id").and_then(|it| it.text()).as_deref(), Some("connect"));
}

/// An agent that was there and cannot go on is not the same as something that one never had.
#[test]
fn who_is_signed_out_has_a_blue_mark_and_signs_in_from_the_card() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = with(&codex(false));
    assert_eq!((mark(&s), name(&s)), ("blue", "Settings, something needs you".into()));
    gear(&mut s);
    assert_eq!(s.says(".card-wide .card-head"), "Sign in to Codex");
    assert!(s.all("#card-later").is_empty(), "without one nothing goes");
    s.press("#card-do");
    s.until("its sign-in, over the box", |s| s.says(".minute .fresh-asks").contains("Sign in to Codex"));
    assert_eq!(s.window.nova.desk.over(), nova_desk::Over::Nothing);
    let data = s.window.nova.data.clone();
    write(&data, &codex(true));
    s.window.window_focus(true);
    s.until("who is in has no mark for it", |s| mark(s) == "a ring");
}

/// Of some makers' programs nobody can know it before a talk. Then it says that, and has no tick.
#[test]
fn what_nova_does_not_know_has_no_tick() {
    let mut s = with(&json!([{"name": "antigravity", "label": "Antigravity", "version": "1.2.0"}]));
    assert_eq!(mark(&s), "a ring");
    gear(&mut s);
    assert!(s.all("#card-agent .card-tick").is_empty());
    assert_eq!(s.says("#card-agent .card-says"), "Not known");
    assert_eq!(s.says("#card-agent .act"), "Sign in");
}

/// Without any agent the plans stand there, all of them, and what the free one costs is said before the press.
#[test]
fn the_plans_stand_on_the_card_and_the_free_one_says_what_it_does_with_my_words() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = with(&json!([]));
    gear(&mut s);
    assert_eq!(s.says(".card-wide .card-head"), "Which plan do you have?");
    let says = ["Claude", "ChatGPT", "Google AI", "SuperGrok", "None yetA free model, 400 MB"];
    assert_eq!(s.each(".card-plan"), says);
    assert!(
        s.says(".card-wide").contains("Stencil may train on what you send, until you turn that off in your account")
    );
    s.press("#card-else");
    s.until("all of them", |s| s.says(".set-head h2") == "Connections" && !s.all("#program-0").is_empty());
    s.press("#list-set-up");
    s.run(400.0);
    s.press("#plan-omp");
    s.until("it comes", |s| s.says(".minute .fresh-asks") == "Installing OMP");
    assert!(s.all(".minute-uses").is_empty(), "one press, without the question what it is to use");
    assert_eq!(mark(&s), "a ring");
    gear(&mut s);
    assert_eq!(s.says("#card-agent .card-says"), "Comes");
}

/// The bookmarks of all browsers with one press, without a count before it.
#[test]
fn bookmarks_come_from_the_card_with_one_press() {
    let (mut s, _) = at_home_with_two();
    gear(&mut s);
    s.until("who is here", |s| s.says(".card-wide .card-head") == "Your bookmarks and sites");
    assert_eq!(s.each(".card-wide .card-row-name"), ["Chrome", "Edge"]);
    s.press("#card-do");
    s.until("they came", |s| !s.all("#card-bookmarks .card-tick").is_empty());
    let known = crate::pages::set_up_tests::marked;
    assert!(known(&s, "https://bread.example/") && known(&s, "https://work.example/"));
    assert_eq!(s.says(".card-wide .card-head"), "Your other computer", "the next one");
    assert!(s.each(".card-small .card-title").contains(&"Passwords".into()));
    // Passwords need a file that the person saves there. The same glass as ever leads through it.
    s.press("#card-passwords .act");
    s.until("the browser is asked", |s| !s.all("#set-passwords-part").is_empty());
}

/// The words that one reads are the words that go.
#[test]
fn a_first_piece_of_work_begins_on_its_card() {
    let mut s = knows(Screen::new());
    gear(&mut s);
    s.press("#card-work .act");
    s.run(400.0);
    assert_eq!(
        (s.says(".card-wide .card-head"), s.all(".card-wide .idea").len()),
        ("What shall it do first?".into(), 4)
    );
    s.press(".card-wide #idea-2");
    s.until("it goes", |s| s.says(".said") == "Plan three dinners and the shopping list");
    assert_eq!(s.window.nova.desk.over(), nova_desk::Over::Nothing);
    gear(&mut s);
    assert!(s.all("#card-work").is_empty(), "there is a first one now");
}

/// The page says all of it, so a new tab has no line for it any more.
#[test]
fn a_new_tab_has_no_line_with_a_cross() {
    let s = knows(Screen::new());
    assert!(s.all("#bring-first, #bring-never").is_empty());
    assert!(!s.text().contains("Set up this computer"));
}

/// Once somebody works with Nova a setting is as near as before, unless something needs them.
#[test]
fn who_has_begun_finds_the_settings_where_they_were_with_the_number_beside_it() {
    let mut s = knows(Screen::new());
    s.say("say Good");
    s.until("the answer", |s| s.says(".answer").contains("Good"));
    s.press("#settings");
    assert_eq!(s.says(".set-head h2"), "General");
    assert_ne!(s.says("#list-set-up .set-count"), "");
    s.press("#list-set-up");
    assert!(s.all("#card-work").is_empty() && s.says(".card-wide .card-head") != "What shall it do first?");
}

/// Where its words begin and end.
fn letters(s: &mut Screen, what: &str) -> (f32, f32) {
    let mut node = s.one(what);
    let ui = &mut s.window.ui;
    while !ui.node(node).is_text() {
        node = ui.children(node)[0];
    }
    let [from, to] = [0, ui.text_content(node).len()].map(|at| stencil_ui::TextPos::new(ui, node, at));
    let it = ui.text_rects(from, to)[0];
    (it.x, it.x + it.w)
}

/// In the wide one the heading and all rows begin at one line, and what one presses ends at one.
#[test]
fn the_wide_card_has_one_left_and_one_right_edge() {
    let (mut s, _) = at_home_with_two();
    gear(&mut s);
    s.until("who is here", |s| s.says(".card-wide .card-head") == "Your bookmarks and sites");
    for wide in [1440.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        let head = letters(&mut s, ".card-wide .card-head").0;
        for it in s.all(".card-row-sign") {
            assert!((s.rect(it)[0] - head).abs() < 1.0, "{wide}: {head}");
        }
        let [x, _, w, _] = s.rect(s.one("#card-do"));
        let does = x + w;
        let later = letters(&mut s, "#card-later").1;
        assert!((does - later).abs() < 1.0, "{wide}: {does} {later}");
    }
}

/// Every width has all of it, and nothing goes out of its card.
#[test]
fn the_cards_fit_in_every_window() {
    for (wide, high, larger) in [(1440.0, 900.0, 100), (860.0, 800.0, 100), (480.0, 800.0, 100), (480.0, 800.0, 200)] {
        let mut s = with(&json!([]));
        s.window.ui.set_viewport(wide, high, 1.0);
        s.window.nova.act(|d| d.show_size(larger));
        s.run(400.0);
        gear(&mut s);
        let small: Vec<_> = s.all(".card-small").into_iter().map(|it| s.rect(it)).collect();
        assert!(small.len() > 1, "{wide} at {larger}: {}", s.text());
        let row = small.iter().filter(|it| (it[1] - small[0][1]).abs() < 1.0).count();
        let most = if wide > 1000.0 {
            3
        } else if larger > 100 {
            1
        } else {
            2
        };
        assert_eq!(row, most.min(small.len()), "{wide} at {larger}: {small:?}");
        for it in s.all(".card-small :is(.card-title, .act), .card-wide :is(.card-plan, .act, .card-head)") {
            let card = s.window.ui.closest(it, ".card-small, .card-wide").unwrap();
            let (it, card) = (s.rect(it), s.rect(card));
            assert!(
                it[0] >= card[0] && it[0] + it[2] <= card[0] + card[2] + 0.5,
                "{wide} at {larger}: {it:?} {card:?}"
            );
            assert!(
                it[1] >= card[1] && it[1] + it[3] <= card[1] + card[3] + 0.5,
                "{wide} at {larger}: {it:?} {card:?}"
            );
        }
    }
}

/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "makes pictures"]
fn pictures_of_the_cards() {
    let shows = |s: &mut Screen, name: &str| {
        for (look, says) in [("night", "night"), ("black", "ultra-black")] {
            s.window.nova.act(|d| d.set("frame", look));
            s.shots(&format!("{name}-{says}"), &[(480.0, 800.0), (1440.0, 900.0)], 500.0);
        }
    };
    let (mut s, home) = at_home_with_two();
    // Round signs that are made up. The real ones are read on the computer of whoever has them.
    for (name, [r, g, b]) in [("Chrome", [230, 170, 60]), ("Edge", [60, 150, 220])] {
        let dot = |n: i32| if (n % 32 - 16).pow(2) + (n / 32 - 16).pow(2) < 256 { [r, g, b, 255] } else { [0; 4] };
        std::fs::write(home.join("programs").join(name), (0..32 * 32).flat_map(dot).collect::<Vec<_>>()).unwrap();
    }
    s.run(3000.0);
    shows(&mut s, "gear");
    gear(&mut s);
    s.until("who is here", |s| s.says(".card-wide .card-head") == "Your bookmarks and sites");
    shows(&mut s, "cards-bookmarks");
    s.press("#card-do");
    s.until("they came", |s| !s.all("#card-bookmarks .card-tick").is_empty());
    shows(&mut s, "cards-half");
    for _ in 0..4 {
        if !s.all("#card-work .act").is_empty() && s.says("#list-set-up .set-count") == "1" {
            s.press("#card-work .act");
            s.run(400.0);
        }
        if s.says("#list-set-up .set-count") == "1" {
            shows(&mut s, "cards-work");
        }
        s.press("#card-later");
        s.run(400.0);
    }
    shows(&mut s, "cards-all-set");
    let mut s = with(&json!([]));
    gear(&mut s);
    shows(&mut s, "cards-plan");
    let mut s = with(&codex(false));
    s.run(300.0);
    shows(&mut s, "gear-calls");
    gear(&mut s);
    shows(&mut s, "cards-signed-out");
}
