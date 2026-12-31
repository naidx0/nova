//! What a person does with the old sessions of other programs, from the menu to the talk that goes on. The logs are made up.

use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use nova_desk::Ground;
use serde_json::json;
use stencil_ui::{Key, Modifiers, PointerButton};

use crate::tests::Screen;

fn log(home: &Path, session: &str, said: &str, hours: i64) -> std::path::PathBuf {
    let folder = home.join(".claude/projects/shop");
    std::fs::create_dir_all(&folder).unwrap();
    let shop = home.join("Storefront");
    std::fs::create_dir_all(&shop).unwrap();
    let at = crate::nova::now() - hours * 3_600_000;
    let mine = json!({"type": "user", "sessionId": session, "cwd": shop, "timestamp": at, "message": {"role": "user", "content": said}});
    let its = json!({"type": "assistant", "timestamp": at, "message": {"role": "assistant", "content": [{"type": "text", "text": format!("Done: {said}")}]}});
    let path = folder.join(format!("{session}.jsonl"));
    std::fs::write(&path, format!("{mine}\n{its}\n")).unwrap();
    path
}

fn codex(home: &Path, session: &str, said: &str, folder: &str) {
    let logs = home.join(".codex/sessions");
    std::fs::create_dir_all(&logs).unwrap();
    let meta =
        json!({"type": "session_meta", "timestamp": "2026-10-01T08:00:00Z", "payload": {"id": session, "cwd": folder}});
    let line = json!({"type": "event_msg", "timestamp": "2026-10-01T08:00:00Z", "payload": {"type": "user_message", "message": said}});
    std::fs::write(logs.join(format!("rollout-{session}.jsonl")), format!("{meta}\n{line}\n")).unwrap();
}

fn opens(s: &mut Screen) {
    s.until("the list of sessions", |s| !s.all("#list-more").is_empty());
    s.press("#list-more");
    s.choose("Bring sessions over");
}

fn all_of_them(s: &mut Screen) {
    s.press("#bring-search");
    s.key(Key::Char('a'), Modifiers { primary: true, ..Default::default() });
}

/// Nothing is looked for before the press. Then they find one, tick it, and are in it with both sides. Where it is already here
/// the list says so.
#[test]
fn a_person_finds_an_old_session_and_goes_on_in_it() {
    let mut s = Screen::new();
    s.say("say In Nova");
    let home = s.folder().to_owned();
    log(&home, "one", "Mend the checkout", 3);
    log(&home, "two", "Paint the door", 5);
    opens(&mut s);
    s.until("both sessions", |s| s.all(".bring-row").len() == 2);
    assert!(s.says(".bring-sheet").contains("The originals stay as they are."));
    s.press("#bring-search");
    s.types("claude CHECKOUT");
    s.until("one fits", |s| s.all(".bring-row").len() == 1);
    s.press(".bring-row");
    assert_eq!(s.says("#bring-now"), "Bring 1 session");
    s.press("#bring-now");
    s.until("its talk", |s| s.all(".bring-sheet").is_empty() && s.text().contains("Done: Mend the checkout"));
    assert!(s.says(".session.on").contains("Mend the checkout"));
    opens(&mut s);
    s.until("both again", |s| s.all(".bring-row").len() == 2);
    let rows: Vec<_> = s.says(".bring-row").lines().map(str::to_owned).collect();
    assert!(rows.iter().any(|it| it.contains("Mend the checkout") && it.contains("Already here")), "{rows:?}");
    assert!(rows.iter().any(|it| it.contains("Paint the door") && !it.contains("Already here")), "{rows:?}");
    s.shots("bring-here", &[(860., 660.)], 320.);
}

/// Of very many only those in sight are drawn, and all that fit are ticked at once.
#[test]
fn many_are_searched_and_ticked_together() {
    let mut s = Screen::new();
    let home = s.folder().to_owned();
    // Who has no session yet finds it at once.
    s.until("the first look", |s| !s.all("#bring-empty").is_empty());
    s.press("#bring-empty");
    s.until("none", |s| s.says(".bring-sheet").contains("No sessions of other programs are on this computer."));
    s.shots("bring-none", &[(860., 660.)], 320.);
    s.window.ui.set_viewport(1440., 900., 1.);
    let names = [
        "Checkout totals",
        "Review the release notes, all of them, and say which of the changes since May a customer would ever notice",
        "Repair the build",
        "Search invoices",
    ];
    for i in 0..300 {
        log(&home, &format!("s{i}"), &names.get(i).map_or(format!("Task {i}"), |it| (*it).into()), i as i64 * 7 + 1);
    }
    codex(&home, "far", "Move the shop", home.join("Old shop").to_str().unwrap());
    s.press("#bring-look");
    s.until("the list", |s| !s.all(".bring-row").is_empty());
    let made = s.all(".bring-row");
    assert!((5..30).contains(&made.len()), "{}", made.len());
    s.press_with(made[0], PointerButton::Primary);
    s.press_modified(made[2], PointerButton::Primary, Modifiers { shift: true, ..Default::default() });
    assert_eq!(s.says("#bring-now"), "Bring 3 sessions");
    for ground in [Ground::Night, Ground::Black] {
        s.window.nova.act(|d| _ = d.set("frame", ground.key()));
        s.shots(&format!("bring-{}", ground.key()), &[(1440., 900.), (860., 660.)], 320.);
    }
    s.window.ui.set_viewport(1440., 900., 1.);
    s.run(100.);
    s.press("#bring-search");
    s.types("folder is gone");
    s.until("none is called so", |s| s.all(".bring-row").is_empty());
    s.shots("bring-no-match", &[(860., 660.)], 320.);
    s.window.ui.set_viewport(1440., 900., 1.);
    s.run(100.);
    s.commands('a', stencil_ui::EditCommand::SelectAll);
    assert_eq!(s.says("#bring-now"), "Bring 3 sessions", "that was for the words in the search");
    s.types("codex");
    let field = s.one("#bring-search");
    assert_eq!(s.window.ui.input_value(field), "codex");
    s.until("the one of Codex", |s| s.says(".bring-list").contains("Its folder is gone"));
    s.press("#bring-all");
    assert_eq!(s.says("#bring-now"), "Bring 4 sessions");
    assert!(s.all("#bring-all").is_empty(), "all that fit are chosen");
    assert_eq!(s.says("#bring-ticked"), "4 chosen");
    s.press("#bring-ticked");
    assert_eq!((s.all(".bring-row").len(), s.says("#bring-ticked")), (4, "Show all".into()));
    s.shots("bring-ticked", &[(860., 660.)], 320.);
}

/// The sheet was closed while they came, and something else is open now. What did not come is said, each with its reason, as soon
/// as there is room for it, and until the person closed that. They stay where they went.
#[test]
fn what_did_not_come_is_said_until_the_person_saw_it() {
    let mut s = Screen::new();
    s.say("say In Nova");
    let home = s.folder().to_owned();
    let all: Vec<_> = (0..60).map(|i| log(&home, &format!("s{i}"), &format!("Task {i}"), i + 1)).collect();
    opens(&mut s);
    s.until("the list", |s| !s.all(".bring-row").is_empty());
    all_of_them(&mut s);
    assert_eq!(s.says("#bring-now"), "Bring 60 sessions");
    std::fs::remove_file(&all[3]).unwrap();
    std::fs::write(&all[58], "{}\n{}\n{}\n").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&all[58])
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(9))
        .unwrap();
    s.press("#bring-now");
    s.key(Key::Escape, Modifiers::default());
    s.press("#list-more");
    s.until("the end of it", |s| s.window.nova.see::<super::Bring>().report.is_some());
    s.run(600.);
    assert!(s.all(".bring-sheet").is_empty(), "not over what they have open");
    assert!(!s.says(".session.on").contains("Task"), "nobody is led away");
    s.key(Key::Escape, Modifiers::default());
    s.until("the report", |s| s.all(".bring-missed .room-who").len() == 2);
    let says = s.says(".bring-sheet");
    for has in [
        "58 of 60 came.",
        "Task 3",
        "It is not there any more.",
        "Task 58",
        "It has changed since this list. Look again.",
    ] {
        assert!(says.contains(has), "{has} in {says}");
    }
    s.shots("bring-missed", &[(860., 660.), (1440., 900.)], 320.);
    s.window.ui.set_viewport(1440., 900., 1.);
    s.run(100.);
    // Something else came over it, and it was not closed.
    let settings = |s: &mut Screen| s.window.nova.act(|d| d.run(nova_desk::Command::Settings));
    settings(&mut s);
    s.run(300.);
    assert!(s.all(".bring-missed").is_empty());
    s.key(Key::Escape, Modifiers::default());
    s.until("it again", |s| s.all(".bring-missed .room-who").len() == 2);
    s.press("#bring-close");
    s.run(600.);
    assert!(s.all(".bring-sheet").is_empty(), "it was seen");
}

/// An agent asks. Its words stand in the search, the person chooses, and it hears what came. They stay with that agent.
#[test]
fn an_agent_asks_and_the_person_chooses() {
    let mut s = Screen::new();
    let home = s.folder().to_owned();
    log(&home, "one", "Mend the checkout", 3);
    log(&home, "two", "Paint the door", 5);
    s.say(r#"tool use_tool {"tool": "bring", "arguments": {"find": "checkout"}}"#);
    s.until("the question", |s| s.says(".question-answers").contains("Choose sessions"));
    s.shots("bring-asked", &[(860., 660.), (1440., 900.)], 400.);
    s.window.ui.set_viewport(1440., 900., 1.);
    s.run(100.);
    let yes = s.all(".question-answers button")[0];
    s.press_with(yes, PointerButton::Primary);
    s.until("the one that fits", |s| s.all(".bring-row").len() == 1);
    let field = s.one("#bring-search");
    assert_eq!(s.window.ui.input_value(field), "checkout");
    s.press("#bring-close");
    s.run(300.);
    assert!(s.says(".question-answers").contains("Choose sessions"), "nothing was answered yet");
    let yes = s.all(".question-answers button")[0];
    s.press_with(yes, PointerButton::Primary);
    s.until("the one that fits", |s| s.all(".bring-row").len() == 1);
    s.press(".bring-row");
    s.press("#bring-now");
    s.until("its answer", |s| s.text().contains("The person brought a session of other programs into Nova."));
    s.until("room", |s| s.all(".bring-sheet").is_empty() && s.all(".question-answers").is_empty());
    assert!(!s.says(".session.on").contains("Mend the checkout"), "they stay with the agent");
    assert_eq!(s.all(".session").len(), 2, "and it is here");
}

/// Pressed before the engine was there, or while it began anew: the list comes all the same.
#[test]
fn the_list_comes_when_the_engine_does() {
    let mut s = Screen::before_its_engine();
    log(&s.folder().to_owned(), "one", "Mend the checkout", 3);
    s.press("#bring-empty");
    s.run(300.);
    assert!(s.says(".bring-sheet").contains("Looking for sessions"), "{}", s.text());
    s.engine_comes();
    s.until("the session", |s| s.all(".bring-row").len() == 1);
}
