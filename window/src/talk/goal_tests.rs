//! `/goal` as one sees it: with the real engine, real git, a real shell and an agent that really writes files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use nova_desk::Round;
use nova_model::{Goal, Stage, ThingId};
use serde_json::json;
use stencil_ui::{Key, Modifiers, PointerButton};

use super::tests::thing;
use crate::tests::Screen;

/// Which command decides, and what the agent does in each turn.
fn plays(at: &Path, more: &str, turns: &[&str]) {
    let print = if cfg!(windows) { r"type bench\limits.txt" } else { "cat bench/limits.txt" };
    let given = json!({"command": format!("{print} speed.txt"), "files": ["bench"], "at_most": 300});
    let first = format!("{more}tool goal {given}");
    fs::write(at.join("goal"), [&[&*first], turns].concat().join("\n---\n")).unwrap();
}

/// A window with a session in a small project, whose agent will do this when it is given a goal.
fn begin(more: &str, turns: &[&str]) -> (Screen, ThingId, PathBuf) {
    let mut s = Screen::with(|at| plays(at, more, turns));
    let work = s.folder().join("shop");
    fs::create_dir_all(work.join("bench")).unwrap();
    for (name, text) in [("speed.txt", "480\n"), ("bench/limits.txt", "a warm start\n")] {
        fs::write(work.join(name), text).unwrap();
    }
    for args in
        ["init -q -b main", "config user.name Kim", "config user.email kim@example.com", "add -A", "commit -qm First"]
    {
        assert!(Command::new("git").args(args.split(' ')).current_dir(&work).status().unwrap().success());
    }
    let (it, folder) = (thing(&s), work.to_string_lossy().into_owned());
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(folder));
        d.choose_project(it, project);
    });
    s.run(50.0);
    s.say("used 10080 11 4000\nsay Hello");
    s.until("it rests", |s| s.says(".row-answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    s.window.nova.act(|d| d.rename(it, "A faster start"));
    (s, it, work)
}

fn goal(s: &Screen, it: ThingId) -> Goal {
    s.window.nova.desk.thing(it).unwrap().goal.clone().unwrap()
}

/// The person types it, and its question stands there.
fn gives(s: &mut Screen) {
    s.say("/goal start under 300 ms");
    s.until("the question", |s| !s.all(".goal-command").is_empty());
    s.run(500.0);
}

fn starts(s: &mut Screen) {
    s.press(".question .pill.main");
    s.until("it began", |s| s.all(".question").is_empty());
}

fn limit(s: &mut Screen, which: usize, words: &str) {
    let field = s.all(".goal-limit")[which];
    s.press_with(field, PointerButton::Primary);
    assert_eq!(s.window.ui.focused(), Some(field));
    s.instead(words);
    s.run(50.0);
}

/// What one wrote in the fields of that question was in the window alone: it went with a new start. Put aside it waits with them.
#[test]
fn what_one_wrote_for_a_goal_waits_with_its_question() {
    let (mut s, ..) = begin("", &["hold"]);
    gives(&mut s);
    limit(&mut s, 0, "7");
    let is = |s: &Screen| {
        [".question .goal-limit", ".question .goal-command"].map(|it| s.window.ui.input_value(s.all(it)[0]).to_owned())
    };
    let had = is(&s);
    assert_eq!(had[0], "7");
    s.press("[data-does=minimize]");
    s.run(400.0);
    assert!(s.all(".question").is_empty());
    assert_eq!(s.says(".aside-line").trim(), "Is this the right check?");
    s.press(".aside-line");
    s.run(600.0);
    assert_eq!(is(&s), had);
    let mut s = s.again();
    s.until("it asks again", |s| !s.all(".goal-command").is_empty());
    s.run(600.0);
    assert_eq!(is(&s), had, "after a new start");
}

#[test]
fn a_goal_begins_with_what_one_wrote_and_says_over_the_box_how_far_it_is() {
    let (mut s, it, work) = begin("", &["sleep 900\nedit speed.txt 410", "sleep 900\nedit speed.txt 290"]);
    gives(&mut s);
    assert_eq!(
        s.says(".question .asked").trim(),
        "Is this the right check?",
        "the command stands in its field and nowhere else"
    );
    let value = |s: &Screen, node| s.window.ui.input_value(node).to_owned();
    assert_eq!(value(&s, s.one(".goal-command")), goal(&s, it).command);
    let limits: Vec<_> = s.all(".goal-limit").into_iter().map(|field| value(&s, field)).collect();
    assert_eq!(limits, ["20", "10"]);
    assert!(s.says(".goal-limits").contains("% of your week."), "{}", s.says(".goal-limits"));
    let why = s.says(".question .why");
    assert!(
        why.contains("Nobody may change bench. speed.txt may change."),
        "what is below bench is a part of it: {why}"
    );

    s.press(".goal-command");
    assert_eq!(s.window.ui.focused(), Some(s.one(".goal-command")));
    limit(&mut s, 1, "10");
    limit(&mut s, 0, "many");
    s.press(".question .pill.main");
    s.run(300.0);
    assert_eq!((s.all(".question").len(), goal(&s, it).numbers.len()), (1, 0), "that is no number, so nothing began");
    limit(&mut s, 0, "5");
    s.key(Key::Enter, Modifiers::default());
    s.until("the first turn", |s| s.says(".goal-now").contains("1 of 5"));
    assert_eq!((goal(&s, it).turns, goal(&s, it).share), (5, 10));
    assert!(
        s.says(".goal-now").contains("start under 300 ms") && s.says(".goal-numbers") == "480",
        "{}",
        s.says(".goal-now")
    );
    s.until("the second turn", |s| s.says(".goal-numbers") == "480, 410" && s.says(".goal-now").contains("2 of 5"));

    s.watch();
    s.until("its end", |s| s.says(".crew-glass").contains("Reached after 2 turns, 480 to 290"));
    // As for other helpers, the copy is named under the pointer and Undo stays after Take over.
    assert!(
        s.all(".goal-now").is_empty() && s.says(".crew-glass").contains("1 file changedTake overLookThrow away"),
        "{}",
        s.says(".crew-glass")
    );
    assert_eq!(fs::read_to_string(work.join("speed.txt")).unwrap(), "480\n");
    // Its line comes in, and stands before a hand is there.
    s.run(200.0);
    s.press(".helper-acts .act:not(.bare)");
    let there = || fs::read_to_string(work.join("speed.txt")).unwrap() == "290";
    s.until("it is in the project", |s| there() && s.says(".helper-acts") == "Undo");
    s.press(".helper-acts .act");
    s.until("it is back in the copy", |s| {
        fs::read_to_string(work.join("speed.txt")).unwrap() == "480\n"
            && s.says(".helper-acts") == "Take overLookThrow away"
    });
}

/// The one button at the box stops it, and what it came to waits there.
#[test]
fn one_press_stops_a_goal_and_what_it_changed_waits() {
    let (mut s, it, _) = begin("", &["edit speed.txt 410", "edit speed.txt 400\nhold"]);
    gives(&mut s);
    starts(&mut s);
    s.until("the second turn", |s| s.says(".goal-now").contains("2 of 20"));
    s.until("it can be stopped", |s| s.window.nova.desk.button(it) == Round::Stop);
    assert!(s.all(".over-sign").is_empty(), "nobody takes over what is not done: {}", s.says(".box-above"));
    s.press(".send");
    s.watch();
    s.until("it stopped", |s| s.says(".crew-glass").contains("Stopped after 2 turns, 480 to 410"));
    assert_eq!(goal(&s, it).is, Stage::Stopped);
    s.run(300.0);
    assert_eq!((s.all(".goal-now").len(), s.all(".question").len()), (0, 0));

    // A fresh copy has nothing to take over. Start again with the last goal's changes still waiting.
    s.until("take over", |s| !s.all(".helper-acts").is_empty());
    gives(&mut s);
    starts(&mut s);
    // Its first turn may be over before one looks. The second one holds.
    s.until("the next goal", |s| ["1 of 20", "2 of 20"].iter().any(|it| s.says(".goal-now").contains(it)));
    assert!(s.all(".helper-acts").is_empty(), "the old changes now belong to the running goal");
    assert!(s.all(".crew-glass").is_empty(), "the running goal cannot also be its own helper");
}

/// Nobody is at work in the talk then but Nova. A press ends that.
#[test]
fn between_two_turns_it_says_that_it_checks() {
    let (mut s, it, _) = begin("", &["hold"]);
    let slow = if cfg!(windows) { "ping -n 90 127.0.0.1 >nul & type" } else { "sleep 90; cat" };
    let given = json!({"command": format!("{slow} speed.txt"), "files": ["bench"], "at_most": 300});
    fs::write(s.folder().join("goal"), format!("tool goal {given}\n---\nhold")).unwrap();
    gives(&mut s);
    starts(&mut s);
    s.until("it says so", |s| s.says(".talk-says").contains("Checks how far it is"));
    assert!(s.says(".goal-now").contains("0 of 20"), "{}", s.says(".goal-now"));
    s.until("since when", |s| goal(s, it).since.is_some());
    assert!(!s.all(".talk-does .talk-since .clock").is_empty(), "{}", s.says(".box-above"));
    s.shots("goal-checks", &[(860.0, 500.0), (480.0, 500.0)], 1_500.0);
    assert!(s.window.nova.desk.button(it) == Round::Stop);
    s.press(".send");
    s.until("it stopped", |s| goal(s, it).is == Stage::Stopped);
    s.run(300.0);
    assert!(s.all(".goal-now").is_empty() && !s.says(".talk-says").contains("Checks"), "{}", s.text());
}

/// It stands in the list behind `/`, and alone it says that words are missing.
#[test]
fn a_goal_is_in_the_list_and_needs_words() {
    let mut s = Screen::new();
    s.types("/goa");
    s.run(100.0);
    assert!(s.text().contains("Work on until a command says that it is reached"), "{}", s.text());
    // Enter takes it from the list, and the second one is for the message.
    s.key(Key::Enter, Modifiers::default());
    s.key(Key::Enter, Modifiers::default());
    assert!(s.window.nova.note().is_some_and(|it| it.contains("Write it behind /goal")), "{}", s.text());
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_goal() {
    let sees = |s: &mut Screen, name: &str, wide: f32, high: f32| {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(400.0);
        // Shared by several windows it lacks single letters.
        s.shot(&format!("{name}-{wide}"));
    };
    let takes =
        |s: &mut Screen, name: &str| [(900.0, 700.0), (1440.0, 900.0)].map(|(wide, high)| sees(s, name, wide, high));
    let work = [
        "say I load the prices later.\nedit speed.txt 410",
        "say The font is fetched once.\nedit speed.txt 395",
        "say Now the first page.\nedit speed.txt 340",
    ];
    let (mut s, ..) = begin(
        "edit bench/warm.txt 3 runs\n",
        &[&work[..], &["ran npm run build => built in 2 s\nrun npm run start\nhold"]].concat(),
    );
    gives(&mut s);
    takes(&mut s, "1-begin");
    starts(&mut s);
    s.until("the fourth turn", |s| {
        s.says(".goal-now").contains("4 of 20") && s.says(".talk-says").contains("npm run start")
    });
    takes(&mut s, "2-at-work");

    let (mut s, ..) = begin("", &[&work[..], &["say The rest was the clock.\nedit speed.txt 290"]].concat());
    gives(&mut s);
    starts(&mut s);
    s.watch();
    s.until("its end", |s| s.says(".crew-glass").contains("Reached after 4 turns"));
    takes(&mut s, "3-done");

    let (mut s, ..) = begin("", &work);
    gives(&mut s);
    limit(&mut s, 0, "3");
    starts(&mut s);
    s.until("the limit", |s| s.says(".question").contains("Turn 3 of 3 is over"));
    takes(&mut s, "4-limit");
    s.press(".question .pill:not(.main)");
    s.watch();
    s.until("it stopped", |s| s.says(".crew-glass").contains("Stopped after 3 turns"));
    takes(&mut s, "4-stopped-there");

    let (mut s, ..) =
        begin("", &["say It is fast enough now.\nedit bench/limits.txt a cold start\nedit speed.txt 100"]);
    gives(&mut s);
    starts(&mut s);
    s.until("it was changed", |s| s.says(".question").contains("The check was changed"));
    takes(&mut s, "5-changed");

    // The longest of everything, and the least room.
    let least = |s: &mut Screen, name: &str| sees(s, name, crate::stood::LEAST.w, crate::stood::LEAST.h);
    let files: Vec<_> = (1..=9).map(|n| format!("bench/a-very-long-name-of-a-measurement-number-{n}.txt")).collect();
    let first = files.iter().map(|it| format!("edit {it} 1\n")).collect::<String>();
    let given =
        json!({"command": format!("cat {}; echo; cat speed.txt", files.join(" ")), "files": files, "at_least": 9e6});
    let numbers: Vec<_> = (1..=7).map(|n| format!("edit speed.txt {}", 1234567.891 + f64::from(n) * 1000.5)).collect();
    let all = [
        &[format!("{first}tool goal {given}")],
        &numbers[..],
        &["say Now\nrun cargo run --release --example measure\nhold".into()],
    ]
    .concat();
    let (mut s, ..) = begin("", &[]);
    fs::write(s.folder().join("goal"), all.join("\n---\n")).unwrap();
    s.say("/goal the first page of the shop stands after less than 300 ms on the slowest computer that anybody still uses");
    s.until("the question", |s| !s.all(".goal-command").is_empty());
    least(&mut s, "6-begin");
    starts(&mut s);
    s.until("the eighth turn", |s| {
        s.says(".goal-now").contains("8 of 20") && s.says(".talk-says").contains("cargo run")
    });
    least(&mut s, "6-at-work");
}
