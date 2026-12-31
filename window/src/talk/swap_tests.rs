//! Another model is chosen while one works.

use nova_model::Pick;
use serde_json::json;
use stencil_ui::{Key, Modifiers, PointerButton};

use super::tests::thing;
use crate::tests::Screen;

const LONG: &str = "full 45\nsay The till charges twice when somebody presses Pay again. I look for the place where it is sent.\nread src/checkout/pay.ts\nread src/checkout/pay.test.ts\nrun npm test -- src/checkout\nhold\nran npm test -- src/checkout => 12 passed\nwait";

fn two() -> Screen {
    let model = |name: &str| json!({"name": name, "efforts": ["low", "medium", "high"], "usual": "high"});
    let one = |name: &str, label: &str, models: &[&str]| json!({"name": name, "label": label, "version": "1", "signed_in": true, "models": models.iter().map(|it| model(it)).collect::<Vec<_>>()});
    let all =
        json!([one("claude", "Claude Code", &["Opus 5.6", "Sonnet 5.6"]), one("codex", "Codex", &["GPT-6.2 Sol"])]);
    let mut s = Screen::with(|data| std::fs::write(data.join("agents.json"), all.to_string()).unwrap());
    s.until("a model", |s| !s.all(".model").is_empty());
    s
}

/// The command that runs comes to its end.
fn through(s: &Screen) {
    std::fs::write(s.folder().join("go"), "").unwrap();
}

/// In the list, as a person does it.
fn choose(s: &mut Screen, name: &str) {
    s.press(".model");
    s.until("the models", |s| s.each(".model-one").iter().any(|it| it == name));
    let row = *s.all(".model-one").iter().find(|it| s.window.ui.text_content(**it) == name).unwrap();
    s.window.ui.scroll_into_view(row, stencil_ui::ScrollBlock::Nearest);
    s.run(48.0);
    s.press_with(row, PointerButton::Primary);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
}

fn at_work(s: &mut Screen, words: &str) {
    choose(s, "Opus 5.6");
    s.say(words);
    s.until("it works", |s| s.text().contains("The till charges twice") && s.window.nova.desk.paper(thing(s)).works);
    s.until("its command", |s| s.says(".told-now").contains("Running the tests"));
}

fn chosen(s: &Screen) -> Pick {
    s.window.nova.desk.pick_of(thing(s)).unwrap()
}

fn answers(s: &Screen) -> bool {
    !s.window.nova.desk.paper(thing(s)).works
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_change() {
    let both = |s: &mut Screen, name: &str| {
        [900.0, 1500.0, 420.0].map(|wide| s.still_at(&format!("{name}-{wide}"), wide, 900.0))
    };
    let mut s = two();
    at_work(&mut s, LONG);
    both(&mut s, "0-works");
    choose(&mut s, "GPT-6.2 Sol");
    both(&mut s, "1-picked");
    s.say("And look at the receipts too.");
    s.run(400.0);
    both(&mut s, "2-sent");
    let stop = if s.all(".switch-now").is_empty() { ".send" } else { ".switch-now" };
    s.press(stop);
    s.run(100.0);
    both(&mut s, "3-pressed");
    through(&s);
    s.until("it is done", |s| answers(s) && s.each(".row-mine").len() == 2);
    s.run(600.0);
    both(&mut s, "4-after");
}

/// The new one is slow to begin: its line is quiet, and the light of the work runs over it.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_light_on_the_quiet_line() {
    let mut s = two();
    at_work(&mut s, LONG);
    let it = thing(&s);
    s.window.nova.act(|d| d.pick(it, Pick { agent: "codex".into(), model: Some("slow".into()), effort: None }));
    s.run(100.0);
    let lit = |s: &Screen| crate::clock::runs(&s.window.ui) == Some(0.0) && !s.all(".edge-light").is_empty();
    s.until("the light before", |s| lit(s));
    s.run(300.0);
    s.shot("7-light-before");
    s.press(".switch-now");
    through(&s);
    s.until("the quiet line", |s| !s.all(".edge-quiet").is_empty());
    s.shot("7-light-switch");
    s.until("no light", |s| !lit(s));
    s.until("the light again", |s| lit(s));
    for n in ["quiet", "quiet-2", "quiet-3"] {
        s.run(200.0);
        assert_eq!((s.all(".edge-quiet").len(), s.says(".talk-says")), (1, "Starting".into()));
        s.shot(&format!("7-light-{n}"));
    }
}

#[test]
fn while_one_works_the_box_shows_who_comes_next_and_a_press_takes_it_back() {
    let mut s = two();
    choose(&mut s, "Opus 5.6");
    choose(&mut s, "GPT-6.2 Sol");
    assert!(s.all(".swap > *").is_empty(), "nobody works, so there is nobody to be next");
    at_work(&mut s, LONG);
    assert!(s.all(".swap > *").is_empty(), "and one that goes on alone has no arrow");
    choose(&mut s, "GPT-6.2 Sol");
    assert_eq!((s.says(".swap-now"), s.says(".model-name")), ("Opus 5.6".into(), "GPT-6.2 Sol".into()));
    assert_eq!(
        (s.all(".swap-sign").len(), s.all(".swap-to").len(), s.says(".switch-now")),
        (2, 1, "Switch now".into())
    );
    assert!(s.says(".told-now").contains("Running the tests"), "the line is that of the one at work");
    s.press(".swap-now");
    s.until("as before", |s| s.all(".swap > *").is_empty());
    assert_eq!(s.says(".model-name"), "Opus 5.6");
    assert!(!answers(&s), "and nobody noticed");
}

#[test]
fn a_message_says_who_will_answer_and_switch_now_goes_on_without_a_word() {
    let mut s = two();
    at_work(&mut s, LONG);
    let was = s.window.ui.attr(s.one(".edge"), "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap();
    assert!(was.starts_with("Context 45%"), "{was}");
    choose(&mut s, "GPT-6.2 Sol");
    s.say("say And the receipts");
    s.until("who answers it", |s| s.text().contains("GPT-6.2 Sol answers next"));
    s.press(".switch-now");
    s.until("no second press", |s| s.all(".switch-now").is_empty());
    s.until("what it waits for", |s| s.says(".switch-waits") == "After this step");
    s.run(300.0);
    let row = s.window.nova.desk.thing(thing(&s)).unwrap();
    assert!(s.each(".speaks").is_empty() && row.line.contains("npm test"), "the command is not cut off: {}", row.line);
    assert_eq!(s.each(".told-now .told-what").last().unwrap(), "Running the tests", "and the talk says so");
    through(&s);
    s.until("it said who it is", |s| s.each(".speaks") == ["GPT-6.2 Sol"]);
    s.until("the message after that", |s| s.text().contains("And the receipts") && answers(s));
    s.run(300.0);
    let text = s.text();
    for never in ["Stopped", "You stopped it", "answers next"] {
        assert!(!text.contains(never), "{never}: {text}");
    }
    assert_eq!(
        (s.all(".row-mine").len(), text.matches("Go on with this task").count()),
        (2, 1),
        "only this agent repeats what it was told: {text}"
    );
    // What it did is one line, and a press opens it.
    super::tests::opens_work(&mut s);
    let text = s.text();
    assert!(text.contains("The till charges twice") && !text.contains("Not finished"), "what was made stays: {text}");
    assert_eq!(s.each(".speaks"), ["GPT-6.2 Sol"], "and it is said once");
    assert!(s.all(".swap > *").is_empty());
}

#[test]
fn only_harder_thought_names_the_model_once() {
    let mut s = two();
    at_work(&mut s, LONG);
    let more = Pick { effort: Some("low".into()), ..chosen(&s) };
    let it = thing(&s);
    s.window.nova.act(|d| d.pick(it, more));
    s.run(100.0);
    assert_eq!(
        (s.says(".swap-now"), s.says(".model-name"), s.says(".model .effort")),
        ("High".into(), "Opus 5.6".into(), "Low".into())
    );
    assert!(s.all(".swap-sign").is_empty());
}

/// Its number is not known yet: the line stays where it was and is quiet.
#[test]
fn the_line_of_the_context_goes_on_from_where_it_was() {
    let mut s = two();
    at_work(&mut s, LONG);
    let part = |s: &mut Screen| {
        let [_, _, used, _] = s.rect(s.one(".edge-used"));
        let [_, _, all, _] = s.rect(s.one(".edge"));
        used / all
    };
    s.run(400.0);
    let before = part(&mut s);
    assert!((before - 0.45).abs() < 0.01, "{before}");
    let it = thing(&s);
    choose(&mut s, "GPT-6.2 Sol");
    // The next one does not say how full it is before it ends.
    s.say("wait");
    s.press(".switch-now");
    through(&s);
    s.until("the new one is at it", |s| {
        s.window.nova.desk.thing(it).and_then(|it| it.at_it.as_ref()).is_some_and(|it| it.agent == "codex")
    });
    s.run(400.0);
    assert_eq!((part(&mut s), s.all(".edge-quiet").len()), (before, 1));
    s.until("its own number", |s| s.all(".edge-quiet").is_empty());
}

/// The one that is chosen is not signed in: the old one stays, and its message can go with one press.
#[test]
fn one_that_cannot_begin_leaves_the_one_before_in_its_place() {
    let mut s = two();
    at_work(&mut s, LONG);
    let it = thing(&s);
    let broken = Pick { agent: "codex".into(), model: Some("broken".into()), effort: None };
    s.window.nova.act(|d| d.pick(it, broken));
    s.run(100.0);
    s.press(".switch-now");
    through(&s);
    s.until("why", |s| s.text().contains("not signed in"));
    s.until("the old one", |s| chosen(s).agent == "claude");
    assert_eq!(s.says(".model-name"), "Opus 5.6");
    assert!(s.each(".speaks").is_empty());
}

/// In no picture stand the limit and work together.
#[test]
fn at_its_limit_one_press_gives_the_task_to_another_one() {
    let mut s = two();
    choose(&mut s, "Opus 5.6");
    s.say("full 45\nsay The till charges twice\nlimit 30");
    let limit = |s: &Screen| s.text().contains("limit is reached");
    s.until("the limit", |s| limit(s) && s.all(".swap > *").is_empty());
    choose(&mut s, "GPT-6.2 Sol");
    assert_eq!((s.says(".swap-now"), s.says(".switch-now")), ("Opus 5.6".into(), "Switch now".into()));
    s.still_at("5-limit-900", 900.0, 900.0);
    s.press(".switch-now");
    s.until("it goes on", |s| {
        let it = thing(s);
        let works = matches!(s.window.nova.desk.entry(it).unwrap().sign, nova_desk::Sign::Works(_));
        assert!(!((works || !answers(s)) && limit(s)), "{}", s.text());
        s.each(".speaks") == ["GPT-6.2 Sol"]
    });
    s.still_at("6-goes-on-900", 900.0, 900.0);
    s.until("the end", answers);
    assert!(!limit(&s), "{}", s.text());
}

#[test]
fn a_change_with_no_words_after_it_is_no_line() {
    let mut s = two();
    s.say("say One");
    s.until("one", |s| s.says(".answer").contains("One") && answers(s));
    for name in ["GPT-6.2 Sol", "Sonnet 5.6", "GPT-6.2 Sol"] {
        choose(&mut s, name);
    }
    assert!(s.each(".speaks").is_empty(), "nobody said anything");
    s.say("say Two");
    s.until("two", |s| s.each(".answer").iter().any(|it| it.contains("Two")) && answers(s));
    assert_eq!(s.each(".speaks"), ["GPT-6.2 Sol"]);
}
