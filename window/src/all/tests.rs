//! In every place that has words the two keys take all of them, and nothing of the places beside it.

use stencil_ui::{Key, Modifiers, PointerButton};

use crate::tests::Screen;

const ANSWER: &str = "say The **till** is right. Open `tea.rs`:\\n\\n- One cup\\n- Two cups\\n\\nIt costs 41.";
const READS: &str = "The till is right. Open tea.rs:\n\n- One cup\n- Two cups\n\nIt costs 41.";

fn talk(words: &str) -> Screen {
    let mut s = Screen::new();
    s.say(&words.replace("\\n", "\n").replace('\n', "\\n"));
    s.until("its answer", |s| !s.all(".told").is_empty() && s.window.nova.desk.running().is_empty());
    s.run(400.0);
    s
}

#[test]
fn a_talk_is_taken_whole_and_reads_as_it_looked() {
    let mut s = talk(ANSWER);
    let all = s.copies_all();
    assert!(all.starts_with("say The **till**") && all.contains(&format!("\n\n{READS}")), "{all}");
    assert!(!all.contains("tokens") && !all.contains("Ask"), "what stands around the words is not of them: {all}");
    assert_eq!(s.all(".all-taken").len(), 1, "and one sees what was taken");
    // It goes as soon as one presses somewhere, and as soon as one writes on.
    let (x, y) = s.middle(s.one(".row-answer .answer"));
    s.press_at(x, y, PointerButton::Primary);
    assert!(s.all(".all-taken").is_empty());
}

/// The middle of a talk that is longer than the window is not drawn.
#[test]
fn a_long_talk_has_its_middle_too() {
    let mut s = Screen::new();
    for i in 0..30 {
        s.say(&format!("say Cup {i} is sold."));
        s.until("its answer", |s| {
            s.window.nova.desk.running().is_empty() && s.each(".answer").contains(&format!("Cup {i} is sold."))
        });
    }
    s.run(400.0);
    assert!(s.all(".row-answer").len() < 30, "all are drawn: {}", s.all(".row-answer").len());
    let all = s.copies_all();
    let cups: Vec<_> = (0..30).filter(|i| !all.contains(&format!("\n\nCup {i} is sold."))).collect();
    assert!(cups.is_empty(), "{cups:?} are not in it");
}

#[test]
fn the_answer_one_pressed_comes_first_and_then_its_talk() {
    let mut s = talk(ANSWER);
    let (x, y) = s.middle(s.all(".row-answer li")[0]);
    s.press_at(x, y, PointerButton::Primary);
    assert_eq!(s.copies_all(), READS);
    let all = s.copies_all();
    assert!(all.starts_with("say The") && all.ends_with(READS), "{all}");
}

#[test]
fn what_one_types_is_taken_before_what_lies_around_it() {
    let mut s = talk("say Tea.");
    s.types("half a cup");
    s.takes_all();
    assert!(s.all(".all-taken").is_empty(), "the field has it");
    s.types("a cup");
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).text, "a cup", "and one writes over it");
    s.takes_all();
    assert!(s.copies_all().contains("Tea."), "once more, and it is the talk");
}

#[test]
fn a_sheet_that_lies_over_the_window_gives_its_own_words() {
    let mut s = talk("say Tea.");
    s.key(Key::Char(','), Modifiers { primary: true, ..Modifiers::default() });
    s.run(300.0);
    let all = s.copies_all();
    assert!(all.contains("Connections") && !all.contains("Tea."), "{all}");
    assert!(all.lines().count() > 5, "each line stands on its own: {all}");
}

#[test]
fn the_inbox_and_usage_give_what_one_reads_there() {
    let mut s = Screen::new();
    s.asks_first();
    s.say("ask rm -r build");
    s.until("it asks", |s| !s.all(".question").is_empty());
    s.press("#control");
    s.run(400.0);
    let all = s.copies_all();
    assert!(all.contains("rm -r build"), "{all}");
    assert!(!all.contains("Settled"), "the list beside it is not in it: {all}");
    s.press("#usage");
    s.run(400.0);
    let all = s.copies_all();
    assert!(all.contains("Limits") && all.contains("Nothing known yet"), "{all}");
    assert!(!all.contains("rm -r build"), "{all}");
}
