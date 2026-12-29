//! A talk is kept as a skill, with real presses and a real engine.

use nova_model::ThingId;
use stencil_ui::{EditCommand, InputEvent, Key, Modifiers, PointerButton};

use crate::tests::Screen;

/// A window with a talk in the project Shop.
fn shop() -> (Screen, ThingId, std::path::PathBuf) {
    let mut s = Screen::new();
    let work = s.folder().join("shop");
    std::fs::create_dir_all(&work).unwrap();
    let (thing, folder) = (s.window.nova.here().unwrap(), Some(work.to_string_lossy().into_owned()));
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Shop", folder);
        d.choose_project(thing, project);
    });
    s.run(48.0);
    (s, thing, work)
}

fn answered(s: &Screen, thing: ThingId, ends: &str) -> bool {
    let has = |it: &stencil_ui::NodeId| s.window.ui.text_content(*it).contains(ends);
    s.all(".row-answer").iter().any(has) && !s.window.nova.desk.running().contains(&thing)
}

fn asks(s: &mut Screen, thing: ThingId, job: &str, ends: &str) {
    s.say(job);
    s.until("the end of the job", |s| answered(s, thing, ends));
}

fn menu(s: &mut Screen) -> String {
    s.press(".icon[aria-label=More]");
    s.run(200.0);
    s.says(".pop:not(.closing)")
}

fn opens(s: &mut Screen) {
    menu(s);
    s.choose("Keep how we did this");
    s.run(200.0);
}

fn ticked(s: &Screen) -> Vec<String> {
    s.all(".keep-piece.on").into_iter().map(|it| s.window.ui.text_content(it)).collect()
}

fn anew(s: &mut Screen, field: &str, words: &str) {
    s.press(field);
    s.does(InputEvent::Command(EditCommand::SelectAll));
    s.types(words);
}

#[test]
fn a_talk_is_kept_as_a_skill_of_its_project() {
    let (mut s, thing, work) = shop();
    asks(&mut s, thing, "say The hours are on the page.", "The hours are");
    asks(&mut s, thing, "say I look first.\nran count => 12\nsay Sorted by day, with a sum.", "with a sum");
    opens(&mut s);
    assert_eq!(s.all(".keep-piece").len(), 4, "{}", s.says(".keep-pieces"));
    let on = ticked(&s);
    assert!(
        on.len() == 2 && on[0].starts_with("You") && on[1] == "AgentSorted by day, with a sum.",
        "the last job alone: {on:?}"
    );
    assert!(!s.all("#keep-go[disabled]").is_empty(), "nobody would know when to use it");
    // The keyboard is where the only thing is missing.
    s.types("When I ask for the hours of the week");
    anew(&mut s, "#keep-name", "Weekly hours!");
    assert_eq!(s.says("#keep-place"), "In Shop, as weekly-hours");
    let first = s.all(".keep-piece")[0];
    s.press_with(first, PointerButton::Primary);
    s.press("#keep-go");
    s.until("it is kept", |s| s.says(".keep").contains("Kept as weekly-hours"));
    let file = std::fs::read_to_string(work.join(".agents/skills/weekly-hours/SKILL.md")).unwrap();
    assert!(file.contains("name: weekly-hours\ndescription: \"When I ask for the hours of the week\""), "{file}");
    let [a, b, c] = ["say The hours are on the page.", "say I look first.", "\n\nSorted by day, with a sum."]
        .map(|it| file.find(it));
    assert!(a.is_some() && a < b && b < c, "in the order of the talk: {file}");
    assert!(!file.contains("\n\nThe hours are on the page."), "what has no tick stays out: {file}");
    s.press(".keep .plug-no");
    s.until("its row", |s| s.says(".skill").contains("weekly-hours"));
    assert!(s.all(".keep").is_empty() || !s.all(".sheet.bye").is_empty());
}

#[test]
fn a_name_that_is_there_already_is_said_before_one_presses() {
    let (mut s, thing, work) = shop();
    let there = work.join(".agents/skills/weekly");
    std::fs::create_dir_all(&there).unwrap();
    std::fs::write(there.join("SKILL.md"), "---\nname: weekly\ndescription: The week.\n---\nOld words.\n").unwrap();
    asks(&mut s, thing, "say Done with it.", "Done with it.");
    opens(&mut s);
    s.types("Every week");
    anew(&mut s, "#keep-name", "Weekly");
    s.until("it says so", |s| s.says("#keep-place").contains("already a skill called weekly"));
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert!(std::fs::read_to_string(there.join("SKILL.md")).unwrap().contains("Old words."));
    s.types(" two");
    assert_eq!(s.says("#keep-place"), "In Shop, as weekly-two");
    s.key(Key::Enter, Modifiers::default());
    s.until("it is kept", |s| s.says(".keep").contains("Kept as weekly-two"));
}

#[test]
fn a_refused_one_keeps_what_was_written() {
    let (mut s, thing, work) = shop();
    asks(&mut s, thing, "say Done with it.", "Done with it.");
    // A file where the folder would go.
    std::fs::write(work.join(".agents"), "mine").unwrap();
    opens(&mut s);
    s.types("Every week");
    anew(&mut s, "#keep-name", "weekly");
    s.press("#keep-go");
    s.until("why not", |s| !s.says(".notes").is_empty());
    s.run(200.0);
    assert_eq!((s.says("#keep-go"), s.window.ui.input_value(s.one("#keep-when"))), ("Keep it".into(), "Every week"));
    assert!(s.all("#keep-go[disabled]").is_empty(), "one can press again");
}

#[test]
fn nothing_is_offered_before_an_agent_has_finished_something() {
    let (mut s, thing, _) = shop();
    s.say("sleep 1500\nsay Now it is done.");
    s.until("it works", |s| s.window.nova.desk.running().contains(&thing));
    let all = menu(&mut s);
    assert!(all.contains("Rename") && !all.contains("Keep how"), "{all}");
    s.key(Key::Escape, Modifiers::default());
    s.until("it is done", |s| answered(s, thing, "Now it is done."));
    assert!(menu(&mut s).contains("Keep how we did this"));
}
