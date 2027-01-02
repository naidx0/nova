use std::path::{Path, PathBuf};
use std::process::Command;

use nova_desk::View;
use nova_model::ThingId;
use stencil_ui::{InputEvent, PointerButton};

use crate::tests::Screen;

fn git(at: &Path, args: &[&str]) {
    let who = ["-c", "user.name=Kim", "-c", "user.email=kim@example.com"];
    let done = Command::new("git").args(who).args(args).current_dir(at).output().unwrap();
    assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
}

/// A session in a git project that has said something, and something in the project that is in no commit.
fn shop() -> (Screen, ThingId, PathBuf) {
    let mut s = Screen::new();
    let at = s.folder().join("shop");
    std::fs::create_dir(&at).unwrap();
    std::fs::write(at.join("till.ts"), "round(sum)\n").unwrap();
    git(&at, &["init", "-q", "-b", "main"]);
    git(&at, &["add", "."]);
    git(&at, &["commit", "-qm", "First"]);
    std::fs::write(at.join("half.md"), "a thought\n").unwrap();
    let first = s.window.nova.here().unwrap();
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", Some(at.display().to_string()));
        d.choose_project(first, project);
    });
    s.say("say The till rounds once");
    s.until("an answer", |s| s.says(".answer").contains("rounds once") && !s.window.nova.desk.paper(first).works);
    (s, first, at)
}

fn in_menu(s: &Screen, says: &str) -> Option<stencil_ui::NodeId> {
    s.all(".pop:not(.closing) .mi").into_iter().find(|it| s.window.ui.text_content(*it).trim() == says)
}

fn forked(s: &mut Screen, first: ThingId) -> ThingId {
    s.until("the other one", |s| {
        s.window.nova.here().is_some_and(|it| it != first) && !s.all(".forked-from").is_empty()
    });
    s.run(400.0);
    s.window.nova.here().unwrap()
}

/// What one sees after the press: the same talk, a line that leads to the first one, and the next key is for the empty box.
#[test]
fn a_session_is_forked_from_its_menu_and_i_write_on_at_once() {
    let (mut s, first, at) = shop();
    s.window.nova.act(|d| d.typed(first, "half a sentence"));
    s.run(200.0);
    let tab = s.one(".tab.on");
    s.press_with(tab, PointerButton::Secondary);
    s.run(400.0);
    s.press_with(in_menu(&s, "Fork").expect("in the menu"), PointerButton::Primary);
    let new = forked(&mut s, first);
    assert!(s.says(".answer").contains("rounds once"), "all of the talk stands there");
    assert!(s.says(".forked-from").starts_with("Forked from "), "{}", s.says(".forked-from"));
    let tabs: Vec<_> = s.window.nova.desk.tabs().iter().map(|it| it.main).collect();
    assert_eq!(tabs, [View::Thing(first), View::Thing(new)]);
    assert!(s.window.nova.desk.paper(new).text.is_empty());

    // Without a press the letters are in its box.
    "say Another way".chars().for_each(|c| s.does(InputEvent::Text(c.into())));
    s.run(100.0);
    assert_eq!(s.window.nova.desk.paper(new).text, "say Another way");
    assert_eq!(s.window.nova.desk.paper(first).text, "half a sentence");
    s.until("its copy", |s| s.window.nova.desk.thing(new).unwrap().copy.as_ref().is_some_and(|it| it.there()));
    s.key(stencil_ui::Key::Enter, Default::default());
    s.until("its answer", |s| s.says(".answer").contains("Another way") && !s.window.nova.desk.paper(new).works);
    assert!(s.folder().join(format!("copies/{new}/half.md")).exists(), "{at:?}");

    s.press(".forked-from");
    s.run(400.0);
    assert_eq!(s.window.nova.here(), Some(first));
    assert!(!s.says(".answer").contains("Another way"));
    // And when that one is gone it says so.
    s.window.nova.act(|d| d.go(View::Thing(new)));
    s.run(300.0);
    s.window.nova.act(|d| d.delete(first));
    s.until("it is gone", |s| s.window.nova.desk.thing(first).is_none());
    s.press(".forked-from");
    assert_eq!(s.window.nova.note(), Some("That session was deleted."));
    assert_eq!(s.window.nova.here(), Some(new));
}

/// By the word in the box, and then the same folder for it, under the word that says where it works.
#[test]
fn a_fork_by_its_word_works_in_the_same_folder_when_i_choose_that() {
    let (mut s, first, at) = shop();
    s.say("/fork");
    let new = forked(&mut s, first);
    assert!(s.window.nova.desk.paper(first).text.is_empty(), "the word was done and not sent");
    let folder = format!("#says-folder-{new}");
    assert_eq!(s.says(&folder), "Shop, separate copy");
    s.press(&folder);
    s.run(400.0);
    assert!(in_menu(&s, "Another project").is_none(), "its copy is one of this project");
    for says in ["Separate copy", "Same folder"] {
        assert!(in_menu(&s, says).is_some(), "{says}");
    }
    s.press_with(in_menu(&s, "Same folder").unwrap(), PointerButton::Primary);
    s.until("the same folder", |s| s.says(".forked-from").contains("in the same folder"));
    s.until("under the box", |s| s.says(&folder) == "Shop, same folder");
    s.say("edit till.ts round(sum) => sum(round)");
    s.until("it is done", |s| {
        s.window.nova.desk.thing(new).is_some_and(|it| it.forked.as_ref().is_some_and(|it| !it.fresh))
            && !s.window.nova.desk.paper(new).works
    });
    s.until("in the project", |_| std::fs::read_to_string(at.join("till.ts")).unwrap() == "sum(round)\n");
    s.run(300.0);
    assert_eq!(s.says(&folder), "Shop", "now it is as with every session");
}

/// What it changed waits in its copy. Over its box stands how much that is, and one press further the way into the project.
#[test]
fn over_the_box_of_a_fork_stands_what_waits_in_its_copy() {
    let (mut s, first, at) = shop();
    s.say("/fork");
    let new = forked(&mut s, first);
    s.say("edit till.ts round(sum) => sum(round)");
    s.until("what it changed", |s| !s.all(".crew-switch").is_empty());
    assert_eq!(s.says(".crew-switch"), "1 file changed");
    s.press(".crew-switch");
    s.run(400.0);
    s.press(".helper-acts .act:first-child");
    s.until("in the project", |_| std::fs::read_to_string(at.join("till.ts")).unwrap() == "sum(round)\n");
    s.until("it says so", |s| s.says(".crew-switch") == "1 file applied");
    assert_eq!(s.window.nova.here(), Some(new));
}

/// Behind the three dots over the talk, and of one that was settled as well. That one stays settled.
#[test]
fn a_settled_session_is_forked_from_its_own_menu() {
    let (mut s, first, _) = shop();
    s.window.nova.act(|d| d.settle(first, true));
    s.until("it is settled", |s| s.window.nova.desk.thing(first).is_some_and(|it| it.settled));
    s.window.nova.act(|d| d.go(View::Thing(first)));
    s.run(400.0);
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.press(&format!("#more-{pane}"));
    s.run(400.0);
    s.press_with(in_menu(&s, "Fork").expect("in its own menu"), PointerButton::Primary);
    let new = forked(&mut s, first);
    let settled = |id| s.window.nova.desk.thing(id).unwrap().settled;
    assert!(settled(first) && !settled(new));
}

/// What is in its copy lies nowhere else, so the question before it goes says how much that is and has the way out of it.
#[test]
fn who_deletes_a_session_hears_what_was_not_applied() {
    let (mut s, first, at) = shop();
    s.say("/fork");
    let new = forked(&mut s, first);
    let asks = |s: &mut Screen| {
        s.press_with(s.one(".tab.on"), PointerButton::Secondary);
        s.run(400.0);
        s.press_with(in_menu(s, "Delete").expect("in its menu"), PointerButton::Primary);
        s.run(400.0);
        assert!(s.window.ui.focused() == Some(s.one("#delete-no")));
        s.says(".deletes p")
    };
    let says = asks(&mut s);
    assert!(says.ends_with("and all its messages. Your files are kept."), "{says}");
    assert!(s.all("#delete-applies").is_empty());
    s.press("#delete-no");
    s.run(400.0);
    s.say("edit till.ts round(sum) => sum(round)");
    s.until("what it changed", |s| !s.all(".crew-switch").is_empty());
    let says = asks(&mut s);
    let desk = &s.window.nova.desk;
    let shop = desk.project(desk.project_of(new).unwrap()).unwrap().name.to_owned();
    assert!(says.ends_with(&format!(". 1 changed file was not applied to {shop}. It will be deleted too.")), "{says}");
    s.press("#delete-applies");
    s.until("in the project", |_| std::fs::read_to_string(at.join("till.ts")).unwrap() == "sum(round)\n");
    assert!(s.all(".deletes:not(.bye .deletes)").is_empty() && s.window.nova.desk.thing(new).is_some());
    s.until("it is counted", |s| s.says(".crew-switch") == "1 file applied");
    let says = asks(&mut s);
    assert!(says.ends_with("Your files are kept."), "{says}");
}
