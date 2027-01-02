//! Somebody with two accounts, in the window with a real engine and the pretend agent: a file `in` in the folder of an account
//! says that somebody is signed in there.

use std::path::PathBuf;

use stencil_ui::{Key, Modifiers};
use stencil_window::Doc;

use crate::tests::Screen;

mod one;
mod others;
mod remote;

const SWITCH: &str = "[id^=\"does-program-\"]";

fn several() -> Screen {
    Screen::with(|data| std::fs::create_dir(data.join("accounts")).unwrap())
}

fn home(s: &Screen, id: &str) -> PathBuf {
    s.folder().join(format!("accounts/pretend-{id}"))
}

fn connected(s: &mut Screen) {
    s.press("#settings");
    s.press("#to-connections");
    s.home();
    s.until("the agent", |s| s.all("[id^=\"program-\"]").len() == 1);
    s.opens("[id^=\"program-\"]");
    s.until("the button", |s| !s.all(SWITCH).is_empty());
}

fn names(s: &Screen) -> Vec<String> {
    s.each(".account-one b")
}

fn chosen(s: &Screen) -> Vec<String> {
    s.each(".account-one[aria-checked=\"true\"] b")
}

/// The second one is there and somebody signed in to it, without the terminal.
fn second(s: &mut Screen) {
    s.window.nova.act(|d| d.do_account(0, nova_model::DoAccount::New { agent: "pretend".into(), account: "2".into() }));
    let mark = home(s, "2");
    s.until("its folder", |_| mark.exists());
    std::fs::write(mark.join("in"), "").unwrap();
    s.window.nova.act(|d| d.do_account(0, nova_model::DoAccount::New { agent: "pretend".into(), account: "2".into() }));
    s.until("signed in", |s| {
        s.window
            .nova
            .desk
            .accounts(0, "pretend")
            .and_then(|it| it.get("2"))
            .is_some_and(|it| it.signed_in == Some(true))
    });
}

#[test]
fn another_account_signs_in_beside_the_first_and_two_presses_change_which_one_is_used() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = several();
    s.run(200.0);
    connected(&mut s);
    assert_eq!(s.says(SWITCH), "Switch account");
    s.shots("accounts-row", &[(1440.0, 900.0), (900.0, 700.0)], 400.0);
    s.press(SWITCH);
    assert_eq!((names(&s), chosen(&s)), (vec!["Account 1".to_owned()], vec!["Account 1".to_owned()]));
    assert!(!s.all(".shop").is_empty(), "the page stays under it");
    for wide in [1440.0, 900.0] {
        s.window.ui.set_viewport(wide, if wide > 1000.0 { 900.0 } else { 700.0 }, 2.0);
        s.run(400.0);
        let [glass, row] = [(".accounts", ".sheet"), (SWITCH, ".shop-is")].map(|(it, of)| {
            let node = s.window.ui.closest(s.all(it)[0], of).unwrap();
            s.rect(node)
        });
        assert!((glass[0] + glass[2] - row[0] - row[2]).abs() < 1.0, "it ends where its row ends: {glass:?} {row:?}");
    }
    // What comes along is said where the pointer rests and not under the button.
    let new = s.all("#account-new")[0];
    assert!(
        s.window
            .ui
            .attr(new, "title")
            .and_then(|it| it.text().map(|it| it.contains("Your instructions are kept. MCP servers of")))
            .unwrap_or_default()
    );
    assert!(!s.says(".accounts").contains("Your instructions are kept. MCP servers of"), "{}", s.says(".accounts"));
    s.shots("accounts-one", &[(1440.0, 900.0), (900.0, 700.0)], 400.0);

    s.press("#account-new");
    let first = crate::terminal::tests::first(&s);
    // PowerShell has quotes of its own inside the outer ones.
    let ends = |it: &str| it.trim_end_matches(['"', '\'']).ends_with("in");
    assert!(
        first.len() == 1 && first[0].contains("pretend-2") && ends(&first[0]),
        "its own sign-in in a terminal: {first:?}"
    );
    let mark = home(&s, "2").join("in");
    s.until("signed in", |_| mark.exists());
    // The first account can answer all the while, and still Nova sees that the second one came.
    s.until("its terminal has gone", |s| s.all(".term").is_empty());
    assert_eq!(s.window.nova.desk.front(), nova_desk::View::Connections, "one is where one pressed");

    connected(&mut s);
    s.press(SWITCH);
    s.until("both", |s| names(s).len() == 2 && !s.says("#account-2").contains("Sign in"));
    assert_eq!(chosen(&s), ["Account 1"], "a sign-in changes nothing by itself");
    s.shots("accounts-two", &[(1440.0, 900.0), (900.0, 700.0)], 400.0);
    s.press("#account-2");
    s.run(300.0);
    assert!(s.all(".accounts").is_empty(), "it is done and goes");
    s.press(SWITCH);
    assert_eq!(chosen(&s), ["Account 2"]);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert!(
        s.all(".accounts").is_empty() && !s.all(".shop-open").is_empty(),
        "Escape closes the glass and not what lies under it"
    );

    s.press(SWITCH);
    s.press("#account-");
    s.press(SWITCH);
    s.press("#more-account-2");
    s.choose("Sign out");
    s.until("signed out", |_| !mark.exists());
    s.until("its terminal has gone, too", |s| s.all(".term").is_empty());
    connected(&mut s);
    s.press(SWITCH);
    assert!(s.says("#account-2").contains("Sign in"), "{}", s.says("#account-2"));
}

#[test]
fn an_account_is_renamed_and_one_that_is_signed_out_can_be_removed() {
    let mut s = several();
    s.run(200.0);
    second(&mut s);
    connected(&mut s);
    s.press(SWITCH);
    s.press("#more-account-2");
    let offers = s.each("[role=\"menuitem\"]");
    assert!(offers.contains(&"Sign out".to_owned()) && !offers.iter().any(|it| it.starts_with("Remove")), "{offers:?}");
    s.shot("accounts-more");
    s.choose("Rename");
    s.takes_all();
    s.types("Work");
    s.shots("accounts-name", &[(1440.0, 900.0), (900.0, 700.0)], 400.0);
    s.key(Key::Enter, Modifiers::default());
    s.until("its name", |s| names(s) == ["Account 1", "Work"]);

    std::fs::remove_file(home(&s, "2").join("in")).unwrap();
    s.window.nova.act(|d| {
        d.do_account(
            0,
            nova_model::DoAccount::Name { agent: "pretend".into(), account: "2".into(), name: "Work".into() },
        )
    });
    // As the page does each time that it comes in front.
    s.window.nova.act(nova_desk::Desk::look_again);
    s.until("signed out", |s| s.says("#account-2").contains("Sign in"));
    s.press("#more-account-2");
    // Nothing brings it back, so it asks once.
    s.choose("Remove account");
    s.run(300.0);
    assert_eq!(names(&s), ["Account 1", "Work"]);
    s.choose("Remove Work");
    s.until("it is gone", |s| names(s) == ["Account 1"]);
    assert!(home(&s, "2").exists(), "what lies in its folder is the person's");
}

#[test]
fn at_a_limit_another_account_is_a_press_and_never_comes_by_itself() {
    let mut s = several();
    s.run(200.0);
    second(&mut s);
    s.press("#new-tab");
    s.say("used 300 100 108\nsay Here is the page.\nlimit 60");
    s.until("at its limit", |s| !s.all(".goes-on [id^=\"other-account-\"]").is_empty());
    s.run(1_000.0);
    let log = std::fs::read_to_string(s.folder().join("pretend.log")).unwrap();
    assert!(!log.contains("home pretend-2"), "nobody pressed");
    s.shots("accounts-limit", &[(1440.0, 900.0), (900.0, 700.0)], 400.0);
    s.press(".goes-on [id^=\"other-account-\"]");
    s.shots("accounts-limit-open", &[(1440.0, 900.0), (900.0, 700.0)], 400.0);
    s.press("#account-2");
    s.until("its task goes on with the other one", |s| {
        std::fs::read_to_string(s.folder().join("pretend.log")).unwrap().contains("home pretend-2")
    });
    s.until("the line in the talk", |s| s.all(".row-speaks").len() == 1);
    assert!(s.says(".row-speaks").contains("Account 2"), "{}", s.says(".row-speaks"));
    s.shots("accounts-goes-on", &[(1440.0, 900.0), (900.0, 700.0)], 400.0);
    s.press("#usage");
    s.until("the plan", |s| !s.all(".usage-limit").is_empty());
    // Only the one with the limit has a card, since 27 December ("not signed in" and "says no limit" were horrible). The one
    // in use now stands in the quiet line, and the card changes it.
    assert!(s.each(".usage-about")[0].starts_with("Account 1"), "{:?}", s.each(".usage-about"));
    assert_eq!((s.all(".usage-limit").len(), s.says(".usage-besides")), (1, "Also connectedPretend, Account 2".into()));
    s.press("#plan-more-pretend");
    s.choose("Switch account");
    s.run(300.0);
    assert_eq!(chosen(&s), ["Account 2"]);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.shots("accounts-usage", &[(1440.0, 900.0), (900.0, 700.0)], 400.0);
}

fn log(s: &Screen) -> String {
    std::fs::read_to_string(s.folder().join("pretend.log")).unwrap()
}

/// A message that waits at the limit has no card, and beside it stands until when, and the way to another account.
fn waits_with_a_way_on(s: &mut Screen, says: &str) {
    s.until("it waits", |s| s.says(".pane.on").contains(says));
    s.until("until when", |s| s.says(".pane.on .talk-does").contains("Plan resets"));
    assert_eq!(s.each(".pane.on .talk-does [id^=\"other-account-\"]"), ["Switch account"]);
    assert!(s.all(".pane.on .goes-on").is_empty(), "it goes by itself");
}

fn plays(s: &Screen, first: &str) {
    let all = serde_json::json!({"First": first, "Written at it": "say Second went", "Another": "say Third went"});
    std::fs::write(s.folder().join("plays.json"), all.to_string()).unwrap();
}

/// With the one that is chosen it goes at once: one that met the limit, one that was written at it, and one of a session that
/// never asked that plan. In either session one can choose it, and the other one does not wait on.
#[test]
fn what_waits_at_a_limit_goes_at_once_with_the_account_that_is_chosen_there() {
    for (wide, pressed) in [(1440.0, 0), (480.0, 1)] {
        let mut s = several();
        s.run(200.0);
        second(&mut s);
        // That is tomorrow, which takes the most room.
        plays(&s, "limit 1430");
        s.press("#new-tab");
        s.say("First");
        waits_with_a_way_on(&mut s, "First");
        s.say("Written at it");
        waits_with_a_way_on(&mut s, "Written at it");
        let one = s.window.nova.here().unwrap();
        s.press("#new-tab");
        s.run(100.0);
        s.say("Another");
        waits_with_a_way_on(&mut s, "Another");
        let all = [one, s.window.nova.here().unwrap()];
        let goes = |s: &mut Screen, at: usize| {
            s.window.nova.act(|d| d.go(nova_desk::View::Thing(all[at])));
            s.run(300.0);
        };
        goes(&mut s, pressed);
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.run(400.0);
        assert!(!log(&s).contains("home pretend-2"), "nobody pressed");
        assert!(s.all(".pane.on .edge-light").is_empty(), "a light runs for hours while nothing works");
        let says = s.one(".pane.on .talk-says");
        assert!(
            s.window.ui.max_scroll(says).x < 1.0,
            "the hour is cut at {wide}: {} in {}",
            s.window.ui.scroll_size(says).w,
            s.rect(says)[2]
        );
        plays(&s, "say First went");
        s.press(".pane.on .talk-does [id^=\"other-account-\"]");
        s.run(300.0);
        s.press("#account-2");
        for at in [pressed, 1 - pressed] {
            goes(&mut s, at);
            let said: &[&str] = if at == 0 { &["First went", "Second went"] } else { &["Third went"] };
            s.until("they went", |s| {
                let all = s.each(".pane.on .answer");
                all.len() == said.len() && all.iter().zip(said).all(|(is, it)| is.contains(it))
            });
            assert!(!s.says(".pane.on").contains("Plan resets"));
        }
        assert!(log(&s).contains("home pretend-2"));
    }
}

/// It can stand there for hours, and nobody works. So its row, its tab and its talk have the sign of a limit, and the window rests.
#[test]
fn at_its_limit_nothing_moves() {
    let mut s = several();
    s.run(200.0);
    plays(&s, "limit 1430");
    s.press("#new-tab");
    // The second one is the last thing said there, and nothing answers it before the plan opens.
    for says in ["First", "And a photo of it"] {
        s.say(says);
        s.until("until when", |s| s.says(".pane.on .talk-does").contains("Plan resets"));
        s.run(1_000.0);
        s.still("at-its-limit");
        assert!(!crate::signs::at_work(&s.window.ui), "{says}: a sign says that somebody works");
        assert_eq!(s.all(".pane.on .talk-does .held .ico").len(), 1, "the sign that it has in the list");
        assert_eq!(s.all(".pane.on .send.stops").len(), 1, "{says}: the button takes it back");
        assert!(s.says(".session .end").starts_with("Until "), "{}", s.says(".session"));
        // Nova's face looks about for half a minute after the last news. Then only the line where one types goes on and off,
        // twice a second. With a sign that turns, or a second that is counted, it never comes to that.
        let mut all = vec![];
        while all.last().is_none_or(|it| *it > 22) {
            assert!(all.len() < 12, "{says}: nobody works, and in each ten seconds so many pictures: {all:?}");
            all.push(crate::tests::asked(&mut s, 10_000.0));
        }
        // Before the pictures that this test asks for itself, one close behind the other.
        assert!(!s.window.rate.at_work(), "{says}: the window rests");
        let moves = (0..250).filter(|_| {
            s.frame();
            s.window.ui.animating()
        });
        assert_eq!(moves.count(), 0, "{says}: of 250 pictures");
    }
}

/// Each says it for itself, and with one account nothing is said of accounts.
#[test]
fn two_sessions_whose_messages_wait_both_say_until_when() {
    for both in [true, false] {
        let mut s = several();
        s.run(200.0);
        if both {
            second(&mut s);
        }
        let all = ["limit 95", "say Two"].map(|says| {
            s.press("#new-tab");
            s.run(100.0);
            s.say(says);
            s.until("it waits", |s| s.says(".pane.on .talk-does").contains("Plan resets"));
            (s.window.nova.here().unwrap(), says)
        });
        for (it, says) in all {
            s.window.nova.act(|d| d.go(nova_desk::View::Thing(it)));
            s.run(300.0);
            if both {
                waits_with_a_way_on(&mut s, says);
            }
            s.until("until when", |s| s.says(".pane.on .talk-does").contains("Plan resets"));
            assert_eq!(s.text().contains("ccount"), both);
        }
    }
}

/// The account has no plan for it. To go on with that could only fail again: another sign-in helps, or another plan.
#[test]
fn an_account_without_a_plan_offers_another_sign_in_and_another_plan() {
    const NONE: &str = "fail Your account does not have access to Pretend. Subscribe at https://example.test/upgrade.";
    let ways = ["Sign in with another account", "Choose another plan"];
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = several();
    s.run(200.0);
    s.press("#new-tab");
    s.say(NONE);
    s.until("the ways on", |s| s.each(".goes-on button") == ways);
    assert!(s.says(".ended").contains("does not have access to Pretend"), "its own words stay");
    let first = s.all(".goes-on button")[0];
    s.press_with(first, stencil_ui::PointerButton::Primary);
    s.until("its sign-in", |s| !s.all(".term").is_empty());
    let mark = home(&s, "2").join("in");
    s.until("signed in", |_| mark.exists());
    s.until("the talk goes on with that one", |s| {
        std::fs::read_to_string(s.folder().join("pretend.log")).unwrap().contains("home pretend-2")
    });
    s.until("nothing is asked any more", |s| s.all(".goes-on button").is_empty());

    // With another plan: who else can answer.
    let mut s = several();
    s.run(200.0);
    s.press("#new-tab");
    s.say(NONE);
    s.until("the ways on", |s| s.each(".goes-on button") == ways);
    let other = s.all(".goes-on button")[1];
    s.press_with(other, stencil_ui::PointerButton::Primary);
    s.until("the models", |s| !s.all(".model-one").is_empty());
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_an_account_without_a_plan() {
    let mut s = several();
    s.run(200.0);
    s.press("#new-tab");
    s.say("fail Your account does not have access to Pretend. Subscribe at https://example.test/upgrade.");
    s.until("the ways on", |s| s.all(".goes-on button").len() == 2);
    for ground in ["night", "ultra"] {
        s.window.nova.act(|d| d.set("frame", ground));
        s.shots(&format!("minute-no-plan-{ground}"), &[(480.0, 800.0), (860.0, 800.0), (1440.0, 900.0)], 400.0);
    }
}

/// The same place in the box as for another model: who is at it, who comes next, and the press that does not wait.
#[test]
fn while_one_works_the_box_says_which_account_comes_next_and_one_can_keep_it() {
    let mut s = several();
    s.run(200.0);
    second(&mut s);
    s.press("#new-tab");
    s.say("say One\nhold\nsay Still");
    s.until("at work", |s| !s.all(".answer").is_empty() && s.says(".answer").contains("One"));
    assert!(s.all(".swap-now").is_empty());
    let uses = |s: &mut Screen| {
        s.window
            .nova
            .act(|d| d.do_account(0, nova_model::DoAccount::Use { agent: "pretend".into(), account: "2".into() }))
    };
    uses(&mut s);
    s.until("the box says it", |s| s.each(".swap-account") == ["Account 1", "Account 2"]);
    s.shots("accounts-next", &[(1440.0, 900.0), (900.0, 700.0)], 400.0);
    s.press(".swap-now");
    s.until("it stays", |s| s.all(".swap-now").is_empty());
    assert_eq!(s.window.nova.desk.accounts(0, "pretend").unwrap().uses, "");
    uses(&mut s);
    s.until("the press", |s| !s.all(".switch-now").is_empty());
    s.press(".switch-now");
    s.until("the other one goes on", |s| s.says(".row-speaks").contains("Account 2"));
    assert!(s.each(".answer").iter().all(|it| !it.contains("Still")), "{:?}", s.each(".answer"));
}

/// Whoever has one account sees what they saw before.
#[test]
fn with_one_account_the_limit_and_the_usage_say_nothing_of_accounts() {
    let mut s = several();
    s.run(200.0);
    s.press("#new-tab");
    // What was refused before anything came of it waits, and only one that was cut off has a way on.
    s.say("used 300 100 108\nsay Here is the page.\nlimit 60");
    s.until("at its limit", |s| !s.all(".goes-on").is_empty());
    assert!(s.all("[id^=\"other-account-\"]").is_empty());
    s.press("#usage");
    s.until("the plan", |s| !s.all(".usage-limit").is_empty());
    assert!(s.each(".usage-plan").iter().all(|it| !it.contains("ccount")) && s.all(".usage-uses").is_empty());
}

/// Nothing was opened yet that asks how late it is here, and the hour of the limit is that of the clock at the wall.
#[test]
fn a_limit_says_the_hour_of_this_place_before_anything_else_was_opened() {
    let mut s = Screen::new();
    let hour =
        |from: chrono::DateTime<chrono::Local>| (from + chrono::Duration::minutes(60)).format("%-H:%M").to_string();
    let before = chrono::Local::now();
    s.say("limit 60");
    s.until("at its limit", |s| s.says(".talk").contains("Resets"));
    let (said, after) = (s.says(".talk"), chrono::Local::now());
    assert!(said.contains(&hour(before)) || said.contains(&hour(after)), "{said}, and here it is {after}");
}
