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
    s.choose("Import sessions");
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
    assert!(s.says(".bring-sheet").contains("Your originals aren't changed."));
    s.press("#bring-search");
    s.types("claude CHECKOUT");
    s.until("one fits", |s| s.all(".bring-row").len() == 1);
    s.press(".bring-row");
    assert_eq!(s.says("#bring-now"), "Import 1 session");
    s.press("#bring-now");
    s.until("its talk", |s| s.all(".bring-sheet").is_empty() && s.text().contains("Done: Mend the checkout"));
    assert!(s.says(".session.on").contains("Mend the checkout"));
    opens(&mut s);
    s.until("both again", |s| s.all(".bring-row").len() == 2);
    let rows: Vec<_> = s.says(".bring-row").lines().map(str::to_owned).collect();
    assert!(rows.iter().any(|it| it.contains("Mend the checkout") && it.contains("Already imported")), "{rows:?}");
    assert!(rows.iter().any(|it| it.contains("Paint the door") && !it.contains("Already imported")), "{rows:?}");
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
    s.until("none", |s| s.says(".bring-sheet").contains("No sessions from other apps on this computer."));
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
    assert_eq!(s.says("#bring-now"), "Import 3 sessions");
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
    assert_eq!(s.says("#bring-now"), "Import 3 sessions", "that was for the words in the search");
    s.types("codex");
    let field = s.one("#bring-search");
    assert_eq!(s.window.ui.input_value(field), "codex");
    s.until("the one of Codex", |s| s.says(".bring-list").contains("Folder not found"));
    s.press("#bring-all");
    assert_eq!(s.says("#bring-now"), "Import 4 sessions");
    assert!(s.all("#bring-all").is_empty(), "all that fit are chosen");
    assert_eq!(s.says("#bring-ticked"), "4 selected");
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
    assert_eq!(s.says("#bring-now"), "Import 60 sessions");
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
        "Imported 58 of 60.",
        "Task 3",
        "This no longer exists.",
        "Task 58",
        "This changed since the list was made. Refresh it.",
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

/// Before one imports it says what one has afterwards, and which ones can only be read.
#[test]
fn the_sheet_says_that_they_go_on_with_their_agent_and_their_whole_talk() {
    let mut s = Screen::new();
    let home = s.folder().to_owned();
    log(&home, "one", "Mend the checkout", 3);
    codex(&home, "far", "Move the shop", home.join("Old shop").to_str().unwrap());
    s.until("the first look", |s| !s.all("#bring-empty").is_empty());
    assert_eq!(s.says("#bring-empty"), "Import sessions");
    s.press("#bring-empty");
    s.until("both", |s| s.all(".bring-row").len() == 2);
    assert_eq!((s.says(".bring-head"), s.says("#bring-now")), ("Import sessions".into(), "Import sessions".into()));
    let goes = "continues with the same agent and full history when you send a message.";
    assert!(s.says(".bring-sheet").contains(&format!("Each {goes}")), "{}", s.says(".bring-sheet"));
    s.press_with(s.all(".bring-row")[0], PointerButton::Primary);
    assert!(s.says(".bring-sheet").contains(&format!("It {goes}")), "{}", s.says(".bring-sheet"));
    // The folder of the other one is gone.
    s.press("#bring-all");
    let says = s.says(".bring-sheet");
    assert!(says.contains(&format!("Each {goes} 1 of them are read-only.")), "{says}");
}

/// The word is Import, in the settings, in "Set up this computer" and in the search, also for who types what they mean.
#[test]
fn import_stands_where_one_looks_for_old_sessions() {
    let mut s = Screen::new();
    log(&s.folder().to_owned(), "one", "Mend the checkout", 3);
    s.say("say In Nova");
    let opened = |s: &mut Screen, by: &str| {
        s.until(by, |s| s.all(".bring-row").len() == 1);
        s.press("#bring-close");
        s.run(400.);
    };
    s.sheet("sessions");
    assert_eq!(s.says("#import-sessions"), "Import");
    s.window.ui.scroll_into_view(s.one("#import-sessions"), stencil_ui::ScrollBlock::Center);
    s.run(300.);
    s.press("#import-sessions");
    opened(&mut s, "from the settings");
    assert_eq!(s.all(".settings-page").len(), 1, "it opens at its button, and that is there when it closed");
    for words in ["import", "old sessions", "continue"] {
        let found = s.window.nova.desk.can_do(words);
        assert!(found.iter().take(3).any(|it| it.name == "Import sessions"), "{words}: {found:?}");
    }
    s.window.nova.act(|d| d.run(nova_desk::Command::Find));
    s.run(300.);
    s.types("import sess");
    s.run(400.);
    s.key(Key::Enter, Modifiers::default());
    opened(&mut s, "from the search");
}

/// At the foot of the list stands one line, as long as other programs left sessions here and none of them came. Its cross
/// closes it for good.
#[test]
fn the_list_offers_them_until_one_came_or_it_was_closed() {
    let offers = |s: &Screen| !s.all("#bring-old").is_empty();
    let begins = |s: Screen| {
        log(&s.folder().to_owned(), "one", "Mend the checkout", 3);
        let mut s = s.again();
        s.say("say In Nova");
        s.until("the line", offers);
        s
    };
    let mut none = Screen::new();
    none.say("say In Nova");
    none.run(600.);
    assert!(!offers(&none), "there are none");
    let mut s = begins(none);
    assert_eq!(s.says("#bring-old"), "Import sessions");
    s.press("#bring-never");
    s.run(300.);
    assert!(!offers(&s));
    let mut s = s.again();
    s.say("say Again");
    s.run(600.);
    assert!(!offers(&s), "closed is closed");

    let mut s = begins(Screen::new());
    s.press("#bring-old");
    s.until("the session", |s| s.all(".bring-row").len() == 1);
    // It is there a picture before it has a place.
    s.run(300.);
    s.press(".bring-row");
    s.press("#bring-now");
    s.until("its talk", |s| s.all(".bring-sheet").is_empty() && s.text().contains("Done: Mend the checkout"));
    assert!(!offers(&s), "one came");
}

/// Everywhere where somebody looks for the way to their old sessions, and the sheet itself.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_ways_to_old_sessions() {
    // With the agents that people have.
    let mut s = Screen::with(|data| {
        crate::pages::second_hour_tests::desk(data);
        let plays = r#"{"What sold best in autumn?": "say Green tea, with 214 cups a day."}"#;
        std::fs::write(data.join("plays.json"), plays).unwrap();
    });
    let home = s.folder().to_owned();
    for (n, said) in
        ["Mend the checkout", "Paint the door of the shop", "Write the letter to all customers"].iter().enumerate()
    {
        log(&home, &format!("s{n}"), said, n as i64 * 20 + 3);
    }
    codex(&home, "far", "Move the shop", home.join("Old shop").to_str().unwrap());
    let mut s = s.again();
    s.until("the first look", |s| !s.all("#bring-empty").is_empty());
    let both = |s: &mut Screen, name: &str| {
        for look in ["night", "black", "dusk"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.shots(&format!("155-{name}-{look}"), &[(1440., 900.), (860., 660.)], 400.);
        }
        s.window.ui.set_viewport(1440., 900., 2.);
        s.run(300.);
    };
    both(&mut s, "first");
    s.say("What sold best in autumn?");
    s.until("the list", |s| !s.all("#list-more").is_empty());
    s.run(600.);
    both(&mut s, "list");
    s.press("#list-more");
    s.run(400.);
    s.still("155-menu");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.);
    s.sheet("sessions");
    both(&mut s, "settings");
    s.window.nova.shut();
    s.run(300.);
    s.window.nova.act(|d| d.run(nova_desk::Command::Find));
    s.run(300.);
    s.types("import");
    s.run(500.);
    s.still("155-find");
    s.key(Key::Escape, Modifiers::default());
    s.key(Key::Escape, Modifiers::default());
    s.run(300.);
    super::open(&mut s.window.nova);
    s.until("the sessions", |s| s.all(".bring-row").len() == 4);
    s.press_with(s.all(".bring-row")[0], PointerButton::Primary);
    s.run(300.);
    both(&mut s, "sheet");
}
