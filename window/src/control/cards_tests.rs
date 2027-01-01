//! What is not set up yet stands on one page of the settings, and at the gear one sees that there is something.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use stencil_ui::{EditCommand, InputEvent};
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

/// The page Connections, and no settings over it.
fn there(s: &Screen) -> bool {
    !s.all(".shop").is_empty() && s.all(".sheet:not(.bye) .set").is_empty()
}

/// What the wide card is about, and the names of the small ones.
fn cards(s: &Screen) -> (String, Vec<String>) {
    // What a Mac has to allow has a test of its own.
    let small = s.each(".card-small .card-title").into_iter().filter(|it| it != "Mac permissions");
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
    assert_eq!((mark(&s), name(&s)), ("a ring", "Settings, setup not finished".into()));
    gear(&mut s);
    assert_eq!(s.says(".set-head h2"), "Set up");
    assert_eq!(s.says("#list-set-up .set-count"), "2");
    // "Computers" is a page of the settings, and this leads to another place.
    let all = ["Pretend", "Services", "Another computer"];
    assert_eq!(cards(&s), ("Connect your apps".into(), vec![all[0].into(), all[2].into()]));
    assert_eq!(s.all("#card-agent .card-tick").len(), 1, "who can answer is here");
    assert_eq!(s.all(".card-wide .act.main").len(), 1, "one white button");
    s.press("#card-later");
    s.run(400.0);
    let now = (s.says(".card-wide .card-head"), s.says("#list-set-up .set-count"));
    assert_eq!(now, ("Add another computer".into(), "1".into()));
    s.press("#card-later");
    s.run(400.0);
    assert_eq!((s.says(".set-head h2"), cards(&s)), ("All set".into(), (String::new(), all.map(Into::into).to_vec())));
    assert!(s.all("#list-set-up .set-count").is_empty());
    assert_eq!((mark(&s), name(&s)), ("", "Settings".into()));
    // The settings are as they were for who has nothing left to do there.
    let file = s.window.nova.data.join("window/taste");
    s.until("it is written down", |_| std::fs::read_to_string(&file).unwrap_or_default().contains("computer"));
    let mut s = knows(s.again());
    assert_eq!(mark(&s), "");
    gear(&mut s);
    assert_eq!(s.says(".set-head h2"), "Appearance");
    s.press("#list-set-up");
    s.run(400.0);
    // What was put off is still one press away.
    s.press("#card-computer .act");
    s.until("where one adds it", |s| there(s) && !s.all("#shop-shut").is_empty());
}

/// A press on a card that lacks something makes it the wide one, and one on what is done leads to its page.
/// "It should persist until you pretty much fill out or have populated at least everything so it's easy to see."
#[test]
fn the_set_up_stays_on_each_new_tab_until_nothing_is_left() {
    let mut s = knows(Screen::new());
    // Before all was looked at a Mac would say "1 of 4" and then "2 of 5".
    assert!(s.all(".start-card, .start-line").is_empty(), "nothing is said that is not known");
    s.until("it was looked", |s| !s.all(".start-card").is_empty());
    // What a Mac has to allow is one more there, and done.
    let mac = usize::from(cfg!(target_os = "macos"));
    assert_eq!(s.says(".start-far"), format!("Set up, {} of {}", 1 + mac, 3 + mac));
    assert_eq!(
        (s.says(".start-asks"), s.each(".start-card .act.main")),
        ("Connect your apps".into(), vec!["Connect".to_owned()])
    );
    assert_eq!(s.all(".start-card > .ribbon").len(), 1);
    // It has the free half over the box, and the box stands where it stands without it.
    let sizes = [(1440.0, 900.0), (480.0, 800.0), (1440.0, 760.0), (480.0, 700.0)];
    let place = |s: &mut Screen, (wide, high): (f32, f32)| {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        let all: Vec<_> = s.all(".start-card, .start-line").into_iter().filter(|it| s.rect(*it)[3] > 0.0).collect();
        assert!(all.len() < 2, "the card or its line, not both at {wide} by {high}");
        (all.first().map(|it| s.rect(*it)), s.rect(s.one("[id^=paper-]")))
    };
    let with: Vec<_> = sizes.map(|size| place(&mut s, size)).into();
    for ((wide, high), (it, field)) in sizes.into_iter().zip(&with) {
        let it = it.unwrap_or_else(|| panic!("nothing at {wide} by {high}"));
        let head = s.rect(s.one(".top"));
        assert!(it[1] >= head[1] + head[3], "{it:?} is all in sight at {wide} by {high}");
        assert!(it[1] + it[3] <= field[1] - 12.0, "{it:?} is over the box {field:?} at {wide} by {high}");
        assert!(it[0] >= 0.0 && it[0] + it[2] <= wide, "{it:?} at {wide}");
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    // While somebody writes nothing stands there but what they write.
    s.types("plums");
    s.run(400.0);
    assert!(s.all(".start-card").is_empty());
    "plums".chars().for_each(|_| s.does(InputEvent::Command(EditCommand::DeleteBackward)));
    s.run(400.0);
    s.press(".start-later");
    s.run(400.0);
    assert!(s.all(".start-card").is_empty());
    for (size, was) in sizes.into_iter().zip(&with) {
        assert_eq!(place(&mut s, size).1, was.1, "the box moves for nothing at {size:?}");
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    assert_eq!(s.says(".start-line"), "Set up, 2 left");
    let mut s = knows(s.again());
    s.until("it was looked", |s| !s.all(".start-line").is_empty());
    assert_eq!(s.says(".start-line"), "Set up, 2 left", "also the next day");
    s.press(".start-line");
    s.run(400.0);
    assert_eq!(s.says(".set-head h2"), "Set up");
    for _ in 0..2 {
        s.press("#card-later");
        s.run(400.0);
    }
    s.press("#settings-close");
    s.run(600.0);
    assert!(s.all(".start-line, .start-card").is_empty(), "nothing is left");
    for (size, was) in sizes.into_iter().zip(&with) {
        assert_eq!(place(&mut s, size), (None, was.1), "the box moves for nothing at {size:?}");
    }
}

/// Where the card is one line its words stand at the left and what one presses at the right, and the ribbon ran through both of them.
#[test]
fn the_ribbon_of_the_card_never_runs_through_its_words() {
    let mut s = knows(Screen::new());
    s.until("it was looked", |s| !s.all(".start-card").is_empty());
    for (wide, high, has) in
        [(1440.0, 900.0, true), (480.0, 1000.0, true), (1440.0, 780.0, false), (480.0, 800.0, false)]
    {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        let ribbon = s.rect(s.one(".start-card > .ribbon"));
        assert_eq!(ribbon[2] > 0.0 && ribbon[3] > 0.0, has, "{ribbon:?} at {wide} by {high}");
        assert!(s.rect(s.one(".start-asks"))[3] > 0.0, "its words are there at {wide} by {high}");
    }
}

#[test]
fn the_card_of_a_new_tab_does_what_it_says() {
    let mut s = knows(Screen::new());
    s.until("it was looked", |s| !s.all(".start-card").is_empty());
    s.press(".start-card .act.main");
    s.until("where the other computer comes in", |s| !s.all(".shop").is_empty());
    s.key(stencil_ui::Key::Escape, stencil_ui::Modifiers::default());
    s.run(600.0);
    // Who can be chosen among stands in the settings.
    let mut s = with(&json!([]));
    s.press(".minute-later");
    s.until("it was looked", |s| !s.all(".start-card").is_empty());
    assert_eq!(
        (s.says(".start-asks"), s.says(".start-card .act.main")),
        ("Which plan do you have?".into(), "Choose".into())
    );
    s.press(".start-card .act.main");
    s.run(600.0);
    assert_eq!((s.says(".set-head h2"), s.says(".card-head")), ("Set up".into(), "Which plan do you have?".into()));
}

/// "The setup should always be there, just maybe under Key or something like that."
#[test]
fn when_all_is_done_the_set_up_stands_below_the_keys_with_a_way_to_change_each() {
    let mut s = knows(Screen::new());
    gear(&mut s);
    assert_eq!(s.each(".set-list-name")[0], "Set up");
    assert!(s.all(".card-change").is_empty(), "one thing at a time");
    for _ in 0..2 {
        s.press("#card-later");
        s.run(400.0);
    }
    assert_eq!(s.each(".set-list-name").last().unwrap(), "Set up");
    assert_eq!(s.says(".set-head h2"), "All set");
    assert_eq!(s.says("#card-agent .card-change"), "Change");
    // What was put off is found there still.
    assert_eq!(s.says("#card-services-do"), "Connect");
    s.press("#card-agent .card-change");
    s.run(400.0);
    assert_eq!(s.all(".shop").len(), 1, "the page of the connections");
}

#[test]
fn the_card_that_i_press_is_the_wide_one() {
    let mut s = knows(Screen::new());
    gear(&mut s);
    s.press("#card-computer .card-whole");
    s.run(400.0);
    assert_eq!(cards(&s), ("Add another computer".into(), vec!["Pretend".into(), "Services".into()]));
    s.press("#card-agent .card-whole");
    s.run(400.0);
    assert!(there(&s), "{}", s.text());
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
            assert_eq!(s.says(".card-wide .card-head"), "Import passwords");
        }
        s.press(if wide { "#card-do" } else { "#card-passwords .act" });
        s.until("the way to them", |s| s.text().contains("Paste the copied address in Chrome"));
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
    assert!(there(&s), "{}", s.text());
    let field = s.window.ui.focused().expect("one can write at once");
    assert_eq!(s.window.ui.attr(field, "id").and_then(|it| it.text()).as_deref(), Some("connect"));
}

/// An agent that was there and cannot go on is not the same as something that one never had.
#[test]
fn who_is_signed_out_has_a_blue_mark_and_signs_in_from_the_card() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = with(&codex(false));
    assert_eq!((mark(&s), name(&s)), ("blue", "Settings, needs your attention".into()));
    gear(&mut s);
    assert_eq!(s.says(".card-wide .card-head"), "Sign in to Codex");
    assert_eq!(s.says("#card-later"), "Not now", "it is on every card");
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
    let says = ["Claude", "ChatGPT", "Google AI", "SuperGrok", "None yetA free model, 400 MB", "OpenCodeFree models"];
    assert_eq!(s.each(".card-plan"), says);
    s.shot("card-plans");
    assert!(s.says(".card-wide").contains("With OpenCode, some free models may be trained on what you send"));
    assert!(
        s.says(".card-wide").contains("Stencil may train on what you send, until you turn that off in your account")
    );
    s.press("#card-else");
    s.until("all of them", |s| there(s) && !s.all("#program-0").is_empty());
    gear(&mut s);
    s.press("#list-set-up");
    s.run(400.0);
    s.press("#plan-omp");
    s.until("it comes", |s| s.says(".minute .fresh-asks") == "Installing OMP");
    assert!(s.all(".minute-uses").is_empty(), "one press, without the question what it is to use");
    assert_eq!(mark(&s), "a ring");
    gear(&mut s);
    assert_eq!(s.says("#card-agent .card-says"), "Installing");
}

/// The bookmarks of all browsers with one press, without a count before it.
#[test]
fn bookmarks_come_from_the_card_with_one_press() {
    let (mut s, _) = at_home_with_two();
    gear(&mut s);
    s.until("who is here", |s| s.says(".card-wide .card-head") == "Import bookmarks and history");
    assert_eq!(s.each(".card-wide .card-row-name"), ["Chrome", "Edge"]);
    s.press("#card-do");
    s.until("they came", |s| !s.all("#card-bookmarks .card-tick").is_empty());
    let known = crate::pages::set_up_tests::marked;
    assert!(known(&s, "https://bread.example/") && known(&s, "https://work.example/"));
    assert_eq!(s.says(".card-wide .card-head"), "Connect your apps", "the next one");
    assert!(s.each(".card-small .card-title").contains(&"Passwords".into()));
    // Passwords need a file that the person saves there. The same glass as ever leads through it.
    s.press("#card-passwords .act");
    s.until("the browser is asked", |s| !s.all("#set-passwords-part").is_empty());
}

/// The box is where that begins, with the ideas under it. The words that one reads are the words that go.
#[test]
fn a_first_piece_of_work_begins_at_the_box_and_has_no_card() {
    let mut s = knows(Screen::new());
    gear(&mut s);
    assert!(!cards(&s).1.contains(&"First piece of work".into()) && s.all(".centre .idea").is_empty());
    s.press("#settings-close");
    s.run(600.0);
    assert_eq!(s.all(".idea").len(), 4);
    s.press("#idea-2");
    s.until("it goes", |s| s.says(".said") == "Plan three dinners and the shopping list");
}

/// "Please let them stand under the head from edge to edge, as one column."
#[test]
fn the_cards_stand_under_the_head_from_edge_to_edge() {
    let mut s = knows(Screen::new());
    gear(&mut s);
    for (wide, high) in [(1440.0, 900.0), (860.0, 700.0), (480.0, 800.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        let (head, cards) = (s.rect(s.one(".set-head")), s.rect(s.one(".cards")));
        assert!((head[0] - cards[0]).abs() < 0.6 && (head[2] - cards[2]).abs() < 0.6, "{head:?} {cards:?} at {wide}");
    }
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
    assert_eq!(s.says(".set-head h2"), "Appearance");
    assert_ne!(s.says("#list-set-up .set-count"), "");
    s.press("#list-set-up");
}

/// Whoever has only pages and terminals here works with Nova all the same. What Nova opened to sign them in is no work.
#[test]
fn who_uses_only_pages_and_terminals_is_not_new() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let opens = |s: &mut Screen| {
        let page = s.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
        s.run(200.0);
        page
    };
    let mut s = knows(Screen::new());
    let page = opens(&mut s);
    crate::terminal::start(&mut s.window.nova, page, None);
    s.until("a terminal", |s| !s.all(".term").is_empty());
    opens(&mut s);
    assert!(!s.window.nova.desk.is_new() && s.all(".idea").is_empty());

    let mut s = knows(Screen::new());
    let page = opens(&mut s);
    let kind = nova_model::Kind::Page { url: "https://bread.example/".into(), profile: nova_model::Profile::Mine };
    s.window.nova.act(|d| d.start(page, kind, "Bread"));
    s.run(300.0);
    assert!(!s.window.nova.desk.is_new());

    let mut s = with(&codex(false));
    gear(&mut s);
    s.press("#card-do");
    s.until("its sign-in", |s| !s.all(".minute").is_empty() && s.window.nova.desk.things().count() > 1);
    assert!(s.window.nova.desk.is_new());
    let mut s = with(&codex(false));
    crate::first::go(&mut s.window.nova, "echo Welcome");
    s.run(400.0);
    assert!(s.window.nova.desk.is_new(), "also out of Connections");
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
    s.until("who is here", |s| s.says(".card-wide .card-head") == "Import bookmarks and history");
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
    for (wide, high, larger) in
        [(1440.0, 900.0, 100), (860.0, 800.0, 100), (480.0, 800.0, 100), (480.0, 700.0, 100), (480.0, 800.0, 200)]
    {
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

/// It is on every card, also on this one, and it holds: until one that could answer cannot any more.
#[test]
fn not_now_holds_until_something_new_happens() {
    let mut s = with(&codex(false));
    assert_eq!(mark(&s), "blue");
    gear(&mut s);
    s.press("#card-later");
    s.run(400.0);
    assert_ne!(s.says(".card-wide .card-head"), "Sign in to Codex");
    assert_eq!(s.says("#card-agent .act"), "Sign in", "the card stays");
    for _ in 0..2 {
        s.press("#card-later");
        s.run(400.0);
    }
    assert_eq!((mark(&s), s.says(".set-head h2")), ("", "All set".into()));
    let file = s.window.nova.data.join("window/taste");
    s.until("it is written down", |_| std::fs::read_to_string(&file).unwrap_or_default().contains("\"computer\""));
    let mut s = knows(s.again());
    assert_eq!(mark(&s), "", "also at the next start");
    let data = s.window.nova.data.clone();
    for (signed_in, is) in [(true, ""), (false, "blue")] {
        write(&data, &codex(signed_in));
        s.window.nova.act(nova_desk::Desk::look_again);
        s.until("it is known", |s| {
            let all = s.window.nova.desk.agents_at(0).unwrap();
            all.iter().any(|it| it.name == "codex" && it.signed_in == Some(signed_in))
        });
        s.run(400.0);
        assert_eq!(mark(&s), is, "{signed_in}");
    }
}

/// Who works with the agents of the Desk needs none on the Laptop.
#[test]
fn one_that_is_signed_out_here_has_no_mark_while_another_computer_answers() {
    use crate::control::places_tests::{agents, joins, no};
    use crate::control::tests::connected;
    use crate::devices::tests::screen_with;
    let book = iroh::address_lookup::memory::MemoryLookup::new();
    let mut desk = screen_with("Desk", &book, |data| agents(data, &[("claude", "Claude Code", Some(true))]));
    let mut laptop = screen_with("Laptop", &book, |data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &[("codex", "Codex", Some(false))]);
    });
    laptop.until("the agents are known", |s| s.window.nova.desk.agents_at(0).is_some());
    laptop.run(300.0);
    assert_eq!(mark(&laptop), "blue");
    connected(&mut laptop);
    joins(&mut laptop, &mut desk);
    no(&mut laptop);
    laptop.until("what the other one has", |s| !nova_desk::works::lends(&s.window.nova.desk).is_empty());
    laptop.run(400.0);
    assert_ne!(mark(&laptop), "blue");
}

/// What I put off in one window is put off in the other.
#[test]
fn not_now_holds_in_every_window() {
    let mut all = crate::over::tests::two_large();
    for s in &mut all {
        s.until("the agents are known", |s| s.window.nova.desk.agents_at(0).is_some());
        s.window.nova.my::<crate::over::rights::Page>().pretend = [true; 4];
        s.run(300.0);
        assert_eq!(mark(s), "a ring");
    }
    gear(&mut all[0]);
    for _ in 0..2 {
        all[0].press("#card-later");
        all[0].run(400.0);
    }
    for _ in 0..20 {
        all.iter_mut().for_each(|it| it.run(100.0));
    }
    assert_eq!(all.each_ref().map(mark), ["", ""]);
}

/// The session in front can be on another computer. The sign-in is for this one.
#[test]
fn a_sign_in_from_a_card_is_one_of_this_computer() {
    use crate::control::places_tests::{agents, joins, no};
    use crate::control::tests::connected;
    use crate::devices::tests::screen_with;
    let book = iroh::address_lookup::memory::MemoryLookup::new();
    let mut desk = screen_with("Desk", &book, |data| agents(data, &[("claude", "Claude Code", Some(true))]));
    let mut laptop = screen_with("Laptop", &book, |data| {
        std::fs::write(data.join("absent"), "").unwrap();
        agents(data, &[("codex", "Codex", Some(false))]);
    });
    connected(&mut laptop);
    joins(&mut laptop, &mut desk);
    no(&mut laptop);
    laptop.until("what the other one has", |s| !nova_desk::works::lends(&s.window.nova.desk).is_empty());
    laptop.window.nova.shut();
    laptop.run(400.0);
    let there = nova_desk::works::lends(&laptop.window.nova.desk)[0].computer;
    let home = 1 - there;
    let page = laptop.window.nova.act(|d| {
        let page = d.new_tab(nova_desk::Strip::Agent);
        d.choose_computer(page, there);
        page
    });
    laptop.until("it is there", |s| s.window.nova.desk.host_for(page) == there);
    laptop.window.nova.act(|d| d.typed(page, "Words that stay"));
    gear(&mut laptop);
    if laptop.all(".cards").is_empty() {
        laptop.press("#list-set-up");
        laptop.run(400.0);
    }
    laptop.press("#card-agent .act");
    laptop.until("its sign-in, over the box", |s| s.says(".minute .fresh-asks").contains("Sign in to Codex"));
    let front = laptop.window.nova.here().unwrap();
    assert_ne!(front, page, "the other one stays as it was");
    assert_eq!(laptop.window.nova.desk.host_for(front), home);
    let data = laptop.window.nova.data.clone();
    agents(&data, &[("codex", "Codex", Some(true))]);
    laptop.window.window_focus(true);
    laptop.until("it can begin", |s| s.all(".minute").is_empty() && s.all(".term").is_empty());
    assert_eq!(laptop.window.nova.desk.host_for(front), home, "also once its terminal is gone");
}

/// Of this one nobody knows whether somebody is in, so its sign-in cannot be over because Nova sees no fault.
#[test]
fn a_sign_in_of_which_nobody_knows_anything_stays_open() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let asks = "printf 'Paste the code: '; read it";
    let mut s = with(&json!([{"name": "antigravity", "label": "Antigravity", "version": "1.2.0", "sign_in": asks}]));
    gear(&mut s);
    s.press("#card-agent .act");
    s.run(2000.0);
    let shown = |s: &Screen| {
        let all = s.window.nova.desk.things().filter(|it| matches!(it.kind, nova_model::Kind::Terminal { .. }));
        all.filter(|it| !it.settled).map(|it| crate::terminal::tests::screen(s, it.id)).collect::<String>()
    };
    s.until("what it asks", |s| shown(s).contains("Paste the code: "));
    s.jump(30.0);
    s.run(1000.0);
    assert!(shown(&s).contains("Paste the code: "));
    assert_eq!(s.window.nova.desk.over(), nova_desk::Over::Nothing);
}

/// What lies in the box is for something else.
#[test]
fn an_idea_takes_nothing_along_that_lies_in_the_box() {
    let mut s = knows(Screen::new());
    let page = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.give(page, "letter.txt".into(), b"Private".to_vec()));
    s.until("it lies there", |s| s.all(".given").len() == 1);
    s.press("#idea-2");
    s.until("it goes", |s| s.says(".said").starts_with("Plan three dinners and the shopping list"));
    assert!(!s.says(".said").contains("letter"), "{}", s.says(".said"));
    assert_ne!(s.window.nova.here(), Some(page));
    assert_eq!(s.window.nova.desk.paper(page).files.len(), 1, "it lies where it lay");
}

/// Its installer did its work. That is not what went wrong.
#[test]
fn a_sign_in_that_somebody_broke_off_says_that_nobody_is_signed_in() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut all = codex(false);
    all[0]["sign_in"] = json!("echo 'Login cancelled'");
    let mut s = with(&all);
    gear(&mut s);
    s.press("#card-do");
    s.until("why", |s| s.says(".minute .minute-why") == "It was canceled");
    gear(&mut s);
    assert!(!s.text().contains("Couldn't install it"), "{}", s.says(".cards"));
    assert_eq!(s.says(".card-wide .card-head"), "Sign in to Codex");
    assert_eq!(
        (s.says(".card-wide .card-row-second"), s.says("#card-do")),
        ("Not signed in yet".into(), "Sign in".into())
    );
    let terminals = |s: &Screen| {
        s.window.nova.desk.things().filter(|it| matches!(it.kind, nova_model::Kind::Terminal { .. })).count()
    };
    let before = terminals(&s);
    s.press("#card-do");
    s.until("once more, with one press", |s| s.says(".minute .fresh-asks") == "Sign in to Codex in your browser");
    assert_eq!(terminals(&s), before, "in the same one");
}

/// Each of these takes the button away that had the keys.
#[test]
fn the_keys_stay_on_the_page_and_one_hears_the_next_title() {
    use stencil_ui::Key;
    let has = |s: &Screen| {
        let it = s.window.ui.focused().expect("something has the keys");
        s.window.ui.attr(it, "id").and_then(|it| it.text()).map(|it| it.into_owned()).unwrap_or_default()
    };
    let presses = |s: &mut Screen, what: &str| {
        let it = s.one(what);
        s.window.ui.focus(it);
        s.key(Key::Enter, Default::default());
        s.run(400.0);
    };
    let (mut s, _) = at_home_with_two();
    gear(&mut s);
    s.until("who is here", |s| s.says(".card-wide .card-head") == "Import bookmarks and history");
    presses(&mut s, "#card-do");
    s.until("they came", |s| !s.all("#card-bookmarks .card-tick").is_empty());
    assert_eq!((s.says(".card-wide .card-head"), has(&s)), ("Connect your apps".into(), "card-do".into()));
    assert_eq!(s.says("#cards-next"), "Connect your apps");
    assert_eq!(s.window.ui.attr(s.one("#cards-next"), "role").unwrap().text().unwrap(), "status");
    presses(&mut s, "#card-later");
    assert_eq!((s.says("#cards-next"), has(&s)), ("Add another computer".into(), "card-do".into()));
    let mut s = with(&codex(false));
    gear(&mut s);
    presses(&mut s, "#card-other");
    assert_eq!(s.says("#cards-next"), "Which plan do you have?");
    assert!(has(&s).starts_with("plan-"), "{}", has(&s));
}

/// One tick for two browsers says too much when one of them gave nothing.
#[test]
fn bookmarks_are_done_when_all_of_them_came() {
    let (mut s, home) = at_home_with_two();
    let marks = crate::pages::set_up_tests::folder_of(&home, "Edge").join("Default/Bookmarks");
    let was = std::fs::read(&marks).unwrap();
    std::fs::write(&marks, "not one of these").unwrap();
    gear(&mut s);
    s.until("who is here", |s| s.says(".card-wide .card-head") == "Import bookmarks and history");
    s.press("#card-do");
    let known = crate::pages::set_up_tests::marked;
    s.until("one came", |s| known(s, "https://bread.example/"));
    s.run(600.0);
    assert!(s.all("#card-bookmarks .card-tick").is_empty());
    assert_eq!(s.says(".card-wide .card-head"), "Import bookmarks and history", "{}", s.says(".cards"));
    assert!(s.says(".card-wide .card-rows").contains("could not read any bookmarks of Edge"));
    assert_eq!(
        (s.says("#card-do"), s.all(".card-wide .card-tick").len()),
        ("Try again".into(), 1),
        "the other one came"
    );
    // The next start does not forget it.
    let mut s = knows(s.again());
    at_home(&mut s, |_| ());
    gear(&mut s);
    s.press("#list-set-up");
    s.until("who is here", |s| s.says(".card-wide .card-head") == "Import bookmarks and history");
    std::fs::write(&marks, was).unwrap();
    s.press("#card-do");
    s.until("now they came", |s| !s.all("#card-bookmarks .card-tick").is_empty());
    assert!(known(&s, "https://work.example/"));
}

/// Who never marked anything there has lost nothing.
#[test]
fn a_browser_with_nothing_in_it_is_no_fault() {
    let mut s = knows(Screen::new());
    at_home(&mut s, |home| {
        browser(home, "Chrome", &["Default"], &["https://bread.example/"], &[]);
        browser(home, "Edge", &["Default"], &[], &[]);
    });
    gear(&mut s);
    s.until("who is here", |s| s.says(".card-wide .card-head") == "Import bookmarks and history");
    s.press("#card-do");
    s.until("done", |s| !s.all("#card-bookmarks .card-tick").is_empty());
    assert!(!s.text().contains("could not read"));
}

/// Tens of thousands of pages, and a picture for every letter.
#[test]
fn no_picture_goes_through_all_known_pages() {
    // Who has no bookmark, only pages: these were counted each time.
    let mut s = knows(Screen::new());
    at_home(&mut s, |home| browser(home, "Chrome", &["Default"], &[], &["https://news.example/"]));
    gear(&mut s);
    s.until("who is here", |s| s.says(".card-wide .card-head") == "Import bookmarks and history");
    s.press("#card-do");
    s.until("they came", |s| !s.all("#card-bookmarks .card-tick").is_empty());
    s.window.nova.shut();
    s.run(3000.0);
    let asked = |s: &mut Screen| {
        let before = crate::pages::WALKS.get();
        for _ in 0..20 {
            s.window.nova.act(|_| ());
            s.frame();
        }
        crate::pages::WALKS.get() - before
    };
    assert_eq!(asked(&mut s), 0);
    gear(&mut s);
    s.run(1000.0);
    assert_eq!(asked(&mut s), 0);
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
    s.until("who is here", |s| s.says(".card-wide .card-head") == "Import bookmarks and history");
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

/// 135 and 136, `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "makes pictures"]
fn pictures_of_the_set_up_that_stays() {
    let sizes = [(480.0, 800.0), (1440.0, 900.0)];
    for (look, says) in [("night", "night"), ("black", "ultra-black")] {
        let shows = |s: &mut Screen, name: &str| {
            s.window.nova.act(|d| d.set("frame", look));
            s.run(3_000.0);
            if !s.all(".ribbon > .pull").is_empty() {
                crate::ribbon::knows();
                for _ in 0..60 {
                    s.frame();
                    s.image();
                    std::thread::sleep(std::time::Duration::from_millis(30));
                }
            }
            s.shots(&format!("135-{name}-{says}"), &sizes, 500.0);
        };
        let mut s = with(&json!([]));
        shows(&mut s, "1-first");
        let mut s = knows(crate::six::with("claude"));
        shows(&mut s, "2-tab");
        s.press(".start-later");
        shows(&mut s, "3-later");
        gear(&mut s);
        shows(&mut s, "4-set-up");
        s.press("#list-general");
        shows(&mut s, "5-general");
        s.press("#list-general");
        s.press("#list-set-up");
        s.run(400.0);
        while !s.all("#card-later").is_empty() {
            s.press("#card-later");
            s.run(400.0);
        }
        shows(&mut s, "6-all-done");
    }
}

/// All that is said on a new tab about it.
fn on_the_tab(s: &Screen) -> String {
    format!("{} | {} | {}", s.says(".start-far"), s.says(".start-asks"), s.says(".start-line"))
}

/// Before its computer answers nothing is known, and somebody who has all of it reads that nothing is there.
#[test]
fn nothing_is_said_about_the_set_up_before_the_computer_answers() {
    let mut s = Screen::before_its_engine();
    s.run(4_000.0);
    assert!(s.all(".start-card, .start-line").is_empty(), "{}", on_the_tab(&s));
}

/// Who is at work is as far as before: the first piece of work is none of these.
#[test]
fn a_first_piece_of_work_changes_nothing_of_how_far_the_set_up_is() {
    let mut s = knows(Screen::new());
    s.until("it was looked", |s| !s.all(".start-card").is_empty());
    let before = on_the_tab(&s);
    s.types("hello");
    s.key(stencil_ui::Key::Enter, stencil_ui::Modifiers::default());
    s.until("it went", |s| !s.window.nova.desk.is_new());
    s.window.nova.act(|d| d.new_tab(nova_desk::Strip::Agent));
    s.until("a new tab", |s| !s.all(".start-card").is_empty());
    let after = on_the_tab(&s);
    assert!(before.starts_with("Set up, "), "{before}");
    assert_eq!(before, after);
}

/// The line and the card count the same as the page to which they lead.
#[test]
fn what_is_left_is_the_same_number_wherever_it_stands() {
    let mut s = knows(Screen::new());
    s.until("it was looked", |s| !s.all(".start-card").is_empty());
    for step in [nova_desk::steps::Step::Computer, nova_desk::steps::Step::Services] {
        s.window.nova.act(|d| d.puts_off(step));
    }
    s.run(400.0);
    // What it shall do first is for the box alone, so there is no ring at the gear and no word on the new tab.
    assert_eq!(mark(&s) == "", s.all(".start-card, .start-line").is_empty(), "{} {}", mark(&s), on_the_tab(&s));
}

/// `NOVA_PICTURES=<folder>`: the lines at the left with their signs, folded out, folded and narrow.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_signs_at_the_left() {
    let mut s = knows(crate::six::with("claude"));
    let shows = |s: &mut Screen, name: &str, sizes: &[(f32, f32)]| {
        for (look, says) in [("night", "night"), ("black", "ultra-black")] {
            s.window.nova.act(|d| d.set("frame", look));
            s.run(600.0);
            crate::ribbon::knows();
            for _ in 0..60 {
                s.frame();
                s.image();
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            s.shots(&format!("144-{name}-{says}"), sizes, 500.0);
        }
    };
    gear(&mut s);
    shows(&mut s, "folded", &[(1440.0, 900.0), (480.0, 800.0)]);
    s.press("#list-general");
    s.run(400.0);
    shows(&mut s, "open", &[(1440.0, 900.0), (480.0, 800.0)]);
}
