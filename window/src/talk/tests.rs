//! The talk with real presses and a real engine.

use nova_desk::Round;
use nova_model::tools::{Did, What};
use nova_model::{
    Ask, AskId, AskKind, AskState, Body, Call, CallState, Down, Ended, Item, ItemId, Mark, Said, Sent, Tool, Who, Why,
    Work,
};
use stencil_ui::anim::{AnimInfo, AnimKind};
use stencil_ui::{EditCommand, InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton, ScrollPhase, Tag};

use crate::start::Icon;
use crate::tests::Screen;

pub(super) fn talk(words: &str) -> Screen {
    let mut s = Screen::new();
    s.say(words);
    s
}

/// The same where agents ask first.
fn asked(words: &str) -> Screen {
    let mut s = Screen::new();
    s.asks_first();
    s.say(words);
    s
}

pub fn thing(s: &Screen) -> nova_model::ThingId {
    s.window.nova.here().unwrap()
}

/// One comes back to this talk: what was done in it is one line.
fn comes_back(s: &mut Screen) {
    let it = thing(s);
    s.window.nova.act(|d| d.stand(it, u64::MAX));
    s.run(50.0);
}

/// Its engine says that there is only this in the talk.
pub fn hears(s: &mut Screen, bodies: impl IntoIterator<Item = Body>) {
    hears_every(s, 1, bodies);
}

/// So many milliseconds lie between one and the next.
fn hears_every(s: &mut Screen, ms: i64, bodies: impl IntoIterator<Item = Body>) {
    let thing = thing(s);
    hears_of(s, thing, ms, bodies);
}

pub fn hears_in(s: &mut Screen, thing: nova_model::ThingId, bodies: impl IntoIterator<Item = Body>) {
    hears_of(s, thing, 1, bodies);
}

fn hears_of(s: &mut Screen, thing: nova_model::ThingId, ms: i64, bodies: impl IntoIterator<Item = Body>) {
    let items = bodies.into_iter().zip(1..).map(|(body, n)| {
        let id = if let Body::Ask(ask) = &body { ItemId(ask.id.0) } else { ItemId::new() };
        Item { id, thing, n, rev: 50, at: n as i64 * ms, run: None, stands: None, body }
    });
    let down = Down::Items { thing, rev: 50, items: items.collect(), older: Some(false), anew: true };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    s.run(400.0);
}

fn top(s: &mut Screen, node: NodeId) -> f32 {
    s.window.ui.rect(node).raw().y
}

fn arrives(s: &Screen) -> Vec<String> {
    s.each(".row-mine .arrives")
}

/// What nobody has read stands at the box since one can change it there, and no longer in the talk with "Take back" under it.
/// Each with what stands at its end.
fn waits(s: &Screen) -> Vec<String> {
    s.all(".waits-line")
        .into_iter()
        .map(|line| {
            let within = |what| s.window.ui.query_all_in(line, what).unwrap_or_default();
            let of = |what| within(what).into_iter().map(|it| s.window.ui.text_content(it)).collect::<String>();
            [of(".waits-says"), of(".waits-note")].join(" / ")
        })
        .collect()
}

/// The whole way of words to one that works: written, sent, there, wanted back, and read.
#[test]
fn words_into_the_work_stand_there_at_once_and_where_they_were_read() {
    let mut s = talk("between\nsay The tea first.\nhold\nsay The tea is done.");
    s.until("it works", |s| s.says(".answer").contains("The tea first."));
    let pictures = |s: &mut Screen, name: &str| {
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.still_at(&format!("steer-{name}-{wide}"), wide, high);
        }
    };
    s.types("And buy the bread");
    assert!(s.all(".reads-late").is_empty());
    pictures(&mut s, "1-typed");
    s.key(Key::Enter, Modifiers::default());
    s.until("it is there", |s| waits(s) == ["And buy the bread / Sent"]);
    assert_eq!(s.says(".talk-scroll").matches("And buy the bread").count(), 1, "it is in one place");
    pictures(&mut s, "2-there");
    s.press(".waits-says");
    s.until("one writes in it", |s| {
        !s.all(".waits-field").is_empty() && s.typed(".waits-field") == "And buy the bread"
    });
    s.until("and nobody hears it", |s| s.log().contains("took it back"));
    pictures(&mut s, "3-changed");
    s.types(" and the milk");
    assert_eq!(s.typed(".box .field"), "", "the box is another place");
    s.key(Key::Enter, Modifiers::default());
    s.until("it is there again", |s| waits(s) == ["And buy the bread and the milk / Sent"]);
    // The window says so before the program has it, and one that is done by then reads it as its next turn.
    s.until("its program has it", |s| s.log().contains("has And buy the bread and the milk"));
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it was read", |s| s.says(".talk").contains("And: And buy the bread and the milk"));
    s.until("it says what it did", |s| arrives(s) == ["Added to this turn"] && waits(s).is_empty());
    pictures(&mut s, "4-read");
    s.until("it is done", |s| s.window.nova.desk.running().is_empty());
    let all = s.says(".talk");
    let at = |what: &str| all.find(what).unwrap_or_else(|| panic!("{what}: {all}"));
    assert!(at("The tea first.") < at("bread and the milk") && at("bread and the milk") < at("And: And buy"), "{all}");
    assert_eq!(
        s.log().lines().filter(|it| it.starts_with("steer ")).collect::<Vec<_>>(),
        ["steer And buy the bread and the milk"]
    );
}

/// Most programs cannot give back what they have. Each of several is taken back by itself, and the line says no more than what
/// is so. With an empty box the up arrow goes to the last one, and what is emptied there is removed.
#[test]
fn an_agent_that_has_the_words_is_told_to_leave_them_out() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("leaves-out"), "").unwrap());
    s.say("between\nsay The tea first.\nhold\nsay The tea is done.");
    s.until("it works", |s| s.says(".answer").contains("The tea first."));
    let pictures = |s: &mut Screen, name: &str| {
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.still_at(&format!("steer-{name}-{wide}"), wide, high);
        }
    };
    for (at, text) in ["And buy the bread", "And the milk", "And the eggs"].into_iter().enumerate() {
        s.say(text);
        s.until("it is there", |s| waits(s).iter().filter(|it| it.ends_with(" / Sent")).count() == at + 1);
    }
    pictures(&mut s, "7-three-unread");
    let line = s.all(".waits-says")[0];
    s.over(line);
    let first = s.all(".waits-away")[0];
    s.press_with(first, PointerButton::Primary);
    s.until("the first is wanted back", |s| s.log().matches("told to leave it out").count() == 1);
    s.key(Key::Up, Modifiers::default());
    s.until("and the last one", |s| s.log().matches("told to leave it out").count() == 2);
    s.key(Key::Char('a'), Modifiers { primary: true, ..Modifiers::default() });
    s.key(Key::Backspace, Modifiers::default());
    s.key(Key::Enter, Modifiers::default());
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("only the second counts", |s| {
        arrives(s) == ["Pretend was told to ignore it", "Added to this turn", "Pretend was told to ignore it"]
    });
    // What was left out waits as a message of its own until its engine has heard that it was emptied.
    s.until("nothing waits", |s| waits(s).is_empty());
    assert_eq!(s.typed(".box .field"), "", "removed is not in the box");
    pictures(&mut s, "8-left-out");
    let said = s.says(".talk");
    assert!(said.contains("And: And the milk") && !said.contains("And: And buy"), "{said}");
}

/// Somebody reads further up while words are read in the middle of an answer that is being written: nothing moves there.
#[test]
fn whoever_reads_further_up_sees_nothing_move_when_words_are_read() {
    let lines: Vec<_> = (0..80).map(|n| format!("Line {n} of what it found.")).collect();
    let mut s = talk(&format!("between\nsay {}\nhold\ntype 60\nsay Done.", lines.join("\\n\\n")));
    s.until("it works", |s| s.says(".answer").contains("Line 79"));
    s.say("And the milk");
    s.until("it is there", |s| waits(s) == ["And the milk / Sent"]);
    s.run(600.0);
    s.wheel(".talk-scroll", -900.0);
    s.run(900.0);
    let first = s.all(".answer")[0];
    let was = top(&mut s, first);
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it was read", |s| s.says(".talk").contains("And: And the milk"));
    // What it wrote is further down than anything that is drawn there.
    s.until("it wrote on", |s| s.window.nova.desk.running().is_empty());
    s.run(600.0);
    let now = top(&mut s, first);
    assert!((was - now).abs() < 1.0, "from {was} to {now}");
}

/// One that hears nothing while it works says so before one presses, and Send now stops it for that.
#[test]
fn before_the_press_the_box_says_that_it_reads_only_when_it_is_done() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    s.say("say The tea first.\nwait");
    s.until("it works", |s| s.says(".answer").contains("The tea first."));
    s.types("say The milk");
    s.until("the box says it", |s| s.each(".reads-late") == ["Sends when the agent is done"]);
    for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
        s.still_at(&format!("steer-5-late-typed-{wide}"), wide, high);
    }
    s.key(Key::Enter, Modifiers::default());
    s.until("it waits", |s| waits(s) == ["say The milk / "] && !s.all(".waits-now").is_empty());
    for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
        s.still_at(&format!("steer-6-late-waits-{wide}"), wide, high);
    }
    // For the pictures it was made narrow, and there the menu has this.
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    let line = s.one(".waits-says");
    s.over(line);
    let now = s.one(".waits-now");
    s.press_with(now, PointerButton::Primary);
    s.until("it was stopped for it", |s| s.says(".talk").contains("The milk") && arrives(s) == ["Added to this turn"]);
    s.until("and answers", |s| s.each(".answer").last().is_some_and(|it| it.contains("The milk")));
    assert!(!s.says(".talk").contains("Stopped after"), "nobody did");
    for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
        s.still_at(&format!("steer-9-steered-{wide}"), wide, high);
    }
}

/// Each of its lines has its plain sign, 16 wide, and is as high as that of any other menu.
#[test]
fn what_comes_into_a_talk_has_plain_signs_and_no_boxes() {
    let mut s = Screen::new();
    // What shines through the glass of the menu is no box behind a sign. In a talk with a blank in its field nothing lies there.
    s.say("say Hello");
    s.until("the talk is there", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    s.types(" ");
    let id = s.window.nova.here().unwrap();
    s.press(&format!("#plus-{id}"));
    s.over_nothing();
    s.run(600.0);
    let lines = s.all(".pop .mi");
    assert!(lines.len() > 5, "{}", s.text());
    for line in lines {
        let ([_, y, w, h], row) = (s.bare_sign(line), s.rect(line));
        assert_eq!(([w, h], row[3]), ([16.0, 16.0], 32.0), "{}", s.window.ui.text_content(line));
        assert!((y + h / 2.0 - row[1] - row[3] / 2.0).abs() <= 0.5, "{row:?}");
    }
}

/// The button that sends is the one that stops as soon as that is done. Two quick presses took the message back.
#[test]
fn two_quick_presses_send_and_do_not_stop_what_was_sent() {
    // In a talk that rests the box stays where it is, so the second press comes down on the same button.
    let mut s = talk("say The bread");
    s.until("it is done", |s| s.says(".answer").contains("The bread") && s.window.nova.desk.running().is_empty());
    s.run(1_000.0);
    s.types("say The tea first.\nwait");
    let ((x, y), pointer, mods) = (s.middle(s.one(".send")), Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    for clicks in [1, 2] {
        s.does(InputEvent::PointerDown { x, y, button: PointerButton::Primary, clicks, pointer, mods });
        s.does(InputEvent::PointerUp { x, y, button: PointerButton::Primary, pointer, mods });
        s.run(48.0);
        assert_eq!(s.typed(".box .field"), "", "the first press sent it");
        let name = s.window.ui.attr(s.one(".send"), "aria-label").and_then(|it| Some(it.text()?.into_owned()));
        assert_eq!(name.as_deref(), Some("Stop"), "after press {clicks}");
    }
    // What it is told after them it hears after them: had the second one stopped it, that came first.
    s.say("And the milk");
    s.until("it heard more", |s| s.says(".talk").contains("And: And the milk"));
    assert!(!s.log().lines().any(|it| it == "stop") && !s.says(".talk").contains("Stopped after"));
    // One press on the button that stops is still enough.
    s.press(".send");
    s.until("it stopped", |s| s.says(".talk").contains("Stopped after"));
}

/// The box floats over the end of the talk. Only what runs in under it fades, just above it, and nothing is blurred.
#[test]
fn the_last_words_of_a_talk_stand_clear_above_the_box() {
    let mut s = Screen::new();
    s.say("say The last words");
    s.until("an answer", |s| s.says(".answer").contains("The last words"));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.run(600.0);
    let mut rect = |what: &str| {
        let node = *s.all(what).last().unwrap();
        s.window.ui.rect(node).raw()
    };
    let (answer, fade, dock) = (rect(".row-answer"), rect(".dock"), rect(".dock-in"));
    assert!(answer.y + answer.h <= fade.y + 0.5, "veiled: {answer:?} under {fade:?}");
    assert!(dock.y - fade.y <= 24.0, "it begins {} above the box", dock.y - fade.y);
}

#[test]
fn a_question_moves_nothing_and_takes_no_words_that_were_on_their_way() {
    let mut s = talk("say Before it\nsleep 3000\nfree Left, Right");
    s.until("an answer", |s| s.says(".answer").contains("Before it"));
    s.types("half a tho");
    assert!(s.all(".question").is_empty(), "this was typed before it asked");
    let (answer, send) = (s.all(".answer")[0], s.one(".send"));
    let before = (top(&mut s, answer), top(&mut s, send));
    s.until("a question", |s| !s.all(".question").is_empty());
    s.run(400.0);
    assert_eq!((top(&mut s, answer), top(&mut s, send)), before, "it moved");
    s.types("ught");
    s.key(Key::Enter, Modifiers::default());
    s.run(200.0);
    assert_eq!(s.all(".question").len(), 1, "what was typed before is no answer");
}

#[test]
fn words_typed_after_the_question_answer_it() {
    let mut s = talk("free Left, Right");
    s.until("a question", |s| !s.all(".question").is_empty());
    s.run(100.0);
    s.say("The middle one");
    s.until("it is answered", |s| s.all(".question").is_empty() && s.says(".answered").contains("The middle one"));
}

/// Whoever has the hand on the keys gives an answer as it is called, or by its number. It lights up before Enter.
#[test]
fn a_choice_that_is_typed_is_chosen() {
    for (asks, typed, chosen) in [
        ("choose Red: the loud one, Green: the calm one, Blue", "2", "Green"),
        ("choose Red: the loud one, Green: the calm one, Blue", "blue", "Blue"),
        ("choose Red, Blue", "2", "Blue"),
        ("free 1, 2, 4", "2", "2"),
        // None of them is called so, and they are numbers themselves.
        ("free 1, 2, 4", "3", "3"),
        ("free Left, Right", "2 of each", "2 of each"),
    ] {
        let mut s = talk(asks);
        s.until("a question", |s| !s.all(".question .pill").is_empty());
        s.run(400.0);
        s.types(typed);
        s.run(100.0);
        let lit = s.each(".lit-one > span:first-child");
        assert_eq!(lit, if ["3", "2 of each"].contains(&typed) { vec![] } else { vec![chosen] }, "{asks}: {typed}");
        s.key(Key::Enter, Modifiers::default());
        s.frame();
        assert!(s.says(".answered").ends_with(chosen), "at once, whoever has heard it: {}", s.text());
        s.until("it is answered", |s| s.all(".question").is_empty() && s.says(".answered").ends_with(chosen));
        assert!(!s.text().contains("Not answered"), "{}", s.text());
    }
}

/// A yes that is written out is the button, which lights up before Enter. What stood in the box before the question came allows
/// nothing, and a digit does not either.
#[test]
fn a_yes_that_is_typed_allows_and_one_from_before_does_not() {
    for (typed, lit, heard) in [
        ("yes", vec!["Allow"], "Allow"),
        ("ok, do it", vec!["Allow"], "Allow"),
        ("no", vec!["Don't allow"], "Deny"),
        ("Always allow this", vec!["Always allow this"], "AllowAlways"),
        ("1", vec![], "Deny"),
        ("yes, but keep the newest", vec![], "Deny"),
    ] {
        let mut s = Screen::new();
        s.asks_first();
        s.say("ask rm -r old");
        s.until("a question", |s| !s.all(".question .pill").is_empty());
        s.run(400.0);
        s.types(typed);
        s.run(100.0);
        assert_eq!(s.each(".question .lit-one"), lit, "{typed}");
        assert_eq!(s.text().contains("Do this instead"), lit.is_empty(), "{typed}");
        s.key(Key::Enter, Modifiers::default());
        s.until("it is answered", |s| s.says(".answer").contains("Heard ") && s.all(".question").is_empty());
        s.until("it is over", |s| !s.window.nova.desk.paper(thing(s)).works);
        let says = s.says(".answer");
        let says = says.split("Heard ").nth(1).and_then(|it| it.split(|it: char| !it.is_alphabetic()).next());
        assert_eq!(says, Some(heard), "{typed}");
        assert_eq!(
            s.each(".bubble").iter().any(|it| it.trim() == typed),
            lit.is_empty(),
            "{typed}: {:?}",
            s.each(".bubble")
        );
    }
    let mut s = Screen::new();
    s.asks_first();
    s.say("hold go\nask rm -r old");
    s.until("it works", |s| s.window.nova.desk.paper(thing(s)).works);
    s.types("yes");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("a question", |s| !s.all(".question .pill").is_empty());
    s.run(400.0);
    assert!(s.all(".question .lit-one").is_empty(), "it was typed for something else");
    s.key(Key::Enter, Modifiers::default());
    s.run(600.0);
    assert!(!s.text().contains("Heard Allow"), "{}", s.text());
}

/// Who writes "do not allow" has "do" in the box on the way, and Enter comes too early at times.
#[test]
fn on_the_way_to_a_no_nothing_ever_says_allow() {
    let mut s = Screen::new();
    s.asks_first();
    s.say("ask rm -r old");
    s.until("a question", |s| !s.all(".question .pill").is_empty());
    s.run(400.0);
    let mut lit = vec![];
    for letter in "do not allow".chars() {
        s.types(&letter.to_string());
        s.run(50.0);
        lit.push(s.each(".question .lit-one"));
    }
    assert_eq!(lit.pop().unwrap(), ["Don't allow"]);
    assert!(lit.iter().all(Vec::is_empty), "{lit:?}");
}

/// Each helper asks the same thing. Only the name and the question id differ.
pub(super) fn helpers_asking(count: usize) -> Screen {
    let mut words = String::new();
    for name in ["Till", "Stock"].into_iter().take(count) {
        words.push_str(&format!("tool start {{\"name\":\"{name}\",\"words\":\"free Red, Green, Blue\"}}\n"));
    }
    let mut s = talk(&format!("{words}say Waiting for the answers."));
    s.until("the helpers ask, and who asked first stands there", |s| {
        let d = &s.window.nova.desk;
        let asks = |id: &nova_model::ThingId| d.thing(*id).is_some_and(|t| t.mark == Mark::Asks);
        let all = d.helpers_of(thing(s)).into_iter().filter_map(|h| h.thing).filter(asks);
        let first = d.questions(d.who_asks(thing(s))).first().map(|q| format!("answers-{}", q.id.0));
        all.filter(|id| !d.questions(*id).is_empty()).count() == count
            && !s.all(".question-of").is_empty()
            && first.is_some_and(|it| s.window.ui.get_element_by_id(&it).is_some())
    });
    s.run(500.0);
    s
}

/// The first answer is already on its way from another control. No picture between it and the next input.
fn answer_elsewhere(s: &mut Screen) {
    let parent = thing(s);
    s.window.nova.act(|d| {
        let first = d.who_asks(parent);
        assert_ne!(first, parent);
        d.answer(first, d.questions(first)[0].id, nova_model::Answer::Picked(vec![2]));
        assert_ne!(d.who_asks(parent), first);
    });
}

/// Only the window clock advances in run(). Wait for the engine too before making a fresh choice.
fn after_first(s: &mut Screen, next: AskId) {
    s.until("the first helper heard the other control and finished", |s| {
        s.window.nova.desk.helpers_of(thing(s)).iter().any(|h| h.took.is_some()) && s.log().contains("Picked([2])")
    });
    s.run(400.0);
    assert!(s.window.ui.get_element_by_id(&format!("answers-{}", next.0)).is_some());
}

fn stale_submit(count: usize, words: &str, click: bool, redraw: bool) {
    let mut s = helpers_asking(count);
    let parent = thing(&s);
    s.types(words);
    assert_eq!(s.window.nova.desk.paper(parent).text, words);
    let button = PointerButton::Primary;
    let (x, y) = s.middle(s.one(".box [title=Send]"));
    if click {
        s.does(InputEvent::PointerDown {
            x,
            y,
            button,
            clicks: 1,
            pointer: Pointer::default(),
            mods: Modifiers::default(),
        });
        s.frame();
    }
    answer_elsewhere(&mut s);
    let next = s.window.nova.desk.who_asks(parent);
    assert_eq!(next == parent, count == 1);
    let id = s.window.nova.desk.questions(next).first().map(|q| q.id);
    if redraw {
        s.run(500.0);
    }
    if click {
        s.does(InputEvent::PointerUp { x, y, button, pointer: Pointer::default(), mods: Modifiers::default() });
        s.run(48.0);
    } else {
        s.key(Key::Enter, Modifiers::default());
    }
    s.run(450.0);
    s.shot(&format!("stale-{count}-{click}-{redraw}"));
    assert_eq!(s.window.nova.desk.questions(next).first().map(|q| q.id), id, "another helper heard the answer");
    assert_eq!(s.window.nova.desk.paper(parent).text, words, "lost the draft");
    assert_eq!(s.typed(".box .field"), words);
    assert!(
        !s.log()
            .lines()
            .any(|line| ["say ", "steer "].iter().any(|prefix| line.strip_prefix(prefix) == Some(words.trim()))),
        "{}",
        s.log()
    );
    if words == "1" {
        assert!(s.all(".lit-one").is_empty(), "the old choice lit up a new answer");
        after_first(&mut s, id.unwrap());
        assert_eq!(s.typed(".box .field"), words);
        s.backspace();
        assert!(s.typed(".box .field").is_empty());
        s.say("2");
        assert!(s.window.nova.desk.questions(next).is_empty(), "the fresh choice was not accepted");
        s.until("a new choice for the second helper", |s| {
            s.window.nova.desk.questions(next).is_empty() && s.log().contains("Picked([1])")
        });
    }
}

#[test]
fn a_stale_submit_to_the_last_helper_cannot_start_a_turn() {
    stale_submit(1, "  The next morning  ", false, false);
}

#[test]
fn a_stale_submit_by_click_does_not_message_the_next_helper() {
    stale_submit(2, "A little later", true, false);
}

#[test]
fn a_stale_submit_by_number_does_not_pick_for_the_next_helper() {
    stale_submit(2, "1", false, false);
}

#[test]
fn a_stale_submit_after_redraw_keeps_the_answer_in_the_box() {
    stale_submit(1, "Only for the till", false, true);
}

fn second_question(words: &str, expected: &str) {
    let mut s = helpers_asking(2);
    let parent = thing(&s);
    answer_elsewhere(&mut s);
    let second = s.window.nova.desk.who_asks(parent);
    let id = s.window.nova.desk.questions(second)[0].id;
    let answers = format!("answers-{}", id.0);
    s.until("the second question is on screen", |s| s.window.ui.get_element_by_id(&answers).is_some());
    s.types(words);
    s.key(Key::Enter, Modifiers::default());
    assert!(s.window.nova.desk.questions(second).iter().any(|q| q.id == id), "answered during the second press");
    assert_eq!(s.typed(".box .field"), words);
    after_first(&mut s, id);
    assert_eq!(s.typed(".box .field"), words);
    s.key(Key::Enter, Modifiers::default());
    assert!(s.window.nova.desk.questions(second).is_empty(), "the next press was not accepted");
    s.until("the second helper hears it", |s| {
        s.window.nova.desk.questions(second).is_empty() && s.log().contains(expected)
    });
    assert!(s.typed(".box .field").is_empty());
}

/// Its engine says that it has the answer, and how the helper goes on. At no moment between the two is the old question there
/// again, and its helper does not look as if it asked once more.
#[test]
fn an_answered_question_of_a_helper_does_not_come_back() {
    let mut s = helpers_asking(2);
    let parent = thing(&s);
    for through in [1, 2] {
        let asks = s.window.nova.desk.who_asks(parent);
        let id = s.window.nova.desk.questions(asks)[0].id;
        s.window.nova.act(|d| d.answer(asks, id, nova_model::Answer::Picked(vec![1])));
        s.until("the helper went on with it and is through", |s| {
            let desk = &s.window.nova.desk;
            assert!(desk.questions(asks).is_empty(), "{through}: it is asked again");
            assert_ne!(desk.thing(asks).unwrap().mark, Mark::Asks, "{through}: it looks as if it asked again");
            assert_ne!(s.window.nova.desk.who_asks(parent), asks, "{through}: it stands over the box again");
            desk.helpers_of(parent).iter().filter(|h| h.took.is_some()).count() == through
        });
    }
}

#[test]
fn the_second_question_waits_for_a_typed_choice() {
    second_question("Green", "Picked([1])");
}

#[test]
fn the_second_question_waits_for_own_words() {
    second_question("The middle one", "The middle one");
}

/// How full its memory is stands at the box in every talk, from the first word on. Before anybody said a number all is free.
#[test]
fn the_line_of_the_context_is_there_from_the_first_turn_on() {
    let mut s = talk("sleep 3000\nfull 40\nsay Done");
    s.run(200.0);
    let edge = s.one(".edge");
    assert!(s.rect(edge)[2] > 300.0, "no line while it works for the first time");
    let used = s.one(".edge-used");
    assert_eq!(s.rect(used)[2], 0.0);
    s.until("its context", |s| s.says(".says-context").contains("40"));
}

/// The sign of a note stands before its first line, as before any line of a list.
#[test]
fn a_note_in_an_answer_has_its_sign_before_its_words() {
    let mut s = talk("say One thing:\\n\\n> [!NOTE]\\n> The bank sees one payment.");
    s.until("a note", |s| !s.all(".callout .co-title").is_empty());
    s.run(300.0);
    let [sign, title, around] = [".callout .co-ic", ".callout .co-title", ".callout"].map(|it| s.rect(s.one(it)));
    assert!(sign[0] + sign[2] <= title[0], "{sign:?} before {title:?}");
    assert!((sign[1] + sign[3] / 2.0 - title[1] - title[3] / 2.0).abs() < 2.0, "in one line: {sign:?} {title:?}");
    assert!(around[3] < 30.0, "one line: {around:?}");
}

/// It comes out of the box: it stands on its straight edge, no wider than it, and the field for own words is always there.
#[test]
fn a_question_is_one_piece_with_the_box_and_own_words_answer_every_one() {
    for (says, words, heard) in [
        ("free Left, Right", "The middle one", "The middle one"),
        ("ask rm -r old", "say I only list them", "I only list them"),
    ] {
        let mut s = asked(says);
        s.until("a question", |s| !s.all(".question").is_empty());
        s.run(400.0);
        let [question, around, field] = [".question", ".box", ".field"].map(|what| s.rect(s.one(what)));
        assert!(
            question[0] >= around[0] && question[0] + question[2] <= around[0] + around[2],
            "{question:?} on {around:?}"
        );
        assert!(
            (question[1] + question[3] - around[1]).abs() < 0.6 && field[1] >= around[1],
            "{question:?} {field:?} on {around:?}"
        );
        assert!(question[3] <= 140.0, "it is small, also with a reason and a command: {question:?}");
        s.say(words);
        s.until("it is answered", |s| s.all(".question").is_empty() && s.text().contains(heard));
        s.until("it rests", |s| s.window.nova.desk.running().is_empty());
        assert_eq!(
            s.text().contains("Heard Deny"),
            says.starts_with("ask"),
            "a no, and what to do instead: {}",
            s.text()
        );
    }
}

/// The two answers to a question stand beside each other on one line, however narrow it is. What is for longer than this
/// once is behind the dots.
#[test]
fn the_answers_to_a_question_stand_on_one_line() {
    let line = |s: &mut Screen, count: usize| {
        let all: Vec<_> = s.all(".question .pill").into_iter().map(|it| s.rect(it)).collect();
        let around = s.rect(s.one(".question"));
        assert_eq!(all.len(), count, "{}", s.says(".question"));
        assert!(all.iter().all(|it| (it[1] - all[0][1]).abs() < 0.6 && it[3] == 32.0), "{all:?}");
        assert!(all.windows(2).all(|it| it[0][0] + it[0][2] <= it[1][0]), "{all:?}");
        assert!(
            all.iter().all(|it| it[0] >= around[0] && it[0] + it[2] <= around[0] + around[2]),
            "{all:?} in {around:?}"
        );
    };
    for wide in [1280.0, 720.0] {
        for (says, count) in [("ask rm -r old", 2), ("free Left, Right", 2), ("free 19:30, 21:00, 22:15", 3)] {
            let mut s = Screen::new();
            s.asks_first();
            s.window.ui.set_viewport(wide, 800.0, 1.0);
            s.say(says);
            s.until("a question", |s| !s.all(".question .pill").is_empty());
            s.run(300.0);
            line(&mut s, count);
            assert_eq!(s.all(".question .always").len(), usize::from(says.starts_with("ask")));
        }
    }
    // Where its program cannot keep a yes, nobody is offered one.
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let kind = AskKind::Permission { tool: Tool::Run, target: "rm -r old".into(), always: false };
    let (id, text, why) = (AskId::new(), "May I run this?".into(), "The old ones are in the way.".into());
    let ask = Ask {
        id,
        kind,
        text,
        why,
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: nova_model::Wants::Word,
        state: AskState::Open,
    };
    hears(&mut s, [Body::Ask(ask)]);
    line(&mut s, 2);
    // No line explains it: what it asks, the command and the answers, and the reason under the pointer.
    assert!(!s.says(".question").contains("in the way"), "{}", s.says(".question"));
    assert_eq!(
        s.window.ui.attr(s.one(".asked"), "title").and_then(|it| Some(it.text()?.into_owned())).as_deref(),
        Some("The old ones are in the way.")
    );
    assert!(s.all(".question .always").is_empty());
    let mut s = Screen::new();
    s.until("Nova", |s| s.window.nova.desk.nova().is_some());
    crate::reach::come(&mut s.window.nova);
    s.asks_first();
    s.run(300.0);
    s.say("ask rm -r old");
    s.until("a question", |s| !s.all(".question .pill").is_empty());
    s.run(300.0);
    line(&mut s, 2);
    // Until 29 December a 1 and Enter allowed it here. No digit does: one is typed by habit.
    assert_eq!(s.says(".question .pill"), "Allow\nDon't allow");
    s.types("1");
    assert!(s.all(".question .lit-one").is_empty(), "a 1 stands for nothing");
    s.backspace();
    let last = s.all(".question .pill .fades")[1];
    let wide = s.rect(last)[2];
    assert!(s.window.ui.scroll_size(last).w <= wide + 0.6, "all of its words are there");
}

/// It has choices as any question, and one of them is a yes.
pub fn asks_for_a_sign_in() -> Body {
    let choice = |label: &str| nova_model::Choice { label: label.into(), note: String::new() };
    let options = nova_model::SITE_MAY.map(choice).into();
    Body::Ask(Ask {
        id: AskId::new(),
        kind: AskKind::Choice { options, many: false, free: false },
        text: nova_model::SIGN_INS.into(),
        why: "shop.example".into(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: nova_model::Wants::Leave,
        state: AskState::Open,
    })
}

#[test]
fn no_digit_lets_anybody_use_a_sign_in() {
    let mut s = messenger();
    hears(&mut s, [asks_for_a_sign_in()]);
    assert_eq!(s.each(".question .pill"), nova_model::SITE_MAY);
    s.types("1");
    assert!(s.all(".question .lit-one").is_empty(), "a 1 stands for nothing");
}

/// "Always allow this" holds in one talk, and the menu of that talk is where it is taken back.
#[test]
fn what_is_always_allowed_is_taken_back_in_the_menu_of_its_talk() {
    const NAME: &str = "Remove from always allowed";
    let mut s = asked("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && !s.window.nova.desk.paper(thing(s)).works);
    let more = format!("#more-{}", s.window.nova.desk.tab().unwrap().at);
    let offered = |s: &mut Screen| {
        s.press(&more);
        s.run(200.0);
        let there = s.says(".pop:not(.closing) .mi").contains(NAME);
        s.key(Key::Escape, Modifiers::default());
        s.run(200.0);
        there
    };
    // The agent says what it heard, whoever answered: the person, or Nova with the yes from before.
    let mut heard = 0;
    let mut asks = |s: &mut Screen, answer: Option<&str>, hears: &str| {
        s.window.nova.focus_box();
        s.run(100.0);
        s.say("ask rm -r old");
        if let Some(answer) = answer {
            s.until("a question", |s| !s.all(".question .pill").is_empty());
            s.run(250.0);
            if let Some(pill) =
                s.all(".question .pill").into_iter().find(|it| s.window.ui.text_content(*it).contains(answer))
            {
                s.press_with(pill, PointerButton::Primary);
            } else {
                assert_eq!(s.says(".question .always"), answer, "the button itself, and no menu of one line");
                s.press(".question .always");
            }
        }
        heard += 1;
        s.until("it goes on", |s| {
            s.says(".answer").matches("Heard").count() == heard && s.says(".answer").ends_with(hears)
        });
    };
    assert!(!offered(&mut s), "nothing was allowed yet");
    asks(&mut s, Some("Always allow this"), "Heard AllowAlways");
    asks(&mut s, None, "Heard AllowAlways");
    assert!(offered(&mut s));
    s.press(&more);
    s.choose(NAME);
    s.until("it is taken back", |s| !s.window.nova.desk.thing(thing(s)).unwrap().allowed);
    assert!(!offered(&mut s), "there is nothing more to take back");
    asks(&mut s, Some("Don't allow"), "Heard Deny");
}

/// While one types the button is there to send. From then on it is the square, in the same place, for that is what a press does.
/// Who is at work says the line over the box, and no second sign says so 200 points under it (decided 122).
#[test]
fn the_button_stops_from_the_first_moment_on() {
    let mut s = Screen::new();
    s.types("wait");
    assert_eq!(s.all(".send[title=Send]").len(), 1, "it can be sent");
    s.key(Key::Enter, Modifiers::default());
    s.until("it was sent, and no sign came yet", |s| {
        s.window.nova.here().is_some_and(|it| s.window.nova.desk.button(it) == Round::Waits)
    });
    s.run(200.0);
    assert_eq!((s.all(".send.stops[title=Stop] .ico").len(), s.all(".send .glyph").len()), (1, 0), "the square alone");
    let (send, field) = (s.one(".send"), s.one(".box"));
    let (send, field) = (s.window.ui.rect(send).raw(), s.window.ui.rect(field).raw());
    assert_eq!((send.x + send.w, send.y + send.h), (field.x + field.w - 8.0, field.y + field.h - 8.0), "at its end");
    s.press(".send");
    s.until("it stopped", |s| {
        let is = s.window.nova.desk.button(thing(s));
        // Until then it is the same square, pale, for there is nothing more to press.
        let pale = s.all(".send.send-ends .ico").len();
        assert!(is != Round::Stopping || (pale, s.all(".send .glyph").len()) == (1, 0));
        is == Round::Rests
    });
}

#[test]
fn with_words_in_the_box_what_works_can_still_be_stopped() {
    let mut s = talk("say Begun\nwait");
    s.until("it can be stopped", |s| s.window.nova.desk.button(thing(s)) == Round::Stop);
    s.types("and then");
    assert_eq!(s.all(".with-tool[title=Send]").len(), 1, "and what is typed can be sent with the pointer");
    s.press(".send.stops");
    s.until("it stopped", |s| !s.window.nova.desk.paper(thing(s)).works);
    assert_eq!(s.window.nova.desk.paper(thing(&s)).text, "and then", "the words stay");
}

#[test]
fn a_step_opens_into_what_came_out_of_it() {
    let began = std::time::Instant::now();
    let mut s = talk("ran cargo test => 12 passed, none failed\nsay Done");
    s.until("its work", |s| s.says(".answer").contains("Done") && !s.window.nova.desk.paper(thing(s)).works);
    comes_back(&mut s);
    // It is the real time, and on a computer that is full that is more than a second.
    // Over the answer stands "Worked for 13 s", and under it that it is done (#755, number 182; #730, "The end is beyond doubt").
    assert_eq!(s.says(".told-end"), "Done");
    let took = s.says(".took");
    let seconds: Option<u64> = took.strip_prefix("Worked for ").and_then(|it| it.strip_suffix(" s")?.parse().ok());
    assert!(seconds.is_some_and(|it| (1..=began.elapsed().as_secs() + 1).contains(&it)), "{took}");
    assert!(s.all(".in-story").is_empty());
    s.press_with(s.one(".took"), PointerButton::Auxiliary);
    assert!(s.all(".in-story").is_empty(), "the middle button does not unfold a command");
    s.press(".took");
    s.run(300.0);
    assert_eq!(s.says(".in-story"), "Run tests12 passed", "in words, and no command");
    assert_eq!(
        s.text().matches(took.trim_start_matches("Worked for ")).count(),
        1,
        "how long it took stands there once: {}",
        s.text()
    );
    s.press(".told-does");
    s.run(300.0);
    assert_eq!(s.says(".told-came .told-ran"), "cargo test");
    assert!(s.says(".told-came").contains("12 passed"), "{}", s.text());
}

/// "46 passed, 2 faile" stood there, with half of the column free behind it. Where there is none the command gives way.
#[test]
fn what_came_out_of_a_step_is_never_cut() {
    let long = format!("npm test -- {}", "packages/till ".repeat(12).trim_end());
    for (run, wide) in [("npm test", 1100.0), ("npm test", 480.0), (&*long, 1100.0), (&*long, 480.0)] {
        let mut s = talk(&format!("ran {run} => 46 passed, 2 failed\nsay Now I mend it."));
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.until("it rests", |s| s.says(".answer").contains("mend it") && !s.window.nova.desk.paper(thing(s)).works);
        later(&mut s);
        s.press(".took");
        // What did not go well counts, and the rest is one press away (#755, number 182).
        s.until("its step", |s| s.says(".told-does .told-result") == "2 failed");
        s.run(500.0);
        let [x, _, w, _] = s.rect(s.one(".told-does .told-result"));
        let doc = &s.window.ui;
        let words = *doc.children(s.one(".told-does .told-result")).last().unwrap();
        let end = stencil_ui::TextPos::new(doc, words, doc.text_content(words).len());
        let ends = doc.text_rects(stencil_ui::TextPos::new(doc, words, 0), end).last().map(|it| it.x + it.w).unwrap();
        assert!(ends <= x + w + 0.6, "{run} at {wide}: its words end at {ends}, and it at {}", x + w);
        let ([x, _, w, _], [left, _, all, _]) = (s.rect(s.one(".told-does")), s.rect(s.one(".row-live")));
        assert!(x >= left && x + w <= left + all + 1.0, "{run} at {wide}: the line stays in its column");
    }
}

#[test]
fn a_link_to_a_file_that_is_gone_says_so_in_one_line() {
    let long = format!("/tmp/{}/notes.md", "a-long-name-of-a-folder/".repeat(6));
    let mut s = talk(&format!("say See [the notes]({long})"));
    // Its name is there before its address.
    s.until("a link", |s| !s.all(".answer a:not(.link-comes)").is_empty());
    s.press(".answer a");
    s.until("a note", |s| s.text().contains("Can't find "));
    let note = s.says(".note");
    assert!(note.contains("notes.md") && !note.contains(&long), "{note}");
}

#[test]
fn the_line_lies_on_the_edge_of_the_box() {
    let mut s = talk("full 40\nsay Done");
    s.until("its context", |s| s.says(".says-context").contains("40"));
    s.run(500.0);
    let line = s.one(".edge-used");
    let line = s.window.ui.rect(line).raw();
    let place = s.one(".box");
    let edge = top(&mut s, place);
    assert!((line.y + line.h / 2.0 - edge).abs() < 0.6, "{line:?} on {edge}");
}

/// A mark without a visible dash would look like a speck.
#[test]
fn a_context_that_is_hardly_used_draws_no_dash() {
    let line = |part: u32| {
        let mut s = talk(&format!("full {part}\nsay Done"));
        s.until("its context", |s| s.says(".says-context").contains(&part.to_string()));
        s.run(500.0);
        let opacity =
            s.window.ui.node(s.one(".edge")).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0);
        assert_eq!(opacity, if part == 1 { 0.0 } else { 1.0 });
        let [edge, free] = [".edge", ".edge-free"].map(|it| {
            let node = s.one(it);
            s.rect(node)[0]
        });
        let used = s.one(".edge-used");
        (s.rect(used)[2], free - edge)
    };
    assert_eq!(line(1), (0.0, 0.0));
    assert!(line(10).0 > 20.0);
}

/// Letter by letter: no picture shows a bare mark, and no line moves that was there already.
#[test]
fn words_on_their_way_stand_as_they_will() {
    let mut s = Screen::new();
    let answer = "The order is **kept in one place** and [the notes](/tmp/n.md) say so.\\n\\n- `one` thing\\n- *two*\\n\\nThen it ends.";
    let steps: String = answer
        .replace("\\n", "\u{1}")
        .chars()
        .map(|c| match c {
            '\u{1}' => "more \\n\n".to_owned(),
            ' ' => "more \\s\n".into(),
            c => format!("more {c}\n"),
        })
        .collect();
    s.say(&steps);
    let mut lines: Vec<f32> = vec![];
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !s.says(".answer").contains("Then it ends.") {
        assert!(std::time::Instant::now() < end, "never: its end\n{}", s.says(".answer"));
        s.frame();
        let says = s.says(".answer");
        assert!(!says.contains(['*', '`', '[', ']', '(']), "{says}");
        let now: Vec<_> = s.all(".answer, .answer p, .answer li").into_iter().map(|it| top(&mut s, it)).collect();
        // The talk follows its end, so it counts from where the answer begins.
        let now: Vec<_> = now.iter().map(|it| it - now[0]).collect();
        for (was, is) in lines.iter().zip(&now) {
            assert!((was - is).abs() < 0.6, "a line moved from {was} to {is}\n{says}");
        }
        lines = now;
    }
}

/// An agent that writes one thing on each line means it so. Also while they come: no line moves when the next one is there.
#[test]
fn each_line_of_an_answer_stands_on_its_own() {
    let mut s = talk("say one\\ntwo\\nthree\nsay `let a = 1;` is code\\nand this stands under it");
    s.until("both", |s| s.all(".answer p").len() == 2 && s.all(".talk-now").is_empty());
    s.run(400.0);
    let high: Vec<_> = s.all(".answer p").into_iter().map(|it| (s.window.ui.rect(it).raw().h / 22.0).round()).collect();
    assert_eq!(high, [3.0, 2.0], "{}", s.says(".answer"));
}

/// Its own talk is one between people: bubbles, and its face once, over the list.
pub(super) fn messenger() -> Screen {
    let mut s = Screen::new();
    s.until("it is known", |s| s.window.nova.desk.nova().is_some());
    s.window.nova.act(|d| d.run(nova_desk::Command::Nova));
    s.window.nova.focus_box();
    s.run(100.0);
    s.say("ran cargo test => 12 passed\nsay Three of them work.\\n\\nThe photos wait for you.\\n\\nShall I look?");
    s.until("its answer", |s| s.says(".answer").contains("Shall I look?"));
    s
}

#[test]
fn an_answer_of_nova_is_one_bubble_and_its_face_stands_once_over_the_list() {
    let mut s = messenger();
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    // What it did goes in 160 ms, where it stood.
    s.run(300.0);
    assert_eq!(
        [".messenger .bubbles .bubble", ".messenger .bubble p"].map(|it| s.all(it).len()),
        [1, 4],
        "{}",
        s.text()
    );
    assert!(s.all(".messenger .talk-rows .glyph").is_empty());
    let faces = [".nova-tile .glyph", ".pane-head .glyph", ".nova-who .glyph"].map(|it| s.all(it).len());
    assert_eq!((faces, s.says(".pane-head h2")), ([1, 0, 1], "Nova".into()), "and once large, beside the talk");
}

/// "13 s" stood there, and right under it "Done in 13 s".
#[test]
fn how_long_nova_worked_stands_once_and_opens_what_it_did() {
    let mut s = messenger();
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    let call =
        Call { tool: Tool::Run, target: "cargo test".into(), state: nova_model::CallState::Done, ..Call::default() };
    let ended = Ended { why: Why::Done, took: 13_000, ..Ended::default() };
    hears_every(
        &mut s,
        13_000,
        [Body::Call(call), Body::Words { text: "All good.".into(), done: true }, Body::Ended(ended)],
    );
    comes_back(&mut s);
    let line = s.one(".told");
    let took = s.part(line, ".took");
    assert_eq!(s.window.ui.text_content(line).matches("13 s").count(), 1, "{}", s.text());
    let hidden = s.one(".row-fold");
    assert_eq!(s.rect(hidden)[3], 0.0, "it has no second line");
    s.press_with(took, PointerButton::Primary);
    s.run(200.0);
    assert!(s.says(".work-line").contains("cargo test"), "{}", s.text());
}

fn mine(text: String, files: Vec<String>) -> Body {
    Body::Said(Said {
        by: Who::Me,
        text,
        files,
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

/// A whole page that one pasted filled the talk, and the answer stood far below it.
#[test]
fn a_long_message_of_the_person_shows_its_beginning_and_more_at_a_press() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let of = |lines: usize| (1..=lines).map(|n| format!("Line {n} of what I pasted.")).collect::<Vec<_>>().join("\n");
    hears_every(&mut s, 1_000, [mine(of(12), vec![]), mine(of(30), vec![])]);
    let high =
        |s: &mut Screen| s.all(".row-mine .bubble").into_iter().map(|it| s.rect(it)[3] - 18.0).collect::<Vec<_>>();
    assert_eq!(high(&mut s), [264.0, 220.0], "a short one is whole, a long one ten lines high");
    let long = s.all(".row-mine .bubble p")[1];
    assert_eq!(
        s.rect(long)[3],
        242.0,
        "the line that ends in three dots is one further down, where the fade has ended"
    );
    assert_eq!(s.says(".row-mine .under button"), "Show more", "and only that one has it");
    s.press(".row-mine .under button");
    s.run(300.0);
    assert_eq!(high(&mut s), [264.0, 660.0]);
    assert_eq!(s.says(".row-mine .under button"), "Show less");

    s.press(".row-mine .under button");
    s.run(300.0);
    assert_eq!(high(&mut s), [264.0, 220.0]);
}

/// Ten lines were seen of a page of 18,000 letters, and all of it was laid out: 1.5 MB in every talk that was open, and again
/// with every change of its width.
#[test]
fn a_folded_message_is_laid_out_as_far_as_it_is_seen_and_copied_whole() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(1440.0, 1600.0, 1.0);
    let many = (1..=600).map(|n| format!("Line {n} of what I pasted.")).collect::<Vec<_>>().join("\n");
    let one = (1..=3_000).map(|n| n.to_string()).collect::<Vec<_>>().join(" ") + " and @tea.rs";
    let said = [mine(many.clone(), vec![]), mine(one.clone(), vec!["/shop/tea.rs".into()])];
    hears_every(&mut s, 1_000, said.into_iter().chain([Body::Words { text: "All good.".into(), done: true }]));
    let words = s.all(".row-mine .bubble p");
    for (it, all) in words.iter().zip([&many, &one]) {
        let drawn = s.window.ui.text_content(*it);
        assert!(all.starts_with(&drawn) && drawn.len() <= 4_000, "{} letters are laid out", drawn.len());
        assert_eq!(s.rect(*it)[3], 242.0, "and it looks as before");
    }
    assert_eq!(
        (s.all(".row-mine .named").len(), s.all(".row-mine .file").len()),
        (0, 0),
        "its file is named further down"
    );

    let ([x, y, _, _], [left, top, wide, _]) = (s.rect(words[0]), s.rect(s.all(".answer p")[0]));
    s.pulls((x + 1.0, y + 8.0), (left + wide - 1.0, top + 8.0));
    s.does(InputEvent::Command(EditCommand::Copy));
    let copied = s.clipboard().expect("something was copied");
    assert!(
        copied.contains(&many) && copied.contains(&one) && copied.ends_with("All good."),
        "{} letters",
        copied.len()
    );

    // Each as soon as it is open: the list lets go of what is out of sight, and the second moves the first out of it.
    for all in [&many, &one] {
        let more = s.all(".row-mine .under button").into_iter().find(|it| s.window.ui.text_content(*it) == "Show more");
        s.press_with(more.unwrap(), PointerButton::Primary);
        s.run(300.0);
        let now: Vec<_> = s.all(".row-mine .bubble p").into_iter().map(|it| s.window.ui.text_content(it)).collect();
        assert!(now.contains(all), "open it is whole: {:?} letters", now.iter().map(String::len).collect::<Vec<_>>());
    }
    assert_eq!(s.all(".row-mine .named").len(), 1, "and its file is named");
}

/// It was grey on grey, and as dark as what the person had said.
#[test]
fn the_words_of_nova_are_bright_and_its_bubble_is_not_that_of_the_person() {
    use stencil_ui::css::Property;
    let light = |c: stencil_ui::color::Rgba| {
        let part = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        assert!((c.r() - c.b()).abs() < 0.01, "no blue");
        0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
    };
    let s = messenger();
    let look = |it: &str, what| light(s.window.ui.node(s.all(it)[0]).style().computed.color(what));
    let (words, answer) =
        (look(".messenger .answer .md", Property::Color), look(".row-answer .bubble", Property::BackgroundColor));
    let mine = look(".row-mine .bubble", Property::BackgroundColor);
    assert!((words + 0.05) / (answer + 0.05) >= 12.0, "{words} on {answer}");
    assert!(mine > answer * 1.5, "{mine} and {answer}");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_talk() {
    let mut s = Screen::new();
    s.asks_first();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.say("think The tests call it again.\nread src/pay.test.ts\nran npm test => 2 failed\nedit src/pay.ts pub fn pay() {\\n    charge(1);\\n}\nthink It is the reader.\nran npm test => 2 failed\nread src/pay.test.ts\nran npm test => 2 failed\nrun npm run build\nhold\nsay People who press Pay again are **charged once** now. I tried it with 12 orders, all of them went well.\\n\\n## What was wrong\\n\\nThe button sent the order again while the first one was on its way. I moved the check into `src/checkout/pay.ts`, where both ways come together, and `src/checkout/pay.test.ts` presses two times.\\n\\n## What is different\\n\\n- **The button** waits until the answer is there, and says so\\n- **A second order** with the same number is not taken\\n- **Two people** paid too much, they stand in `paid-double.csv`\\n\\n| Day | Orders | Double |\\n|---|---|---|\\n| Monday | 214 | 2 |\\n| Tuesday | 198 | 0 |\\n\\nShall I send the money back?\nask npm run refund -- --all");
    s.until("it builds", |s| s.says(".talk-now").contains("npm run build"));
    s.still("talk-works");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("a question", |s| !s.all(".question .pill").is_empty());
    s.run(600.0);
    s.still("talk-asks");
    let yes = s.all(".question .pill")[0];
    s.press_with(yes, PointerButton::Primary);
    s.until("it is done", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.run(600.0);
    let answer = *s.all(".answer").last().unwrap();
    s.over(answer);
    s.still("talk-answer");
    comes_back(&mut s);
    s.press(".took");
    s.still("talk-opened");
    s.over_nothing();
    s.wheel(".talk-scroll", -260.0);
    s.still("talk-further-up");
}

/// What stands before an answer in a day of work: steps, the agent's own list, a question that was answered, and files.
fn session(answer: &str, done: bool) -> [Body; 10] {
    use nova_model::{Answer, CallState, Changes, Choice, Phase, Plan, Step, StepState};
    let said = |text: &str| {
        Body::Said(Said {
            by: Who::Me,
            text: text.into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let words = |text: &str, done| Body::Words { text: text.into(), done };
    let call = |tool, target: &str, result: &str, changes| {
        Body::Call(Call {
            tool,
            target: target.into(),
            result: result.into(),
            state: CallState::Done,
            took: Some(1_200),
            changes,
            ..Call::default()
        })
    };
    let step = |text: &str, state| Step { text: text.into(), state, at: None };
    let steps = vec![
        step("Find where an order is sent", StepState::Done),
        step("Charge it once", StepState::Done),
        step("Try it with two presses", StepState::Now),
    ];
    let options = ["Refund both", "Only tell me"].map(|it| Choice { label: it.into(), note: String::new() }).into();
    let kind = AskKind::Choice { options, many: false, free: true };
    let ask = Ask {
        id: AskId::new(),
        kind,
        text: "Two people paid twice. What should I do?".into(),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: nova_model::Wants::Word,
        state: AskState::Answered(Answer::Picked(vec![1])),
    };
    [
        said("Go on, and tell me how it went."),
        Body::Thought { text: "The tests call it again.".into(), took: Some(4_000) },
        call(Tool::Read, "src/checkout/pay.ts", "212 lines", None),
        Body::Plan(Plan { phases: vec![Phase { name: String::new(), steps }] }),
        words(
            "The button sends the order again while the first one is on its way. I mend that in `src/checkout/pay.ts` first.",
            true,
        ),
        call(Tool::Write, "src/checkout/pay.ts", "", Some(Changes { files: 1, added: 24, removed: 9 })),
        call(Tool::Run, "npm test -- src/checkout/pay.test.ts --reporter dot", "12 passed", None),
        Body::Ask(ask),
        said("And what is left to do?"),
        words(answer, done),
    ]
}

/// Real answers, whole, each at the end of a session with steps, a list, a question and files, at the four widths one works at:
/// while it is written, as one sees it then, and when it is done. `ONLY=<part of a name>` for some.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_answers() {
    let only = std::env::var("ONLY").unwrap_or_default();
    let mut all: Vec<_> = std::fs::read_dir("src/talk/answers")
        .unwrap()
        .map(|it| it.unwrap().path())
        .filter(|it| it.extension().is_some_and(|it| it == "md"))
        .collect();
    all.sort();
    for it in all.iter().filter(|it| only.split(',').any(|only| it.to_string_lossy().contains(only))) {
        let name = it.file_stem().unwrap().to_string_lossy();
        let text = std::fs::read_to_string(it).unwrap();
        let half = text.floor_char_boundary(text.len() * 3 / 5);
        let mut s = talk("say Good");
        // Each window has its own.
        s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
        for (wide, high) in [(420.0, 800.0), (900.0, 700.0), (1440.0, 900.0), (1920.0, 1080.0)] {
            for (state, text, done) in [("comes", &text[..half], false), ("done", &text[..], true)] {
                s.window.ui.set_viewport(wide, high, 2.0);
                hears(&mut s, session(text, done));
                s.run(2_000.0);
                s.until("its diagrams", |s| s.all(".mmd-wait").is_empty());
                if done {
                    // As high as the answer is long, so that one sees all of it at once.
                    let scroll = s.one(".talk-scroll");
                    for _ in 0..2 {
                        let more = s.window.ui.max_scroll(scroll).y;
                        let now = s.window.ui.rect(s.window.ui.root()).raw().h;
                        s.window.ui.set_viewport(wide, now + more, 2.0);
                        s.run(300.0);
                    }
                }
                s.still(&format!("{name}-{wide}-{state}"));
            }
        }
    }
    if !only.is_empty() {
        return;
    }
    let mut s = talk(
        "behind npm run dev => Ready on port 3000\nsay The shop runs at **localhost:3000**, and I leave it on for you.",
    );
    s.until("it rests", |s| s.says(".answer").contains("The shop runs") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.still("runs-behind");
    s.press("[id^=runs-on-]");
    s.run(300.0);
    s.still("runs-behind-opened");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_novas_own_talk() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.say("say The shop is mended.");
    s.until("an answer", |s| s.says(".answer").contains("mended"));
    s.until("Nova", |s| s.window.nova.desk.nova().is_some());
    crate::reach::come(&mut s.window.nova);
    s.run(300.0);
    let nova = s.window.nova.desk.nova().unwrap();
    s.say("say I look at the orders.\ntool read {\"what\": \"98516e\"}\nread orders.csv\nsleep 10500\nrun npm test\nhold\nsay Two people paid twice, both on Monday.\\n\\nShall I send the money back?");
    for (name, says) in [("reads", "Reading orders.csv"), ("runs", "Running a command")] {
        s.until(says, |s| s.says(".typing").contains(says));
        s.still(&format!("nova-{name}"));
    }
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it is done", |s| s.says(".answer").contains("send the money") && !s.window.nova.desk.paper(nova).works);
    s.run(600.0);
    s.still("nova-done");
    s.press(".told .took");
    s.still("nova-opened");
    s.window.nova.focus_box();
    s.run(100.0);
    s.say("say So an order goes:\\n\\n```mermaid\\nflowchart LR\\n  A[Shop] -->|pays| B{Paid once?}\\n  B -->|yes| C[Oven]\\n  B -->|no| D[Money back]\\n```");
    s.until("a diagram", |s| !s.all(".answer .mfig-body > svg").is_empty() && !s.window.nova.desk.paper(nova).works);
    s.run(600.0);
    s.still("nova-diagram");
}

/// What it does now stands where its next bubble will: one line, changed in place. No row for a step and nothing over the
/// box, so nothing moves. What went wrong on the way and was done otherwise is nowhere.
#[test]
fn nova_says_in_one_place_what_it_does_now_and_has_no_row_for_a_step() {
    let mut s = messenger();
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.say("say I look.\ntool read {\"what\": \"98516e\"}\nread src/pay.ts\nsleep 900\nrun curl -s https://example.com/a\nhold\nsay Two weeks.");
    let mut seen: Vec<(String, f32)> = vec![];
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while seen.last().is_none_or(|it| it.0 != "Running a command") {
        assert!(std::time::Instant::now() < end, "never: {seen:?}\n{}", s.text());
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(s.all(".work-line, .talk-now").is_empty(), "{}", s.text());
        assert!(!s.text().contains("98516e") || s.says(".row-mine").contains("98516e"), "{}", s.text());
        if let [line] = s.all(".typing")[..]
            && s.says(".answer").contains("I look.")
        {
            let now = (s.says(".typing"), s.rect(line)[1] - s.rect(s.one(".box"))[1]);
            seen.pop_if(|it| it.0 == now.0);
            seen.push(now);
        }
    }
    assert!(seen.iter().any(|it| it.0 == "Reading pay.ts"), "{seen:?}");
    // It glides there once, and then only its words change.
    let ([.., (_, reads), _], line) = (&seen[..], s.one(".typing")) else { panic!("{seen:?}") };
    s.run(300.0);
    let rests = s.rect(line)[1] - s.rect(s.one(".box"))[1];
    assert!((rests - reads).abs() < 0.6, "{seen:?}, then {rests}");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("its answer", |s| s.says(".answer").contains("Two weeks."));
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    // What it did goes in 160 ms, where it stood.
    s.run(300.0);
    let all: Vec<_> = s.all(".row-answer .bubble").into_iter().map(|it| s.rect(it)).collect();
    let [.., first, last] = all[..] else { panic!("{all:?}") };
    assert!((first[1] + first[3] - last[1]).abs() < 0.6 && first[2] == last[2], "one answer is one bubble: {all:?}");
    assert!(s.all(".typing").is_empty());
}

/// A look for a page that is not there is no failure of the work: it is grey like the others and says why on a press. It never has
/// a bare number for a name.
#[test]
fn a_step_that_went_wrong_is_quiet_and_says_why_on_a_press() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let (name, no) = ("98516e".into(), Some("There is no page 98516e that you reach.".into()));
    hears_over(
        &mut s,
        [
            Body::Did(Did {
                sign_in: None,
                drew: None,
                sorted: None,
                leads: None,
                shown: false,
                url: None,
                what: What::Read,
                thing: None,
                name,
                no,
                picture: None,
                set: None,
                said: None,
            }),
            Body::Words { text: "I look elsewhere.".into(), done: true },
        ],
    );
    // Since what was opened says why it did not open, so does what was read.
    assert_eq!(s.says(".told-does"), "Read something that doesn't existnot found");
    let colour =
        |s: &Screen, it: &str| s.window.ui.node(s.one(it)).style().computed.color(stencil_ui::css::Property::Color);
    assert_eq!(s.all(".told-wrong, .told-cross").len(), 0);
    let [r, g, b, _] = colour(&s, ".told-does .told-result").0;
    assert!(r == g && g == b, "it goes on another way, so nothing is red");
    s.press(".told-does");
    s.run(300.0);
    assert!(
        s.says(".told-came").len() > 20 && !s.says(".told-came").contains("Nothing came"),
        "{}",
        s.says(".told-came")
    );
}

/// "Looked for canvas" had an empty box under it: "Nothing came out of it". All of that is in the line now, at its right end.
#[test]
fn a_search_without_a_result_is_one_line_that_says_so() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let looked = |no: Option<&str>| {
        Body::Did(Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: What::Found,
            thing: None,
            name: "canvas".into(),
            no: no.map(Into::into),
            picture: None,
            set: None,
            said: None,
        })
    };
    hears_over(
        &mut s,
        [looked(Some(nova_model::tools::NOTHING)), Body::Words { text: "I draw one.".into(), done: true }],
    );
    assert_eq!(s.says(".told-does"), "Look for canvasnothing found");
    assert!(s.all(".wrong, .told-wrong").is_empty(), "nothing went wrong");
    s.shot("talk-search-without-a-result");
    let line = s.one(".told-does");
    let (it, end) = (s.rect(line), s.rect(s.one(".told-does .told-result")));
    assert!(it[0] + it[2] - end[0] - end[2] < 24.0, "at the right end: {end:?} in {it:?}");
    s.press(".told-does");
    s.run(300.0);
    assert!(s.all(".told-came").is_empty(), "{}", s.says(".told-came"));
}

/// Enter, and in the very next picture the words stand there, all of them in sight: in a new tab, in one that goes on,
/// further up in a long one, and in Nova's own they stand in the talk, and while the agent works as a pending bubble.
#[test]
fn what_was_sent_stands_there_in_the_picture_of_enter() {
    let there = |s: &mut Screen, words: &str| {
        s.types(words);
        s.for_an_agent();
        s.does(InputEvent::KeyDown {
            key: Key::Enter,
            mods: Modifiers::default(),
            repeat: false,
            physical: Default::default(),
        });
        s.frame();
        let last = s.all(".row-mine .bubble, .waits-says").last().copied();
        let last = last.unwrap_or_else(|| panic!("nothing stands there: {}", s.text()));
        assert_eq!(s.window.ui.text_content(last), words);
        let (it, paper) = (s.rect(last), s.rect(s.one(".box")));
        assert!(it[3] > 0.0 && it[1] + it[3] <= paper[1], "{words} at {it:?}, the box at {paper:?}");
        s.does(InputEvent::KeyUp { key: Key::Enter, mods: Modifiers::default(), physical: Default::default() });
        it
    };
    let mut s = Screen::new();
    s.window.ui.set_viewport(1280.0, 600.0, 1.0);
    there(&mut s, "stream 4");
    s.until("its answer", |s| s.says(".answer").len() > 400);
    s.until("it is over", |s| !s.window.nova.desk.paper(thing(s)).works && !s.all(".told").is_empty());
    s.wheel(".talk-scroll", -400.0);
    there(&mut s, "wait");
    assert_eq!(
        s.all(".talk-now").len(),
        1,
        "the line over the box comes a picture after the words, and they go up for it"
    );
    s.until("it works", |s| s.window.nova.desk.button(thing(s)) != Round::Rests);
    let first = there(&mut s, "say And this");
    // It keeps its place in the list when the engine has it. Read it is in the talk, goes up with what comes, and never comes
    // down, moves to another side or goes back.
    let end = std::time::Instant::now() + std::time::Duration::from_millis(500);
    let mut read: Option<[f32; 4]> = None;
    while std::time::Instant::now() < end {
        s.frame();
        let says = |s: &mut Screen, what: &str| {
            s.all(what).into_iter().rfind(|it| s.window.ui.text_content(*it) == "say And this").map(|it| s.rect(it))
        };
        match (says(&mut s, ".row-mine .bubble"), says(&mut s, ".talk-scroll .waits-says")) {
            (Some(now), None) => {
                if let Some(was) = read {
                    assert!(now[1] <= was[1] + 0.6 && (now[0] - was[0]).abs() < 0.6, "{was:?}, then {now:?}");
                }
                read = Some(now);
            }
            (None, Some(now)) => {
                assert!(read.is_none(), "it went back");
                assert!((now[1] - first[1]).abs() < 0.6 && (now[0] - first[0]).abs() < 0.6, "{first:?}, then {now:?}");
            }
            both => panic!("in one place: {both:?}, {}", s.text()),
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut s = messenger();
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    there(&mut s, "say Good");
}

thread_local! { pub(super) static LOOKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

#[test]
fn only_a_link_needs_a_look_for_its_sign() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let row = s.one(".row-answer");
    let win = &mut s.window;
    for (text, looks) in [("[Shop](https://shop.test/)", 1), ("Just words", 0)] {
        super::rows::say(&mut win.ui, row, text, Some(""));
        assert_eq!(win.ui.query_all_in(row, ".link-pic").unwrap().len(), looks);
        LOOKS.set(0);
        super::links::sites(&mut win.ui, &win.nova, row);
        assert_eq!(LOOKS.get(), looks, "{text}");
    }
}

/// Its sign stands before its name and is known last: the name stepped 18 to the right for it.
#[test]
fn a_link_has_its_room_before_its_address_is_there() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let row = s.one(".row-answer");
    for to in ["https://shop.test/a", "src/pay.ts"] {
        let whole = format!("See [the notes]({to}) for more");
        let mut wide = vec![];
        for end in ["See [the notes".len(), "See [the notes](sr".len(), whole.find(" for").unwrap(), whole.len()] {
            super::rows::say(&mut s.window.ui, row, &whole[..end], Some(""));
            s.frame();
            let link = s.part(row, ".link-to");
            wide.push(s.rect(link)[2]);
            assert_eq!(s.window.ui.query_all_in(row, ".link-pic").unwrap().len(), 1);
        }
        assert!(wide.iter().all(|it| (it - wide[0]).abs() < 0.6), "{to}: {wide:?}");
    }
}

/// A long answer that comes in jerks, in a talk of its own: each call draws one picture. By the clock of the pictures, so
/// that a busy computer changes nothing.
fn streams(s: &mut Screen) -> impl FnMut(&mut Screen) + use<> {
    streams_after(s, "Here it is.\n\n")
}

/// The same, once this stands there.
fn streams_after(s: &mut Screen, head: &str) -> impl FnMut(&mut Screen) + use<> {
    hears(s, [Body::Words { text: head.into(), done: false }]);
    let thing = thing(s);
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let text: String = (1..200).map(|n| format!("- **Line {n}** of `an answer`, long enough to break in its middle in a window as narrow as this one is.\n")).collect();
    let pieces: Vec<_> = text.as_bytes().chunks(70).map(|it| String::from_utf8(it.into()).unwrap()).collect();
    let (mut pieces, mut at, mut picture) = (pieces.into_iter(), head.len() as u64, 0);
    move |s| {
        if picture % 12 == 0 {
            let text = pieces.next().unwrap();
            let long = text.len() as u64;
            s.window.nova.hear(nova_desk::HERE, vec![Down::Grow { thing, item, at, text }]);
            at += long;
        }
        picture += 1;
        s.frame();
    }
}

/// Words come, fade in and are drawn in the same thirty pictures a second, and so are the signs, wherever the pictures of the
/// screen lie beside that beat. Only while a light runs or a number rolls there are more. Each word had pictures of its own
/// once: an agent that wrote took all 60 for nothing but that.
#[test]
fn an_agent_that_writes_is_drawn_thirty_times_a_second() {
    const BEAT: f64 = 1000.0 / 30.0;
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.rate.screen = 120.0;
    s.window.ui.set_viewport(1440.0, 2400.0, 1.0);
    hears(&mut s, [Body::Words { text: "Here it is. ".into(), done: false }]);
    let thing = thing(&s);
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let mut at = "Here it is. ".len() as u64;
    s.jump(2.0);
    let mut all = vec![];
    // So far after the beat, of the 8.3 ms between two pictures.
    for beside in [0.0, 0.3, 1.7, 3.4, 6.8] {
        s.frame_at(((s.now / BEAT).floor() + 2.0) * BEAT + beside);
        let (mut drawn, mut calm) = (0, 0);
        for n in 0..300 {
            if n % 12 == 0 {
                let text = String::from("the reader takes a piece at once ");
                let long = text.len() as u64;
                s.window.nova.hear(nova_desk::HERE, vec![Down::Grow { thing, item, at, text }]);
                // As its engine wakes the window.
                s.pictures.invalidate();
                at += long;
            }
            s.frame_at(s.now + 1000.0 / 120.0);
            let light = crate::clock::runs(&s.window.ui) == Some(0.0) || crate::clock::crosses(&mut s.window.ui);
            let rolls = crate::count::rolling(&s.window.ui);
            let draws = s.window.ui.needs_paint();
            if draws {
                s.image();
            }
            // The first half second is still that of what came before.
            if n >= 60 && !light && !rolls {
                calm += 1;
                drawn += usize::from(draws);
            }
        }
        all.push((beside, calm, (drawn as f64 * 120.0 / f64::from(calm)).round()));
    }
    assert!(all.iter().any(|it| it.1 > 100), "a light ran nearly always: {all:?}");
    // The caret blinks twice a second, and once in a while something else comes in for some hundred milliseconds. Words with
    // pictures of their own make 60.
    let right = |most: f64| all.iter().filter(|it| it.1 < 60 || (24.0..=most).contains(&it.2)).count();
    assert!(
        right(34.0) * 2 > all.len() && right(45.0) == all.len(),
        "beside the beat, how many counted, a second: {all:?}"
    );
    s.until("all of it", |s| s.says(".answer").trim_end().ends_with("at once"));
}

/// A picture that comes for something else, as a number at the foot does, looks for no style and no place of a talk anew, also
/// while its last answer is still open. How many of each, and with a word more.
#[test]
fn a_picture_in_which_a_talk_stays_as_it_is_lays_nothing_out() {
    let mut s = talk("say Good");
    s.window.ui.set_viewport(1000.0, 480.0, 1.0);
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let text = "It goes on, and on.\n\n".repeat(30);
    hears(&mut s, [Body::Words { text: text.clone(), done: false }]);
    let thing = thing(&s);
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    s.run(1500.0);
    let mut took = |s: &mut Screen| {
        s.window.ui.take_flush_times();
        s.window.ui.wake_at(s.window.ui.now);
        s.pictures.invalidate();
        s.frame();
        let took = s.window.ui.take_flush_times();
        (took.restyled, took.laid_out)
    };
    let all: Vec<_> = (0..60).map(|_| took(&mut s)).collect();
    // Once a second a clock says something else, and every other second the foot does.
    let still = all.iter().filter(|it| **it == (0, 0)).count();
    assert!(still >= 54, "{still} of 60: {all:?}");
    s.window.nova.hear(nova_desk::HERE, vec![Down::Grow { thing, item, at: text.len() as u64, text: "More ".into() }]);
    let more = (0..30).map(|_| took(&mut s)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    assert!(more.0 > 0 && more.1 > 0, "a word more, and nothing was looked for: {more:?}");
}

thread_local! { pub(super) static SYNCED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

#[test]
fn growing_the_last_answer_does_not_read_the_keys_of_the_earlier_rows() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    SYNCED.set(0);
    hears(&mut s, (0..200).map(|i| Body::Words { text: format!("Part {i}"), done: i != 199 }));
    assert!(SYNCED.get() >= 200);
    let thing = thing(&s);
    let item = s.window.nova.desk.row(thing, 199).unwrap().id.item;
    SYNCED.set(0);
    let grows = Down::Grow { thing, item, at: 8, text: " is here".into() };
    s.window.nova.hear(nova_desk::HERE, vec![Down::Waits(vec![]), grows]);
    s.until("the end", |s| s.says(".answer").contains("Part 199 is here"));
    assert_eq!(SYNCED.get(), 0);
}

#[test]
fn the_still_controls_keep_their_paint_as_an_answer_grows() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let mut next = streams(&mut s);
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    for _ in 0..48 {
        next(&mut s);
    }
    let controls = s.all("#foot-says, .foot-under-box, .writes, .edge-free");
    assert!(!controls.is_empty());
    s.window.ui.scene(&gpu, &mut renderer);
    s.window.ui.take_paint_counts();
    let before = s.says(".answer");
    for _ in 0..12 {
        next(&mut s);
    }
    assert!(s.says(".answer").len() > before.len());
    let held = s.window.ui.scene(&gpu, &mut renderer).command_count();
    let kept = s.window.ui.take_paint_counts().reused;
    // Same picture, but make it paint these parts again.
    for it in controls {
        s.window.ui.set_retention(it, stencil_ui::Retention::NONE);
    }
    let drawn = s.window.ui.scene(&gpu, &mut renderer).command_count();
    assert!(kept > 0 && drawn > held, "{kept} recordings reused, {held} commands with them, {drawn} without");
}

#[test]
fn growing_the_answer_leaves_the_box_alone() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let mut next = streams(&mut s);
    for _ in 0..36 {
        next(&mut s);
    }
    let before = s.says(".answer");
    super::DRAWS.set(0);
    crate::press::LOOKED.set(0);
    for n in 0..120 {
        // The engine says who waits after each letter, also when nobody does and nobody did.
        if n == 40 {
            s.window.nova.hear(nova_desk::HERE, vec![Down::Waits(vec![])]);
        }
        next(&mut s);
    }
    // Each look goes through all that is drawn, and an answer gets long.
    assert_eq!(crate::press::LOOKED.get(), 0);
    assert!(s.says(".answer").len() > before.len());
    assert_eq!(super::DRAWS.get(), 0);
}

/// After a minute of an answer with some code in it, two fifths of what a picture took were looks through all of that answer,
/// for small pages, pictures and what was read, of which it had none.
#[test]
fn an_answer_with_code_in_it_is_not_gone_through_with_each_word() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let mut next = streams_after(&mut s, "So it begins:\n\n```rust\nfn main() {}\n```\n\n");
    for _ in 0..36 {
        next(&mut s);
    }
    let before = s.says(".answer");
    crate::press::LOOKED.set(0);
    for _ in 0..120 {
        next(&mut s);
    }
    assert!(s.says(".answer").len() > before.len());
    assert_eq!(crate::press::LOOKED.get(), 0, "looks through all of it, for ten times that words came");
}

/// One rule that asked each row what stands in it had all of them styled anew, four times in a picture.
#[test]
fn a_row_that_comes_into_sight_leaves_the_others_as_they_are() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    hears(
        &mut s,
        std::array::from_fn::<_, 100, _>(|n| {
            let text = format!("Part {n}.\n\n- One\n- Two\n- Three");
            if n % 2 == 0 {
                Body::Said(Said {
                    by: Who::Me,
                    text,
                    files: vec![],
                    pick: None,
                    sent: Sent::Taken,
                    answers: vec![],
                    left_out: false,
                    chosen: vec![],
                })
            } else {
                Body::Words { text, done: true }
            }
        }),
    );
    for _ in 0..3 {
        s.wheel(".talk-scroll", -500.0);
    }
    s.window.ui.take_flush_times();
    s.wheel(".talk-scroll", -500.0);
    let (styled, all) = (s.window.ui.take_flush_times().restyled, s.all(".talk-rows *").len() as u64);
    assert!(styled > 0 && styled * 2 < all, "{styled} styled of {all}");
}

/// One picture showed other messages in the place of those one read, and in the next all were built again.
#[test]
fn older_messages_leave_the_rows_in_sight_as_they_are() {
    let mut s = Screen::new();
    let lines: Vec<_> = (0..900).map(|n| format!("say Line {n}.")).collect();
    // The newest turn is here whole at once, so what comes later is of the one before it.
    s.does(InputEvent::Text(lines[..880].join("\n")));
    s.key(Key::Enter, Modifiers::default());
    s.until("the first turn", |s| s.says(".answer").contains("Line 879.") && !s.window.nova.desk.paper(thing(s)).works);
    s.does(InputEvent::Text(lines[880..].join("\n") + "\nwait"));
    s.key(Key::Enter, Modifiers::default());
    s.until("the last line", |s| s.says(".answer").contains("Line 899."));
    let mut s = s.again();
    s.until("its end", |s| s.says(".answer").contains("Line 899."));
    s.run(200.0);
    let thing = thing(&s);
    s.wheel(".talk-scroll", -900.0);
    let rows = |s: &mut Screen| {
        s.all(".talk-row").into_iter().map(|it| (it, s.window.ui.text_content(it))).collect::<Vec<_>>()
    };
    let was = rows(&mut s);
    let many = s.window.nova.desk.rows(thing);
    // They are here, and the wheel turns before there is a picture.
    for wait in 0.. {
        if s.window.nova.desk.rows(thing) != many {
            break;
        }
        assert!(wait < 2_000, "no older ones come");
        s.window.nova.act(|d| d.scrolled_up(thing));
        std::thread::sleep(std::time::Duration::from_millis(3));
        s.window.nova.listen();
        s.window.nova.turn();
    }
    for step in 0..2 {
        let at = s.one(".talk-scroll");
        let y = s.window.ui.node(at).scroll.y;
        s.window.ui.set_scroll(at, 0.0, y - 400.0);
        stencil_window::update(&mut s.window, s.now);
        let now = rows(&mut s);
        let stays = was.iter().filter(|it| now.contains(it)).count();
        assert!(was.len() > 20 && stays * 2 > was.len(), "step {step}: of {} rows {stays} stay", was.len());
        s.frame();
    }
}

#[test]
fn who_reads_further_up_is_left_there_while_words_come() {
    let mut s = talk("say Good");
    s.window.ui.set_viewport(1000.0, 522.0, 1.0);
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let (mut next, at) = (streams(&mut s), s.one(".talk-scroll"));
    let stands = |s: &Screen| (s.window.ui.node(at).scroll.y, s.window.ui.max_scroll(at).y);
    let mut until = |s: &mut Screen, most: f32| {
        (0..2_000)
            .find(|_| {
                next(s);
                stands(s).1 > most
            })
            .expect("more words")
    };
    until(&mut s, 400.0);
    let (y, end) = stands(&s);
    assert!(end - y < 40.0, "it does not follow: {} left", end - y);
    s.wheel(".talk-scroll", -300.0);
    let (y, end) = stands(&s);
    assert!(end - y > 100.0);
    until(&mut s, end + 300.0);
    assert!((stands(&s).0 - y).abs() < 1.0, "it moved");
    s.wheel(".talk-scroll", 100_000.0);
    let end = stands(&s).1;
    until(&mut s, end + 300.0);
    let (y, end) = stands(&s);
    assert!(end - y < 40.0, "it does not follow again: {} left", end - y);
}

/// Behind other windows nothing goes on, whenever they come: not the fading of a word and not the way to the end. Seen again
/// it stands at the end at once.
#[test]
fn covered_in_the_middle_of_an_answer_it_stops_where_it_is() {
    let mut s = talk("say Good");
    s.window.ui.set_viewport(1000.0, 500.0, 1.0);
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let (mut next, at) = (streams(&mut s), s.one(".talk-scroll"));
    for moment in 0..20 {
        (0..60 + moment).for_each(|_| next(&mut s));
        s.window.rate.covered = Some(|_| true);
        (0..60)
            .find(|_| {
                next(&mut s);
                s.window.nova.unseen
            })
            .expect("it looks four times a second");
        for picture in 0..40 {
            next(&mut s);
            assert!(!s.window.ui.animating(), "moment {moment}, picture {picture}: something moves for nobody");
        }
        s.window.rate.covered = Some(|_| false);
        s.frame();
        let left = s.window.ui.max_scroll(at).y - s.window.ui.node(at).scroll.y;
        assert!(left < 1.0, "moment {moment}: {left} left to the end");
    }
}

/// The end of the talk goes up with what streams, a bit in each picture. No picture jumps by a line, and none goes back.
#[test]
fn the_talk_glides_along_with_what_streams() {
    let mut s = talk("say Good");
    s.window.ui.set_viewport(1000.0, 480.0, 1.0);
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let (mut next, scroll) = (streams(&mut s), s.one(".talk-scroll"));
    let (mut last, mut steps) = (None, vec![]);
    for _ in 0..600 {
        next(&mut s);
        if s.window.ui.max_scroll(scroll).y > 30.0 {
            let now = s.rect(s.one(".answer"))[1];
            steps.extend(last.replace(now).map(|last: f32| last - now));
        }
    }
    let (most, moved) = (steps.iter().fold(0f32, |a, b| a.max(*b)), steps.iter().filter(|it| **it != 0.0).count());
    assert!(steps.iter().all(|it| *it > -0.6), "back: {steps:?}");
    assert!(steps.iter().sum::<f32>() > 300.0 && moved > 100, "{steps:?}");
    assert!(most < 22.0 / 2.0, "half a line of 22 or more, {most}, in one picture: {steps:?}");
}

/// The first rows of a table are there at once. The page went after them at its full speed from one picture to the next.
///
/// Words leave thirty times a second and a picture comes each 16 ms, so it is the moment that says whether both rows leave with
/// one picture or with two. After 25 pictures it is the same again: each of them is tried here.
/// The page goes the same soft way to 70 dots of new height and to 104, so what its speed changes by is measured against that
/// height. Counted in dots alone the higher one was red, and nobody sees a difference: the curve is the same.
#[test]
fn the_page_sets_out_softly_for_what_is_there_at_once() {
    let mut s = talk("say Good");
    s.window.ui.set_viewport(1000.0, 480.0, 1.0);
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.nova.by_itself();
    let text = "It goes on, and on.\n\n".repeat(30);
    hears(&mut s, [Body::Words { text: text.clone(), done: false }]);
    let (thing, scroll) = (thing(&s), s.one(".talk-scroll"));
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let mut long = text.len() as u64;
    for moment in 0..25 {
        s.run(1500.0);
        while (s.now / 16.0).round() as u64 % 25 != moment {
            s.frame();
        }
        let more = "| Basket | Till |\n|---|---|\n| Bread | 41.97 |\n| Tea | 8.40 |\n\nIt goes on.\n\n";
        s.window.nova.hear(nova_desk::HERE, vec![Down::Grow { thing, item, at: long, text: more.into() }]);
        long += more.len() as u64;
        let stands = |s: &Screen| (s.window.ui.node(scroll).scroll.y, s.window.ui.max_scroll(scroll).y);
        let mut all = vec![stands(&s)];
        for _ in 0..60 {
            s.frame();
            all.push(stands(&s));
        }
        let steps: Vec<_> = all.windows(2).map(|it| it[1].0 - it[0].0).collect();
        let came = all.windows(2).map(|it| it[1].1 - it[0].1).fold(0.0, f32::max);
        let jolt = steps.windows(2).map(|it| (it[1] - it[0]).abs()).fold(0.0, f32::max);
        assert!(steps.iter().sum::<f32>() > 60.0 && steps.iter().all(|it| *it > -0.6), "{moment}: {steps:?}");
        assert!(
            jolt < came * 0.06,
            "{moment}: its speed changes by {jolt} for {came} from one picture to the next: {steps:?}"
        );
    }
}

/// The line of work over the box goes when a turn is over, and under the answer comes what is told of it. What one reads stays
/// where it is: the new line stands in the air that the other left.
#[test]
fn the_end_of_an_answer_moves_nothing_over_it() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 480.0, 1.0);
    s.say(&format!("read a.ts\nsay {}\nhold", "It goes on, and on.\\n\\n".repeat(30)));
    s.until("it holds", |s| s.says(".answer").len() > 300 && s.all(".talk-now").len() == 1);
    s.run(1500.0);
    let answer = s.all(".answer")[0];
    let first = s.rect(answer)[1];
    std::fs::write(s.folder().join("go"), "").unwrap();
    let mut after = 0;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while after < 90 {
        assert!(std::time::Instant::now() < end, "the line does not go");
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let now = s.rect(answer)[1];
        assert!((now - first).abs() < 0.6, "from {first} to {now}");
        after += usize::from(s.all(".talk-now").is_empty());
    }
    let (end, dock) = (s.rect(s.one(".talk-end")), s.rect(s.one(".dock")));
    assert!((end[1] + end[3] - dock[1] - dock[3]).abs() < 40.0 && !s.all(".told").is_empty(), "{end:?} over {dock:?}");
}

/// With a line for the files it does not all fit into that air. Then it sets out with a small step, as always.
#[test]
fn an_answer_that_ends_with_files_does_not_begin_with_a_jump() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 480.0, 1.0);
    s.say(&format!("edit a.ts one\\ntwo\nsay {}\nhold", "It goes on, and on.\\n\\n".repeat(30)));
    s.until("it holds", |s| s.says(".answer").len() > 300 && s.all(".talk-now").len() == 1);
    s.run(1500.0);
    let answer = s.all(".answer")[0];
    let mut all = vec![s.rect(answer)[1]];
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it is over", |s| s.all(".talk-now").is_empty());
    all.extend((0..60).map(|_| (s.frame(), s.rect(answer)[1]).1));
    let steps: Vec<_> = all.windows(2).map(|two| two[0] - two[1]).collect();
    // The first step is a ninth of the 36 that the line leaves.
    assert!(all[0] - all[60] > 2.0 && steps.iter().all(|it| (-0.6..=4.0).contains(it)), "{steps:?}");
}

/// Thoughts, steps, files and words: whatever folds when it is over, what one reads goes up in small steps or stays.
#[test]
fn a_turn_of_everything_ends_without_a_jump() {
    for (wide, high) in [(860.0, 600.0), (1440.0, 900.0)] {
        for many in [2, 30] {
            let mut s = Screen::new();
            s.window.ui.set_viewport(wide, high, 1.0);
            s.say(&format!(
                "think First the till, then the prices.\nread src/pay.ts\nran cargo test => 12 passed\nsay I looked.\nthink Now the page.\nedit a.ts one\\ntwo\nedit b.ts one\\ntwo\nsay {}\nhold",
                "It goes on, and on.\\n\\n".repeat(many)
            ));
            s.until("it holds", |s| {
                s.all(".answer p").iter().filter(|it| s.window.ui.text_content(**it).contains("goes on")).count()
                    == many
                    && s.all(".talk-now").len() == 1
            });
            s.run(1500.0);
            let last = |s: &mut Screen| s.rect(*s.all(".answer p").last().unwrap())[1];
            let mut all = vec![last(&mut s)];
            std::fs::write(s.folder().join("go"), "").unwrap();
            for _ in 0..2000 {
                s.frame();
                all.push(last(&mut s));
                if s.all(".talk-now").is_empty() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert!(s.all(".talk-now").is_empty(), "it never ends");
            all.extend((0..240).map(|_| (s.frame(), last(&mut s)).1));
            let steps: Vec<_> = all.windows(2).map(|two| two[0] - two[1]).filter(|it| it.abs() > 0.01).collect();
            // Its work goes into its line now, and in a talk that does not fill its page the words go up for that: in one
            // movement, which begins and ends softly, and no part of it in one picture.
            let (all, most) = (steps.iter().sum::<f32>(), steps.iter().copied().fold(0.0, f32::max));
            assert!(
                steps.iter().all(|it| *it >= -0.6) && most <= f32::max(12.0, all * 0.4),
                "{many} at {wide}: {steps:?}"
            );
        }
    }
}

/// Who opens a session that asks sees what the question is about, and not only half of it behind the question.
#[test]
fn who_comes_to_a_question_sees_the_last_words_over_it() {
    let mut s = talk(&format!("say Before it{}\nchoose Left, Right", "\\n\\nAnd more".repeat(40)));
    s.until("a question", |s| !s.all(".question").is_empty() && s.says(".answer").contains("And more"));
    let asks = thing(&s);
    s.press("#new-tab");
    s.run(400.0);
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(asks)));
    s.until("it is there", |s| !s.all(".question").is_empty() && !s.all(".answer p").is_empty());
    s.run(600.0);
    let last = s.rect(*s.all(".answer p").last().unwrap());
    let question = s.rect(s.one(".question"));
    let room = question[1] - last[1] - last[3];
    assert!((16.0..60.0).contains(&room), "{last:?} over {question:?}");
}

/// Questions and answers of Nova's own talk: what belongs together is nearer than what comes next, and all of it has one edge.
#[test]
fn in_novas_talk_an_answer_is_nearer_to_its_question_than_to_the_next_one() {
    let mut s = messenger();
    // What its real turn still sends would take the place of what is made up here.
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ended = || Body::Ended(Ended { why: Why::Done, took: 42_000, ..Ended::default() });
    let said = |text: &str| {
        Body::Said(Said {
            by: Who::Me,
            text: text.into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    hears(&mut s, [said("One?"), words("First."), ended(), said("Two?"), words("Second."), ended()]);
    let mut all: Vec<_> = s.all(".bubble").into_iter().map(|it| s.rect(it)).collect();
    all.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let gaps: Vec<_> = all.windows(2).map(|it| it[1][1] - it[0][1] - it[0][3]).collect();
    assert_eq!(gaps.len(), 3, "{all:?}");
    assert!(gaps[0] <= 14.0 && gaps[2] <= 14.0, "{gaps:?}");
    assert!((2.0 * gaps[0]..=40.0).contains(&gaps[1]), "{gaps:?}");
    // Plain answers have no sign at their end (decided 56): there the sign to copy it stands first.
    assert!(s.all(".told-end").is_empty());
    let [told, answer] =
        [".row-newest .told-copy", ".row-newest .answer p"].map(|it| s.rect(*s.all(it).last().unwrap()));
    assert!((told[0] + 4.0 - answer[0]).abs() < 1.0, "{told:?} under {answer:?}");
}

/// A key moves nothing, but this comes by itself: also while one types the box grows for it, and does not jump.
#[test]
fn a_question_grows_out_of_the_box_also_while_one_types() {
    let mut s = talk(&format!("say Before it{}\nhold\nchoose Left, Right", "\\n\\nAnd more".repeat(40)));
    s.until("an answer", |s| s.says(".answer").contains("Before it"));
    s.reads_all();
    s.types("half a tho");
    s.run(600.0);
    let answer = s.all(".answer")[0];
    let stood = s.rect(answer)[1];
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("a question", |s| !s.all(".question").is_empty());
    let mut high = vec![];
    for _ in 0..30 {
        assert_eq!(s.rect(answer)[1], stood, "the talk goes down for the question that is not measured yet");
        high.push(s.rect(s.one(".question"))[3]);
        s.frame();
    }
    high.dedup();
    assert!(high.len() > 4 && high.is_sorted(), "{high:?}");
}

/// "At the end nothing folds. It folds when the person goes on: with their next message all of the turn before goes into its one
/// line. And when they come back later from elsewhere it is folded already" (LEAD, 30 December, #730). Until then it was put away
/// right when it ended.
#[test]
fn steps_are_put_away_when_the_person_goes_on() {
    let mut s = talk("ran cargo test => 12 passed\nread src/pay.ts\nsay Done");
    s.until("it is over", |s| s.says(".answer").contains("Done") && !s.window.nova.desk.paper(thing(s)).works);
    s.run(600.0);
    assert_eq!((s.all(":is(.told-quiet, .told-now)").len(), s.all(".took").len()), (2, 0), "{}", s.text());
    s.window.ui.set_viewport(1000.0, 480.0, 1.0);
    let long: String = (1..40).map(|n| format!("Line {n}.\\n\\n")).collect();
    s.say(&format!("read a.ts\nread b.ts\nsay {long}\nhold"));
    s.until("a long one", |s| s.says(".answer").contains("Line 39"));
    // The talk goes up for the last words before it stands.
    s.run(600.0);
    let last = s.rect(*s.all(".answer p").last().unwrap())[1];
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it is over", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.run(600.0);
    assert_eq!(s.rect(*s.all(".answer p").last().unwrap())[1], last, "nothing moves for that");
    s.wheel(".talk-scroll", -100_000.0);
    s.run(600.0);
    // The one that counts and the last step (99, #743).
    assert_eq!(
        (s.all(":is(.told-quiet, .told-now)").len(), s.all(".took").len()),
        (2, 1),
        "only the turn before: {}",
        s.text()
    );
    later(&mut s);
    s.wheel(".talk-scroll", -100_000.0);
    s.run(600.0);
    assert_eq!((s.all(".in-story").len(), s.all(".took").len()), (0, 2), "one comes back: {}", s.text());
}

/// Drawn smaller the box is no lower than it was: nothing comes down after it.
#[test]
fn another_size_is_whole_with_its_first_picture() {
    let mut s = talk("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello") && !s.window.nova.desk.paper(thing(s)).works);
    s.run(1500.0);
    for step in [-1, -1, 1, 1, 1, -1] {
        s.window.nova.act(move |d| d.resize(step));
        s.frame();
        s.frame();
        let at = |s: &mut Screen| [".talk-end", ".answer", ".dock"].map(|it| s.rect(s.one(it)));
        let first = at(&mut s);
        s.run(600.0);
        assert_eq!(first, at(&mut s), "after {step}");
    }
}

/// While it comes an answer only grows, whatever its last line turns out to be: nothing over it goes up and down.
#[test]
fn an_answer_never_gets_lower_while_it_comes() {
    let text = "It is **kept in one place** and `Since` says where.\n\n## What was wrong\n\nThere are three:\n\n- the reader, which takes a piece as soon as it is there and never waits for another one that may come later\n- the row\n  1. found once\n  2. and kept\n\n```rust\nfn gather() {\n    all.push(more);\n}\n```\n\n> Nobody asked for it.\n\n| Part | Before | After |\n|---|---:|---:|\n| reader | 4.2 ms | 0.3 ms |\n| row | 1.1 ms | 0.1 ms |\n\n---\n\n1. First [the notes](notes.md)\n2. Then the rest.\n\nI would do the reader first.";
    let mut s = talk("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    let row = s.one(".row-answer");
    let doc = &mut s.window.ui;
    let at = doc.create(stencil_ui::Tag::Div);
    doc.append(row, at);
    let (mut high, mut lower) = (0.0, vec![]);
    for end in (1..=text.len()).filter(|end| text.is_char_boundary(*end)) {
        super::rows::say(doc, at, &text[..end], (end < text.len()).then_some(""));
        let now = doc.rect(at).raw().h;
        if now < high - 0.6 {
            lower.push((high - now, &text[text.floor_char_boundary(end.saturating_sub(24))..end]));
        }
        high = now;
    }
    assert!(lower.is_empty(), "{lower:#?}");
}

/// The first picture was late: the rows at the beginning were built and then those at the end, and all of them were gone through
/// for the air over the box.
#[test]
fn a_long_talk_opens_at_its_end_with_no_more_work_than_a_short_one() {
    fn opens<const MANY: usize>() -> u64 {
        let mut s = talk("say Good");
        s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
        hears(
            &mut s,
            std::array::from_fn::<_, MANY, _>(|n| {
                let text = format!(
                    "Part {n} takes a piece as soon as it is there.\n\n- **One** more `line` of it\n- The second\n\nTwo things had to change for that."
                );
                if n % 2 == 0 {
                    Body::Said(Said {
                        by: Who::Me,
                        text: format!("And number {n}?"),
                        files: vec![],
                        pick: None,
                        sent: Sent::Taken,
                        answers: vec![],
                        left_out: false,
                        chosen: vec![],
                    })
                } else {
                    Body::Words { text, done: true }
                }
            }),
        );
        s.press("#new-tab");
        s.run(600.0);
        let (x, y) = s.middle(s.one(".tab:not(.on)"));
        let (pointer, mods, button) = (Default::default(), Modifiers::default(), PointerButton::Primary);
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.run(600.0);
        s.window.ui.take_flush_times();
        s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        s.frame();
        assert!(s.says(".answer").contains(&format!("Part {}", MANY - 1)), "its end is there in the first picture");
        let work = s.window.ui.take_flush_times().laid_out;
        let air = |what: &str| {
            s.all(what).iter().filter(|it| s.window.ui.node(**it).style().computed.var("--air").is_some()).count()
        };
        assert_eq!((air(".talk-end"), air(".talk-row")), (1, 0), "how high the box is concerns no row");
        work
    }
    let (short, long) = (opens::<18>(), opens::<100>());
    println!("{short} boxes laid out for a short talk, {long} for a long one");
    assert!(long * 4 < short * 5, "{short} boxes laid out for a short talk, {long} for a long one");
}

/// A window full of rows was made to find out that one long answer fills it: 42 ms at each change of tab.
#[test]
fn a_talk_of_many_long_messages_opens_as_quickly_as_one_with_few() {
    let work = |many: usize, pasted: bool| {
        let mut s = talk("say Good");
        // Of what is pasted the agent makes nothing.
        let more = if pasted {
            "\ncalled One more line of it".repeat(60)
        } else {
            format!("\\n\\n{}", "- **One** more `line` of it\\n".repeat(60))
        };
        for n in 0..many {
            s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
            s.say(&format!("say Part {n}{more}"));
            s.until("the answer", |s| s.each(".answer").iter().any(|it| it.starts_with(&format!("Part {n}"))));
        }
        s.press("#new-tab");
        s.types("Half a sentence");
        s.press(".tab:not(.on)");
        // The engine can say something meanwhile, which is more work.
        let opens = |_: usize| {
            s.press(".tab:not(.on)");
            s.run(300.0);
            s.window.ui.take_flush_times();
            s.press(".tab:not(.on)");
            s.run(300.0);
            assert!(s.says(".answer").contains(&format!("Part {}", many - 1)));
            s.window.ui.take_flush_times().laid_out
        };
        (0..3).map(opens).min().unwrap()
    };
    // What is in sight, and as much above it.
    for pasted in [false, true] {
        // Of a pasted one only its beginning is seen, so it takes ten of them to fill that.
        let (some, many) = (work(if pasted { 10 } else { 3 }, pasted), work(if pasted { 20 } else { 12 }, pasted));
        assert!(many * 4 < some * 5, "pasted {pasted}: {some} boxes laid out, and then {many}");
    }
}

/// It was gone for a sixth of a second, until the words before it had left.
#[test]
fn what_is_said_while_words_stream_never_goes_away_again() {
    let mut s = talk("stream 3");
    s.until("words", |s| s.says(".answer").len() > 100);
    s.say("say And this");
    let end = std::time::Instant::now() + std::time::Duration::from_millis(600);
    while std::time::Instant::now() < end {
        // A pending bubble gives way to its transcript row without a gap or a second copy.
        let there =
            s.each(".row-mine .bubble, .talk-scroll .waits-says").iter().filter(|it| *it == "say And this").count();
        assert_eq!(there, 1, "{}", s.text());
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Four columns of numbers have room, and stand still.
#[test]
fn a_longer_number_further_down_moves_no_column() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    for (wide, high) in [(1440.0, 900.0), (860.0, 900.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        let row = s.one(".row-answer");
        let first = "| Basket | Till | Before | Now |\n|---|---|---|---|\n| Bread | 41.97 | 41.96 | 41.97 |\n";
        let mut places = vec![];
        for text in [first.to_owned(), format!("{first}| A week | 1,203.55 | 1,203.52 | 1,203.55 |\n")] {
            super::rows::say(&mut s.window.ui, row, &text, Some(""));
            s.frame();
            let cells = s.window.ui.query_all_in(row, "th").unwrap();
            places.push(cells.into_iter().map(|it| s.rect(it)).map(|it| it[0] + it[2]).collect::<Vec<_>>());
        }
        let moved = places[0].iter().zip(&places[1]).map(|it| (it.0 - it.1).abs()).fold(0.0, f32::max);
        assert!(places[0].len() == 4 && moved < 0.6, "{wide}: by {moved}: {places:?}");
    }
}

/// Words that come in one row of a table move no other. A column only gets wider, and what waits says so before the row is
/// there. All of it is as wide as the talk at the most, and when the answer is over nothing changes.
#[test]
fn a_table_stands_still_while_it_is_written() {
    // Its first row says how its columns stand, so it comes with it.
    let head = "Kinds of bread:\n\n| Name | Flour | Good with |\n|---|---|---|\n| Rye | Rye | Smoked fish, pickled herring or a sharp cheese from the hills |\n";
    let rows = "| Whole wheat loaf | White wheat flour with eggs and butter, often a little yogurt | Jam |\n| Pita | `spelt` | Chopped salad |\n";
    let text = format!("{head}{rows}\nThat is all.");
    for wide in [420.0, 1280.0] {
        let mut s = talk("say Good");
        s.until("an answer", |s| s.says(".answer").contains("Good"));
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(100.0);
        let row = s.one(".row-answer");
        let doc = &mut s.window.ui;
        let at = doc.create(Tag::Div);
        doc.append(row, at);
        let (mut was, mut steps) = (vec![], 0);
        for end in (head.len()..=text.len()).chain([text.len()]) {
            let waits = &text[end..(end + 150).min(text.len())];
            super::rows::say(doc, at, &text[..end], (end < text.len()).then_some(waits));
            let now: Vec<_> = doc
                .query_all_in(at, "th")
                .unwrap()
                .into_iter()
                .map(|it| doc.rect(it).raw())
                .map(|it| [it.x, it.w])
                .collect();
            let (room, table) = (doc.rect(at).raw(), doc.rect(doc.query_all_in(at, "tr").unwrap()[0]).raw());
            assert!(now.len() == 3 && table.x + table.w <= room.x + room.w + 0.6, "{table:?} in {room:?}");
            steps += usize::from(!was.is_empty() && was != now);
            was = now;
        }
        assert!(steps <= 1, "{steps} times the columns moved, {wide} wide");
        let cells = |doc: &mut stencil_ui::Document, n: usize| {
            doc.query_all_in(at, &format!("tr > :nth-child({n})"))
                .unwrap()
                .into_iter()
                .map(|it| doc.rect(it).raw().x)
                .collect::<Vec<_>>()
        };
        for n in 1..=3 {
            let all = cells(doc, n);
            assert!(all.len() == 4 && all.iter().all(|x| (x - all[0]).abs() < 0.6), "column {n} at {all:?}");
        }
    }
}

/// A streamed table at the very start of an answer keeps every column wide enough for short values like `240` or `31/100`.
#[test]
fn a_streamed_table_at_start_keeps_short_cells_on_one_line() {
    for (name, text) in [
        (
            "customers",
            "| Channel | New customers | Share of total |\n|---|---:|---:|\n| Search | 240 | 48% |\n| Referrals | 145 | 29% |\n| Social media | 75 | 15% |\n| Local ads | 40 | 8% |\n| **Total** | **500** | **100%** |\n\nSearch brought in nearly half.",
        ),
        (
            "fractions",
            "| Category | Fraction of drive |\n|---|---|\n| Photos | 23/50 |\n| Videos | 31/100 |\n| Backups | 3/20 |\n| Apps | 2/25 |\n\nTogether they add up.",
        ),
    ] {
        let mut s = talk("say Good");
        s.until("an answer", |s| s.says(".answer").contains("Good"));
        s.window.ui.set_viewport(900.0, 820.0, 1.0);
        s.run(100.0);
        let row = s.one(".row-answer");
        let doc = &mut s.window.ui;
        let at = doc.create(Tag::Div);
        doc.append(row, at);
        for end in (1..=text.len()).step_by(7).chain([text.len()]) {
            let waits = &text[end..(end + 20).min(text.len())];
            super::rows::say(doc, at, &text[..end], (end < text.len()).then_some(waits));
        }
        super::rows::say(doc, at, text, None);
        s.run(100.0);
        let doc = &mut s.window.ui;
        let tbl = doc.query_all_in(at, ".tbl").unwrap()[0];
        let style = doc.attr(tbl, "style").and_then(|v| v.text()).map(|v| v.into_owned());
        let cells: Vec<_> = doc
            .query_all_in(at, "td")
            .unwrap()
            .into_iter()
            .map(|it| (doc.text_content(it), doc.rect(it).raw()))
            .collect();
        let tall: Vec<_> = cells.iter().filter(|(_, r)| r.h > 38.0).collect();
        assert!(
            tall.is_empty(),
            "{name}: wrapped cells {tall:?}, tbl={:?}, style={style:?}, all={cells:?}",
            doc.rect(tbl).raw()
        );
    }
}

/// "November" has eight letters as "sixtieth" has, and is wider.
#[test]
fn a_table_breaks_no_word() {
    let mut s = talk(
        "say So:\\n\\n| Month | Sold |\\n|---|---|\\n| October | 41 |\\n| November | 58 |\\n| Summary | 99 |\\n\\nThat is all.",
    );
    s.until("the table", |s| s.says(".answer").contains("That is all."));
    let high: Vec<_> = s.all(".answer td").into_iter().map(|it| s.rect(it)[3]).collect();
    assert_eq!(high, [34.0; 6]);
}

/// A diagram is there with its first whole line and grows with each one, and nobody sees a gap, a line of its words, or it move
/// when its end comes. What stands over it stays.
#[test]
fn a_diagram_grows_while_it_is_written() {
    let mut s = talk("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    let row = s.one(".row-answer");
    let text = "**How** an order goes:\n\n```mermaid\nflowchart TD\n  A[Shop] --> B[Till]\n  subgraph Kitchen\n    B --> C[Oven]\n    C --> D[Shelf]\n  end\n  D --> E[Door]\n```\n\nThat is all.";
    let at = s.window.ui.create(Tag::Div);
    s.window.ui.append(row, at);
    let seen = |s: &mut Screen| -> Vec<[f32; 4]> {
        let all = s.window.ui.query_all_in(at, ".answer > .md:not(.draws) .mfig-body > svg").unwrap();
        // The talk itself follows its end.
        let top = s.rect(at)[1];
        all.into_iter().map(|it| s.rect(it)).map(|it| [it[0], it[1] - top, it[2], it[3]]).collect()
    };
    let (mut was, mut grew) = (Vec::<[f32; 4]>::new(), 0);
    let whole = text.rfind("```").unwrap();
    for end in 1..=text.len() {
        let live = end < text.len();
        super::rows::say(&mut s.window.ui, at, &text[..end], live.then_some(&text[end..(end + 20).min(text.len())]));
        s.frame();
        assert!(
            end <= whole || s.all(".draws").is_empty(),
            "its fence is laid out as a part of it: {:?}",
            &text[whole..end]
        );
        let mut now = seen(&mut s);
        assert!(
            now.len() <= 1 && (was.is_empty() || !now.is_empty()),
            "{was:?} was there, and now {now:?} after {:?}",
            &text[..end]
        );
        if text[..end].ends_with('\n') {
            s.until("it is laid out", |s| s.all(".draws").is_empty());
            now = seen(&mut s);
        }
        if let ([was], [now]) = (&was[..], &now[..]) {
            assert!(now[3] >= was[3] && now[1] == was[1], "from {was:?} to {now:?} after {:?}", &text[..end]);
            grew += usize::from(now[3] > was[3]);
        }
        was = now;
        let says = s.window.ui.text_content(at);
        assert!(!says.contains("flowchart TD") && !says.contains('`'), "{says}");
    }
    let body = s.window.ui.query_all_in(at, ".mfig-body").unwrap()[0];
    let heard = s.window.ui.attr(body, "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap();
    assert!(heard.contains("Shop to Till") && heard.contains("D to Door"), "{heard}");
    assert!(was.len() == 1 && grew >= 3, "it grew {grew} times: {was:?}");
}

#[test]
fn model_names_draw_both_unicode_hyphens_without_changing_the_text() {
    let names = ["GPT-6.2 Sol", "GPT\u{2010}6.2 Sol", "GPT\u{2011}6.2 Sol"];
    let lines = names.map(|name| format!("{name} and `{name}`")).join("\\n\\n");
    let mut s = talk(&format!("say {lines}"));
    s.until("all three names", |s| s.all(".answer .md p").len() == 3 && s.window.nova.desk.running().is_empty());
    s.run(400.0);
    s.shot("hyphens");
    let image = s.image();
    let mut ink = vec![];
    for (row, name) in s.all(".answer .md p").into_iter().zip(names) {
        assert_eq!(s.window.ui.text_content(row), format!("{name} and {name}"));
        let [x, y, w, h] = s.rect(row).map(|v| (v * s.window.ui.scale).round() as usize);
        let pixels = (y..y + h).map(|line| &image.pixels[line * image.width as usize + x..][..w]);
        ink.push(pixels.flatten().filter(|p| p.0[0] > 140).count());
    }
    assert!(ink[0] > 80 && ink.iter().all(|n| n.abs_diff(ink[0]) <= 4), "same visible names: {ink:?}");
}

#[test]
fn answer_text_and_controls_keep_the_composer_edges() {
    let mut s = talk("say Ready");
    s.until("ready", |s| s.says(".answer").contains("Ready") && s.window.nova.desk.running().is_empty());
    let long = "OrderNumber".repeat(23);
    let text = format!(
        "# {long}\n\nHere are the results.\n\n- {long}\n\n> {long}\n\n```rust\n{long}\n```\n\n{}",
        include_str!("answers/02-six-columns.md")
    );
    hears(&mut s, [Body::Words { text, done: true }]);
    for width in [1800.0, 1440.0, 900.0, 480.0] {
        s.window.ui.set_viewport(width, 1000.0, 1.0);
        s.run(350.0);
        let [x, _, w, _] = s.rect(s.one(".box"));
        let [left, _, column, _] = s.rect(s.one(".answer"));
        assert!(left >= x && left + column <= x + w && column <= 776.5);
        for selector in [
            ".answer h1",
            ".answer .md p",
            ".answer .md ul",
            ".answer blockquote",
            ".answer .code",
            ".answer .code-head",
            ".answer .tbl",
        ] {
            let nodes = s.all(selector);
            assert!(!nodes.is_empty(), "{selector}");
            for node in nodes {
                let [a, _, b, _] = s.rect(node);
                assert!(
                    a >= left - 0.5 && a + b <= left + column + 0.5,
                    "{selector} {a} + {b} in {left} + {column} at {width}"
                );
            }
        }
        assert!(s.window.ui.max_scroll(s.one(".answer .code pre")).x > 1.0);
        s.shot(&format!("measure-{width}"));
    }
}

#[test]
fn diagram_actions_stay_with_the_picture_inside_the_composer_edges() {
    let mut s = talk(
        "say The order:\\n\\n```mermaid\\nflowchart TD\\nA[Order received] --> B[Check the stock] --> C{Enough stock?}\\nC --> D[Send the order]\\n```",
    );
    s.until("the chart", |s| !s.all(".answer .mfig-body > svg").is_empty() && s.window.nova.desk.running().is_empty());
    for width in [1800.0, 1440.0, 900.0, 480.0, 1280.0] {
        s.window.ui.set_viewport(width, 800.0, 1.0);
        if width == 1280.0 {
            s.window.nova.act(|d| d.split(nova_desk::Side::Right)).unwrap();
        }
        s.run(400.0);
        let svg = s.one(".answer .mfig-body > svg");
        s.over(svg);
        s.run(300.0);
        s.shot(&format!("flow-{width}"));
        let pane = s.one(".pane:has(.answer)");
        let [x, _, w, _] = s.rect(s.window.ui.query_all_in(pane, ".box").unwrap()[0]);
        let [a, _, b, _] = s.rect(s.one(".answer .mfig-head"));
        let [chart, _, size, _] = s.rect(svg);
        assert!(
            a >= x && a + b <= x + w && a <= chart + size + 24.0,
            "controls {a} + {b}, diagram {chart} + {size}, box {x} + {w}"
        );
        assert_eq!(s.all(".mfig-head button").len(), 3);
        let [left, _, column, _] = s.rect(s.one(".answer"));
        assert!(
            (chart + size / 2.0 - left - column / 2.0).abs() <= 1.0,
            "diagram {chart} + {size}, column {left} + {column} at {width}"
        );
        assert!(a >= chart + size, "controls {a} overlap a short diagram {chart} + {size} at {width}");
    }
}

/// A diagram scrolls within the answer even when there is spare room beside it.
#[test]
fn a_wide_diagram_can_still_be_read() {
    let lines: String = (0..10).map(|i| format!("  Person{i}->>Person{}: hands over the bread\\n", i + 1)).collect();
    let mut s = talk(&format!("say So:\\n\\n```mermaid\\nsequenceDiagram\\n{lines}```\\n\\nThat is all."));
    s.until("it is drawn", |s| {
        !s.all(".answer .mfig-body > svg").is_empty()
            && s.all(".draws").is_empty()
            && s.window.nova.desk.running().is_empty()
    });
    let heard = s
        .window
        .ui
        .attr(s.one(".answer .mfig-body"), "aria-label")
        .and_then(|it| Some(it.text()?.into_owned()))
        .unwrap();
    assert!(
        heard.contains("Person0 to Person1") && heard.contains("hands over the bread") && heard.chars().count() <= 320,
        "{heard}"
    );
    for view in [1440.0, 900.0] {
        s.window.ui.set_viewport(view, 900.0, 1.0);
        s.run(200.0);
        let (svg, room) = (s.one(".answer .mfig-body > svg"), s.one(".answer .mfig-body"));
        let (is, by_itself, wide) = (s.rect(svg)[2], s.window.ui.node(svg).intrinsic.unwrap().w, s.rect(room));
        assert!(by_itself > 1500.0 && is >= by_itself * 0.74, "{is} wide, and {by_itself} by itself");
        assert!(s.window.ui.max_scroll(room).x > 1.0 && wide[0] + wide[2] <= view - 8.0, "{wide:?} in {view}");
        assert_eq!(wide[2], s.rect(s.one(".answer"))[2], "{wide:?} in {view}");
        assert!((s.rect(svg)[0] - wide[0]).abs() <= 1.0, "the first participant must be reachable at {view}");
        let [x, _, w, _] = s.rect(s.one(".box"));
        assert!(wide[0] >= x && wide[0] + wide[2] <= x + w, "{wide:?} outside {x} + {w}");
    }
}

/// The last column of four is in sight in a small window as in a wide one, also when it was wide or small before.
#[test]
fn every_column_of_a_table_can_be_reached_at_every_width() {
    let mut s =
        talk(&format!("say {}", std::fs::read_to_string("src/talk/answers/16-bread.md").unwrap().replace('\n', "\\n")));
    s.until("the table", |s| s.says(".answer").contains("your kitchen") && s.window.nova.desk.running().is_empty());
    for view in [1440.0, 420.0, 900.0, 420.0] {
        s.window.ui.set_viewport(view, 900.0, 1.0);
        s.run(300.0);
        let table = s.one(".answer .tbl");
        let (pane, more) = (s.rect(s.one(".talk")), s.window.ui.max_scroll(table).x);
        let all: Vec<_> = s.all(".answer tr:last-child > td").into_iter().map(|it| s.rect(it)).collect();
        let last = *all.last().unwrap();
        assert!(last[2] > 0.0 && last[0] + last[2] <= pane[0] + pane[2] + 0.6, "{last:?} in {pane:?} at {view}");
        assert!(more <= 1.0, "{more} to go at {view}");
        assert_eq!(last[1] > all[0][1] + 1.0, view == 420.0, "under each other only in a small one: {all:?} at {view}");
    }
}

/// The parts of a diagram are as large from the first one on, and no larger than the words around it.
#[test]
fn a_diagram_has_one_size_from_its_first_line_to_its_last() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 900.0, 1.0);
    let body = s.window.ui.body();
    let doc = &mut s.window.ui;
    let at = doc.create(Tag::Div);
    doc.set_style(at, "position: absolute; top: 0; left: 0; width: 566px");
    doc.append(body, at);
    let text = "So:\n\n```mermaid\nsequenceDiagram\n  participant S as Shop\n  participant Q as Queue\n  participant B as Bank\n  participant K as Kitchen\n  participant R as Rider\n  S->>Q: order\n```\n\nThat is all.";
    let mut sizes = vec![];
    for (end, _) in text.match_indices('\n').skip(4).chain([(text.len(), "")]) {
        let live = end < text.len();
        super::rows::say(&mut s.window.ui, at, &text[..(end + 1).min(text.len())], live.then_some(""));
        s.until("it is laid out", |s| s.all(".draws, .mmd-wait").is_empty());
        s.run(100.0);
        if let [svg] = s.all(".answer .mfig-body > svg")[..] {
            sizes.push(s.rect(svg)[2] / s.window.ui.node(svg).intrinsic.unwrap().w);
        }
    }
    // Its letters are 16 by themselves.
    assert!(sizes.len() > 5 && sizes.iter().all(|it| (it - sizes[0]).abs() < 0.06 && *it < 0.85), "{sizes:?}");
}

/// A press opens a diagram over the window. The wheel brings what is under the pointer nearer, the keys move it, and Escape
/// closes it and nothing else.
#[test]
fn a_diagram_is_seen_large_on_a_press() {
    let mut s = talk("say So:\\n\\n```mermaid\\nflowchart TD\\n  A[Shop] --> B[Oven]\\n```\\n\\nThat is all.");
    s.until("it is drawn", |s| {
        !s.all(".answer .mfig-body > svg").is_empty()
            && s.all(".draws").is_empty()
            && s.window.nova.desk.running().is_empty()
    });
    s.run(300.0);
    let heard =
        s.window.ui.attr(s.one(".talk .mfig-body"), "aria-label").and_then(|it| Some(it.text()?.into_owned())).unwrap();
    assert!(heard.contains("Shop to Oven"), "{heard}");
    let small = s.rect(s.one(".talk .mfig-body > svg"));
    s.press(".talk .mfig-body");
    s.until("it is large", |s| !s.all(".seen-large .mfig-body > svg").is_empty());
    s.run(300.0);
    let svg = s.one(".seen-large .mfig-body > svg");
    let was = s.rect(svg);
    assert!(was[3] > small[3] * 1.5, "{was:?} was {small:?}");
    s.wheel(".large-room", -300.0);
    s.run(100.0);
    let near = s.rect(svg);
    assert!(near[2] > was[2] * 1.3, "{near:?} was {was:?}");
    assert!((near[0] + near[2] / 2.0 - was[0] - was[2] / 2.0).abs() < 1.0, "what is under the pointer stays there");
    s.key(Key::Right, Modifiers::default());
    s.run(100.0);
    assert!(s.rect(svg)[0] < near[0] - 10.0, "to the right of it: {:?} was {near:?}", s.rect(svg));
    s.key(Key::Char('0'), Modifiers::default());
    s.run(100.0);
    assert!((s.rect(svg)[2] - was[2]).abs() < 1.0, "whole again");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert!(s.all(".seen-large").is_empty() && s.all(".talk").len() == 1);
}

/// Words lie on no card, and a command breaks between its words, so that no line ends half empty before it.
#[test]
fn a_command_goes_on_in_the_next_line_and_a_list_has_air_under_it() {
    let mut s = talk(
        "say When the machine is back up again run `sudo systemctl is-active bakery-of-the-corner.service` and look.",
    );
    s.until("it rests", |s| s.says(".answer").contains("and look") && !s.window.nova.desk.paper(thing(s)).works);
    let answer = s.one(".answer");
    s.window.ui.set_style(answer, "width: 400px");
    s.run(200.0);
    let [code, words] = [".answer code", ".answer p"].map(|it| s.rect(s.one(it)));
    assert!(code[1] < words[1] + 21.0 && code[3] > 30.0, "{code:?} in {words:?}");
    hears(&mut s, session("Good.", true));
    let (card, next) = (s.rect(s.one(".card")), s.rect(*s.all(".answer").last().unwrap()));
    assert!(next[1] - card[1] - card[3] >= 14.0, "{card:?} and then {next:?}");
}

/// What nobody can draw stands there in its words, as code does.
#[test]
fn a_diagram_that_cannot_be_drawn_shows_its_words() {
    let mut s = talk("say So:\\n\\n```mermaid\\nflowchart TD\\n  A --> --> [\\n```\\n\\nThat is all.");
    s.until("its words", |s| s.says(".answer .mmd-fallback").contains("A --> --> ["));
    assert_eq!(s.all(".mfig-body > svg").len(), 0);
}

/// Each word fades in from when it came, however often its line is made anew, and says what it said. Not with less motion.
#[test]
fn new_words_fade_in() {
    let mut s = talk("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    let row = s.one(".row-answer");
    let text = "The first words, then **some that stand out** and `code` in the middle.\n\nThen the last ones.";
    for less in [false, true] {
        s.window.ui.reduced_motion = less;
        let at = s.window.ui.create(Tag::Div);
        s.window.ui.append(row, at);
        let mut most = 0;
        for end in (1..text.len()).step_by(6).chain([text.len()]) {
            super::rows::say(&mut s.window.ui, at, &text[..end], Some(""));
            s.frame();
            most = most.max(s.window.ui.query_all_in(at, ".comes").unwrap().len());
        }
        assert_eq!(most > 3, !less, "{most} words fade");
        assert_eq!(
            s.window.ui.text_content(at).replace('\n', ""),
            "The first words, then some that stand out and code in the middle.Then the last ones."
        );
        // Later ones do not make those fade again that are there.
        s.run(400.0);
        super::rows::say(&mut s.window.ui, at, &format!("{text} One"), Some(""));
        let new: Vec<_> = s
            .window
            .ui
            .query_all_in(at, ".md:last-child .comes")
            .unwrap()
            .into_iter()
            .map(|it| s.window.ui.text_content(it))
            .collect();
        assert_eq!(new, if less { vec![] } else { vec![" One"] });
        s.window.ui.remove(at);
    }
}

/// The same command again is one more step under the one before, which keeps its place. Opened when it is over, both stand there as they
/// did (#755, number 182). Until 0.0.14 they were "Ran the tests 2 times".
#[test]
fn what_a_step_says_stays_where_it_is_when_it_is_done_again() {
    let mut s = talk("ran npm test => 12 passed\nhold\nran npm test => 12 passed\nsay Done");
    s.until("once", |s| s.says(".told-now:not(.bye)").contains("Run tests"));
    s.run(500.0);
    let once = s.rect(s.one(".told-does"));
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("again", |s| s.says(".answer").contains("Done"));
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.run(500.0);
    // Each of both is a step with what came of it (#755, number 182).
    let both = vec!["Run tests12 passed".to_owned(); 2];
    assert_eq!((s.each(".told-does"), s.all(".told-quiet").len()), (both.clone(), 0));
    assert_eq!(s.rect(s.all(".told-does")[0]), once, "it keeps its place");
    later(&mut s);
    s.press(".took");
    s.run(400.0);
    assert_eq!((s.each(".told-does"), s.all(".told-quiet").len()), (both, 0), "and that is what one finds");
    let line = s.all(".told-does")[1];
    let first = [line, s.all(".told-does .told-result")[1]].map(|it| s.rect(it));
    s.press_with(line, PointerButton::Primary);
    s.run(300.0);
    let now = [line, s.all(".told-does .told-result")[1]].map(|it| s.rect(it));
    assert_eq!(now, first, "nothing in it moves as it opens");
}

/// With each word all of the code was made anew: 300 lines took 30 ms, and a picture has 8.
#[test]
fn a_word_in_long_code_makes_only_its_last_lines_anew() {
    let mut s = talk("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    let row = s.one(".row-answer");
    let doc = &mut s.window.ui;
    let [room, at] = [row; 2].map(|_| doc.create(Tag::Div));
    doc.set_style(room, "height: 600px; overflow: auto");
    doc.append(row, room);
    doc.append(room, at);
    let all = |doc: &stencil_ui::Document, what| doc.query_all_in(at, what).unwrap();
    let text = |lines: usize| {
        "Here:\n\n```rust\n".to_owned() + &(0..lines).map(|n| format!("    all.push({n});\n")).collect::<String>()
    };
    let mut work = |lines: usize| {
        // It comes, and the end of it is in sight.
        for n in (0..=lines).step_by(10) {
            super::rows::say(doc, at, &text(n), Some(""));
            let most = doc.max_scroll(room).y;
            doc.set_scroll(room, 0.0, most);
            doc.rect(at);
        }
        let there = all(doc, "pre span");
        super::rows::say(doc, at, &(text(lines) + "    all"), Some(""));
        doc.rect(at);
        let anew = all(doc, "pre span").into_iter().filter(|it| !there.contains(it)).count();
        let below = |doc: &mut stencil_ui::Document, it| doc.rect(it).raw().y - doc.rect(at).raw().y;
        let was = all(doc, ".code-on").get(3).map(|it| below(doc, *it));
        // Once more follows, or it is over, it is one piece, with one button that copies it. Line 256 is where it was, so who
        // reads there goes on reading.
        let whole = text(lines) + "    all\n```\n\nDone.";
        for live in [true, false] {
            super::rows::say(doc, at, &whole, live.then_some(""));
            assert_eq!(all(doc, ".code").len(), 1, "{live}");
            assert!(whole.contains(doc.text_content(all(doc, "pre")[0]).trim()));
            let now = was.map(|_| below(doc, all(doc, ".md-lines")[4]));
            assert!(
                now.zip(was).is_none_or(|(now, was)| (now - was).abs() < 0.6),
                "{live}: line 256 went from {was:?} to {now:?}"
            );
        }
        (anew, was.is_some())
    };
    let ((some, _), (many, read)) = (work(50), work(400));
    assert!(some > 0 && many < some * 2, "a word makes {some} lines anew of 50, and {many} of 400");
    assert!(read, "line 256 was not looked at");
}

/// What stands in it and where, from top to bottom. The words that fade in stand in spans of their own.
fn looks(doc: &mut stencil_ui::Document, at: NodeId, top: f32, all: &mut Vec<String>) {
    for it in doc.children(at).to_vec() {
        if doc.node(it).is_text() || doc.has_class(it, "comes") {
            continue;
        }
        let r = doc.rect(it).raw();
        let is = ["leads", "titled", "to-do", "tasks", "task", "done", "even", "broad", "md-recs", "sorts", "printed"];
        let is: Vec<_> = is.into_iter().filter(|class| doc.has_class(it, class)).collect();
        // What is not seen has no place.
        let place = if r.w * r.h == 0.0 { [0.0; 4] } else { [r.x, r.y - top, r.w, r.h] };
        let place = place.map(|it| (it * 2.0).round() / 2.0);
        all.push(format!("{:?} {is:?} {place:?} {:?}", doc.node(it).tag(), doc.text_content(it)));
        looks(doc, it, top, all);
    }
}

/// An answer comes in parts, each in a place of its own, and how far two things stand from each other goes by what both are. In
/// every step it stands there as one that was there at once: the line under a heading was 12 further down until one came back.
#[test]
fn an_answer_that_comes_in_steps_stands_as_one_that_was_there_at_once() {
    let all = "# Tea in winter\n\n**Green** sold best, as `sales.csv` says.\n\n## Why\n\n### What they say\n\nIt is warm.\n\n\
        **Next steps**\n\n**More** of it is on its way.\n\nThen:\n\n- Fewer cups\n- **More** sugar\n\n**Cups** stay.\n\n\
        > So it is.\n\n---\n\n**Prices**\n\n#### In March\n\n| Kind | Sold |\n|---|---|\n| Green | 41 |\n\nThat is all.";
    let mut s = talk("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    s.window.ui.set_viewport(900.0, 4000.0, 1.0);
    let row = s.window.ui.body();
    let doc = &mut s.window.ui;
    let mut place = |doc: &mut stencil_ui::Document| {
        let at = doc.create(Tag::Div);
        doc.set_style(at, "position: absolute; top: 0; left: 0; width: 566px");
        doc.append(row, at);
        at
    };
    let grows = place(doc);
    for end in (1..all.len()).step_by(3).chain([all.len(), all.len() + 1]) {
        let text = &all[..end.min(all.len())];
        super::rows::say(doc, grows, text, (end <= all.len()).then_some(""));
        let (from, last) = nova_desk::words::on_its_way(text);
        let once = place(doc);
        super::rows::say(doc, once, &format!("{}{last}", &text[..from]), None);
        let [is, would] = [grows, once].map(|at| {
            let (top, mut all) = (doc.rect(at).raw().y, vec![]);
            // What they are in is no part of the answer.
            for part in doc.query_all_in(at, ".answer > .md").unwrap() {
                looks(doc, part, top, &mut all);
            }
            all
        });
        let other = is.iter().zip(&would).find(|(a, b)| a != b);
        assert!(other.is_none() && is.len() == would.len(), "at {end}: {other:#?}\n{text}");
        doc.remove(once);
    }
}

/// Of a long list or table only its end is made anew with each word. After every step it stands there as one that was made as a
/// whole: the same things, words, numbers and places, also where a mark opens, air comes between two, or something else follows.
#[test]
fn a_long_list_or_table_that_grows_is_as_one_made_at_once() {
    let many = |from: usize, to: usize, it: &dyn Fn(usize) -> String| (from..to).map(it).collect::<String>();
    let rows = |to| many(1, to, &|n| format!("| {n} | The *till* | was read `once` | {} |\n", n * 20));
    let texts = [
        ("list", many(1, 14, &|n| format!("- **Part {n}** of the `till` was read, see https://example.com/{n}\n"))),
        ("numbers", many(1, 14, &|n| format!("{n}. Read **part {n}** again\n")) + "\nThat is all."),
        ("from 7", many(7, 14, &|n| format!("{n}. Read part {n} again\n"))),
        ("all one", many(1, 13, &|n| format!("1. Read part {n} again\n"))),
        ("code", many(1, 12, &|n| format!("{n}. Do this:\n   ```sh\n   cargo run {n}\n\n   ls\n   ```\n"))),
        ("inside", many(1, 9, &|n| format!("- Part {n}\n  - its *first*\n  - its second\n"))),
        ("tasks", many(1, 9, &|n| format!("- [{}] Part {n}\n", if n % 2 == 0 { "x" } else { " " }))),
        ("air", many(1, 9, &|n| format!("{n}. Part {n}\n\n   It waits.\n\n"))),
        ("late air", many(1, 7, &|n| format!("- Part {n}\n")) + "\n- Part 7\n- Part 8\n"),
        ("another", many(1, 7, &|n| format!("- Part {n}\n")) + "* Star\n* Star two\n"),
        ("lazy", many(1, 7, &|n| format!("- Part {n}\n")) + "goes on here\n- Part 8\n"),
        ("rule", many(1, 7, &|n| format!("- Part {n}\n")) + "- - -\n\nMore.\n"),
        ("table", format!("Bread:\n\n| No | What | How | Much |\n|---|---|---|---|\n{}\nThat is all.", rows(12))),
        (
            "wide cell",
            format!(
                "| No | What | How | Much |\n|---|---|---|---|\n{}| 9 | {} | a | 3 |\n",
                rows(8),
                "long words ".repeat(9)
            ),
        ),
        (
            "two",
            format!("| A | B |\n|---|---|\n| 1 | 2 |\n\n| No | What | How | Much |\n|---|---|---|---|\n{}", rows(9)),
        ),
        (
            "prose",
            format!(
                "| No | What | How | Much |\n|---|---|---|---|\n{}| 9 | {} | {} | 3 |\n",
                rows(7),
                "so ".repeat(60),
                "it ".repeat(60)
            ),
        ),
    ];
    let mut s = talk("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    // All of it is in sight: what is not has no size.
    s.window.ui.set_viewport(900.0, 4000.0, 1.0);
    let row = s.window.ui.body();
    const PLACE: &str = "position: absolute; top: 0; left: 0; width: 566px";
    for (name, text) in texts {
        let doc = &mut s.window.ui;
        let grows = doc.create(Tag::Div);
        doc.set_style(grows, PLACE);
        doc.append(row, grows);
        let mut kept = 0;
        for end in (1..text.len()).step_by(5).chain([text.len()]).filter(|it| text.is_char_boundary(*it)) {
            let waits = &text[end..(end + 40).min(text.len())];
            let first = doc.query_all_in(grows, "li, td").unwrap().first().copied();
            super::rows::say(doc, grows, &text[..end], Some(waits));
            kept +=
                usize::from(first.is_some() && doc.query_all_in(grows, "li, td").unwrap().first().copied() == first);
            let once = doc.create(Tag::Div);
            doc.set_style(once, PLACE);
            doc.append(row, once);
            super::rows::say(doc, once, &text[..end], Some(waits));
            doc.rect(grows);
            let [mut is, mut would] = [vec![], vec![]];
            for (at, all) in [(grows, &mut is), (once, &mut would)] {
                let top = doc.rect(at).raw().y;
                looks(doc, at, top, all);
            }
            let other = is.iter().zip(&would).find(|(a, b)| a != b);
            assert!(other.is_none() && is.len() == would.len(), "{name} at {end}: {other:#?}\n{}", &text[..end]);
            doc.remove(once);
        }
        assert!(kept > 5 || matches!(name, "lazy" | "another"), "{name}: made as a whole each time");
        doc.remove(grows);
    }
}

/// A list of 200 things took 30 ms with each word, and a picture has 8.
#[test]
fn a_word_in_a_long_list_or_table_makes_only_its_end_anew() {
    let mut s = talk("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    let row = s.one(".row-answer");
    let doc = &mut s.window.ui;
    let kinds: [(&str, &str, fn(usize) -> String); 3] = [
        ("", "- And", |n| format!("- **Part {n}** of the `till` was read\n")),
        ("| No | What |\n|---|---|\n", "| 7 | And", |n| format!("| {n} | was `read` |\n")),
        ("", "7. And", |n| format!("{n}. Do this:\n     ```sh\n     cargo run {n}\n     ```\n")),
    ];
    for (head, begins, makes) in kinds {
        let mut anew = |many: usize| {
            let at = doc.create(Tag::Div);
            doc.append(row, at);
            let text = head.to_owned() + &(1..=many).map(makes).collect::<String>() + begins;
            super::rows::say(doc, at, &text, Some(""));
            let there = doc.query_all_in(at, "*").unwrap();
            for more in [" one", " one `two`", " one `two` three, and"] {
                super::rows::say(doc, at, &(text.clone() + more), Some(""));
            }
            let new = doc.query_all_in(at, "*").unwrap().into_iter().filter(|it| !there.contains(it)).count();
            doc.remove(at);
            new
        };
        let (some, many) = (anew(20), anew(200));
        assert!(
            some > 0 && many <= some + 2,
            "{begins}: a word makes {some} parts anew of 20 things, and {many} of 200"
        );
    }
}

/// Who reads in the middle of long code goes on reading there when it becomes one piece: in no picture does the line move.
#[test]
fn who_reads_in_long_code_stays_there_when_it_is_whole() {
    let code = |lines: usize| {
        "Here:\n\n```rust\n".to_owned() + &(0..lines).map(|n| format!("    all.push({n});\n")).collect::<String>()
    };
    for up in [-8000.0, -4000.0] {
        let mut s = talk("say Good");
        s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
        s.window.ui.set_viewport(1000.0, 600.0, 1.0);
        let (it, id) = (thing(&s), ItemId::new());
        let hear = |s: &mut Screen, rev, text, done| {
            let item =
                Item { id, thing: it, n: 9, rev, at: 9, run: None, stands: None, body: Body::Words { text, done } };
            s.window.nova.act(|d| {
                d.hear(nova_desk::HERE, Down::Items { thing: it, rev, items: vec![item], older: None, anew: false })
            });
        };
        for n in 1..=40 {
            hear(&mut s, 50 + n, code(n as usize * 10), false);
            s.frame();
        }
        assert_eq!(s.all(".answer .code-on").len(), 6);
        s.wheel(".talk-scroll", up);
        s.run(600.0);
        // What is out of sight has no place.
        let scroll = s.one(".talk-scroll");
        let (from, all) = (top(&mut s, scroll), s.all(".answer pre span"));
        let line = all
            .into_iter()
            .find(|it| (150.0..180.0).contains(&(s.window.ui.rect(*it).raw().y - from)))
            .expect("a line in sight");
        let (is, was) = (s.window.ui.text_content(line), top(&mut s, line));
        assert!(is.contains("all.push(") && is.lines().count() == 1, "{is}");
        let place = |s: &mut Screen| {
            let at = s.all(".answer pre span").into_iter().find(|it| s.window.ui.text_content(*it) == is).unwrap();
            top(s, at)
        };
        for (rev, done) in [(91, false), (92, true)] {
            hear(&mut s, rev, code(400) + "```\n\nDone.", done);
            for picture in 0..20 {
                s.frame();
                assert_eq!(s.all(".answer .code").len(), 1);
                let now = place(&mut s);
                assert!((now - was).abs() < 0.6, "picture {picture}, {done}: {is} went from {was} to {now}");
            }
        }
    }
}

/// A line with room under it stays under the pointer in every picture, whatever it opens, so that the same press again closes
/// it and hits nothing else. At the end of a talk the whole of it went up by as much as was opened.
#[test]
fn what_one_presses_stays_under_the_pointer() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 800.0, 1.0);
    let rests = |s: &Screen, answers| s.all(".answer").len() == answers && !s.window.nova.desk.paper(thing(s)).works;
    s.say(&format!("say {}", "Before it.\\n\\n".repeat(12)));
    s.until("the first is over", |s| rests(s, 1));
    s.say(&format!(
        "read src/pay.ts\nran npm test => 12 passed\nedit src/lib.rs pub fn pay() {{}}\nsay {}",
        "It goes on.\\n\\n".repeat(4)
    ));
    s.until("it is over", |s| rests(s, 2));
    comes_back(&mut s);
    s.run(1200.0);
    let line = s.one(".took");
    let (was, (x, y)) = (s.rect(line)[1], s.middle(line));
    for opens in [true, false, true, false] {
        s.press_at(x, y, PointerButton::Primary);
        for picture in 0..60 {
            let now = s.rect(line)[1];
            assert!((now - was).abs() < 0.6, "picture {picture}, opens: {opens}, from {was} to {now}");
            s.frame();
        }
        assert_eq!(!s.all(".in-story").is_empty(), opens);
    }
    let scroll = s.one(".talk-scroll");
    let most = s.window.ui.max_scroll(scroll).y;
    assert!(most > 100.0 && most - s.window.ui.node(scroll).scroll.y < 1.0, "the end is followed again");
}

/// Where these stand in each of so many pictures, 120 a second: how far down, and how high.
fn ways(s: &mut Screen, many: usize, all: &[NodeId]) -> Vec<Vec<[f32; 2]>> {
    let picture = |s: &mut Screen| {
        s.moment();
        all.iter().map(|it| s.window.ui.rect_now(*it).raw()).map(|it| [it.y, it.h]).collect()
    };
    (0..many).map(|_| picture(s)).collect()
}

/// "Drop downs and everything should be smooth as well." In a talk of ten thousand a step opens and closes a bit in each
/// picture, turns round where it is, and nothing over it moves by a hair. The rows out of sight have no part in it.
#[test]
fn a_step_unrolls_in_a_talk_of_ten_thousand_and_what_one_reads_stands_still() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(1000.0, 900.0, 1.0);
    let call = |n: usize| {
        Body::Call(Call {
            tool: Tool::Run,
            target: format!("make {n}"),
            out: (1..12).map(|n| format!("Line {n}\n")).collect(),
            state: nova_model::CallState::Done,
            ..Call::default()
        })
    };
    let words = |n: usize| Body::Words { text: format!("Thought {n}"), done: true };
    hears(&mut s, (0..10_000).map(|n| if n % 2 == 1 { call(n) } else { words(n) }));
    s.wheel(".talk-scroll", -900.0);
    s.run(600.0);
    // What was done before the newest part is shut (99, #743): three that stand together are opened.
    let mut shut: Vec<_> = s.all(".told-chapter").into_iter().map(|it| (s.rect(it)[1], it)).collect();
    shut.retain(|it| it.0 > 150.0 && it.0 < 400.0);
    shut.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, it) in shut.into_iter().take(3) {
        s.press_with(it, PointerButton::Primary);
        s.run(400.0);
    }
    s.over_nothing();
    let mut lines: Vec<_> = s.all(".told-does").into_iter().map(|it| (s.rect(it)[1], it)).collect();
    lines.retain(|it| it.0 > 150.0 && it.0 < 600.0);
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let [above, line, below] = [0, 1, 2].map(|n| lines[n].1);
    let place = s
        .window
        .ui
        .closest(line, ".told-now")
        .and_then(|it| s.window.ui.query_all_in(it, ".rolls").ok()?.pop())
        .unwrap();
    let all = [above, line, below, place];
    let rests = ways(&mut s, 1, &all).remove(0);
    let (x, y) = s.middle(line);
    SYNCED.set(0);
    let press = |s: &mut Screen| {
        let (button, pointer, mods) = (PointerButton::Primary, Default::default(), Modifiers::default());
        s.does(stencil_ui::InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
        s.does(stencil_ui::InputEvent::PointerUp { x, y, button, pointer, mods });
    };
    press(&mut s);
    let opens = [vec![rests.clone()], ways(&mut s, 36, &all)].concat();
    press(&mut s);
    let closes = [vec![opens[36].clone()], ways(&mut s, 36, &all)].concat();
    let whole = opens[36][3][1];
    assert!(whole > 150.0, "{whole}");
    for (says, way) in [("opens", &opens), ("closes", &closes)] {
        println!("{says}: {:?}", way.iter().map(|it| it[3][1].round()).collect::<Vec<_>>());
        for two in way.windows(2) {
            let [was, now] = [&two[0], &two[1]];
            assert!((0..2).all(|n| (now[n][0] - rests[n][0]).abs() < 0.6), "{says}: what one reads went to {now:?}");
            assert!((now[3][1] - was[3][1]).abs() < whole * 0.4, "{says} in a jump: {was:?} {now:?}");
            let along = (now[2][0] - was[2][0]) - (now[3][1] - was[3][1]);
            assert!(along.abs() < 1.1, "{says}: what is below goes along: {was:?} {now:?}");
        }
        assert!(way.windows(2).filter(|it| it[0][3][1] != it[1][3][1]).count() > 8, "{says} on its way");
    }
    assert!(closes[36][3][1] < 0.6 && s.all(".told-came").is_empty());
    // Half way back, and again.
    press(&mut s);
    let mut way = ways(&mut s, 5, &all);
    for _ in 0..2 {
        press(&mut s);
        way.extend(ways(&mut s, 5, &all));
    }
    let high: Vec<_> = way.iter().map(|it| it[3][1]).collect();
    println!("turns: {high:?}");
    assert!(high[4] > high[9] && high[9] < high[14] && high.windows(2).all(|it| (it[1] - it[0]).abs() < whole * 0.4));
    s.run(400.0);
    let list = s.window.ui.query_all(".talk-rows").unwrap()[0];
    assert!(s.window.ui.children(list).len() < 200, "only what is near is there");
}

/// The line of a turn opens: its steps are rows of their own. They come out from under it, and the answer goes down with their
/// edge and up again, also turned round half way.
#[test]
fn the_steps_of_a_turn_come_out_from_under_its_line_and_the_answer_goes_along() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 1000.0, 1.0);
    s.say("read src/pay.ts\nran npm test => 12 passed\nedit src/lib.rs pub fn pay() {}\nsay It goes on.");
    s.until("it is over", |s| s.says(".answer").contains("goes on") && !s.window.nova.desk.paper(thing(s)).works);
    comes_back(&mut s);
    s.run(1200.0);
    // The answer may be drawn anew when the rows over it change, so it is looked for in each picture.
    let ways = |s: &mut Screen, many: usize| {
        let picture = |s: &mut Screen| {
            s.moment();
            [".took", ".answer"].map(|it| s.window.ui.rect_now(s.one(it)).raw()).map(|it| [it.y, it.h])
        };
        (0..many).map(|_| picture(s)).collect::<Vec<_>>()
    };
    let rests = ways(&mut s, 1).remove(0);
    s.tap(".took");
    let opens = [vec![rests], ways(&mut s, 36)].concat();
    let far = opens[36][1][0] - rests[1][0];
    s.tap(".took");
    let closes = [vec![opens[36]], ways(&mut s, 36)].concat();
    assert!(far > 50.0 && (closes[36][1][0] - rests[1][0]).abs() < 0.6, "{opens:?} {closes:?}");
    for way in [&opens, &closes] {
        println!("answer: {:?}", way.iter().map(|it| it[1][0].round()).collect::<Vec<_>>());
        assert!(way.iter().all(|it| (it[0][0] - rests[0][0]).abs() < 0.6), "the line stands: {way:?}");
        assert!(way.windows(2).all(|it| (it[1][1][0] - it[0][1][0]).abs() < far * 0.4), "no jump: {way:?}");
        assert!(way.windows(2).filter(|it| (it[1][1][0] - it[0][1][0]).abs() > 0.05).count() > 8, "{way:?}");
    }
    s.tap(".took");
    let there = ways(&mut s, 5);
    s.tap(".took");
    let back = ways(&mut s, 5);
    let jump = (back[0][1][0] - there[4][1][0]).abs();
    assert!(jump < far * 0.4 && back[4][1][0] < there[4][1][0], "{there:?} {back:?}");
}

/// Right over the box nothing of it could be seen. There the line goes up for three lines of what it opened, at once and no
/// further. Closed again it is back where it was, and the end is followed.
#[test]
fn what_is_opened_at_the_end_comes_into_sight_under_its_line() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(1000.0, 480.0, 1.0);
    let thoughts = |n| if n == 13 { (1..60).map(|n| format!("Line {n}\n")).collect() } else { format!("Thought {n}") };
    let said = |n| {
        if n % 2 == 1 {
            Body::Call(Call {
                tool: Tool::Run,
                target: format!("make {n}"),
                out: thoughts(n),
                state: nova_model::CallState::Done,
                ..Call::default()
            })
        } else {
            Body::Words { text: thoughts(n), done: true }
        }
    };
    hears(&mut s, std::array::from_fn::<_, 15, _>(said));
    s.run(800.0);
    let (line, scroll) = (*s.all(".told-does").last().unwrap(), s.one(".talk-scroll"));
    let (at, end, top) = (s.rect(line)[1], s.window.ui.max_scroll(scroll).y, s.rect(scroll)[1]);
    assert!(end > 0.0 && at > top + 80.0, "{at} below {top}, {end} to scroll");
    s.press_with(line, PointerButton::Primary);
    let now = s.rect(line)[1];
    let shows = s.rect(s.one(".dock"))[1] - s.rect(s.one(".told-came"))[1];
    assert!(now <= at && shows > 24.0 && shows < 96.0, "from {at} to {now}, {shows} of it is seen");
    s.run(800.0);
    assert_eq!(s.rect(line)[1], now);
    s.press_with(line, PointerButton::Primary);
    s.run(800.0);
    assert!(s.all(".told-came").is_empty(), "it is shut");
    assert!(s.window.ui.max_scroll(scroll).y - s.window.ui.node(scroll).scroll.y < 1.0, "and one is back at the end");
    let body = Body::Words { text: "One more.\n\n".repeat(12), done: true };
    let item = Item { id: ItemId::new(), thing: thing(&s), n: 16, rev: 51, at: 16, run: None, stands: None, body };
    let down = Down::Items { thing: item.thing, rev: 51, items: vec![item], older: None, anew: false };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
    s.run(1500.0);
    let most = s.window.ui.max_scroll(scroll).y;
    assert!(most > end + 100.0 && most - s.window.ui.node(scroll).scroll.y < 1.0, "the end is not followed");
}

/// The line that one presses stays where it is, also when it was cut at the upper end: at the end of the talk and further up.
#[test]
fn a_line_at_the_upper_edge_is_not_pushed_out_by_what_it_opens() {
    let is_over = |high: f32| {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1000.0, high, 1.0);
        s.say(&format!(
            "read src/pay.ts\nran npm test => 12 passed\nedit src/lib.rs pub fn pay() {{}}\nsay {}",
            "It goes on.\\n\\n".repeat(30)
        ));
        s.until("it is over", |s| s.says(".answer").len() > 300 && !s.window.nova.desk.paper(thing(s)).works);
        s.run(1200.0);
        comes_back(&mut s);
        s
    };
    for up in [false, true] {
        // Room for the wheel between the head and the box, which has a line under it.
        let mut s = is_over(522.0);
        // It is drawn only near the eye.
        s.wheel(".talk-scroll", -100_000.0);
        let (scroll, top) = (s.one(".talk-scroll"), s.rect(s.one(".talk-scroll"))[1]);
        let cut = s.window.ui.node(scroll).scroll.y + s.rect(s.one(".took"))[1] - top + 6.0;
        if up {
            s.wheel(".talk-scroll", cut - s.window.ui.node(scroll).scroll.y);
        } else {
            s = is_over(522.0 + s.window.ui.max_scroll(scroll).y - cut);
        }
        s.run(600.0);
        let scroll = s.one(".talk-scroll");
        let line = s.one(".took");
        let was = s.rect(line)[1];
        assert!(was < top && was > top - 12.0, "{was} is not cut at {top}");
        s.press_with(line, PointerButton::Primary);
        s.run(600.0);
        let (now, step) = (s.rect(line)[1], s.rect(s.all(".in-story")[0])[1]);
        assert!(
            (now - was).abs() < 0.6 && step > now,
            "further up: {up}, from {was} to {now} below {top}, a step at {step}"
        );
        s.press_with(line, PointerButton::Primary);
        s.run(1200.0);
        let left = s.window.ui.max_scroll(scroll).y - s.window.ui.node(scroll).scroll.y;
        assert_eq!(left < 1.0, !up, "{left} to the end");
    }
}

/// Further up a round button leads back to what is said now. Until one presses it nothing moves there.
#[test]
fn a_button_leads_to_the_end_and_is_there_only_further_up() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 500.0, 1.0);
    s.say("stream 5\nhold\nstream 2\nsay The very end");
    s.until("its answer", |s| s.says(".answer").len() > 900);
    let at = s.one(".talk-scroll");
    let stands = |s: &Screen| (s.window.ui.node(at).scroll.y, s.window.ui.max_scroll(at).y);
    let shown = |s: &Screen| !s.all(".looks-up .to-end").is_empty();
    // On a busy computer the last words are still on their way here.
    s.until("the end, and no button", |s| {
        let (y, end) = stands(s);
        end - y < 1.0 && !shown(s)
    });
    let (_, end) = stands(&s);
    s.wheel(".talk-scroll", -300.0);
    s.run(400.0);
    let (y, _) = stands(&s);
    assert!(shown(&s) && end - y > 200.0, "{y} of {end}");
    let (it, paper) = (s.rect(s.one(".to-end")), s.rect(s.one(".box")));
    assert!(
        it[1] + it[3] <= paper[1] && (it[0] + it[2] / 2.0 - paper[0] - paper[2] / 2.0).abs() < 1.0,
        "{it:?} over {paper:?}"
    );
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("the rest of it", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.run(400.0);
    assert!((stands(&s).0 - y).abs() < 1.0 && shown(&s), "it moved from {y} to {:?}", stands(&s));
    s.press(".to-end");
    let mut last = stands(&s).0;
    for _ in 0..45 {
        s.frame();
        let now = stands(&s).0;
        assert!(now >= last - 0.6, "back from {last} to {now}");
        last = now;
    }
    let (y, end) = stands(&s);
    assert!(end - y < 1.0 && !shown(&s), "{y} of {end}");
    s.types("more");
    assert_eq!(s.window.nova.desk.paper(thing(&s)).text, "more", "and one writes on");
}

/// While words stream only who goes up leaves the end. A finger that rests or goes down does not.
#[test]
fn only_who_scrolls_up_leaves_the_end() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 480.0, 1.0);
    s.say("stream 6");
    let at = s.one(".talk-scroll");
    s.until("more than fits", |s| s.window.ui.max_scroll(at).y > 60.0);
    for _ in 0..40 {
        s.wheel(".talk-scroll", 3.0);
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.run(600.0);
    assert!(s.window.ui.max_scroll(at).y - s.window.ui.node(at).scroll.y < 1.0);
}

/// Also when something above grows in the very moment of the wheel, which moves the talk by itself.
#[test]
fn who_scrolls_up_while_something_above_grows_is_not_pulled_back() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(1000.0, 480.0, 1.0);
    hears(
        &mut s,
        std::array::from_fn::<_, 14, _>(|n| Body::Words { text: format!("Thought {n}.\n\nIt goes on."), done: true }),
    );
    let scroll = s.one(".talk-scroll");
    let (top, rests) = (s.rect(scroll)[1], s.window.ui.node(scroll).scroll.y);
    let above = s.all(".answer").into_iter().filter(|it| s.window.ui.rect(*it).raw().y + 60.0 < top).count() - 2;
    let (it, first) = (thing(&s), s.window.ui.text_content(s.all(".answer")[above]));
    let row = (0..14).find(|n| first.contains(&format!("Thought {n}."))).unwrap();
    let id = s.window.nova.desk.row(it, row).unwrap().id.item;
    let body = Body::Words { text: "It grew.\n\n".repeat(6), done: true };
    let item = Item { id, thing: it, n: row as u64 + 1, rev: 51, at: 1, run: None, stands: None, body };
    s.window.nova.act(|d| {
        d.hear(nova_desk::HERE, Down::Items { thing: it, rev: 51, items: vec![item], older: None, anew: false })
    });
    s.frame();
    assert!(s.window.ui.node(scroll).scroll.y > rests + 50.0, "nothing moved by itself");
    s.wheel(".talk-scroll", -200.0);
    let y = s.window.ui.node(scroll).scroll.y;
    s.run(600.0);
    let now = s.window.ui.node(scroll).scroll.y;
    assert!((now - y).abs() < 1.0 && s.window.ui.max_scroll(scroll).y - now > 150.0, "from {y} to {now}");
}

/// "Thoughts stream whole, quiet and grey, in their place between the steps" (LEAD, 30 December, #730). Each was one line with its
/// first sentence, and all of them in one line under "Thought for 2 s" before that.
#[test]
fn thoughts_stand_whole_between_the_steps_where_they_were_thought() {
    let mut s = talk("think The tests call it again.\nhold");
    s.until("what it thinks now", |s| s.says(".talk-now").contains("Thinking"));
    assert!(s.all(".work-line").is_empty(), "{}", s.text());
    s.press(".talk-runs");
    s.until("its thought", |s| s.says(".prints-out") == "The tests call it again.");
    s.key(Key::Escape, Modifiers::default());
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    let thought = |text: &str| Body::Thought { text: text.into(), took: Some(1200) };
    let call = |target: &str| {
        Body::Call(Call {
            tool: Tool::Read,
            target: target.into(),
            state: nova_model::CallState::Done,
            ..Default::default()
        })
    };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let turn = || {
        [
            thought("The tests call it again."),
            call("a.rs"),
            thought("Then it is the reader. It asks twice."),
            call("c.rs"),
            thought("**Hm**\n\nHm."),
            call("b.rs"),
            words("It is the reader."),
        ]
    };
    let thinks = ["The tests call it again.", "Then it is the reader. It asks twice.", "HmHm."];
    hears(&mut s, turn());
    // The last three steps stand there. With the fourth comes the line that counts, and it has all of them where they were thought.
    assert_eq!(s.each(":is(.told-thinks, .told-what)"), ["Read a.rs", "Read c.rs", "Read b.rs"]);
    hears(&mut s, turn().into_iter().take(6).chain([call("d.rs"), words("It is the reader.")]));
    // It has its place when the first of them has stood for a second.
    crate::nova::WALL.set(Some(crate::nova::now() + 2_000));
    s.run(300.0);
    s.press(".told-quiet");
    s.run(400.0);
    assert_eq!(
        s.each(":is(.told-thinks, .told-what)"),
        [thinks[0], "Read a.rs", thinks[1], "Read c.rs", thinks[2], "Read b.rs", "Read d.rs"]
    );
    // And in a turn that was put away and is opened.
    hears_over(&mut s, turn());
    assert_eq!(s.each(".told-thinks").concat(), thinks.concat(), "{}", s.text());
}

/// The count at the end of a row is whole at every width. It stands behind the words, and they fade before it. The step has
/// a count of its own: of one that only went well ("exit 0") the row says nothing.
#[test]
fn a_row_is_never_wider_than_the_talk_and_its_count_is_whole() {
    let mut s = talk(
        "ran find . -name a-file-with-a-very-long-name-that-nobody-reads-to-its-end-in-a-narrow-window -print -exec wc -l => 1 passed\nsay I look.",
    );
    s.until("it rests", |s| s.says(".answer").contains("I look") && !s.window.nova.desk.paper(thing(s)).works);
    later(&mut s);
    s.press(".took");
    s.until("the step", |s| s.says(".told-does .told-result") == "1 passed");
    let mut wide = vec![];
    for width in [1440.0, 900.0, 640.0, 420.0] {
        s.window.ui.set_viewport(width, 800.0, 1.0);
        s.run(300.0);
        let [row, thing, count] = [".talk-row.row-live", ".told-what", ".told-does .told-result"].map(|it| s.one(it));
        let [row, thing, count] = [row, thing, count].map(|it| s.rect(it));
        assert!(count[0] + count[2] <= row[0] + row[2] - 28.0 + 0.6, "{count:?} in {row:?} at {width}");
        // The figure has its distance to the words within it.
        assert!(thing[0] + thing[2] <= count[0] + 16.6, "{thing:?} lies over {count:?} at {width}");
        wide.push(count[2]);
    }
    assert!(wide.iter().all(|it| (it - wide[0]).abs() < 0.6), "cut: {wide:?}");
}

/// What another agent sends is one line, with whose it is and its beginning, and a press on it shows all of it.
#[test]
fn a_message_of_another_agent_is_one_line_and_opens() {
    let mut s = talk("say The first one");
    s.until("an answer", |s| s.says(".answer").contains("The first one"));
    let other = thing(&s);
    s.press("#new-tab");
    s.say("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good"));
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
    let text = (1..=9).map(|n| format!("Line {n} of what it found out")).collect::<Vec<_>>().join("\n");
    let said = |text: &str| {
        Body::Said(Said {
            by: Who::Agent(other),
            text: text.into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    hears_every(&mut s, crate::nova::now() / 10, [said("Your order"), said(&text)]);
    let line = s.one(".row-hops .work-line");
    let says = s.window.ui.text_content(line);
    assert!(
        says.contains("The first one") && says.contains("Line 1 of what it found out") && !says.contains("Line 2"),
        "{says}"
    );
    assert_eq!(s.rect(line)[3], 28.0);
    let here = thing(&s);
    let tab = s.window.nova.desk.tabs().into_iter().find(|it| it.main.thing() == Some(other)).unwrap().id;
    s.window.nova.act(|d| d.close_tab(tab));
    s.run(300.0);
    s.press_with(s.one(".row-hops .hop-names"), PointerButton::Auxiliary);
    s.run(300.0);
    assert_eq!(thing(&s), here);
    assert!(s.window.nova.desk.tabs().iter().any(|it| it.main.thing() == Some(other) && !it.here));
    assert!(s.all(".row-hops .gave").is_empty());
    let line = s.one(".row-hops .work-line");
    let was = s.rect(line)[1];
    s.press_with(line, PointerButton::Primary);
    s.run(300.0);
    assert!(s.says(".row-hops .gave").contains("Line 9 of what it found out"), "{}", s.says(".row-hops"));
    assert_eq!(s.rect(s.one(".row-hops .work-line"))[1], was, "it opens under the pointer");
}

/// A session at work, and a message of another one that waits for it.
fn waits_for_it() -> (Screen, nova_model::ThingId, nova_model::ThingId) {
    let mut s = talk("wait");
    s.until("it works", |s| s.window.nova.desk.paper(thing(s)).works);
    let busy = thing(&s);
    s.press("#new-tab");
    // So it is where an agent cannot hear anything while it works.
    s.say(&format!("tool say {}", serde_json::json!({"to": nova_model::tools::short(busy.0), "when": "next", "words": "The harbour shop closes at six on Sundays now.\nPlease leave the other shops as they are."})));
    let from = thing(&s);
    s.until("it is said", |s| {
        s.window.nova.desk.thing(from).is_some_and(|it| !it.busy()) && s.says(".answer").contains("Told")
    });
    s.window.nova.act(|d| {
        d.rename(from, "Opening hours");
        d.go(nova_desk::View::Thing(busy));
    });
    // The talk that one leaves has a row of its own.
    s.until("it is here", |s| {
        s.all(".row-hops .work-line").len() == 1 && s.says(".row-hops").contains("Opening hours")
    });
    s.run(500.0);
    (s, busy, from)
}

/// It was a bubble with "Send now" and "Take back", and that put the words of an agent into the person's box.
#[test]
fn a_message_of_an_agent_that_nobody_heard_is_one_line_and_can_be_cancelled() {
    let (mut s, busy, from) = waits_for_it();
    let line = s.one(".row-hops .work-line");
    assert_eq!(s.rect(line)[3], 28.0);
    let says = s.says(".row-hops");
    assert!(
        says.contains("Opening hours")
            && says.contains("The harbour shop closes")
            && says.contains("Not delivered yet"),
        "{says}"
    );
    let buttons: Vec<_> = s.all(".row-hops button.act").into_iter().map(|it| s.window.ui.text_content(it)).collect();
    assert_eq!(buttons, ["Cancel"], "neither Take back nor Send now");
    s.press_with(line, PointerButton::Primary);
    s.run(300.0);
    assert!(
        s.says(".row-hops .gave .pl-reads").contains("Please leave the other shops"),
        "it reads as words, not as output"
    );
    s.until("how many there are", |s| s.says(".hop-every") == "1 message");
    let (line, whole) = (s.one(".row-hops .work-head"), s.one(".row-hops .gave"));
    let ([_, y, _, h], [_, under, ..]) = (s.rect(line), s.rect(whole));
    let seen = s.window.ui.node(whole).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0);
    assert!(under >= y + h && seen == 1.0, "it lies on its own line, where nobody can press Cancel: {under}, {seen}");
    let cancel = s.one(".row-hops .hop-all");
    s.press_with(cancel, PointerButton::Primary);
    s.until("it is cancelled", |s| s.says(".row-hops").contains("Canceled") && s.all(".row-hops .hop-all").is_empty());
    assert_eq!(s.window.nova.desk.paper(busy).text, "");
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(from)));
    s.run(200.0);
    s.press(&format!("#{}", crate::nova::box_id(from)));
    s.say("say Good");
    s.until("its next step", |s| s.log().contains("The person cancelled what you said to"));
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_message_that_waits() {
    let (mut s, _, _) = waits_for_it();
    s.shots("hop-waits", &[(900.0, 900.0), (1500.0, 900.0)], 500.0);
    let line = s.one(".row-hops .work-line");
    s.press_with(line, PointerButton::Primary);
    s.shots("hop-open", &[(900.0, 900.0), (1500.0, 900.0)], 500.0);
    let cancel = s.one(".row-hops .hop-all");
    s.press_with(cancel, PointerButton::Primary);
    s.until("it is cancelled", |s| s.says(".row-hops").contains("Canceled"));
    s.shots("hop-cancelled", &[(900.0, 900.0), (1500.0, 900.0)], 500.0);
}

/// So many messages of the work of these three, as an engine that knows them tells it.
fn passes(s: &mut Screen, many: u64) -> [nova_model::ThingId; 3] {
    let mut all = vec![];
    for name in ["Checks every till", "Reads the till", "Checks the prices"] {
        s.press("#new-tab");
        s.say("say Good");
        s.until("an answer", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
        let at = thing(s);
        s.window.nova.act(|d| d.rename(at, name));
        all.push(at);
    }
    let [a, b, c] = all[..] else { panic!() };
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(a)));
    let began = s.window.nova.desk.thing(a).unwrap().made;
    let words = [
        "Read the till and say where it charges twice",
        "It is charged once more in pay.ts, line 41",
        "The gift price is rounded in cart.ts, which one is right?",
        "The one in the list of prices",
    ];
    let hops = (1..=many).map(|n| {
        let k = (n as usize - 1) / 2;
        let (from, to) = [(a, b), (b, c), (a, c)][k % 3];
        // The one before the last is no answer to the one that still waits for its own.
        let answer = n % 2 == 0 && n + 1 != many;
        let k = if n + 1 == many { 900 } else { k };
        let (from, to) = if answer { (to, from) } else { (from, to) };
        let last = n == many;
        nova_model::Hop {
            n,
            id: ItemId(uuid::Uuid::from_u128(7_000 + k as u128)),
            answer,
            from,
            to,
            at: began + n as i64 * 7_000,
            line: words[(n as usize - 1) % 4].into(),
            sent: if last && !answer { Sent::Waiting } else { Sent::Taken },
            waits: !answer && n + 2 == many,
            item: None,
        }
    });
    let mut hops: Vec<_> = hops.collect();
    hops.reverse();
    s.window.nova.act(|d| d.follow_all(a));
    // The engine of this test does not know them yet, so its answer is given here, right after the question went out.
    s.frame();
    for id in 1..3_000 {
        s.window.nova.desk.hear(
            nova_desk::HERE,
            Down::Got { id, got: Ok(nova_model::Got::Hops { hops: hops.clone(), older: false }) },
        );
    }
    s.window.nova.act(|_| {});
    s.run(400.0);
    [a, b, c]
}

/// One session with helpers of its own, whose turn is still on: the first of them are done, the last one failed.
pub fn job(s: &mut Screen, many: usize, done: usize) -> (nova_model::ThingId, Vec<nova_model::ThingId>) {
    job_after(s, "I put some on it, each with a part of its own.", many, done)
}

/// The same behind these words.
pub(super) fn job_after(
    s: &mut Screen,
    before: &str,
    many: usize,
    done: usize,
) -> (nova_model::ThingId, Vec<nova_model::ThingId>) {
    let names = [
        "Reads the till",
        "Checks the prices",
        "Writes the letter",
        "Tries it on a phone",
        "Looks for the old receipts",
        "Counts the stock",
        "Asks the bank",
        "Cleans the list",
        "Draws the page",
    ];
    s.press("#new-tab");
    s.say("say Good");
    s.until("an answer", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let a = thing(s);
    s.window.nova.act(|d| d.rename(a, "Checkout"));
    let model = s.window.nova.desk.thing(a).unwrap().clone();
    let at = crate::nova::now();
    let who: Vec<_> = (0..many).map(|_| nova_model::ThingId::new()).collect();
    let rows = who.iter().enumerate().map(|(n, id)| {
        let mark = if n + 1 == many && done == many {
            Mark::Stopped
        } else if n < done {
            Mark::Idle
        } else {
            Mark::Working { work: Work::Run }
        };
        let line = if n < done { "Found 2 places" } else { "Running npm test" };
        nova_model::Row::Thing(nova_model::Thing {
            id: *id,
            rev: 600,
            name: names[n % names.len()].into(),
            answers: Some(nova_model::Pick { agent: "pretend".into(), model: Some("nova-astra".into()), effort: None }),
            from: Some(a),
            mark,
            line: line.into(),
            made: at - 90_000,
            touched: at - 5_000,
            ..model.clone()
        })
    });
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 600, rows: rows.collect(), anew: false }));
    let run = Some(nova_model::RunId::new());
    let starts = who.iter().enumerate().map(|(n, id)| {
        Body::Did(Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: What::Helper,
            thing: Some(*id),
            name: names[n % names.len()].into(),
            no: None,
            picture: None,
            set: None,
            said: Some(nova_model::Sending {
                id: ItemId::new(),
                line: format!("Look at {} and say what is wrong there", names[n % names.len()].to_lowercase()),
                waits: n >= done,
            }),
        })
    });
    let bodies = [Body::Words { text: before.into(), done: true }]
        .into_iter()
        .chain(starts)
        .chain([Body::Words { text: "They are at it.".into(), done: true }]);
    let items = (20..)
        .zip(bodies)
        .map(|(n, body)| Item {
            id: ItemId::new(),
            thing: a,
            n,
            rev: 601,
            at: at - 90_000 + n as i64,
            run,
            stands: None,
            body,
        })
        .collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Items { thing: a, rev: 601, items, older: None, anew: false }));
    s.run(400.0);
    (a, who)
}

/// Until somebody asks to see more, one line in the talk and the one over the box are all there is.
#[test]
fn a_command_in_a_helper_tip_cannot_escape_the_glass() {
    let mut s = talk(&format!("{}run npm test\nwait", many(2).1));
    s.until("helpers", |s| !s.all(".crew-switch").is_empty());
    s.watch();
    s.until("helper rows", |s| s.all(".crew-glass .helper").len() == 2);
    s.run(600.0);
    let helper = s.all(".crew-glass .helper")[0];
    let command = format!(
        "Running python -c 'import sys;sys.path.insert(0,\"tests\");code=open(\"tests/{}\").read()'",
        "voices_".repeat(16)
    );
    s.window.ui.set_attr(helper, "title", format!("Agent architecture and plan\n{command}"));
    s.over(helper);
    s.run(1600.0);
    let mut layer = stencil_kit::TooltipLayer::default();
    assert!(layer.sync(&mut s.window.ui));
    s.run(400.0);
    s.shot("tool-hint");
    assert!(s.says(".tooltip").contains(&command));
    let [x, y, w, h] = s.rect(s.one(".tooltip"));
    let labels = s.all(".tooltip .tt-lbl");
    assert_eq!(labels.len(), 2);
    for node in labels {
        let [left, top, width, high] = s.rect(node);
        assert!(
            left >= x && top >= y && left + width <= x + w - 6.0 && top + high <= y + h,
            "text {left} {top} {width} {high} in {x} {y} {w} {h}"
        );
    }
}

/// Who is done has a tick for a moment and goes, so that the signs are always those at work. Three need no number.
#[test]
fn a_finished_helper_ticks_once_and_leaves_the_stack() {
    let mut s = talk(&format!("{}run npm test\nsleep 1500\nhelp h1 done Fine.\nwait", many(3).1));
    s.until("the tick", |s| s.all(".helper-stack .sign-done").len() == 1);
    assert_eq!(s.all(".helper-stack .waits-one").len(), 3);
    // It comes up to its size.
    s.run(300.0);
    let tick = s.one(".helper-stack .sign-done");
    let (tick, whose) = (s.rect(tick), s.rect(s.one(".helper-stack .who.done")));
    assert!(tick[2] < 12.0 && whose[2..] == [14.0, 14.0], "{tick:?} at the foot of its icon, {whose:?}");
    assert!(tick[0] + tick[2] > whose[0] + whose[2] && tick[1] + tick[3] > whose[1] + whose[3], "{tick:?} {whose:?}");
    s.shot("background-done");
    s.until("it goes", |s| s.all(".helper-stack .waits-one").len() == 2);
    assert!(s.all(".helper-stack .sign-done").is_empty() && s.all(".stack-more").is_empty());
}

/// Whether the session works on or only waits for them, their signs stand side by side in the same way, and there are never
/// more than three: of more than three there are two and how many more (#755).
#[test]
fn who_helps_stands_in_one_pile_wherever_it_is_said() {
    for then in ["wait", "run npm test\nwait"] {
        let mut s = talk(&format!("{}{then}", many(12).1));
        s.until("their signs", |s| s.each(".stack-more") == ["+10"]);
        s.run(500.0);
        assert_eq!((s.all(".talk-now .waits-one").len(), s.each(".stack-more")), (2, vec!["+10".to_owned()]), "{then}");
        let at: Vec<_> = s.all(".talk-now .waits-one").into_iter().map(|it| s.rect(it)).collect();
        assert!(at.windows(2).all(|it| it[1][0] - it[0][0] == 14.0 && it[0][2] == 14.0), "{at:?}");
    }
}

/// `NOVA_PICTURES=<folder>`: one to twelve, while the session works on and while it waits, one that failed, one that asks.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_stack() {
    for count in [1, 2, 3, 5, 12] {
        for (name, then) in [("waits", "wait"), ("works", "run npm test\nwait")] {
            let mut s = talk(&format!("{}{then}", many(count).1));
            s.until("their signs", |s| s.all(".talk-now .waits-one").len() == count.min(3));
            s.shots(&format!("stack-{count}-{name}"), &[(860.0, 500.0), (1440.0, 500.0)], 500.0);
        }
    }
    let mut s = talk(&format!(
        "{}run npm test\nsleep 900\nhelp h1 done Fine.\nsleep 2500\nhelp h2 fail Shut.\nwait",
        many(4).1
    ));
    s.window.ui.set_viewport(860.0, 500.0, 2.0);
    let begun = std::time::Instant::now();
    let mut n = 0;
    while begun.elapsed().as_secs() < 7 {
        s.frame();
        if begun.elapsed().as_millis() >= n * 150 {
            s.shot(&format!("stack-goes-{n:02}"));
            n += 1;
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    assert!(s.window.nova.act(|d| d.set("frame", "ultra")));
    s.shots("stack-black", &[(860.0, 500.0), (1440.0, 500.0)], 500.0);
    // The one with the tick goes, and the others close up, in pictures 16 ms apart.
    let mut s = talk(&format!("{}run npm test\nsleep 900\nhelp h1 done Fine.\nwait", many(3).1));
    s.window.ui.set_viewport(860.0, 500.0, 2.0);
    s.until("one goes", |s| !s.all(".waits-one.bye").is_empty());
    for n in 0..14 {
        s.shot(&format!("stack-closes-{n:02}"));
        s.run(16.0);
    }
    let mut s = helpers_asking(2);
    s.shots("stack-asks", &[(860.0, 500.0), (1440.0, 500.0)], 500.0);
}

#[test]
fn background_helpers_have_live_faces_while_the_parent_runs_a_command() {
    for count in [1, 2, 6] {
        let mut s = talk(&format!("{}run npm test\nwait", many(count).1));
        s.until("the parent works too", |s| runs(s, 1, "Run tests") && !s.all(".crew-switch").is_empty());
        for width in [1280.0, 480.0] {
            s.window.ui.set_viewport(width, 840.0, 1.0);
            s.run(600.0);
            s.shot(&format!("background-{count}-{width}"));
            let faces = s.all(".over-sign.crew-switch .waits-one");
            let working = s.rect(s.one(".talk-runs .glyph"));
            for face in &faces {
                let badge = s.rect(*face);
                // On one line with what runs.
                let middle = |it: [f32; 4]| it[1] + it[3] / 2.0;
                assert_eq!((&badge[2..], middle(badge)), (&[14.0, 14.0][..], middle(working)));
            }
            // Three at most, and of more than three two (decided 118).
            assert_eq!(faces.len(), if count > 3 { 2 } else { count });
            assert_eq!(
                s.each(".helper-stack .stack-more"),
                if count > 3 { vec![format!("+{}", count - 2)] } else { vec![] }
            );
            if count > 1 {
                let (first, second) = (s.rect(faces[0]), s.rect(faces[1]));
                assert_eq!(first[0] + first[2], second[0], "{first:?} {second:?}");
                // Only the small sign of the first lies over the second.
                let mark = s.rect(s.window.ui.query_all_in(faces[0], ".who-mark").unwrap()[0]);
                assert_eq!(mark[0] + mark[2], second[0] + 2.0, "{mark:?} {second:?}");
            }
            let [x, _, w, h] = s.rect(s.one(".crew-switch"));
            let [left, _, width, _] = s.rect(s.one(".box"));
            assert!(x >= left && x + w <= left + width && h == 28.0);
            assert!(s.all(".crew-glass").is_empty());
        }
        s.press(".crew-switch");
        s.until("all the helpers", |s| s.all(".crew-glass .helps").len() == count);
    }
}

#[test]
fn the_message_link_stays_with_the_active_helper() {
    for count in [1, 9] {
        let mut s = Screen::new();
        job(&mut s, count, count / 2);
        for width in [1440.0, 480.0] {
            s.window.ui.set_viewport(width, 840.0, 1.0);
            s.run(400.0);
            s.shot(&format!("helper-row-{count}-{width}"));
            // One alone is its own line, and its model stands in the hint of that (28 December).
            let row = s.one(if count == 1 { ".job .helper" } else { ".job-head" });
            assert!(s.window.ui.attr(row, "title").unwrap().text().unwrap().to_lowercase().contains("astra"));
            let [x, _, w, _] = s.rect(s.one(if count == 1 { ".job .helper" } else { ".job .arrow" }));
            let [a, _, b, _] = s.rect(s.one(".job .hop-all"));
            let [left, _, width, h] = s.rect(s.one(if count == 1 { ".job" } else { ".job .work-head" }));
            assert!(
                (0.0..=28.0).contains(&(a - x - w)) && a + b <= left + width + 1.0 && h <= 32.0,
                "end {}, link {a} {b}, row {left} {width} {h}",
                x + w
            );
        }
    }
}

#[test]
fn helpers_stand_open_while_they_work_and_of_many_the_first() {
    // They opened by themselves only when somebody asked, until 28 December: "while starting them they all open up in their
    // full format and stay there".
    for (count, done, lines) in [(3, 0, 3), (20, 5, 8)] {
        let mut s = Screen::new();
        let (home, _) = job(&mut s, count, done);
        for wide in [900.0, 1440.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(600.0);
            s.shot(&format!("untouched-{count}-{wide}"));
            let ground =
                s.window.ui.node(s.one(".job")).style().computed.color(stencil_ui::css::Property::BackgroundColor);
            assert_eq!(ground.a(), 0.0);
            let rows: Vec<_> = s.all(".job .helper").into_iter().map(|it| s.rect(it)).collect();
            assert!(rows.len() == lines && rows.iter().all(|it| it[3] == 30.0), "{wide}: {rows:?}");
            assert!(s.all(".comb, .crew-glass, .over-view.open").is_empty());
            assert_eq!(s.says(".talk-says"), format!("Waiting for {} helpers", count - done));
        }
        assert_eq!(s.each(".job-more"), if count > lines { vec!["12 more"] } else { vec![] });
        if count > lines {
            // Its words stand under the names. What the pointer lights up reaches out by ten.
            let (more, name) = (s.rect(s.one(".job-more")), s.rect(s.all(".job .helper-name")[0]));
            assert!((more[0] + 10.0 - name[0]).abs() < 1.5 && more[2] < 120.0, "{more:?} under {name:?}");
        }
        s.window.ui.focus(s.one(".job-head"));
        s.key(Key::Enter, Modifiers::default());
        s.run(300.0);
        assert!(s.all(".job .who-helps").is_empty(), "a press folds it, also while they work");
        s.press(".job-head");
        s.run(300.0);
        assert_eq!(s.all(".job .helper").len(), lines);
        if count > lines {
            s.press(".job-more");
            s.run(300.0);
            assert!(s.window.nova.desk.tab().is_some_and(|it| it.pane_of(nova_desk::View::Helpers(home)).is_some()));
        }
    }
}

#[test]
fn helpers_stay_closed_on_return_and_after_a_restart_unless_chosen() {
    let mut s = talk(&format!("{}wait", many(3).1));
    let closed = |s: &mut Screen| {
        s.until("three helpers", |s| s.says(".talk-says") == "Waiting for 3 helpers");
        s.run(600.0);
        // Over the box. In the talk they stand open since 28 December.
        assert!(s.all(".crew-glass, .over-view.open").is_empty(), "{}", s.text());
        assert_eq!(s.all(".crew-switch[aria-expanded=false]").len(), 1);
    };
    closed(&mut s);
    let home = thing(&s);
    s.press("#new-tab");
    s.say("say Another session.");
    s.until("another session", |s| s.says(".answer").contains("Another session."));
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(home)));
    closed(&mut s);
    let mut s = s.again();
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(home)));
    closed(&mut s);
}

/// The one line opens while they work and when all are done. An open line keeps up with each step.
#[test]
fn the_block_of_those_who_help_says_what_each_does_now() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (a, who) = job(&mut s, 9, 5);
    assert_eq!(
        (s.all(".row-job").len(), s.says(".job-name"), s.says(".job-done")),
        (1, "9 helpers".into(), "4 working, 5 done".into())
    );
    let says = s.says(".job");
    assert!(["Look at", "No answer yet"].iter().all(|it| !says.contains(it)), "{says}");
    // As they were sent, eight of nine: until 28 December the first eight, and now those at work before those that are done.
    let lines = s.each(".job .helper");
    assert!(
        lines.len() == 8
            && lines[4].contains("Running npm test")
            && lines[4].contains("1 min")
            && lines[3].contains("Found 2 places"),
        "{lines:?}"
    );
    assert_eq!((s.all(".job .who").len(), s.all(".job .sign-done").len()), (8, 4));
    // One takes a step.
    let mut it = s.window.nova.desk.thing(who[6]).unwrap().clone();
    (it.rev, it.line) = (700, "Reading till.ts".into());
    s.window
        .nova
        .act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 700, rows: vec![nova_model::Row::Thing(it)], anew: false }));
    s.run(100.0);
    assert_eq!(
        s.each(".job .helper").iter().filter(|it| it.contains("Reading till.ts")).count(),
        1,
        "{:?}",
        s.each(".job .helper")
    );
    s.press(".job .hop-all");
    s.run(300.0);
    assert!(s.window.nova.desk.tab().is_some_and(|it| it.pane_of(nova_desk::View::Trace(a)).is_some()));
    let at = s.each(".job .helper").iter().position(|it| it.contains("Reading till.ts")).unwrap();
    s.press_with(s.all(".job .helper")[at], PointerButton::Primary);
    s.run(300.0);
    // Since 28 December it leads to the list of all of them, and since 29 December this one stands in its place.
    assert!(s.window.nova.desk.tab().is_some_and(|it| it.pane_of(nova_desk::View::Helpers(a)).is_some()));
    assert_eq!(s.window.nova.desk.looked_at(a), Some(who[6]));
    // All are over.
    let mut s = Screen::new();
    job(&mut s, 3, 3);
    // An older talk, but one of them failed, so it stands open.
    assert_eq!((s.says(".job-name"), s.says(".job-done")), ("2 of 3 helpers done".into(), "1 failed, 1 min".into()));
    assert_eq!(s.each(".job-done .job-failed").concat().trim_end(), "1 failed,", "only that is red");
    assert_eq!(s.all(".job .helper").len(), 3);
    // What one can do about the one that failed lies on nothing.
    let acts = s.rect(s.one(".job .goes-on"));
    let row = s.one(".job .helps:has(.goes-on)");
    let there: Vec<_> = [".helper-name", ".helper-now", ".clock"]
        .iter()
        .flat_map(|it| s.window.ui.query_all_in(row, it).unwrap())
        .collect();
    for it in there {
        let it = s.rect(it);
        assert!(it[2] == 0.0 || it[0] + it[2] <= acts[0], "{it:?} under {acts:?}");
    }
}

/// One alone has its name and sign on one line. A folder is no name for its part of the work.
#[test]
fn one_that_helps_is_one_line_and_a_folder_is_no_name() {
    let mut s = Screen::new();
    job(&mut s, 1, 0);
    assert_eq!(
        (s.all(".job .who").len(), s.all(".job .helper").len(), s.all(".hop, .job-head").len()),
        (1, 1, 0),
        "{}",
        s.says(".job")
    );
    assert_eq!((s.says(".job .helper-name .fades"), s.rect(s.one(".job"))[3]), ("Reads the till".into(), 30.0));
    assert!(s.says(".job .helper").contains("Running npm test"));
    let mut s = Screen::new();
    let (_, who) = job(&mut s, 2, 0);
    let parts = |s: &mut Screen, part: &str, rev: u64| {
        let rows = who
            .iter()
            .map(|it| {
                nova_model::Row::Thing(nova_model::Thing {
                    rev,
                    part: Some(part.into()),
                    ..s.window.nova.desk.thing(*it).unwrap().clone()
                })
            })
            .collect();
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev, rows, anew: false }));
        s.run(100.0);
        s.says(".job-name")
    };
    assert_eq!(parts(&mut s, "The contracts", 700), "The contracts");
    assert_eq!(parts(&mut s, "/home/ada/dev/wt-contracts", 701), "2 helpers");
}

/// Whom the session waits for costs no more pictures than any work does, and with less movement eight a second for all of them:
/// there it was none, and all of them looked as if they had stopped.
#[test]
fn waiting_for_many_costs_no_more_than_work() {
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let mut costs = |s: &mut Screen| {
        s.run(1000.0);
        let (mut drawn, mut took, begins) = (0, 0.0, s.window.ui.now);
        // Once around for the light: a part of it holds one or two of its ways, by when one begins to count.
        for n in 1..=576 {
            let from = std::time::Instant::now();
            s.window.ui.update(begins + f64::from(n) * 1000.0 / 120.0);
            if s.window.ui.needs_paint() {
                s.window.ui.scene(&gpu, &mut renderer);
                drawn += 1;
            }
            took += from.elapsed().as_secs_f64() * 1000.0;
        }
        println!("{} pictures and {took:.1} ms in 4.8 seconds", drawn);
        drawn
    };
    let mut works = talk("hold");
    works.until("it works", |s| s.all(".talk-now").len() == 1);
    let alone = costs(&mut works);
    assert!(alone > 0);
    for many in [2, 24] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        job(&mut s, many, 0);
        assert_eq!(s.says(".talk-says"), format!("Waiting for {many} helpers"));
        let waits = costs(&mut s);
        assert!(waits <= alone, "{waits} for {many} and {alone} for work");
        s.window.ui.set_reduced_motion(true);
        let calm = costs(&mut s);
        assert!(
            (36..=44).contains(&calm),
            "with less movement they get brighter and darker, and the time goes on: {calm}"
        );
    }
}

#[test]
fn citation_files_a_markdown_link_opens_the_exact_file() {
    let mut s = talk("say Ready");
    s.until("ready", |s| s.says(".answer").contains("Ready") && !s.window.nova.desk.paper(thing(s)).works);
    let name = if cfg!(windows) { "May #2.md" } else { "May #2 10:30\".md" };
    let file = s.folder().join(name);
    std::fs::write(&file, "# The second report").unwrap();
    let path = file.to_string_lossy().replace('\\', "/");
    let text = format!("See [May #2]({path}) and `[example]({path})`.");
    hears(&mut s, [Body::Words { text, done: true }]);
    assert_eq!(s.all(".answer .link-to").len(), 1, "{}", s.says(".answer"));
    assert_eq!(s.says(".answer .link-to"), "May #2");
    assert!(s.says(".answer").contains(&format!("[example]({path})")));
    s.press(".answer .link-to");
    s.until("the exact file", |s| !s.all(".file-column h1").is_empty());
    assert_eq!(s.says(".file-column h1"), "The second report");
}

#[test]
fn citation_copy_from_an_answer_and_the_talk_uses_the_same_words() {
    let mut s = Screen::new();
    let (home, helpers) = job(&mut s, 3, 0);
    let id = nova_model::tools::short(helpers[1].0);
    let raw = r#":codex-file-citation{path="/work/May #2.xlsx" artifact_kind="workbook" purpose="output"}"#;
    let text = format!("{id} saved {raw}.\u{e200}cite\u{e202}turn0\u{e201} Read [the report](report.md).");
    let bodies = [Body::Words { text, done: true }, Body::Ended(Ended { why: Why::Done, ..Ended::default() })];
    let items = (90..)
        .zip(bodies)
        .map(|(n, body)| Item {
            id: ItemId::new(),
            thing: home,
            n,
            rev: 700,
            at: crate::nova::now(),
            run: None,
            stands: None,
            body,
        })
        .collect();
    s.window
        .nova
        .act(|d| d.hear(nova_desk::HERE, Down::Items { thing: home, rev: 700, items, older: None, anew: false }));
    s.run(400.0);
    let nova = &s.window.nova;
    let last = nova
        .desk
        .talk(home)
        .find(|r| matches!(r.is, nova_desk::Is::Words { text, .. } if text.contains("saved")))
        .unwrap();
    let plain = "Checks the prices saved /work/May #2.xlsx. Read the report.";
    let row = super::rows::says(nova, home, &last);
    let all = super::rows::says_all(nova, home);
    let answer = *s.all(".answer").last().unwrap();
    s.over(answer);
    s.run(250.0);
    s.press_with(*s.all(".told-copy").last().unwrap(), PointerButton::Primary);
    assert_eq!(
        s.clipboard().as_deref(),
        Some("Checks the prices saved /work/May #2.xlsx. Read [the report](report.md).")
    );
    assert_eq!(row, plain);
    assert!(all.ends_with(plain), "{all}");
    let primary = Modifiers { primary: true, ..Modifiers::default() };
    s.key(Key::Char('a'), primary);
    s.key(Key::Char('c'), primary);
    assert_eq!(s.clipboard().as_deref(), Some(plain));
    s.key(Key::Char('a'), primary);
    s.key(Key::Char('c'), primary);
    assert_eq!(s.clipboard().as_deref(), Some(all.as_str()));
}

/// The letters by which the agent names a helper are its sign and its name, and a press goes to it.
#[test]
fn a_helper_that_the_agent_names_has_its_sign_and_its_name() {
    let mut s = Screen::new();
    let (home, who) = job(&mut s, 3, 0);
    let id = nova_model::tools::short(who[1].0);
    let item = Item {
        id: ItemId::new(),
        thing: home,
        n: 90,
        rev: 700,
        at: crate::nova::now(),
        run: None,
        stands: None,
        body: Body::Words { text: format!("Now {id} is next, see `git show {id}`."), done: true },
    };
    s.window.nova.act(|d| {
        d.hear(nova_desk::HERE, Down::Items { thing: home, rev: 700, items: vec![item], older: None, anew: false })
    });
    s.run(300.0);
    assert!(
        s.each(".answer").concat().contains(&format!("Now Checks the prices is next, see git show {id}.")),
        "{:?}",
        s.each(".answer")
    );
    let sign = s.window.ui.query_all_in(s.one(".helper-named"), ".who").unwrap();
    assert_eq!(sign.len(), 1);
    assert_eq!(
        s.window.ui.attr(sign[0], "data-agent").and_then(|it| Some(it.text()?.into_owned())).as_deref(),
        Some("pretend")
    );
    s.press_with(sign[0], PointerButton::Auxiliary);
    s.run(300.0);
    assert_eq!(s.window.nova.here(), Some(home));
    assert!(s.window.nova.desk.tabs().iter().any(|it| it.main == nova_desk::View::Thing(who[1]) && !it.here));
    s.press(".helper-named");
    s.run(300.0);
    assert_eq!(s.window.nova.here(), Some(who[1]));
    assert_eq!(s.all(".tab.on .who").len(), 1, "its tab has the same: {:?}", s.each(".tab"));
}

#[test]
fn the_sign_above_the_box_opens_only_the_helper_it_names() {
    let mut s = Screen::new();
    let (home, _) = job(&mut s, 3, 0);
    let count = s.window.nova.desk.tabs().len();
    let to = s.window.nova.desk.waits_for_help(home)[1].thing.unwrap();
    let sign = s.all(".talk-runs .waits-one")[1];
    assert!(s.window.ui.attr(sign, "title").and_then(|a| a.text()).is_some_and(|t| t.to_lowercase().contains("astra")));
    s.press_with(sign, PointerButton::Auxiliary);
    s.over_nothing();
    s.run(500.0);
    let tabs = s.window.nova.desk.tabs();
    assert_eq!((s.window.nova.here(), tabs.len()), (Some(home), count + 1));
    assert!(tabs.iter().any(|it| it.main.thing() == Some(to) && !it.here));
    assert!(s.all(".crew-glass").is_empty());
}

#[test]
fn a_modified_press_on_a_single_compact_sign_leaves_the_line_closed() {
    let mut s = Screen::new();
    let (home, who) = job(&mut s, 1, 0);
    let count = s.window.nova.desk.tabs().len();
    s.press_with(s.one(".job .helper-sign"), PointerButton::Auxiliary);
    s.run(300.0);
    assert!(s.all(".crew-glass").is_empty());
    let tabs = s.window.nova.desk.tabs();
    assert_eq!((s.window.nova.here(), tabs.len()), (Some(home), count + 1));
    assert!(tabs.iter().any(|it| it.main == nova_desk::View::Thing(who[0]) && !it.here));
}

/// A small sign can lie under a neighbour, and the glass can cover the talk. Check what the pointer actually hits.
fn hits_button(s: &mut Screen, button: NodeId, part: NodeId) {
    let (x, y) = s.middle(part);
    assert_eq!(
        s.window.ui.hit_test(x, y).and_then(|it| s.window.ui.closest(it, "button")),
        Some(button),
        "at {x}, {y}"
    );
}

/// In their list it is always seen, so it counts as soon as the pointer is there. A press on it opened the helper.
#[test]
fn stop_in_the_list_of_helpers_counts_at_once() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    job(&mut s, 3, 0);
    s.watch();
    let stop = s.all(".crew-list .helper-stop")[0];
    s.over(stop);
    hits_button(&mut s, stop, stop);
}

#[test]
fn the_middle_button_on_a_swarm_sign_opens_just_that_helper() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let (home, who) = job(&mut s, 15, 0);
    let count = s.window.nova.desk.tabs().len();
    // In the talk the first of them have lines since 28 December. The comb stands in the glass.
    assert!(s.all(".comb-one, .crew-glass").is_empty());
    s.watch();
    for place in [".crew-glass .comb-one"] {
        let sign = s
            .all(place)
            .into_iter()
            .find(|it| {
                s.window.ui.attr(*it, "title").is_some_and(|a| a.text().is_some_and(|t| t.contains("Draws the page")))
            })
            .unwrap();
        hits_button(&mut s, sign, sign);
        s.press_with(sign, PointerButton::Auxiliary);
        s.run(300.0);
        let tabs = s.window.nova.desk.tabs();
        assert_eq!((s.window.nova.here(), tabs.len()), (Some(home), count + 1));
        assert!(tabs.iter().any(|it| it.main == nova_desk::View::Thing(who[8]) && !it.here));
    }
}

/// The same helper in the talk, the glass and its steps leads to one tab. A plain press still reads its steps.
#[test]
fn a_modified_press_on_a_helper_leaves_its_steps_in_place() {
    for wide in [900.0, 1440.0] {
        helper_presses(wide);
    }
}

fn helper_presses(wide: f32) {
    let mut s = Screen::new();
    s.window.ui.set_viewport(wide, 900.0, 2.0);
    let (home, who) = job(&mut s, 3, 0);
    let count = s.window.nova.desk.tabs().len();
    let behind = |s: &Screen| {
        let tabs = s.window.nova.desk.tabs();
        assert_eq!((s.window.nova.here(), tabs.len()), (Some(home), count + 1));
        assert!(tabs.iter().any(|it| it.main == nova_desk::View::Thing(who[0]) && !it.here));
    };
    let first = |s: &Screen, what: &str| {
        s.all(what).into_iter().find(|it| s.window.ui.text_content(*it).contains("Reads the till")).unwrap()
    };
    let cmd = Modifiers { primary: true, ..Modifiers::default() };
    assert!(s.all(".crew-glass").is_empty());
    s.watch();
    let row = first(&s, ".crew-list .helper");
    for what in [".helper-name", ".helper-sign", ".helper-now"] {
        let part = s.part(row, what);
        hits_button(&mut s, row, part);
    }
    let stop = s.all(".crew-list .helper-stop")[0];
    hits_button(&mut s, stop, stop);
    s.press_with(stop, PointerButton::Auxiliary);
    assert_eq!(s.window.nova.desk.tabs().len(), count);
    s.press_modified(s.part(row, ".helper-now"), PointerButton::Primary, cmd);
    s.run(300.0);
    behind(&s);
    s.press(".crew-switch");
    s.over_nothing();
    s.run(400.0);
    assert!(s.all(".crew-glass").is_empty());
    let row = first(&s, ".job .helper");
    let sign = s.part(row, ".helper-sign");
    hits_button(&mut s, row, sign);
    s.press_modified(sign, PointerButton::Primary, Modifiers { shift: true, ..cmd });
    s.run(300.0);
    assert_eq!((s.window.nova.here(), s.window.nova.desk.tabs().len()), (Some(who[0]), count + 1));
}

/// While the session only waits for them the line says for whom, with their signs, and nothing at its end says it again. Who
/// needs the person comes first.
#[test]
fn the_line_says_for_whom_the_session_waits() {
    let mut s = talk(&format!("{}wait", many(2).1));
    s.until("it waits", |s| s.says(".talk-says") == "Waiting for 2 helpers");
    assert_eq!(
        (s.all(".talk-runs .helper-stack .who").len(), s.all(".over-sign").len(), s.all(".talk-now .clock").len()),
        (2, 0, 1)
    );
    s.press(".talk-runs");
    s.run(300.0);
    assert_eq!(s.all(".crew-glass .helper").len(), 2);
    let mut s = talk("help a asks Explore | Check the prices | x\nwait");
    s.until("the one by its name", |s| s.says(".talk-says") == "Waiting for Check the prices");
}

/// Its sign left when its page came, and the same sign came again in its place. Two with the same words were one.
#[test]
fn a_helper_keeps_its_sign_and_its_line_from_its_call_to_its_end() {
    let each = |step: &str| ["a", "b"].map(|it| format!("help {it} {step}\n")).concat();
    let mut s = talk(&format!(
        "{}hold\n{}sleep 400\n{}say They go on",
        each("calls Explore | Check the prices | x"),
        each("begins x"),
        each("behind")
    ));
    s.until("it waits", |s| s.says(".talk-says") == "Waiting for 2 helpers");
    s.press(".talk-runs");
    s.run(400.0);
    let id = thing(&s);
    let keys =
        |all: Vec<nova_desk::Helper>| all.iter().map(nova_desk::Helper::key).collect::<std::collections::BTreeSet<_>>();
    let (signs, lines, was) =
        (s.all(".talk-runs .waits-one"), s.all(".crew-glass .helper"), keys(s.window.nova.desk.helping(id)));
    assert!(s.window.nova.desk.helping(id).iter().all(|it| it.thing.is_none()), "none has a page yet");
    assert_eq!((signs.len(), lines.len(), was.len()), (2, 2, 2), "with the same words they are two");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("their pages", |s| s.window.nova.desk.helping(id).iter().all(|it| it.thing.is_some()));
    s.frame();
    assert_eq!((s.all(".talk-runs .waits-one"), s.all(".crew-glass .helper")), (signs, lines.clone()));
    s.until("its turn is over", |s| s.says(".answer").contains("They go on"));
    s.run(400.0);
    assert_eq!(s.all(".crew-glass .helper"), lines, "they go on behind it");
    assert_eq!(keys(s.window.nova.desk.helpers_of(id)), was, "also when only their pages are known");
}

/// To look at them nobody has to press: the pointer rests on the line, their glass is there, and it goes when the pointer has
/// left both. A press on one leads to its talk at once.
#[test]
fn the_pointer_on_the_line_shows_who_helps_and_a_press_leads_to_the_talk_of_one() {
    let mut s = talk(&format!("{}wait", many(2).1));
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("it waits", |s| s.says(".talk-says") == "Waiting for 2 helpers");
    s.over_nothing();
    s.run(400.0);
    let there = |s: &Screen| s.all(".over-crew:not(.bye) .crew-glass").len() == 1;
    s.over(s.one(".talk-runs"));
    s.run(500.0);
    assert!(!there(&s), "it only passes");
    s.run(300.0);
    assert!(
        there(&s)
            && s.all(".talk-runs[aria-expanded=true][aria-pressed=false]").len() == 1
            && !super::crew::watched(&s.window.nova, thing(&s)),
        "a preview without a pin"
    );
    let line = |s: &Screen| {
        s.all(".crew-glass .helper").into_iter().find(|it| s.window.ui.text_content(*it).contains("h0.rs")).unwrap()
    };
    s.over(line(&s));
    s.run(500.0);
    assert!(there(&s), "one can go into it");
    s.press_with(line(&s), PointerButton::Primary);
    s.until("its page", |s| s.all(".talk").len() == 2 && !s.all(".looks-on").is_empty());
    s.run(600.0);
    s.shot("hover-open");
    assert!(!there(&s), "the side shows it now, and the pointer that still rests there holds nothing open");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_those_who_help() {
    for (many, done) in [(1, 0), (2, 1), (3, 3), (12, 5), (24, 11), (36, 15)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1500.0, 900.0, 2.0);
        job(&mut s, many, done);
        s.shots(&format!("job-{many}-{done}"), &[(1500.0, 900.0), (900.0, 900.0)], 400.0);
        if done < many {
            s.watch();
        }
        s.shots(&format!("job-{many}-{done}-open"), &[(1500.0, 900.0), (900.0, 900.0), (480.0, 900.0)], 400.0);
    }
    // One at work, one that failed, one that is quiet and one that asks.
    for (name, count, marks) in [
        ("three", 3, vec![]),
        ("swarm", 20, vec![]),
        ("failed", 3, vec![(1, Mark::Stopped, "The till is shut.")]),
        ("waits", 3, vec![(1, Mark::Asks, "May I run rm?")]),
        ("quiet", 3, vec![(1, Mark::Working { work: Work::Think }, "Read pay.rs")]),
    ] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        let (_, who) = job(&mut s, count, count / 4);
        let rows = marks
            .into_iter()
            .map(|(n, mark, line)| {
                let it = s.window.nova.desk.thing(who[n]).unwrap().clone();
                nova_model::Row::Thing(nova_model::Thing {
                    rev: 700,
                    did: Some(crate::nova::now() - 7 * 60_000),
                    mark,
                    line: line.into(),
                    ..it
                })
            })
            .collect();
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 700, rows, anew: false }));
        s.shots(&format!("signs-{name}"), &[(1440.0, 900.0), (900.0, 900.0)], 400.0);
        if matches!(name, "three" | "swarm") {
            for wide in [900.0, 1440.0] {
                s.window.ui.set_viewport(wide, 900.0, 2.0);
                s.run(400.0);
                s.over(s.one(".crew-switch"));
                s.run(1_000.0);
                assert_eq!(s.all(".over-view.open .crew-glass").len(), 1);
                s.shot(&format!("signs-{name}-hover-{wide}"));
                // The tall glass can cover the place where over_nothing parks the pointer.
                let field = s.one(".field");
                let (x, y) = s.middle(field);
                assert_eq!(s.window.ui.hit_test(x, y).and_then(|it| s.window.ui.closest(it, ".field")), Some(field));
                s.over(field);
                s.run(600.0);
                assert!(
                    s.all(".crew-glass, .over-view.open").is_empty(),
                    "{name} at {wide}: {} leaving",
                    s.all(".over-crew.bye").len()
                );
            }
        }
        s.watch();
        assert_eq!(s.all(".crew-switch[aria-expanded=true]").len(), 1);
        s.shots(&format!("signs-{name}-open"), &[(1440.0, 900.0), (900.0, 900.0)], 400.0);
    }
}

/// All of one piece of work beside its session: a line each in the order of time, the newest in sight, a question lit
/// together with its answer, those of one agent alone, and the way there and back.
#[test]
fn all_messages_of_a_piece_of_work_stand_beside_it() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let [a, b, _] = passes(&mut s, 61);
    let rows = s.all(".trace-row");
    assert_eq!((rows.len(), s.says(".trace-head .digits")), (61, "61 messages".into()));
    let says = |s: &Screen, it| s.window.ui.text_content(it);
    let first = says(&s, rows[0]);
    assert!(
        first.starts_with("0:07")
            && first.contains("Checks every till to Reads the till")
            && first.contains("Read the till and say"),
        "{first}"
    );
    assert!(
        says(&s, rows[60]).ends_with("Not delivered yet") && says(&s, rows[58]).contains("No answer yet"),
        "{} {}",
        says(&s, rows[58]),
        says(&s, rows[60])
    );
    let (page, last) = (s.one(".trace-rows"), s.rect(rows[60]));
    let page = s.rect(page);
    assert!(
        last[1] >= page[1] && last[1] + last[3] <= page[1] + page[3],
        "the newest is in sight: {last:?} in {page:?}"
    );
    s.over(rows[56]);
    s.run(200.0);
    assert_eq!(s.all(".trace-row.lit").len(), 2, "the question and its answer");
    s.press(".trace-who");
    s.run(200.0);
    s.choose("Reads the till");
    s.run(300.0);
    let of = s.all(".trace-row");
    assert!(of.len() < 61 && of.iter().all(|it| says(&s, *it).contains("Reads the till")), "{}", of.len());
    // To where it was said, and back.
    let line = of.into_iter().rev().find(|it| says(&s, *it).contains("Checks every till to Reads")).unwrap();
    s.press_with(line, PointerButton::Primary);
    s.run(400.0);
    assert_eq!(s.window.nova.desk.front(), nova_desk::View::Thing(b));
    s.press(".came-back");
    s.run(400.0);
    assert!(
        s.window.nova.desk.tab().is_some_and(|it| it.pane_of(nova_desk::View::Trace(a)).is_some())
            && s.all(".came-back").is_empty()
    );
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_agents_say_to_each_other() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let [a, b, c] = passes(&mut s, 25);
    let row = s.all(".trace-row")[20];
    s.over(row);
    s.still("trace-1440");
    s.window.ui.set_viewport(900.0, 900.0, 2.0);
    s.still("trace-900");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    let line = s.all(".trace-row")[22];
    s.press_with(line, PointerButton::Primary);
    s.still("trace-there");
    let (id, other) = (ItemId::new(), ItemId::new());
    let told = |id, to, name: &str, line: &str, waits| {
        Body::Did(Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: What::Asked,
            thing: Some(to),
            name: name.into(),
            no: None,
            picture: None,
            set: None,
            said: Some(nova_model::Sending { id, line: line.into(), waits }),
        })
    };
    let answers = vec![nova_model::Answered {
        to: id,
        from: b,
        last: None,
        why: Some(Why::Done),
        line: "It is charged once more in pay.ts, line 41".into(),
    }];
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(a)));
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    // Behind what stands there already, a few seconds ago.
    let bodies = [
        Body::Words { text: "I ask the two others where it goes wrong.".into(), done: true },
        told(id, b, "Reads the till", "Read the till and say where it charges twice", false),
        told(
            other,
            c,
            "Checks the prices",
            "Which gift price is right, the one in cart.ts or the one in the list of prices that the shop has?",
            true,
        ),
        Body::Said(Said {
            by: Who::Agent(a),
            text: "Reads the till is done.".into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers,
            left_out: false,
            chosen: vec![],
        }),
        Body::Words { text: "The first is found, the prices are still looked at.".into(), done: true },
    ];
    let items = (20..)
        .zip(bodies)
        .map(|(n, body)| Item {
            id: ItemId::new(),
            thing: a,
            n,
            rev: 500,
            at: crate::nova::now() - (25 - n as i64) * 20_000,
            run: None,
            stands: None,
            body,
        })
        .collect();
    s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Items { thing: a, rev: 500, items, older: None, anew: false }));
    s.run(400.0);
    s.still("talk-1440");
    s.window.ui.set_viewport(900.0, 900.0, 2.0);
    s.run(300.0);
    s.still("talk-900");
}

/// `cargo test -- --ignored --exact --nocapture`: 200 messages as they open, and as one goes over them.
#[test]
#[ignore = "measures, on an idle computer"]
fn how_long_200_messages_take() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let [a, ..] = passes(&mut s, 200);
    let took = |s: &mut Screen, opening: bool, does: &mut dyn FnMut(&mut Screen, usize)| {
        let mut all: Vec<f64> = (0..20)
            .map(|n| {
                let began = std::time::Instant::now();
                does(s, n);
                s.frame();
                began.elapsed().as_secs_f64() * 1_000.0
            })
            .collect();
        if opening {
            let opens = all.iter().skip(1).step_by(2);
            println!(
                "200 messages mean over {} opens: {:.3} ms",
                opens.len(),
                opens.clone().sum::<f64>() / opens.len() as f64
            );
        }
        let mean = all.iter().sum::<f64>() / all.len() as f64;
        all.sort_by(f64::total_cmp);
        format!("{mean:.3} mean, {:.2} in the middle, {:.2} at most", all[10], all[19])
    };
    let view = nova_desk::View::Trace(a);
    let opens = took(&mut s, true, &mut |s, n| {
        s.window.nova.act(|d| if n % 2 == 0 { d.go(nova_desk::View::Control) } else { d.go(view) })
    });
    let over = took(&mut s, false, &mut |s, n| {
        let row = s.all(".trace-row")[180 + n % 10];
        s.over(row);
    });
    let scrolls = took(&mut s, false, &mut |s, n| s.wheel(".trace-rows", if n < 10 { -90.0 } else { 90.0 }));
    println!("TOOK ms: opening and leaving {opens}; going over {over}; scrolling {scrolls}");
}

/// Under the newest answer stands how to copy it, how long ago it came and how long it took. Its tokens, and all of it under
/// an older one, come with the pointer. It lies in room that is there anyway: nothing moves, and nothing stands on anything else.
#[test]
fn an_answer_says_what_it_took_and_the_newest_one_always() {
    let mut s = talk("say It was ## so.");
    s.until("it rests", |s| s.says(".answer").contains("so.") && !s.window.nova.desk.paper(thing(s)).works);
    s.say("say I look.\nedit src/notes.md What it costs\nsay It is **mended**.\\n\\n- once");
    s.until("it rests", |s| {
        s.all(".told").len() == 2 && !s.all(".changed").is_empty() && !s.window.nova.desk.paper(thing(s)).works
    });
    s.over_nothing();
    // One second after its end the work goes into its line (99, #743), and from then on nothing moves.
    s.run(1_600.0);
    let seen = |s: &Screen, it| {
        s.window.ui.node(it).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0)
    };
    let (all, answers) = (s.all(".told"), s.all(".answer"));
    let (old, told, first, answer) = (all[0], all[1], answers[0], *answers.last().unwrap());
    let files = s.one(".changed");
    let before = [first, answer, files].map(|it| s.rect(it));
    assert_eq!([old, told].map(|it| seen(&s, it)), [0.0, 1.0]);
    // Who only passes brings no line.
    s.over(first);
    s.run(150.0);
    assert_eq!([old, told].map(|it| seen(&s, it)), [0.0, 1.0]);
    s.over_nothing();
    s.run(300.0);
    assert_eq!([old, told].map(|it| seen(&s, it)), [0.0, 1.0]);
    s.over(first);
    s.run(300.0);
    assert_eq!([old, told].map(|it| seen(&s, it)), [1.0, 1.0]);
    assert_eq!([first, answer, files].map(|it| s.rect(it)), before);
    let says: Vec<_> = s.window.ui.children(told).to_vec().into_iter().map(|it| s.window.ui.text_content(it)).collect();
    // "Under the answer" that it is done (#730), over it how long it took (#755, number 182), and nothing of it a second time. What its tests said stands there when it
    // changed no file, and else in the line of what proves it.
    assert!(says[0] == "Done" && says[2] == "just now", "{says:?}");
    let tokens = s.window.ui.query_all_in(told, ".told-by").unwrap()[0];
    assert!(
        s.window.ui.text_content(tokens).ends_with(" tokens written") && s.says(".took").starts_with("Worked for "),
        "{says:?}"
    );
    assert_eq!(seen(&s, tokens), 0.0, "what it cost is for who asks");
    s.over(answer);
    s.run(200.0);
    assert_eq!(seen(&s, tokens), 1.0);
    let (line, [_, answer, files]) = (s.rect(told), before);
    // Their letters stand 6 from each other (decided 64), and each has air of its own in its line: 2, 5 and 5.
    let words = s.rect(*s.all(".answer li").last().unwrap());
    let far = [files[1] + 5.0 - (words[1] + words[3] - 2.0), line[1] + 5.0 - (files[1] + files[3] - 5.0)];
    assert!(far.iter().all(|it| (it - 6.0).abs() <= 1.0), "{far:?}: {words:?}, {files:?}, {line:?}");
    for (told, text) in [(told, "It is **mended**.\n\n- once"), (old, "It was ## so.")] {
        let copy = s.part(told, ".told-copy");
        assert!(s.rect(copy)[0] >= s.rect(told)[0], "its ground is cut off on the left");
        let [x, _, wide, high] = s.rect(copy);
        // How work ended stands first, at the edge of the words. Under a plain answer that is the sign to copy it.
        let ends = s.window.ui.query_all_in(told, ".told-end").unwrap();
        let x = ends.first().map_or(x + 5.0, |it| s.rect(*it)[0]);
        assert_eq!(ends.len(), usize::from(text.contains("mended")));
        assert!(wide >= 24.0 && high >= 24.0 && (x - answer[0]).abs() < 1.0, "{x} under {answer:?}");
        s.press_with(copy, PointerButton::Primary);
        assert_eq!(s.clipboard().as_deref(), Some(text));
    }
}

/// Where nothing was changed there is nothing to prove, and what the tests said stands with how it ended (#730).
#[test]
fn the_tests_of_an_answer_that_changed_no_file_stand_in_its_quiet_line() {
    let mut s = talk("ran npm test => ok\nsay All is well.");
    s.until("it rests", |s| !s.all(".told").is_empty() && !s.window.nova.desk.paper(thing(s)).works);
    let says = s.says(".told");
    assert!(says.starts_with("Done") && says.contains("Tests passed"), "{says}");
    assert!(s.all(".proof").is_empty(), "it changed nothing");
}

/// What the person answered comes as they said it: only the answer in the bubble, and the question once, quietly above it.
/// The agent gets both in one message.
#[test]
fn an_answer_is_a_bubble_of_its_own_with_the_question_once_above_it() {
    let asked = "I could not find it by that name. Which one did you mean?";
    let ask = |answer| {
        let kind = AskKind::Choice { options: vec![], many: false, free: true };
        Body::Ask(Ask {
            id: AskId::new(),
            kind,
            text: asked.into(),
            why: String::new(),
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: nova_model::Wants::Word,
            state: AskState::Answered(nova_model::Answer::Words(answer)),
        })
    };
    let said = || {
        Body::Said(Said {
            by: Who::Me,
            text: format!("You asked: {asked}\nMy answer: The desktop one"),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ended = || Body::Ended(Ended { why: Why::Done, took: 42_000, ..Ended::default() });
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    // The turn went on after it asked.
    hears(&mut s, [ask("The desktop one".into()), words("I go on meanwhile."), ended(), said()]);
    assert_eq!((s.says(".bubble"), s.says(".replies")), ("The desktop one".into(), asked.into()));
    let [quiet, bubble] = [".replies", ".bubble"].map(|it| s.rect(s.one(it)));
    assert!(quiet[1] + quiet[3] <= bubble[1] && quiet[3] < 45.0, "{quiet:?} over {bubble:?}");
    if let Ok(to) = std::env::var("NOVA_SEEN") {
        s.picture(&std::path::Path::new(&to).join("answer-later.png"));
    }
    // It asked last: its line stands right above, so nothing is there twice.
    hears(&mut s, [words("One thing is open."), ask("The desktop one".into()), said()]);
    assert_eq!((s.says(".bubble"), s.all(".replies").len()), ("The desktop one".into(), 0));
    assert_eq!(s.says(".answered").trim(), asked);
    if let Ok(to) = std::env::var("NOVA_SEEN") {
        s.picture(&std::path::Path::new(&to).join("answer-next.png"));
    }
    assert_eq!(s.text().matches("The desktop one").count(), 1, "{}", s.text());
}

/// After a break the answers to all that was asked go to the agent in one message. Each of them stands under its own question, and
/// nothing of how it is sent is read.
#[test]
fn two_answers_in_one_message_stand_each_under_its_own_question() {
    let text = "You asked: Which colour?\nMy answer: Blue\n\nlike the old one\n\nYou asked: Which size?\nMy answer: 40";
    let said = Body::Said(Said {
        by: Who::Me,
        text: text.into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    });
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    hears(&mut s, [said]);
    assert!(!s.text().contains("You asked") && !s.text().contains("My answer"), "{}", s.text());
    let row = *s.all(".row-mine").last().unwrap();
    let [asked, says] = [".replies", ".bubble"].map(|what| s.window.ui.query_all_in(row, what).unwrap());
    let read = |all: &[NodeId]| all.iter().map(|it| s.window.ui.text_content(*it)).collect::<Vec<_>>();
    assert_eq!(read(&asked), ["Which colour?", "Which size?"]);
    assert_eq!(read(&says), ["Blue\n\nlike the old one", "40"]);
    let at: Vec<_> = [asked[0], says[0], asked[1], says[1]].map(|it| s.rect(it)).to_vec();
    assert!(at.windows(2).all(|it| it[0][1] + it[0][3] <= it[1][1]), "one under the other: {at:?}");
}

/// It says how long ago in words, and the time of the clock to whoever points at that.
#[test]
fn an_answer_of_before_says_how_long_ago_it_came() {
    let mut s = talk("say One");
    s.until("it rests", |s| s.says(".answer") == "One" && !s.window.nova.desk.paper(thing(s)).works);
    let (thing, at) = (thing(&s), crate::nova::now() - 200_000);
    let ended = Body::Ended(Ended { why: Why::Done, took: 42_000, ..Ended::default() });
    let items = [Body::Words { text: "Two".into(), done: true }, ended].into_iter().zip(1..);
    let items = items
        .map(|(body, n)| Item { id: ItemId::new(), thing, n, rev: 50, at, run: None, stands: None, body })
        .collect();
    s.window
        .nova
        .act(|d| d.hear(nova_desk::HERE, Down::Items { thing, rev: 50, items, older: Some(false), anew: true }));
    s.run(400.0);
    let told = s.one(".row-newest .told");
    // It did nothing but answer, so no sign stands under that, and no "Done" (decided 56).
    assert_eq!(s.window.ui.text_content(told), "3 min ago42 s");
    assert!(s.all(".row-newest .told-end").is_empty());
    let title = s
        .window
        .ui
        .attr(s.one(".row-newest .told span[title]"), "title")
        .and_then(|it| it.text().map(|it| it.into_owned()))
        .unwrap();
    assert!(title.len() >= 5 && title.as_bytes()[title.len() - 3] == b':', "{title}");
}

/// At the end of work stands how it ended and how long it took, with its sign (#730), and one line has all of it.
#[test]
fn how_work_ended_stands_in_one_line_with_when() {
    let mut s = talk("say One");
    s.until("it rests", |s| s.says(".answer") == "One" && !s.window.nova.desk.paper(thing(s)).works);
    let (thing, at) = (thing(&s), crate::nova::now() - 200_000);
    let ended = Body::Ended(Ended { why: Why::Done, took: 42_000, ..Ended::default() });
    let looked =
        Body::Call(Call { tool: Tool::Read, target: "till.ts".into(), state: CallState::Done, ..Call::default() });
    let items = [looked, Body::Words { text: "Two".into(), done: true }, ended].into_iter().zip(1..);
    let items = items
        .map(|(body, n)| Item { id: ItemId::new(), thing, n, rev: 50, at, run: None, stands: None, body })
        .collect();
    s.window
        .nova
        .act(|d| d.hear(nova_desk::HERE, Down::Items { thing, rev: 50, items, older: Some(false), anew: true }));
    later(&mut s);
    let told = s.one(".row-newest .told");
    // How long it took says the line over the answer (#755, number 182).
    assert_eq!((s.says(".took"), s.window.ui.text_content(told)), ("Worked for 42 s".into(), "Done3 min ago".into()));
    // "One point higher than 9 min ago beside it" (LEAD, 30 December).
    let [ends, ago] = [".told-end > .fades", "span[title]"].map(|it| {
        let mut node = s.window.ui.query_all_in(told, it).unwrap()[0];
        while let Some(inner) = s.window.ui.children(node).first() {
            node = *inner;
        }
        let end = stencil_ui::TextPos::new(&s.window.ui, node, 4);
        s.window.ui.text_rects(stencil_ui::TextPos::new(&s.window.ui, node, 0), end)[0]
    });
    assert!((ends.y - ago.y).abs() < 0.1 && (ends.h - ago.h).abs() < 0.1, "{ends:?} beside {ago:?}");
}

/// Only its code stands in a block: not of which kind it is, and Copy only over the block one points at. The same while the
/// answer comes, in the moment it ends, and in the bubbles of Nova.
#[test]
fn copy_lies_over_no_word_of_an_answer_while_it_comes_and_when_it_ends() {
    let steps = [
        "The first words of it.\\n\\n",
        "```te",
        "xt\\npass 12",
        "\\npass 13\\n",
        "``",
        "`\\n\\n",
        "- One\\n- T",
        "wo",
    ];
    let script = format!("say Now.\n{}", steps.map(|it| format!("more {it}\nsleep 60")).join("\n"));
    let mut s = Screen::new();
    for its in ["", ".from-nova "] {
        let nova = !its.is_empty();
        if nova {
            // By key, and the pointer is on nothing: what it lies on in the pane behind has its Copy.
            crate::reach::come(&mut s.window.nova);
            s.over_nothing();
            s.run(400.0);
        }
        s.say(&script);
        let seen = |s: &Screen, it| {
            s.window.ui.node(it).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0)
        };
        let (mut pictures, mut ends) = (0, None);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while ends.is_none_or(|at| at + 30 > pictures) {
            assert!(std::time::Instant::now() < until, "{}", s.text());
            pictures += 1;
            let on = if pictures % 2 == 0 { "p" } else { ".code" };
            if let Some(on) = s.all(&format!("{its}.answer {on}")).last().copied() {
                s.over(on);
            }
            s.frame();
            for head in s.all(".code-head") {
                let code = s.window.ui.closest(head, ".code").unwrap();
                let kind = s.part(head, "span");
                assert!(s.rect(kind)[2] == 0.0, "the kind of the code: {}", s.window.ui.text_content(head));
                let ([x, y, wide, high], [left, top, w, h]) = (s.rect(head), s.rect(code));
                // While a block still comes it has none, and nothing without a size is seen.
                assert!(
                    wide == 0.0
                        || seen(&s, head) == 0.0
                        || x >= left && x + wide <= left + w && y >= top && y + high <= top + h,
                    "Copy at {:?} of {:?}",
                    [x, y, wide, high],
                    [left, top, w, h]
                );
                assert!(
                    on == ".code" || wide == 0.0 || seen(&s, head) == 0.0,
                    "{its}{pictures}: Copy with the pointer on other words: {:?} in {:?}, {:?}",
                    s.rect(head),
                    s.rect(code),
                    s.all(&format!("{its}.answer p")).iter().map(|it| s.rect(*it)).collect::<Vec<_>>()
                );
            }
            // The one in the pane behind is whole since long.
            if ends.is_none()
                && !s.all(&format!("{its}.row-newest")).is_empty()
                && s.window.nova.desk.running().is_empty()
            {
                ends = Some(pictures);
            }
        }
        assert!(
            pictures > 40
                && s.says(&format!("{its}.answer")).contains("Two")
                && s.all(".code-copy").len() == 1 + usize::from(nova),
            "{pictures}"
        );
        let copy = *s.all(".code-copy").last().unwrap();
        s.over(copy);
        s.press_with(copy, PointerButton::Primary);
        assert_eq!(s.clipboard().as_deref(), Some("pass 12\npass 13"));
    }
}

/// Copy stands over its code, and never over the box when the code has scrolled away under that: Send is there.
#[test]
fn a_press_on_the_box_is_not_for_what_lies_under_it() {
    let lines = "Another line of it.\\n\\n".repeat(40);
    let mut s = talk(&format!("say {lines}```sh\\nnpm test\\n```\\n\\n{lines}That is all."));
    s.until("all of it", |s| s.says(".answer").ends_with("That is all."));
    s.run(400.0);
    let (copy, paper) = (s.one(".code-copy"), s.one(".pane.on .box"));
    let mut under = 0;
    for _ in 0..200 {
        s.wheel(".talk-scroll", -12.0);
        s.run(32.0);
        let ((x, y), [left, top, wide, high]) = (s.middle(copy), s.rect(paper));
        if x < left || x > left + wide || y < top || y >= top + high {
            continue;
        }
        under += 1;
        let hit = s.window.ui.hit_test(x, y).unwrap();
        assert!(s.window.ui.closest(hit, ".box").is_some(), "at {x} {y}: {:?}", s.window.ui.text_content(hit));
    }
    assert!(under > 3, "it went by under the box {under} times");
}

/// A long answer has a title, parts and parts of those, and one sees which is which. What it still needs stands behind a
/// box to tick, on one line with it and in the colour of all words. Copy comes with the pointer and takes no room.
#[test]
fn a_long_answer_shows_its_order_and_what_is_still_to_do() {
    let mut s = talk(
        "say # The shop\\n\\n## The form\\n\\n### The street\\n\\n- [x] A copy\\n- [ ] Your yes\\n\\n1. Copy\\n2. Go\\n\\n- One\\n\\n```sh\\nnpm test\\n```\\n\\nAnd *that* is all.",
    );
    s.until("all of it", |s| s.says(".answer").contains("is all"));
    s.run(300.0);
    let high = ["h1", "h2", "h3", "p"].map(|it| {
        let it = s.one(&format!(".answer {it}"));
        s.rect(it)[3]
    });
    assert!(high[0] > high[1] && high[1] > high[2] && high[2] == high[3], "{high:?}");
    let (boxes, words) = (s.all(".answer .cb"), s.all(".answer .task .li-t"));
    assert_eq!((boxes.len(), words.len()), (2, 2));
    let ink = |s: &Screen, it| s.window.ui.node(it).style().computed.color(stencil_ui::css::Property::Color);
    for (tick, words) in boxes.into_iter().zip(words) {
        assert_eq!(ink(&s, words), ink(&s, s.one(".answer .md > p, .answer p")));
        let (tick, words) = (s.rect(tick), s.rect(words));
        let off = tick[1] + tick[3] / 2.0 - words[1] - words[3] / 2.0;
        assert!(tick[2] > 10.0 && off.abs() < 1.0 && tick[0] + tick[2] < words[0], "{tick:?} before {words:?}");
    }
    // The words of all lists begin in one line, whatever stands before them.
    let begin: Vec<f32> = s.all(".answer .li-t").into_iter().map(|it| s.rect(it)[0]).collect();
    assert!(begin.len() == 5 && begin.iter().all(|it| *it == begin[0]), "{begin:?}");
    let (code, copy) = (s.one(".answer .code"), s.one(".answer .code-head"));
    let seen =
        |s: &Screen| s.window.ui.node(copy).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0);
    let line = s.rect(code)[3];
    assert!(line < 2.0 * 22.0 && seen(&s) == 0.0, "one line of code is {line} high");
    s.over(code);
    s.run(100.0);
    assert_eq!((seen(&s), s.rect(code)[3]), (1.0, line));
    // It may lie on a long command, so it has a ground of its own.
    let look = &s.window.ui.node(s.one(".answer .code-copy")).style().computed;
    assert_eq!(look.color(stencil_ui::css::Property::BackgroundColor).a(), 1.0, "one reads the command through it");
}

/// Agents write most of their headings as a line in bold. Such a line stands with what is under it and apart from what is over
/// it, and what is still to do is seen before one reads it.
#[test]
fn a_bold_line_leads_what_is_under_it_and_what_is_open_has_boxes() {
    let mut s = talk(
        "say All of it is in.\\n\\n**Done**\\n- The key\\n- The page:\\n  - its form\\n  - its foot\\n- The rest\\n\\n**Tested:** all of it, twice.\\n\\n**Still open**\\n- The price\\n\\nThat is all.",
    );
    s.until("all of it", |s| s.says(".answer").contains("That is all"));
    s.run(300.0);
    let all: Vec<_> =
        s.all(".answer .md > *").into_iter().map(|it| (s.rect(it), s.window.ui.text_content(it))).collect();
    let air = |i: usize| all[i].0[1] - all[i - 1].0[1] - all[i - 1].0[3];
    for (i, head) in [(1, "Done"), (4, "Still open")] {
        assert_eq!(all[i].1, head);
        assert!(air(i) >= 2.0 * air(i + 1) && air(i + 1) < 10.0, "{} over and {} under {head}", air(i), air(i + 1));
        assert!(all[i].0[3] < 26.0, "{head} is {} high", all[i].0[3]);
    }
    assert!(air(3) >= 20.0, "what begins bold is {} from what was before", air(3));
    // A line of its own is a heading, and not only bold words.
    let size =
        |s: &Screen, i: usize| s.window.ui.node(s.all(".answer .md > * > strong")[i]).style().computed.font_size();
    assert!(size(&s, 0) > size(&s, 1) && size(&s, 0) == size(&s, 2), "{:?}", [0, 1, 2].map(|i| size(&s, i)));
    // One sees where the points of a point end.
    let points: Vec<_> = s.all(".answer .li-t").into_iter().map(|it| s.rect(it)).collect();
    let [inner, after] = [points[3][1] - points[2][1], points[4][1] - points[3][1]];
    assert!(after > inner + 4.0, "{inner} between two of them, {after} after them");
    let dots = |s: &Screen, it| {
        s.window
            .ui
            .node(it)
            .style()
            .computed
            .is(stencil_ui::css::Property::ListStyleType, stencil_ui::css::Keyword::None)
    };
    let boxes: Vec<_> = s.all(".answer .md > ul > li").into_iter().map(|it| dots(&s, it)).collect();
    assert_eq!(boxes, [false, false, false, true], "what is done has dots, what is open a box");
}

/// Six columns go sideways under the first one in a usual window, and in a small one each row stands by itself. Numbers
/// stand at the right and a long column gets more room than a short one. The head stays while one reads on.
#[test]
fn a_table_is_read_across_and_its_head_stays() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let many = (1..60)
        .map(|n| format!("| Order {n} | {}.50 | It came on time and nobody had to ask for it a second time |\n", n * 7))
        .collect::<String>();
    let wide = include_str!("answers/02-six-columns.md");
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let said = |text: String| [Body::Words { text, done: true }];
    hears(&mut s, said(wide.into()));
    // These six columns need 863px, even the widest answer is 776px.
    for view in [1920.0, 1440.0, 900.0] {
        s.window.ui.set_viewport(view, 900.0, 1.0);
        s.run(300.0);
        let table = s.one(".answer .tbl");
        let (at, more) = (s.rect(table), s.window.ui.max_scroll(table).x);
        if view == 900.0 {
            // The last columns faded out at the right there, and nobody saw that they go on.
            let cells: Vec<_> = s.all(".answer tbody tr:first-child > td").into_iter().map(|it| s.rect(it)).collect();
            assert!(more <= 1.0 && cells.len() == 6, "{more} further at the right, {cells:?}");
            assert!(cells.windows(2).all(|it| it[1][1] > it[0][1]), "one under the other: {cells:?}");
            assert!(cells.iter().all(|it| it[0] >= at[0] - 0.6 && it[0] + it[2] <= at[0] + at[2] + 0.6), "{cells:?}");
            continue;
        }
        assert!(more > 1.0, "{more} further at the right in a window {view} wide");
        let [left, _, width, _] = s.rect(s.one(".answer"));
        assert_eq!((at[0], at[2]), (left, width), "{at:?} in {view}");
        {
            s.window.ui.set_scroll(table, more, 0.0);
            s.run(100.0);
            let cells: Vec<_> = s.all(".answer tbody tr:first-child > td").into_iter().map(|it| s.rect(it)).collect();
            assert!(
                (cells[0][0] - at[0]).abs() < 1.0 && (cells[5][0] + cells[5][2] - at[0] - at[2]).abs() < 1.0,
                "its first and its last column at {cells:?} in {at:?}"
            );
        }
        let high = s.all(".answer td").into_iter().map(|it| s.rect(it)[3]).fold(0.0, f32::max);
        assert!(high <= 6.0 * 22.0 + 12.0, "a row is {high} high in {view}");
    }
    hears(
        &mut s,
        said(format!("All of them:\n\n| Which | Price | What came of it |\n|---|---|---|\n{many}\nThat is all.")),
    );
    assert_eq!(s.window.ui.max_scroll(s.one(".answer .tbl")).x, 0.0, "three columns fit without scrolling");
    let cells: Vec<_> = s.all(".answer tr:nth-child(3) > td").into_iter().map(|it| s.rect(it)).collect();
    assert!(cells[2][2] > 2.0 * cells[0][2], "{cells:?}");
    let right = |s: &Screen, it| {
        s.window.ui.node(it).style().computed.is(stencil_ui::css::Property::TextAlign, stencil_ui::css::Keyword::Right)
    };
    let sides: Vec<_> = s.all(".answer th, .answer tr:nth-child(3) > td").into_iter().map(|it| right(&s, it)).collect();
    assert_eq!(sides, [false, true, false, false, true, false], "the head of a number stands over it");
    let (head, scroll) = (s.one(".answer thead"), s.one(".talk-scroll"));
    s.wheel(".talk-scroll", -600.0);
    s.run(500.0);
    let (head, scroll) = (s.rect(head), s.rect(scroll));
    assert!((head[1] - scroll[1]).abs() < 30.0, "its head is at {head:?} in {scroll:?}");
}

/// Six kinds of answers one gets all day (`answers/22` to `27`). Words, tables and the box have one edge at the right, long
/// lines have air between them, and long code scrolls inside the same edges.
#[test]
fn an_answer_is_easy_to_read_in_every_room() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let mut faults = vec![];
    for (name, text) in [
        ("report", include_str!("answers/23-report.md")),
        ("code", include_str!("answers/24-code.md")),
        ("failed", include_str!("answers/27-failed.md")),
    ] {
        for wide in [900.0, 1440.0, 1920.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            hears(&mut s, [Body::Words { text: text.into(), done: true }]);
            s.run(300.0);
            let [left, _, column, _] = s.rect(s.one(".answer"));
            for words in s.all(".answer .md > p, .answer .md > ul, .answer .md > ol") {
                let it = s.rect(words);
                if (it[0], it[2]) != (left, column) {
                    faults.push(format!("{name} at {wide}: {it:?} in {left} {column}"));
                }
            }
            let size = s.window.ui.node(s.all(".answer .md > p")[0]).style().computed.font_size();
            let line =
                s.all(".answer .md > p, .answer .li-t").into_iter().map(|it| s.rect(it)[3]).fold(f32::MAX, f32::min);
            if line < 1.6 * size {
                faults.push(format!("{name} at {wide}: letters of {size} on lines of {line}"));
            }
            for code in s.all(".answer .code") {
                let pre = s.part(code, "pre");
                let (it, cut) = (s.rect(code), s.window.ui.max_scroll(pre).x);
                let longest = s.window.ui.text_content(pre).lines().map(|it| it.trim_end().len()).max().unwrap();
                if (it[0], it[2]) != (left, column) {
                    faults.push(format!(
                        "{name} at {wide}: code of {longest} letters is {} wide in {column}, {cut} of it cut",
                        it[2]
                    ));
                }
            }
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// While long code comes it stands in parts that look like one: all are as wide, they only get wider, and the end of the answer
/// moves none of them.
#[test]
fn code_that_comes_has_one_edge_at_the_right_and_its_end_moves_nothing() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    let text = include_str!("answers/24-code.md");
    let row = s.one(".row-answer");
    let at = s.window.ui.create(Tag::Div);
    s.window.ui.append(row, at);
    let (mut was, mut parts) = (vec![], 0);
    for end in
        (0..text.len()).step_by(41).skip(1).filter(|end| text.is_char_boundary(*end)).chain([text.len(), text.len()])
    {
        let done = end == text.len() && !was.is_empty() && parts > 0;
        super::rows::say(&mut s.window.ui, at, &text[..end], (!done).then_some(""));
        s.frame();
        let top = s.rect(at)[1];
        // The command behind it is a piece of its own.
        let (short, long): (Vec<_>, Vec<_>) = s
            .window
            .ui
            .query_all_in(at, ".code")
            .unwrap()
            .into_iter()
            .partition(|it| s.window.ui.text_content(*it).contains("npm"));
        assert!(short.into_iter().all(|it| s.rect(it)[2] == 680.0), "one short line is as wide as the long ones");
        let now: Vec<_> = long.into_iter().map(|it| s.rect(it)).map(|it| [it[1] - top, it[2]]).collect();
        assert!(now.iter().all(|it| it[1] == 680.0), "at {end} its parts are {now:?}");
        if let (Some(was), Some(now)) = (was.first(), now.first()) {
            let (was, now): ([f32; 2], [f32; 2]) = (*was, *now);
            assert!(now[0] == was[0] && now[1] >= was[1], "at {end} from {was:?} to {now:?}");
        }
        parts = parts.max(now.len());
        was = now;
    }
    assert!(parts > 1 && was[0][1] == 680.0, "{parts} parts, {was:?}");
}

/// What Git writes over a change is the least of it: one line without a ground of its own. A change stands as near to its words
/// as code does, a name in bold words is as bold, and an answer is apart from the steps before it.
#[test]
fn what_leads_to_a_change_or_an_answer_is_told_from_it() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(900.0, 900.0, 1.0);
    let step = Body::Call(Call {
        tool: Tool::Run,
        target: "npm test".into(),
        state: nova_model::CallState::Done,
        ..Call::default()
    });
    hears(
        &mut s,
        [
            step,
            Body::Words {
                text: format!(
                    "**Ask `find` for it.** So:\n\n```sh\nnpm test\n```\n\n{}",
                    include_str!("answers/25-diff.md")
                ),
                done: true,
            },
        ],
    );
    s.run(300.0);
    let [head, diff, code] = [".md-diff-unified .md-dsep", ".md-diff", ".answer .code"].map(|it| s.rect(s.one(it)));
    let ground = |s: &Screen, it| {
        s.window.ui.node(s.one(it)).style().computed.color(stencil_ui::css::Property::BackgroundColor).a()
    };
    let over = |s: &mut Screen, it: [f32; 4]| {
        s.all(".answer .md > p")
            .into_iter()
            .map(|p| s.rect(p))
            .map(|p| it[1] - p[1] - p[3])
            .filter(|air| *air >= 0.0)
            .fold(f32::MAX, f32::min)
    };
    let [over_diff, over_code] = [diff, code].map(|it| over(&mut s, it));
    let bold = [".answer strong", ".answer strong code"]
        .map(|it| s.window.ui.node(s.all(it)[0]).style().computed.number(stencil_ui::css::Property::FontWeight));
    let (step, words) = (s.rect(s.one(".told-now")), s.rect(s.all(".answer p")[0]));
    let is = (
        head[3] < 30.0,
        ground(&s, ".md-diff-unified .md-dsep") == 0.0,
        (over_diff - over_code).abs() < 0.6,
        bold[0] == bold[1],
        // From step to step, letters to letters (decided 64): the line of the step has 6 to spare, and that of the words 3.
        (words[1] - step[1] - step[3] - 3.0).abs() <= 1.0,
    );
    assert_eq!(
        is,
        (true, true, true, true, true),
        "its head is {} high, {} over it and {} over code, {bold:?}, {} after the steps",
        head[3],
        over_diff,
        over_code,
        words[1] - step[1] - step[3]
    );
}

/// What one takes out of an answer with the hand is what stands there, and no sign of the window comes with it: a table for a
/// table, also in the order one gave it, a change without its numbers, a piece of code and the whole answer.
#[test]
fn what_is_copied_out_of_an_answer_is_clean() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(1440.0, 2400.0, 1.0);
    let pulls = |s: &mut Screen, from: NodeId, to: NodeId| {
        let ([x, y, _, _], [left, top, wide, high]) = (s.rect(from), s.rect(to));
        s.pulls((x + 1.0, y + 8.0), (left + wide - 1.0, top + high - 8.0));
        s.does(InputEvent::Command(EditCommand::Copy));
        s.clipboard().expect("something was copied")
    };
    hears(&mut s, [Body::Words { text: include_str!("answers/23-report.md").into(), done: true }]);
    s.run(300.0);
    let (head, cells) = (s.all(".answer th")[0], s.all(".answer td"));
    let rows = [
        "First page\t12,480\t0.41 s\t0.44 s\t0.44 s",
        "Search\t8,214\t0.29 s\t2.94 s\t0.31 s",
        "Product\t31,077\t0.38 s\t0.52 s\t0.37 s",
        "Basket\t2,950\t0.22 s\t0.25 s\t0.25 s",
        "Orders of a customer\t640\t0.61 s\t1.80 s\t0.58 s",
    ];
    let table = |order: [usize; 5]| {
        format!("Page\tOpened a day\tBefore\tNow\tWith the index\n{}", order.map(|i| rows[i]).join("\n"))
    };
    let whole = pulls(&mut s, cells[0], *cells.last().unwrap());
    assert_eq!(whole, rows.join("\n"));
    s.press_with(s.all(".answer th")[1], PointerButton::Primary);
    s.run(300.0);
    let last = *s.all(".answer td").last().unwrap();
    assert_eq!(pulls(&mut s, head, last), table([2, 0, 1, 3, 4]));
    for (text, what) in
        [(include_str!("answers/25-diff.md"), ".md-dl"), (include_str!("answers/24-code.md"), ".code-copy")]
    {
        hears(&mut s, [Body::Words { text: text.into(), done: true }]);
        s.run(300.0);
        if what == ".md-dl" {
            let lines = s.all(".answer .md-diff-unified .md-dl");
            let from = s.window.ui.query_all_in(lines[1], ".md-dt").unwrap()[0];
            let copied = pulls(&mut s, from, lines[2]);
            assert_eq!(
                copied,
                "where: eq(orders.number, number),\n    where: and(eq(orders.number, number), eq(orders.mail, mail.toLowerCase())),"
            );
        } else {
            s.over(s.all(".answer .code")[0]);
            s.run(100.0);
            s.press_with(s.all(what)[0], PointerButton::Primary);
            let code = text.split("```ts\n").nth(1).unwrap().split("\n```").next().unwrap();
            assert_eq!(s.clipboard().as_deref(), Some(code));
        }
    }
}

/// The hand is on the keys alone since before the table came: its cells are apart as well.
#[test]
fn a_table_that_came_after_the_last_press_is_copied_with_the_keys_alone() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(1440.0, 2400.0, 1.0);
    s.press_with(s.all(".answer p")[0], PointerButton::Primary);
    hears(&mut s, [Body::Words { text: include_str!("answers/23-report.md").into(), done: true }]);
    s.run(300.0);
    let whole = s.copies_all();
    assert!(whole.contains("| Search | 8,214 | 0.29 s |") || whole.contains("Search\t8,214\t0.29 s"), "{whole}");
}

/// The press was before the table came, and the hand went on over it when it was there. Then only the keys: the kit makes no
/// choice larger with Shift and an arrow outside a field, so that changes nothing in what is chosen.
#[test]
fn a_table_that_came_under_the_hand_is_copied_with_its_cells_apart() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(1440.0, 2400.0, 1.0);
    let leads = "Here it is, and what comes after it takes its time.\n\n".repeat(20);
    hears(&mut s, [Body::Words { text: leads.clone(), done: false }]);
    let thing = thing(&s);
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let [x, y, _, high] = s.rect(s.all(".answer p")[0]);
    let (from, pointer, mods) = ((x + 1.0, y + high / 2.0), Pointer::default(), Modifiers::default());
    s.carries(from, (from.0 + 8.0, from.1));
    s.window.nova.hear(
        nova_desk::HERE,
        vec![Down::Grow { thing, item, at: leads.len() as u64, text: include_str!("answers/23-report.md").into() }],
    );
    s.reads_all();
    s.run(700.0);
    let [x, y, wide, high] = s.rect(s.all(".answer td")[9]);
    let to = (x + wide - 1.0, y + high - 8.0);
    s.does(InputEvent::PointerMove { x: to.0, y: to.1, pointer, mods });
    s.does(InputEvent::PointerUp { x: to.0, y: to.1, button: PointerButton::Primary, pointer, mods });
    s.run(64.0);
    let chosen = |s: &Screen| stencil_ui::input::selection_text(&s.window.ui);
    let was = chosen(&s);
    for key in [Key::Down, Key::Right] {
        s.key(key, Modifiers { shift: true, ..mods });
    }
    assert_eq!(chosen(&s), was);
    s.key(Key::Char('c'), Modifiers { primary: true, ..mods });
    let copied = s.clipboard().expect("something was copied");
    assert!(
        copied.ends_with("\nFirst page\t12,480\t0.41 s\t0.44 s\t0.44 s\nSearch\t8,214\t0.29 s\t2.94 s\t0.31 s"),
        "{:?}",
        copied.split("Page").last()
    );
}

/// The same table, copied through the menu (Edit -> Copy) instead of a key: its cells stay apart there too.
#[test]
fn a_table_that_came_under_the_hand_is_copied_from_the_menu_with_its_cells_apart() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(1440.0, 2400.0, 1.0);
    let leads = "Here it is, and what comes after it takes its time.\n\n".repeat(20);
    hears(&mut s, [Body::Words { text: leads.clone(), done: false }]);
    let thing = thing(&s);
    let item = s.window.nova.desk.row(thing, 0).unwrap().id.item;
    let [x, y, _, high] = s.rect(s.all(".answer p")[0]);
    let (from, pointer, mods) = ((x + 1.0, y + high / 2.0), Pointer::default(), Modifiers::default());
    s.carries(from, (from.0 + 8.0, from.1));
    s.window.nova.hear(
        nova_desk::HERE,
        vec![Down::Grow { thing, item, at: leads.len() as u64, text: include_str!("answers/23-report.md").into() }],
    );
    s.reads_all();
    s.run(700.0);
    let [x, y, wide, high] = s.rect(s.all(".answer td")[9]);
    let to = (x + wide - 1.0, y + high - 8.0);
    s.does(InputEvent::PointerMove { x: to.0, y: to.1, pointer, mods });
    s.does(InputEvent::PointerUp { x: to.0, y: to.1, button: PointerButton::Primary, pointer, mods });
    s.run(64.0);
    s.does(InputEvent::Command(EditCommand::Copy));
    let copied = s.clipboard().expect("something was copied");
    assert!(
        copied.ends_with("\nFirst page\t12,480\t0.41 s\t0.44 s\t0.44 s\nSearch\t8,214\t0.29 s\t2.94 s\t0.31 s"),
        "{:?}",
        copied.split("Page").last()
    );
}

/// A word that arrives after a finished table or diagram must not re-arm its size observer on every update.
#[test]
fn an_unchanged_table_or_diagram_does_not_fire_its_size_observer_again() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let row = s.one(".row-answer");
    let at = s.window.ui.create(Tag::Div);
    s.window.ui.append(row, at);
    let mut view = super::rows::view().streaming(true).mount(&mut s.window.ui, at);
    view.set_source(&mut s.window.ui, "| Page | Count |\n|---|---|\n| Home | 10 |\n\nFirst");
    super::rows::sets(&mut s.window.ui, &view, 0, None);
    s.frame();
    s.frame();
    view.append(&mut s.window.ui, " word");
    super::rows::sets(&mut s.window.ui, &view, 0, None);
    s.window.ui.begin_layout_batch();
    let fired = s.window.ui.finish_layout(|_| {});
    assert!(!fired, "unchanged table re-armed its size observer");
    // A table whose columns stay the same while its rows are made anew still gets its tracks.
    let mut table = super::rows::view().streaming(true).mount(&mut s.window.ui, at);
    table.set_source(&mut s.window.ui, "| Page | Count |\n|---|---|\n| Home | 10 |");
    super::rows::sets(&mut s.window.ui, &table, 0, None);
    table.append(&mut s.window.ui, "\n| Shop | 20 |");
    super::rows::sets(&mut s.window.ui, &table, 0, None);
    s.frame();
    let tbl = s.window.ui.query_all_in(table.root, ".tbl").unwrap()[0];
    assert!(s.window.ui.has_class(tbl, "even") && s.window.ui.node(tbl).style().computed.var("--columns").is_some());
}

/// Whatever closes while an answer comes, a table, code, a change, a list: all that stood before it stays where it is and as
/// large as it is, letter by letter, and the end of the answer changes nothing either. In a window with room beside the
/// words and in one without. The head of a table stays in sight by itself, and its columns may get wider (`a_table_stands_still...`).
#[test]
fn nothing_jumps_when_a_table_or_code_closes() {
    let mut faults = vec![];
    for (name, text) in [
        ("report", include_str!("answers/23-report.md")),
        ("code", include_str!("answers/24-code.md")),
        ("diff", include_str!("answers/25-diff.md")),
        ("links", include_str!("answers/26-links.md")),
        ("failed", include_str!("answers/27-failed.md")),
    ] {
        // Where a part ends or begins, each letter on both sides of it.
        let ends: Vec<_> = text
            .match_indices("\n\n")
            .map(|it| it.0)
            .chain(text.match_indices("```").map(|it| it.0))
            .chain([text.len()])
            .collect();
        for wide in [900.0, 1440.0] {
            let mut s = talk("say Good");
            s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            let row = s.one(".row-answer");
            let at = s.window.ui.create(Tag::Div);
            s.window.ui.append(row, at);
            let mut had: Vec<(String, [f32; 4])> = vec![];
            for end in (1..=text.len())
                .filter(|it| {
                    text.is_char_boundary(*it) && (it % 60 == 0 || ends.iter().any(|end| end.abs_diff(*it) < 6))
                })
                .chain([text.len() + 1])
            {
                let live = end <= text.len();
                super::rows::say(&mut s.window.ui, at, &text[..end.min(text.len())], live.then_some(""));
                s.frame();
                let [left, top, ..] = s.rect(at);
                let parts = s
                    .window
                    .ui
                    .query_all_in(at, ".md > :is(p, h1, h2, h3, ul, ol, .code, .md-diff), .li-t, tbody tr, .md-dl")
                    .unwrap();
                let now: Vec<_> = parts
                    .into_iter()
                    .map(|it| (s.window.ui.node(it).tag(), s.window.ui.text_content(it), s.rect(it)))
                    .map(|(tag, says, it)| {
                        let wide = if tag == Some(Tag::Tr) { 0.0 } else { it[2] };
                        (format!("{tag:?} {says}"), [it[0] - left, it[1] - top, wide, it[3]])
                    })
                    .collect();
                // One whose words are still the same. Code in parts becomes one piece, and that is another test.
                let mut left = now.iter();
                for (says, was) in &had {
                    if let Some((_, is)) = left.clone().find(|it| it.0 == *says) {
                        left.by_ref().find(|it| it.0 == *says);
                        let moved = was.iter().zip(is).any(|(was, is)| (was - is).abs() > 0.6);
                        if moved && was[3] > 0.0 && is[3] > 0.0 {
                            faults.push(format!(
                                "{name} at {wide}, {end} of {}: {:?} from {was:?} to {is:?}",
                                text.len(),
                                says.chars().take(40).collect::<String>()
                            ));
                        }
                    }
                }
                had = now;
            }
        }
    }
    assert!(faults.is_empty(), "{} jumps: {:#?}", faults.len(), &faults[..faults.len().min(30)]);
}

/// In a pane as narrow as half of a small window a long name goes on in the next line, and does not stand there as a box of its
/// own whose dot is beside its last line.
#[test]
fn a_long_name_in_a_list_begins_beside_its_dot_in_a_narrow_pane() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(420.0, 900.0, 1.0);
    hears(&mut s, [Body::Words { text: include_str!("answers/26-links.md").into(), done: true }]);
    s.run(300.0);
    let name = s
        .all(".answer li code")
        .into_iter()
        .find(|it| s.window.ui.text_content(*it).ends_with("capitals.sql"))
        .unwrap();
    let doc = &s.window.ui;
    let words = *doc.children(name).last().unwrap();
    let lines = doc.text_rects(
        stencil_ui::TextPos::new(doc, words, 0),
        stencil_ui::TextPos::new(doc, words, doc.text_content(words).len()),
    );
    let (behind, last) = (
        doc.children(doc.parent(name).unwrap()).iter().copied().skip_while(|it| *it != name).nth(1).unwrap(),
        lines[lines.len() - 1],
    );
    let goes_on = doc.text_rects(stencil_ui::TextPos::new(doc, behind, 0), stencil_ui::TextPos::new(doc, behind, 4))[0];
    assert!(
        (goes_on.y + goes_on.h / 2.0 - last.y - last.h / 2.0).abs() < 4.0,
        "its last line is at {last:?}, and what follows at {goes_on:?}"
    );
}

/// What a command printed is read and not worked on: where there is no room beside it, its lines go on below and nothing of
/// what went wrong is cut. Code stays as it was written.
#[test]
fn a_log_is_never_cut_and_code_keeps_its_lines() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(900.0, 900.0, 1.0);
    for (text, cut) in [(include_str!("answers/27-failed.md"), false), (include_str!("answers/24-code.md"), true)] {
        hears(&mut s, [Body::Words { text: text.into(), done: true }]);
        s.run(300.0);
        let pre = s.all(".answer .code pre")[0];
        assert_eq!(
            s.window.ui.max_scroll(pre).x > 1.0,
            cut,
            "{}",
            s.window.ui.text_content(pre).lines().next().unwrap()
        );
    }
}

/// While an answer comes, nothing that one can read already moves: twenty real ones, some words more with each picture.
#[test]
fn no_word_of_an_answer_moves_while_the_rest_of_it_comes() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let body = s.window.ui.body();
    for file in std::fs::read_dir("src/talk/answers")
        .unwrap()
        .map(|it| it.unwrap().path())
        .filter(|it| it.extension().is_some_and(|it| it == "md"))
    {
        let text = std::fs::read_to_string(&file).unwrap();
        let doc = &mut s.window.ui;
        let node = doc.create(Tag::Div);
        doc.set_style(node, "position: absolute; top: 0; left: 0; width: 566px");
        doc.append(body, node);
        let mut had: Vec<(String, f32)> = vec![];
        for end in (1..text.len()).step_by(37).filter(|end| text.is_char_boundary(*end)) {
            super::rows::say(&mut s.window.ui, node, &text[..end], Some(""));
            s.frame();
            // The next drawing is made out of sight and has no place yet.
            let now: Vec<_> = s
                .all(".answer .md:not(.draws) > *")
                .into_iter()
                .map(|it| (s.window.ui.text_content(it), s.rect(it)[1]))
                .collect();
            // Also the one that is being written stays where it began.
            for ((says, was), (_, is)) in had.iter().zip(&now) {
                assert!((was - is).abs() < 0.6, "{} at {end}: {says:?} went from {was} to {is}", file.display());
            }
            had = now;
        }
        s.window.ui.remove(node);
    }
}

/// Its fence closes and words follow before it is drawn whole: they come when its height is known, and stay where they came.
#[test]
fn what_stands_under_a_diagram_does_not_move_when_it_is_drawn() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let (body, node) = (s.window.ui.body(), s.window.ui.create(Tag::Div));
    s.window.ui.set_style(node, "position: absolute; top: 0; left: 0; width: 566px");
    s.window.ui.append(body, node);
    // The kit lays out one that is too wide a second time and does not say so: this one never is.
    let text =
        "```mermaid\nflowchart TD\n  A[Shop] --> B[Queue]\n  B --> C[Oven]\n  C --> D[Shelf]\n```\n\nThe queue is new.";
    let (open, words) = (text.find("  C -->").unwrap(), "The queue is new.");
    let until = text.find(words).unwrap() + words.len();
    super::rows::say(&mut s.window.ui, node, &text[..open], Some(""));
    let mut at = vec![];
    let begun = std::time::Instant::now();
    while at.len() < 6 || !s.all(".draws, .mmd-wait").is_empty() {
        assert!(begun.elapsed().as_secs() < 20, "never drawn, its words at {at:?}");
        super::rows::say(&mut s.window.ui, node, &text[..until], Some(""));
        s.frame();
        let under = s.all(".answer .md > p").into_iter().find(|it| s.window.ui.text_content(*it).starts_with(words));
        at.extend(under.map(|it| s.rect(it)[1]));
    }
    assert!(at.iter().all(|it| (it - at[0]).abs() < 0.6), "{at:?}");
}

/// The first diagram is still being drawn when the second one already comes. The words between them wait for the first, and it
/// never stands a second time where the second one will be.
#[test]
fn a_diagram_that_is_drawn_late_never_stands_in_the_place_of_the_next_one() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let (body, node) = (s.window.ui.body(), s.window.ui.create(Tag::Div));
    s.window.ui.set_style(node, "position: absolute; top: 0; left: 0; width: 566px");
    s.window.ui.append(body, node);
    let text = include_str!("answers/21-a-diagram.md");
    let (first, second) = (text.find("```\n\nThe queue").unwrap(), text.find("  Q->>B").unwrap());
    super::rows::say(&mut s.window.ui, node, &text[..first], Some(""));
    // They are drawn one after the other. This large one is asked for before the first one can be laid out the other way.
    let large: String = (0..150).map(|n| format!("  N{n}[Step {n}] --> N{}\n", n + 1)).collect();
    let beside = s.window.ui.create(Tag::Div);
    s.window.ui.append(body, beside);
    super::rows::page(&mut s.window.ui, beside, &format!("```mermaid\nflowchart TD\n{large}```"));
    // No picture is made in between, so the first one cannot be there yet, however quick it is drawn.
    super::rows::say(&mut s.window.ui, node, &text[..second], Some(""));
    assert!(!s.says(".answer").contains("The queue is new"), "it was drawn at once, so this tries nothing");
    let (mut seen, mut under, begun) = (vec![], Vec::<f32>::new(), std::time::Instant::now());
    while !seen.last().is_some_and(|it: &Vec<String>| it.iter().any(|it| it.contains("sequenceDiagram"))) {
        assert!(begun.elapsed().as_secs() < 20, "the second is never drawn: {seen:?}");
        s.frame();
        let now: Vec<_> = s
            .all(".answer > .md:not(.draws) .mfig")
            .into_iter()
            .map(|it| format!("{} at {}", s.window.ui.text_content(it), s.rect(it)[1]))
            .collect();
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        let words = s.all(".answer .md > p");
        let words = words.into_iter().find(|it| s.window.ui.text_content(*it).starts_with("The queue is new"));
        under.extend(words.map(|it| s.rect(it)[1]));
    }
    // The first one is too wide and is laid out a second time, from top to bottom: its words come after that.
    assert!(
        !under.is_empty() && under.iter().all(|it| (it - under[0]).abs() < 0.6),
        "what stands under the first one moved: {under:?}"
    );
    let twice = |it: &Vec<String>| it.iter().filter(|it| it.contains("flowchart")).count() > 1;
    assert!(!seen.iter().any(twice), "the first one stands there twice: {seen:#?}");
}

/// What is opened again is there all at once: an answer that is finished, and a page such as a plan or a file. Its diagram is
/// drawn beside it, and the words under that one come when it stands as it stays.
#[test]
fn words_under_a_diagram_that_is_opened_again_never_move() {
    let text = include_str!("answers/21-a-diagram.md");
    for finished in [true, false] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(900.0, 700.0, 1.0);
        let (body, node) = (s.window.ui.body(), s.window.ui.create(Tag::Div));
        s.window.ui.set_style(node, "position: absolute; top: 0; left: 0; width: 566px");
        s.window.ui.append(body, node);
        // Each has a diagram of its own, or the second time it would be there at once.
        let text = text.replace("Shop]", if finished { "Shop A]" } else { "Shop B]" });
        if finished {
            super::rows::say(&mut s.window.ui, node, &text, None);
        } else {
            s.window.ui.add_class(node, "answer");
            super::rows::page(&mut s.window.ui, node, &text);
        }
        never_moves(&mut s, node);
    }
}

/// The kit draws one diagram after the other: what is asked for after this one waits.
pub fn draws_long(s: &mut Screen, name: &str) {
    let (body, beside) = (s.window.ui.body(), s.window.ui.create(Tag::Div));
    s.window.ui.append(body, beside);
    let large: String = (0..150).map(|n| format!("  N{n}[{name} {n}] --> N{}\n", n + 1)).collect();
    super::rows::page(&mut s.window.ui, beside, &format!("```mermaid\nflowchart TD\n{large}```"));
}

/// From the first picture in which one sees them, what stands under the diagrams in here stays where it is.
pub fn never_moves(s: &mut Screen, node: NodeId) {
    assert!(
        !s.window.ui.query_all_in(node, ".mmd-wait").unwrap().is_empty(),
        "it is there at once, so this tries nothing"
    );
    // This one comes before any is laid out the other way.
    draws_long(s, "Step");
    let (mut had, mut still) = (Vec::<(String, f32)>::new(), 0);
    // A full computer draws slowly, but it goes on drawing.
    let (mut waits, mut since) = (usize::MAX, std::time::Instant::now());
    while still < 5 {
        let now = s.all(".mmd-wait").len();
        if now != waits {
            (waits, since) = (now, std::time::Instant::now());
        }
        assert!(since.elapsed().as_secs() < 20, "never drawn, {waits} wait");
        // How long they wait at the most is another test.
        s.stands();
        // The first one is too wide, so it stands as it stays when it goes from top to bottom.
        let first = s.window.ui.query_all_in(node, ".mfig-body > svg").unwrap().first().map(|it| s.rect(*it));
        let stands = first.is_some_and(|[_, _, w, h]| h > w) && s.all(".mmd-wait, .draws").is_empty();
        still = if stands { still + 1 } else { 0 };
        let all = s.window.ui.query_all_in(node, ".md > :is(p, h2, ul)").unwrap();
        let seen: Vec<_> = all.into_iter().filter(|it| s.window.ui.visible(*it)).collect();
        let now: Vec<_> = seen.into_iter().map(|it| (s.window.ui.text_content(it), s.rect(it)[1])).collect();
        for (says, was) in &had {
            let is = now.iter().find(|it| it.0 == *says).map(|it| it.1);
            assert!(is.is_some_and(|is| (is - was).abs() < 0.6), "{says:?} went from {was} to {is:?}");
        }
        had = now;
    }
    assert!(had.len() > 5, "only {had:?} came");
}

/// A row goes while its diagram is still being drawn, and nobody waits for that one any more.
#[test]
fn a_diagram_that_went_with_its_row_is_waited_for_no_more() {
    let mut s = Screen::new();
    let body = s.window.ui.body();
    let doc = &mut s.window.ui;
    let node = doc.create(Tag::Div);
    doc.append(body, node);
    super::rows::page(doc, node, "```mermaid\nflowchart TD\n  A[Gone] --> B[Before]\n```");
    assert!(super::rows::undrawn(doc).borrow().len() == 1 && super::rows::draws(doc, node));
    doc.remove(node);
    assert!(super::rows::undrawn(doc).borrow().is_empty());
}

/// Twelve large diagrams take seconds. Words that come late are worse than words that move once.
#[test]
fn words_under_diagrams_that_take_long_come_after_a_moment() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    let (body, node) = (s.window.ui.body(), s.window.ui.create(Tag::Div));
    s.window.ui.set_style(node, "position: absolute; top: 0; left: 0; width: 566px");
    s.window.ui.add_class(node, "answer");
    s.window.ui.append(body, node);
    let mut text = "The first words.\n\n".to_owned();
    for it in 0..12 {
        let lines: String = (0..150).map(|n| format!("  N{n}[Part {it} {n}] --> N{}\n", n + 1)).collect();
        text += &format!("```mermaid\nflowchart TD\n{lines}```\n\nUnder {it}.\n\n");
    }
    let begun = s.now;
    super::rows::page(&mut s.window.ui, node, &text);
    loop {
        s.frame();
        let all = s.all(".answer > .md > p");
        assert!(s.window.ui.visible(all[0]), "what stands above them is there at once");
        let last = s.window.ui.visible(all[all.len() - 1]);
        let (waits, gone) = (s.all(".mmd-wait").len(), s.now - begun);
        assert!(waits > 0, "all were drawn within {gone} ms, so this tries nothing");
        assert!(last || gone < 300.0 + 32.0, "its last words are not there after {gone} ms, {waits} wait");
        if last {
            assert!(gone >= 300.0, "its last words came after {gone} ms, and move with each of them");
            break;
        }
    }
}

/// Who opens a finished talk reads its end. That stays where it is while the diagrams over it are drawn and get their height.
#[test]
fn the_end_of_a_talk_stays_while_the_diagrams_over_it_are_drawn() {
    let mut text = "sleep 1000\nsay Three ways.\\n\\n".to_owned();
    for it in ["A", "B", "C"] {
        let lines: String = (0..8).map(|n| format!("  N{n}[Way {it} {n}] --> N{}\\n", n + 1)).collect();
        text += &format!("```mermaid\\nflowchart LR\\n{lines}```\\n\\nThat was {it}.\\n\\n");
    }
    // It is written while one looks elsewhere, so nothing of it was drawn before.
    let mut s = talk(&(text + "These are the last words."));
    s.until("it works", |s| s.window.nova.desk.paper(thing(s)).works);
    let its = thing(&s);
    s.press("#new-tab");
    s.until("it is done", |s| !s.window.nova.desk.paper(its).works);
    s.run(600.0);
    draws_long(&mut s, "Long");
    let tab = s.one(".tab:not(.on)");
    let ((x, y), pointer, mods) = (s.middle(tab), Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, button: PointerButton::Primary, clicks: 1, pointer, mods });
    s.does(InputEvent::PointerUp { x, y, button: PointerButton::Primary, pointer, mods });
    // From the first picture on that has the talk: a quick computer has drawn them all a few pictures later.
    let (mut at, mut still, mut waited, begun) = (vec![], 0, 0, std::time::Instant::now());
    while still < 60 {
        assert!(begun.elapsed().as_secs() < 20, "never drawn: {at:?}");
        s.frame();
        waited = waited.max(s.all(".talk .mmd-wait").len());
        still = if s.all(".mmd-wait, .draws").is_empty() { still + 1 } else { 0 };
        let last = s.all(".answer > .md > p").pop().filter(|it| s.window.ui.visible(*it));
        if let Some(last) = last {
            assert_eq!(s.window.ui.text_content(last), "These are the last words.");
            let (now, y) = (s.now, s.rect(last)[1]);
            if at.last().is_none_or(|it: &(f64, f32, usize)| (it.1 - y).abs() > 0.5) {
                at.push((now, y, s.all(".mmd-wait, .draws").len()));
            }
        }
    }
    assert!(waited > 0, "nothing waited, so this tried nothing: {}", s.says(".talk"));
    assert_eq!(at.len(), 1, "when it stood where, and how many waited: {at:?}");
}

/// How long after a line came a wide flowchart stands with it: laid out one way, and both ways as it is shown.
#[test]
#[ignore = "a measurement, for a quiet computer"]
fn how_much_later_a_line_of_a_wide_flowchart_comes() {
    let mut out = String::new();
    for boxes in [10, 40, 150] {
        let (mut one, mut both) = (vec![], vec![]);
        for round in 0..5 {
            let mut s = Screen::new();
            s.window.ui.set_viewport(900.0, 700.0, 1.0);
            let (body, node) = (s.window.ui.body(), s.window.ui.create(Tag::Div));
            s.window.ui.set_style(node, "position: absolute; top: 0; left: 0; width: 566px");
            s.window.ui.append(body, node);
            let lines: String = (1..boxes).map(|n| format!("  N{}[R{round} {n}] --> N{n}\n", n - 1)).collect();
            super::rows::say(&mut s.window.ui, node, &format!("```mermaid\nflowchart LR\n{lines}"), Some(""));
            let (begun, mut first) = (std::time::Instant::now(), None);
            while !s.all(".draws").is_empty() {
                s.frame();
                if first.is_none() && !s.all(".answer > .md > .mfig .mfig-body > svg").is_empty() {
                    first = Some(begun.elapsed().as_secs_f64() * 1000.0);
                }
            }
            one.push(first.unwrap());
            both.push(begun.elapsed().as_secs_f64() * 1000.0);
        }
        let middle = |all: &mut Vec<f64>| {
            all.sort_by(f64::total_cmp);
            all[all.len() / 2]
        };
        out += &format!("{boxes} boxes\tone way {:.0} ms\tboth {:.0} ms\n", middle(&mut one), middle(&mut both));
    }
    if let Some(to) = std::env::var_os("NOVA_DIAGRAMS") {
        std::fs::write(to, &out).unwrap();
    }
    println!("{out}");
}

/// The agent closes a diagram, says some words and stops there for a while: they are there as soon as it is drawn, and also when
/// it cannot be, with no other piece.
#[test]
fn words_under_a_diagram_come_when_it_is_drawn_and_no_piece_follows() {
    for line in ["  C --> D[Shelf]\n", "  C --> [[[\n"] {
        let mut s = Screen::new();
        let (body, node) = (s.window.ui.body(), s.window.ui.create(Tag::Div));
        s.window.ui.append(body, node);
        let open = "So:\n\n```mermaid\nflowchart TD\n  A[Shop] --> B[Queue]\n  B --> C[Oven]\n";
        super::rows::say(&mut s.window.ui, node, open, Some(""));
        s.frame();
        super::rows::say(&mut s.window.ui, node, &format!("{open}{line}```\n\nThe queue is new."), Some(""));
        assert!(!s.says(".answer").contains("queue is new"), "it was drawn at once, so this tries nothing");
        s.until("its words", |s| s.says(".answer").contains("The queue is new."));
        s.run(100.0);
        assert!(
            s.all(".draws").is_empty() && s.says(".answer").starts_with("So:"),
            "after {line:?}: {}",
            s.says(".answer")
        );
    }
}

/// Not "Failed" and not "cut off", also in a narrow window. `NOVA_PICTURES=<folder>`: in two widths.
#[test]
fn a_command_that_the_clock_ended_says_whose_clock_it_was() {
    let mut s = talk(
        "behind npm run check => 812 of 4000 looked at\novertime 120 npm run check\nran npm run build\nsay It was not done yet.",
    );
    let says = "Stopped after 2 hours by Claude Code's time limit";
    s.until("it rests", |s| s.says(".answer").contains("not done yet") && !s.window.nova.desk.paper(thing(s)).works);
    later(&mut s);
    opens_work(&mut s);
    s.until("whose clock", |s| s.text().contains(says));
    assert!(!s.text().contains("ailed") && !s.text().contains("cut off"), "{}", s.text());
    assert!(s.all(".over-sign").is_empty(), "it does not run on");
    s.shots("clock", &[(860.0, 500.0), (480.0, 500.0)], 500.0);
}

/// Commands that only run on are one small sign. A press gives a small menu with each, its time and a stop of its own, and a
/// press on one of them what it says.
#[test]
fn commands_that_run_on_are_one_small_sign_and_are_stopped_there() {
    let mut s = talk("behind npm run dev => Ready on port 3000\nbehind npm run types => No errors\nsay The shop runs.");
    s.until("it rests", |s| s.says(".answer").contains("The shop runs") && !s.window.nova.desk.paper(thing(s)).works);
    s.run(300.0);
    assert_eq!((s.each(".over-sign"), s.all(".helper, .talk-does, .going").len()), (vec!["2".to_owned()], 0));
    let (sign, dock) = (s.rect(s.one(".over-sign")), s.rect(s.one(".box")));
    assert!(
        sign[3] == 28.0 && sign[1] + sign[3] <= dock[1] && sign[2] < 60.0 && sign[0] > dock[0] + dock[2] - 92.0,
        "{sign:?} over {dock:?}"
    );
    s.press(".over-sign");
    s.run(300.0);
    assert_eq!(s.each(".going-name"), ["npm run dev", "npm run types"]);
    assert!(
        s.all(".going-line").into_iter().all(|it| s.rect(it)[3] == 42.0) && s.all(".going .clock").len() == 2,
        "{}",
        s.text()
    );
    // With the keyboard: down to the second, and what it says.
    s.key(Key::Down, Modifiers::default());
    s.key(Key::Enter, Modifiers::default());
    s.until("what it says", |s| s.says(".prints").contains("No errors"));
    assert_eq!((s.each(".prints-of"), s.all(".going").len()), (vec!["npm run types".to_owned()], 0));
    s.press(".prints .line-stop");
    s.until("only the other runs", |s| s.says(".over-sign") == "1");
    s.key(Key::Escape, Modifiers::default());
    s.press(".over-sign");
    s.press(".going-end");
    s.until("both have ended", |s| s.all(".over-sign, .talk-now").is_empty());
    s.say("say And on.");
    s.until("the talk goes on", |s| s.says(".answer").contains("And on."));
}

/// While it works who helps and what runs on are two signs at the end of the line of what it does. One turn has one time.
#[test]
fn an_hour_has_one_line_with_one_time() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 900.0, 1.0);
    hour(&mut s, 0, Some(63));
    assert_eq!(
        (s.each(".talk-now .over-sign"), s.all(".talk-now .clock").len(), s.all(".crew-glass .helps").len()),
        // Two that help are two signs, and two commands a sign and a number.
        (vec![String::new(), "2".into()], 1, 0),
        "{}",
        s.says(".box-above")
    );
    assert_eq!(s.all(".talk-now .helper-stack .waits-one").len(), 2);
    let [does, signs, line] = [".talk-does", ".over-signs", ".box-above"].map(|it| s.rect(s.one(it)));
    assert!(does[0] + does[2] <= signs[0] && does[1] == signs[1] && line[3] == 28.0, "{does:?} {signs:?} in {line:?}");
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 900.0, 1.0);
    hour(&mut s, 0, None);
    later(&mut s);
    assert!(
        s.says(".took") == "Worked for 1 h" && !s.says(".row-newest .told-end").contains("1 h"),
        "its work is one line, and that says how long it took (#755, number 182): {}",
        s.says(".took")
    );
    assert_eq!(
        (s.says(".job-name"), s.says(".job-done").contains("done"), s.all(".hop-all").len()),
        ("3 helpers done".into(), false, 1),
        "each thing once"
    );
    // Whoever comes back reads the answer under how long it took and the one line of the helpers, which stays (28 December).
    comes_back(&mut s);
    s.run(400.0);
    let [took, answer, job] = [".took", ".row-answer .answer", ".row-job"].map(|it| s.rect(s.one(it)));
    assert!(
        took[1] < job[1] && job[1] < answer[1] && job[3] < 40.0 && s.all(".who-helps").is_empty(),
        "{took:?} {job:?} {answer:?}"
    );
    // The files that stand there as made are not named a second time under it.
    let changed = s.says(".row-newest .proof-line");
    assert!(
        changed.contains(" files") && !changed.contains("report.md") && !changed.contains("checkout.html"),
        "{changed}"
    );
    s.press(".took");
    s.run(400.0);
    opens_work(&mut s);
    assert!(s.rect(s.one(".row-job"))[3] >= 28.0);
    assert!(
        s.says(".took") == "Worked for 1 h" && !s.says(".row-newest .told-end").contains("1 h"),
        "{}",
        s.says(".row-newest .told")
    );
    assert!(s.says(".row-newest .told").contains("just now"));
    assert_eq!((s.all(".seen-tile").len(), s.all(".seen-pane").len()), (5, 5), "{}", s.text());
    // Its pictures were not kept: their names in a line.
    let mut s = Screen::new();
    hour(&mut s, 86_400_000, None);
    comes_back(&mut s);
    not_kept(&mut s);
    s.press(".took");
    s.run(400.0);
    opens_work(&mut s);
    // Each has its line in the part where it was looked at.
    let says = s.text();
    let named = ["The till before the tap", "Charged twice", "One tap", "Two fast taps", "On a phone"];
    assert!(s.all(".seen-tile").is_empty() && named.iter().all(|it| says.contains(it)), "{says}");
}

/// The line comes and goes while the sign and the glass of who helps stay: each keeps its place, whichever was there first.
#[test]
fn what_it_does_keeps_its_place_also_when_who_helps_was_there_first() {
    let mut s = talk("say The first one");
    s.until("it rests", |s| s.says(".answer").contains("The first one") && !s.window.nova.desk.paper(thing(s)).works);
    let call = Call {
        tool: Tool::Agent,
        target: "Looks at the tests".into(),
        behind: true,
        state: nova_model::CallState::Running,
        ..Call::default()
    };
    hears(&mut s, [Body::Call(call)]);
    s.watch();
    s.run(400.0);
    let model = s.window.nova.desk.thing(thing(&s)).unwrap().clone();
    for (n, works) in [true, false, true].into_iter().enumerate() {
        // Also when its own turn is over it waits for that one.
        assert_eq!(s.says(".talk-says"), "Waiting for Looks at the tests");
        let row = nova_model::Thing {
            rev: (1 << 40) + n as u64,
            mark: if works { Mark::Working { work: Work::Run } } else { Mark::Idle },
            ..model.clone()
        };
        s.window.nova.act(|d| {
            d.hear(
                nova_desk::HERE,
                Down::Rows { rev: (1 << 40) + n as u64, rows: vec![nova_model::Row::Thing(row)], anew: false },
            )
        });
        s.run(16.0);
        s.run(400.0);
        let [glass, line] = [".crew-glass", ".talk-now"].map(|it| s.rect(s.one(it)));
        // While the line says that it waits for them, their sign has nothing to add.
        assert!(s.all(".over-signs").is_empty());
        assert!(glass[1] + glass[3] <= line[1], "{n}: {glass:?} {line:?}");
        let does = s.all(".talk-does").first().map(|it| s.rect(*it));
        assert!(
            does.is_none_or(|it| it[1] == line[1] && it[0] + it[2] <= line[0] + line[2]) && does.is_some(),
            "{n}: {does:?} {line:?}"
        );
    }
}

/// Who still works behind an answer that is there stays in sight, and a press puts its talk beside this one.
#[test]
fn a_helper_that_goes_on_behind_stands_over_the_box_and_opens_beside() {
    let mut s = talk("say The first one");
    s.until("it rests", |s| s.says(".answer").contains("The first one") && !s.window.nova.desk.paper(thing(s)).works);
    let helper = thing(&s);
    s.press("#new-tab");
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let first = s.window.nova.desk.tabs().iter().find(|it| it.look.name.contains("first")).unwrap().id;
    s.window.nova.act(|d| d.close_tab(first));
    let target = "Looks at the tests".into();
    let call = Call { tool: Tool::Agent, target, behind: true, helper: Some(helper), ..Call::default() };
    hears(&mut s, [Body::Call(call)]);
    s.watch();
    assert!(s.says(".helper").starts_with("Looks at the tests"), "{}", s.says(".helper"));
    assert_eq!(s.all(".talk").len(), 1);
    s.goes_to(s.one(".helper"));
    s.until("its talk", |s| s.says(".answer").contains("The first one"));
    s.run(300.0);
    let all: Vec<_> = s.all(".talk").into_iter().map(|it| s.rect(it)).collect();
    assert!(
        all.len() == 2 && (all[0][1] - all[1][1]).abs() < 40.0 && all[0][0] + all[0][2] <= all[1][0] + 1.0,
        "{all:?}"
    );
}

/// Every second is said once, in its order, and by all clocks in the same picture.
#[test]
fn every_second_is_seen_once() {
    let start = |name: &str| format!("tool start {{\"words\": \"wait\", \"name\": \"{name}\"}}\nsleep 270\n");
    let mut s = talk(&format!("{}{}{}wait", start("One"), start("Two"), start("Three")));
    s.watch();
    s.until("three lines", |s| s.all(".crew-glass .helps").len() == 3 && !s.all(".talk-since .clock").is_empty());
    s.live(700.0, |_, _| ()); // its last step has begun
    let mut seen: Vec<Vec<i64>> = vec![];
    s.live(4_300.0, |s, _| {
        let now = s
            .each(".crew-glass .helps .clock, .talk-since .clock")
            .iter()
            .map(|it| it.trim_end_matches(" s").parse().unwrap())
            .collect();
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    });
    assert!((4..=6).contains(&seen.len()), "{seen:?}");
    assert!(seen.windows(2).all(|two| two[0].iter().zip(&two[1]).all(|(a, b)| a + 1 == *b)), "{seen:?}");
}

/// Whoever watches has a line of each under the other, 42 high, with what it does now. One that is done goes from there, and
/// what came of it stands in the talk.
#[test]
fn all_who_help_stand_under_each_other_while_one_watches() {
    let mut s = talk(&format!(
        "{}help a run npm run prices\nhelp b say I look.\nhold\nhelp a ran npm run prices => ok\nhelp a done Two are **wrong**.\nwait",
        asks(&[
            "a Explore | Check the prices | x",
            "b general-purpose | Write the letter to all customers | x",
            "c reviewer | | You are a reviewer. Read /work/shop/pay.rs and say what is wrong."
        ])
    ));
    s.watch();
    s.until("three cards", |s| s.all(".helps").len() == 3 && s.says(".crew-glass").contains("Running npm run prices"));
    s.run(300.0);
    let cards = s.each(".helps .helper");
    assert!(!cards.iter().any(|it| it.contains("Waiting for the model")), "{cards:?}");
    // What its program calls it nobody else knows, so it says that it is at work as the others do (118, #747).
    assert!(
        cards[2].contains("Read pay.rs") && !cards[2].contains("reviewer") && cards[2].contains("Working"),
        "{cards:?}"
    );
    let row = s.all(".helps .helper")[2];
    assert!(s.window.ui.attr(row, "aria-label").unwrap().text().unwrap().contains("Working"));
    assert_eq!((s.says(".talk-says").as_str(), s.says(".over-sign")), ("Waiting for 3 helpers", "".into()));
    let all: Vec<_> = s.all(".helps").into_iter().map(|it| s.rect(it)).collect();
    assert!(all.iter().all(|it| it[0] == all[0][0] && it[3] == 42.0 && (it[2] - all[0][2]).abs() < 1.0), "{all:?}");
    let ([x, y, w, h], line) = (s.rect(s.one(".crew-glass")), s.rect(s.one(".talk-now")));
    let paper = s.rect(s.one(".box"));
    assert!(x == paper[0] && w == paper[2] && y + h == line[1], "{:?} over {line:?}", [x, y, w, h]);
    std::fs::write(s.folder().join("go"), "").unwrap();
    assert!(
        s.says(".helpers-done").starts_with("Started helpers") && !s.says(".helpers-done").contains("Check the prices"),
        "{}",
        s.says(".helpers-done")
    );
    // Who is done has its line in the talk and not over the box (decided 118).
    s.until("one is done", |s| s.all(".helps").len() == 2);
    s.run(300.0);
    let cards = s.each(".helps .helper");
    assert!(cards.iter().all(|it| !it.starts_with("Check the prices")), "{cards:?}");
    s.press(".helpers-done");
    s.until("a line for each", |s| s.all(".helped").len() == 3);
    let done = s.each(".helped").swap_remove(0);
    assert!(done.contains("Check the prices") && done.contains("Two are wrong.") && !done.contains('*'), "{done}");
    s.press_with(s.all(".helped")[0], PointerButton::Primary);
    s.until("its talk", |s| s.all(".talk").len() == 2);
    // Over its box stands what it does, and in its talk what it was asked and what came of it.
    s.run(300.0);
    assert!(s.says(".looks-now").contains("Done"), "{}", s.says(".looks-now"));
    // Since 29 December it comes over the list beside the session, and no press makes a tab of it. Its name stands in the head
    // there, and nowhere twice. What kind it is stands in the box.
    let hint = s
        .window
        .ui
        .attr(s.one(".looks-on .field"), "placeholder")
        .and_then(|it| Some(it.text()?.into_owned()))
        .unwrap_or_default();
    assert_eq!((s.says(".helpers-talk .helpers-head b"), hint.trim()), ("Check the prices".into(), "Add to this task"));
    assert!(
        s.all(".helper-head").is_empty() && s.says(".looks-about").contains("Explore"),
        "{}",
        s.says(".looks-about")
    );
    s.until("its answer on its page", |s| s.each(".answer").iter().any(|it| it.contains("Two are wrong.")));
}

/// A helper within a program hears only the session that asked it. What one writes in its box goes there, with whose it is.
#[test]
fn words_to_a_helper_go_through_its_session() {
    let mut s = talk(&format!("{}wait", asks(&["a Explore | Check the prices | Read all of them."])));
    s.watch();
    s.until("one works", |s| s.all(".helps").len() == 1);
    let session = thing(&s);
    s.goes_to(s.one(".helper"));
    s.until("its talk", |s| !s.all(".looks-on .field").is_empty() && s.says(".bubble").contains("Read all of them."));
    s.run(300.0);
    // The way back to its session stands over it, and the box says that the words go through that.
    assert_eq!((s.all(".looks-tell, .said .from").len(), s.all(".helpers-back").len()), (0, 1));
    assert_eq!(s.says(".helpers-passed"), "passed on by the main agent");
    let helper = s.window.nova.desk.helping(session)[0].thing.unwrap();
    s.press(".looks-on .field");
    s.types("Leave out the tea");
    s.key(Key::Enter, Modifiers::default());
    // Its session stands still until it is done. So the words wait where one wrote them, and can be taken back.
    s.until("they wait", |s| {
        s.says(".looks-waits").contains("Leave out the tea") && s.says(".looks-waits").contains("Sends when it's done")
    });
    assert_eq!(s.window.nova.desk.paper(helper).text, "");
    assert!(s.window.nova.note().is_none_or(|it| !it.contains("Sent to")), "{:?}", s.window.nova.note());
    s.run(500.0);
    assert!(s.says(".looks-waits").contains("Leave out the tea"), "they went into a turn that cannot pass them on");
    s.press(".looks-waits .act");
    s.until("taken back", |s| s.all(".looks-waits").is_empty());
}

/// One that works behind its session: that has the words at once.
#[test]
fn words_to_a_helper_behind_its_session_go_at_once() {
    let mut s = talk("say I ask one.\nhelp a asks Explore | Check the prices | Read all of them.\nhelp a behind\nwait");
    s.watch();
    s.until("one works", |s| s.all(".helps").len() == 1);
    s.run(300.0);
    s.goes_to(s.one(".helper"));
    s.until("its talk", |s| !s.all(".looks-on .field").is_empty() && s.says(".bubble").contains("Read all of them."));
    s.press(".looks-on .field");
    s.types("Leave out the tea");
    s.key(Key::Enter, Modifiers::default());
    s.until("its session has them", |s| s.each(".row-mine .hop") == ["To Check the pricesLeave out the tea"]);
    // The stand-in says the order again in its answer, so only what stands there as the person's own counts.
    assert!(!s.says(".row-mine").contains("Pass this on"), "{}", s.text());
    assert!(s.window.nova.note().is_some_and(|it| it.contains("Sent to")), "{:?}", s.window.nova.note());
    s.until("the stand-in heard the order", |s| s.says(".answer").contains("And: Pass this on"));
    s.until("nothing waits there", |s| s.all(".looks-waits").is_empty());
}

fn many(count: usize) -> (Vec<String>, String) {
    let names: Vec<String> = (0..count).map(|it| format!("h{it}")).collect();
    let orders: Vec<String> = names.iter().map(|it| format!("{it} Explore | Look at {it}.rs | x")).collect();
    let asked = asks(&orders.iter().map(String::as_str).collect::<Vec<_>>());
    (names, asked)
}

/// Two in a block of the talk are two lines, under each other, and what they do begins in one column.
#[test]
fn two_in_a_block_have_a_line_each_in_one_column() {
    let mut s = Screen::new();
    job(&mut s, 2, 0);
    s.run(400.0);
    let all: Vec<_> = s.all(".job .helper").into_iter().map(|it| s.rect(it)).collect();
    assert!(
        all.len() == 2
            && all.iter().all(|it| it[3] == 30.0 && it[0] == all[0][0])
            && s.rect(s.one(".who-helps"))[3] == 60.0,
        "{all:?}"
    );
    let [name, now, time] = [".helper-name", ".helper-now", ".helper-time"].map(|it| s.rect(s.all(it)[0]));
    assert!(name[0] + name[2] <= now[0] && now[0] + now[2] <= time[0] + 9.0, "{name:?} {now:?} {time:?}");
    let other = s.rect(s.all(".helper-now")[1]);
    assert_eq!(other[0], now[0]);
}

/// Of a name that was shortened all is in the hint.
#[test]
fn no_name_of_a_helper_ends_in_dots() {
    let whole = "Why the second tap on Pay reaches the bank before the first is answered";
    let mut s = talk(&format!("{}wait", asks(&[&format!("a Explore | {whole} | x"), "b Explore | Prices | x"])));
    s.watch();
    s.until("two lines", |s| s.all(".helps").len() == 2);
    assert_eq!(s.each(".helper-name .fades"), ["Why the second tap on Pay", "Prices"]);
    let first = s.all(".helper")[0];
    let hint = s.window.ui.attr(first, "title").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default();
    assert!(hint.starts_with(whole) && hint.contains("Explore"), "{hint}");
}

/// Its Stop is there without the pointer, beside the time in the middle of both lines, and on the edge of the signs above.
#[test]
fn the_stop_of_a_line_stands_beside_its_time() {
    let mut s = talk(&format!("{}wait", many(3).1));
    s.watch();
    s.until("three lines", |s| s.all(".helps").len() == 3 && s.all(".helper-stop").len() == 3);
    s.run(300.0);
    let [card, stop, now, time] =
        [".helper", ".helper-stop", ".helper-now", ".helper-time"].map(|it| s.rect(s.all(it)[1]));
    let [mark, above] = [".helper-stop .ico", "#crew-see .ico"].map(|it| s.rect(s.all(it)[0]));
    let middle = |it: [f32; 4]| it[1] + it[3] / 2.0;
    // The square takes the middle 10 of the 16 of its drawing.
    assert!((mark[0] + mark[2] * 13.0 / 16.0 - above[0] - above[2]).abs() < 1.1, "{mark:?} under {above:?}");
    assert!(
        (middle(stop) - middle(time)).abs() < 1.1 && time[2] > 0.0 && time[0] + time[2] <= stop[0],
        "{stop:?} in {card:?}, the time at {time:?}"
    );
    assert!(now[0] + now[2] <= stop[0] + 9.0, "{now:?} under {stop:?}");
}

/// Two parts of one work are a line each with a count of its own, and the list says how many help. A press opens one of
/// them, and the other stays as it is.
#[test]
fn two_parts_of_the_work_are_a_line_each_and_open_alone() {
    let start = |name: &str, part: &str| {
        format!("tool start {{\"words\": \"wait\", \"name\": \"{name}\", \"part\": \"{part}\"}}\n")
    };
    let all = [
        ("One", "Check the shops"),
        ("Two", "Check the shops"),
        ("Three", "Check the shops"),
        ("Four", "Write the letters"),
        ("Five", "Write the letters"),
    ];
    let mut s = talk(&format!("{}wait", all.map(|(name, part)| start(name, part)).concat()));
    s.watch();
    s.until("a line for each part", |s| {
        s.all(".crew-glass .helps").len() == 2 && s.says(".crew-glass").contains("0 of 3 done")
    });
    s.run(300.0);
    assert_eq!(s.each(".crew-glass .helper-name"), ["Check the shops", "Write the letters"]);
    assert!(s.says(".crew-glass").contains("0 of 2 done"));
    s.window.nova.act(|d| d.show_lines(nova_desk::Lines::Two));
    s.until("the list says how many", |s| {
        s.all(".works-in .crew .who").len() == 2 && s.says(".works-in .crew") == "+3"
    });
    s.press_with(s.all(".crew-glass .helper")[1], PointerButton::Primary);
    s.until("who writes", |s| s.all(".crew-glass .helps").len() == 4);
    assert_eq!(s.each(".crew-glass .helper-name .fades"), ["Check the shops", "Write the letters", "Four", "Five"]);
    s.run(300.0);
    s.press_with(s.all(".crew-glass .helper")[1], PointerButton::Primary);
    s.until("two lines again", |s| s.all(".crew-glass .helps").len() == 2);
}

/// "See all" has everybody under each other beside the talk: who works as they were sent, then who is over, as they were sent.
/// A line says what it does now or what came of it, and what one can do with one is done in its talk.
#[test]
fn all_who_help_stand_under_each_other_beside_the_talk() {
    let mut s = talk(&format!("{}help h2 fail It ran out of memory.\nhelp h4 done Fine.\nwait", many(9).1));
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    // See all appears after the second helper and moves as more arrive. Open the list with all nine in place.
    s.until("one failed and seven still working", |s| {
        s.says(".over-sign.broke") == "1 failed" && s.says(".talk-says") == "Waiting for 7 helpers"
    });
    let home = thing(&s);
    s.watch();
    s.until("the way to all of them", |s| s.all("#crew-see").len() == 1);
    s.press("#crew-see");
    let names = |s: &Screen| s.each(".helpers-name");
    s.until("all of them", |s| names(s).len() == 9);
    s.run(300.0);
    // Who failed waits for the person and is first.
    let sent: Vec<_> = [2, 0, 1, 3, 5, 6, 7, 8, 4].map(|it| format!("Look at h{it}.rs")).into();
    assert_eq!(names(&s), sent);
    // Who is done has the green check, and what came of it.
    let last = s.all(".helpers-line")[8];
    let words = s.each(".helpers-word");
    assert_eq!((words.len(), &*words[0], &*words[8]), (9, "It ran out of memory.", "Fine."));
    assert_eq!(s.window.ui.query_all_in(last, ".helper-sign .done").unwrap().len(), 1);
    assert_eq!(s.each(".helpers-line.broke .helpers-word"), ["It ran out of memory."]);
    let opens = |s: &mut Screen, name: &str| {
        let at = names(s).iter().position(|it| it.contains(name)).unwrap();
        s.press_with(s.all(".helpers-line")[at], PointerButton::Primary);
        s.until("its talk", |s| s.says(".helpers-talk .helpers-head b").contains(name));
        s.run(500.0);
    };
    // Each is stopped in its own talk, and only that one ends.
    let at_work = |s: &Screen| {
        let all = s.window.nova.desk.helpers_of(home);
        all.into_iter().filter(|it| it.took.is_none()).map(|it| it.does).collect::<Vec<_>>()
    };
    opens(&mut s, "h0.rs");
    s.press(".helpers-talk .looks-on .stops");
    s.until("it has ended", |s| at_work(s).len() == 6);
    assert!(!at_work(&s).contains(&"Look at h0.rs".to_owned()));
    s.until("its page says so", |s| s.says(".helpers-talk .looks-now .helper-now") == "Stopped");
    assert_eq!(s.each(".looks-now [data-does]"), ["Resume"]);
    // The reason of the failure, and what one can do.
    s.press(".helpers-talk .helpers-back");
    s.run(400.0);
    opens(&mut s, "h2.rs");
    let talk = s.says(".helpers-talk");
    assert!(talk.contains("It ran out of memory."), "{talk}");
    assert_eq!(s.each(".looks-now [data-does]"), ["Restart", "Skip"]);
    s.still("failed-its-page");
    // Who failed goes on through its session, which alone can send it again.
    s.press(".helpers-talk .looks-now [data-does=again]");
    s.until("its session has it", |s| s.text().contains("Start it again with the same job."));
}

/// It failed, and the person went on with something else. It can still be decided, for as long as nobody has.
#[test]
fn who_failed_within_the_program_can_be_left_out_after_the_next_message() {
    let mut s = talk(&format!("{}help h0 fail The till is shut.\nhelp h1 done Fine.\nsay That is all.", many(2).1));
    s.until("the turn is over", |s| s.says(".helpers-done").contains("1 failed"));
    let home = thing(&s);
    s.say("say Something else.");
    s.until("the next answer", |s| s.each(".answer").iter().any(|it| it.contains("Something else.")));
    let id =
        s.window.nova.desk.helpers_of(home).into_iter().find(|it| it.does.contains("h0.rs")).unwrap().thing.unwrap();
    s.window.nova.act(|d| d.look_beside(home, id));
    for wide in [900.0, 1440.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(400.0);
        s.still(&format!("failed-page-{wide}"));
        let [row, line] = [".looks-now", ".looks-now .helper-line"].map(|it| s.rect(s.one(it)));
        let ways: Vec<_> = s.all(".looks-now [data-does]").into_iter().map(|it| s.rect(it)).collect();
        assert_eq!(ways.len(), 2);
        assert_eq!(s.says(".looks-now .helper-now"), "Failed", "one word, that is never cut");
        let word = s.window.ui.query_all_in(s.one(".looks-now"), ".helper-step > span").unwrap()[0];
        let (word, room) = (s.rect(word), s.rect(s.one(".looks-now .helper-now")));
        assert!(word[2] <= room[2], "{wide}: {word:?} in {room:?}");
        assert!(line[0] + line[2] <= ways[0][0] + 0.6, "{wide}: {line:?} under {ways:?}");
        assert!(ways[1][0] + ways[1][2] <= row[0] + row[2] + 0.6, "{wide}: {ways:?} in {row:?}");
    }
    s.press(".looks-now [data-does=without]");
    s.until("it is decided, on the same page", |s| s.says(".looks-now").contains("Dismissed"));
    assert_eq!(s.each(".looks-now [data-does]"), ["Restart"]);
}

/// A question of one who helps stands at the box of its session with its name, and there one answers it: by a press or in
/// words, which are for that one. Then all is as small as it was.
#[test]
fn a_question_of_a_helper_is_answered_at_the_box_of_its_session() {
    let start = |name: &str, words: &str| format!("tool start {{\"words\": \"{words}\", \"name\": \"{name}\"}}\n");
    for (answer, heard) in [(None, "Send it"), (Some("Not on a Sunday"), "Not on a Sunday")] {
        let mut s = talk(&format!(
            "{}{}say The letter waits for your word.",
            start("Letter", "free Send it, Not yet"),
            start("Till", "wait")
        ));
        s.until("its question", |s| !s.all(".question .pill").is_empty());
        let home = thing(&s);
        s.run(300.0);
        assert_eq!(s.says(".question-of"), "Letter");
        assert!(s.all(".crew-glass .helps").is_empty(), "all gives way to it");
        if answer.is_none() {
            s.still_at("story-5-helper-900", 900.0, 900.0);
            s.still_at("story-5-helper-1440", 1440.0, 900.0);
        }
        match answer {
            None => s.press_with(s.all(".question .pill")[0], PointerButton::Primary),
            Some(words) => s.say(words),
        }
        s.watch();
        s.until("it is answered", |s| {
            s.all(".question").is_empty()
                && s.all(".crew-glass .helps").iter().any(|it| s.window.ui.text_content(*it).contains("Till"))
        });
        assert!(s.window.nova.desk.paper(home).text.is_empty() && !s.text().contains(&format!("{heard}Till")));
        let letter =
            s.window.nova.desk.helpers_of(home).into_iter().find(|it| it.does == "Letter").unwrap().thing.unwrap();
        s.window.nova.act(|d| d.look_beside(home, letter));
        s.until("it has heard that", |s| {
            s.says(".answered").contains(heard) || s.each(".answered").iter().any(|it| it.contains(heard))
        });
    }
}

/// One that failed says why and stays until one says what now. One that the person stopped has no sign, and can go on.
#[test]
fn who_failed_or_was_stopped_waits_for_what_now() {
    let start = |name: &str, words: &str| format!("tool start {{\"words\": \"{words}\", \"name\": \"{name}\"}}\n");
    let mut s =
        talk(&format!("{}{}say The till is mended.", start("Prices", "fail No answer"), start("Letter", "wait")));
    s.watch();
    s.until("it failed", |s| s.says(".crew-glass").contains("Skip") && s.all(".crew-glass .helper-stop").len() == 1);
    s.run(300.0);
    let line = |s: &Screen, name: &str| {
        s.all(".crew-glass .helps").into_iter().find(|it| s.window.ui.text_content(*it).contains(name))
    };
    let says = s.window.ui.text_content(line(&s, "Prices").unwrap());
    assert!(says.contains("No answer") && says.contains("Restart"), "{says}");
    // The pointer on a button says what happens then.
    let then = |s: &Screen, does: &str| {
        let button = s.one(&format!(".crew-glass [data-does={does}]"));
        s.window.ui.attr(button, "title").and_then(|it| Some(it.text()?.into_owned())).unwrap_or_default()
    };
    assert_eq!(then(&s, "again"), "Starts the same task from the beginning.");
    assert_eq!(then(&s, "without"), "The others continue. This task is skipped.");
    assert_eq!(s.all(".crew-glass .act.main[data-does=again]").len(), 1, "the first is the filled one");
    let [words, buttons] = [".helper-now", ".helper-acts"]
        .map(|it| s.window.ui.query_all_in(line(&s, "Prices").unwrap(), it).unwrap()[0])
        .map(|it| s.rect(it));
    assert!(words[0] + words[2] <= buttons[0] + 0.6, "{words:?} under {buttons:?}");
    s.press(".crew-glass .helper-stop");
    s.until("it rests", |s| line(s, "Letter").is_some_and(|it| s.window.ui.text_content(it).contains("Resume")));
    s.run(300.0);
    let letter = line(&s, "Letter").unwrap();
    assert!(
        s.window.ui.text_content(letter).contains("Stopped")
            && s.window.ui.query_all_in(letter, ".sign-wrong, .sign-done").unwrap().is_empty()
    );
    s.still_at("story-11-900", 900.0, 900.0);
    s.still_at("story-11-1440", 1440.0, 900.0);
    // Without the one, and the other goes on with what it had begun. In a narrow pane too, where the name stays whole.
    s.window.ui.set_viewport(480.0, 900.0, 2.0);
    s.run(300.0);
    s.still("story-11-480");
    let row = line(&s, "Prices").unwrap();
    let [name, acts] = [".helper-name .fades", ".goes-on"].map(|it| s.window.ui.query_all_in(row, it).unwrap()[0]);
    assert!(s.window.ui.max_scroll(name).x < 1.0 && s.rect(name)[0] + s.rect(name)[2] <= s.rect(acts)[0] + 0.6);
    s.press(".crew-glass [data-does=\"without\"]");
    s.until("only the other", |s| line(s, "Prices").is_none() && line(s, "Letter").is_some());
    s.press(".crew-glass .helps [data-does=\"again\"]");
    let id =
        s.window.nova.desk.helpers_of(thing(&s)).into_iter().find(|it| it.does == "Letter").unwrap().thing.unwrap();
    s.window.nova.act(|d| d.look_beside(nova_desk::View::thing(d.front()).unwrap(), id));
    s.until("it was told", |s| s.text().contains("Go on from where you were."));
}

/// For the person one within the program of its session is the same as a session by itself: who failed or was stopped stays when
/// the turn is over, until one decides or begins something new. The engine keeps that, so it outlives the window.
#[test]
fn who_failed_within_the_program_stays_after_the_turn() {
    let mut s = talk(&format!(
        "{}help h0 fail The till is shut.\nhold\nhelp h1 done Fine.\nhelp h3 fail No answer.\nsay That is all.",
        many(4).1
    ));
    s.watch();
    s.until("they work", |s| s.all(".helps").len() == 4 && s.all(".helps.broke").len() == 1);
    s.run(300.0);
    let home = thing(&s);
    let card =
        |s: &Screen, name: &str| s.all(".helps").into_iter().find(|it| s.window.ui.text_content(*it).contains(name));
    let stop = |s: &mut Screen, name: &str| {
        let it = s.window.ui.query_all_in(card(s, name).unwrap(), ".helper-stop").unwrap()[0];
        s.press_with(it, PointerButton::Primary)
    };
    stop(&mut s, "h2.rs");
    // The program may finish as soon as it sees "go". Wait for it to answer Stop first.
    s.until("h2 stopped", |s| card(s, "h2.rs").is_some_and(|it| s.window.ui.text_content(it).contains("Stopped")));
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("the turn is over", |s| {
        !s.window.nova.desk.paper(home).works && s.says(".answer").contains("That is all.")
    });
    later(&mut s);
    // What was done went into the line of its turn. Shut, a red one says who failed, and each has a line of its own in there.
    assert_eq!(s.each(".row-fold .told-wrong"), ["2 failed"], "{}", s.text());
    opens_work(&mut s);
    // Who helped has one line, shut as it stood there, and that one opens to each of them.
    s.press(".helpers-done[aria-expanded=false]");
    s.run(400.0);
    let names = |s: &Screen| {
        ["h0.rs", "h1.rs", "h2.rs", "h3.rs"].into_iter().filter(|it| card(s, it).is_some()).collect::<Vec<_>>()
    };
    assert_eq!(names(&s), ["h0.rs", "h2.rs", "h3.rs"]);
    let action = |name| {
        let button = s.window.ui.query_all_in(card(&s, name).unwrap(), "[data-does=again]").unwrap();
        assert_eq!(button.len(), 1);
        s.window.ui.text_content(button[0])
    };
    assert_eq!(["h0.rs", "h2.rs", "h3.rs"].map(action), ["Restart", "Resume", "Restart"]);
    let says =
        |s: &Screen, name: &str| s.each(".talk-rows .row-work").into_iter().find(|it| it.contains(name)).unwrap();
    let ends = [("h0.rs", "The till is shut."), ("h1.rs", "Fine."), ("h2.rs", "Stopped"), ("h3.rs", "No answer.")];
    assert!(ends.iter().all(|(name, end)| says(&s, name).ends_with(end)), "{}", s.text());
    assert!(s.window.ui.text_content(card(&s, "h0.rs").unwrap()).contains("The till is shut."));
    s.still("stays-inside");
    let without = |s: &mut Screen, name: &str| {
        s.over(card(s, name).unwrap());
        s.run(400.0);
        let it = s.window.ui.query_all_in(card(s, name).unwrap(), "[data-does=\"without\"]").unwrap()[0];
        s.press_with(it, PointerButton::Primary)
    };
    // The reason gives its place to what one can do, and neither lies on the other.
    s.over(card(&s, "h0.rs").unwrap());
    s.run(200.0);
    s.still("stays-inside-over");
    // Also where there is little room.
    s.window.ui.set_viewport(480.0, 900.0, 2.0);
    s.run(300.0);
    let it = card(&s, "h0.rs").unwrap();
    s.over(it);
    s.run(200.0);
    s.still("stays-inside-480");
    let ways: Vec<_> =
        s.window.ui.query_all_in(it, ".goes-on .act").unwrap().into_iter().map(|it| s.rect(it)).collect();
    let [x, y, wide, high] = s.rect(it);
    let name = s.rect(s.window.ui.query_all_in(it, ".helper-name .fades").unwrap()[0]);
    assert!(
        ways.len() == 2
            && ways.iter().all(|w| {
                w[0] + 0.6 >= name[0] + name[2] && w[0] + w[2] <= x + wide && w[1] >= y && w[1] + w[3] <= y + high
            }),
        "{ways:?} in {:?}",
        [x, y, wide, high]
    );
    without(&mut s, "h0.rs");
    s.until("without that one", |s| names(s) == ["h2.rs", "h3.rs"]);
    let id =
        s.window.nova.desk.helpers_of(home).into_iter().find(|it| it.does.contains("h0.rs")).unwrap().thing.unwrap();
    s.until("the engine has it", |s| {
        !s.window.nova.desk.pending_changes(id) && s.window.nova.desk.thing(id).is_some_and(|it| it.without)
    });
    let mut s = s.again();
    s.until("the same in a new window", |s| names(s) == ["h2.rs", "h3.rs"]);
    // Something new.
    s.say("say Good.");
    s.until("they are gone", |s| s.each(".answer").iter().any(|it| it.contains("Good.")) && names(s).is_empty());
}

/// The same helper in the talk: its line has no sign of a failure when one goes on without it, and one within the program starts
/// again from its own page, where nothing else could say so.
#[test]
fn who_was_set_aside_within_the_program_starts_again_from_its_page() {
    let mut s = talk(&format!("{}help h0 fail The till is shut.\nhelp h1 done Fine.\nsay That is all.", many(2).1));
    s.watch();
    // The work is put away, and its line says that somebody failed (99, #743).
    let failed = |s: &Screen| s.says(".row-fold .told-wrong").contains("failed") && s.all(".helps.broke").len() == 1;
    s.until("the turn is over", |s| {
        s.says(".answer").contains("That is all") && !s.window.nova.desk.paper(thing(s)).works
    });
    later(&mut s);
    s.until("who failed", |s| failed(s) && s.all(".took").len() == 1);
    s.run(300.0);
    let home = thing(&s);
    let stand = |s: &mut Screen| [".row-fold", ".row-answer"].map(|it| s.rect(s.one(it)));
    let stood = stand(&mut s);
    s.press(".crew-glass [data-does=without]");
    s.run(100.0);
    // The line stays where it is and is not red any more, and nothing under it moves.
    let line = s.says(".row-fold");
    assert!(!line.contains("failed"), "{line}");
    assert!(s.all(".row-fold .told-wrong").is_empty() && s.all(".helps.broke").is_empty());
    let signs = ":is(.told-quiet, .row-fold) :is(.sign-wrong, .sign-done)";
    assert!(s.all(signs).is_empty(), "{line}");
    s.run(400.0);
    assert_eq!(stand(&mut s), stood);
    s.still("set-aside-under-the-turn");
    s.press(".took");
    s.run(400.0);
    opens_parts(&mut s);
    s.press(".helpers-done[aria-expanded=false]");
    s.run(400.0);
    assert!(s.all(".helped.broke").is_empty() && s.each(".helped .helper-now").contains(&"Dismissed".to_owned()));
    assert!(s.all(".told-quiet").is_empty(), "it stands once");
    s.still("set-aside-in-the-talk");
    crate::helpers::sees(&mut s.window.nova, home);
    s.until("the list says so", |s| s.each(".helpers-word").contains(&"Dismissed".to_owned()));
    assert!(s.all(":is(.helpers .broke, .helpers-list .sign-wrong)").is_empty());
    let id =
        s.window.nova.desk.helpers_of(home).into_iter().find(|it| it.does.contains("h0.rs")).unwrap().thing.unwrap();
    s.window.nova.act(|d| d.look_beside(home, id));
    s.until("its page", |s| s.all(".looks-now [data-does=again]").len() == 1);
    assert!(s.says(".looks-now").contains("Dismissed"), "{}", s.says(".looks-now"));
    // Beside the talk it still opens, and what one presses moves with it.
    s.run(400.0);
    s.still("set-aside-its-page");
    s.press(".looks-now [data-does=again]");
    s.until("its session was told", |s| {
        s.window.nova.desk.front() == nova_desk::View::Thing(home) && s.text().contains("Start it again")
    });
}

/// In the block of the talk the buttons stood over the name of a helper where there is little room, as in the list of 0.0.8.
#[test]
fn what_one_can_do_for_a_helper_never_lies_over_its_name() {
    let mut s = Screen::new();
    job(&mut s, 3, 3);
    for (wide, larger) in [(1440.0, 1.0), (900.0, 1.0), (640.0, 1.0), (480.0, 2.0), (400.0, 2.0)] {
        s.window.ui.set_viewport(wide, 900.0, larger);
        s.run(400.0);
        if s.all(".who-helps .goes-on").is_empty() {
            s.press(".job .work-line");
            s.run(400.0);
        }
        let row = s.one(".who-helps .helps:has(.goes-on)");
        let [name, now, acts] =
            [".helper-name", ".helper-now", ".goes-on"].map(|it| s.rect(s.window.ui.query_all_in(row, it).unwrap()[0]));
        let row = s.rect(row);
        assert!(now[2] == 0.0 || now[2] >= 40.0, "{wide}: a scrap of its words, {now:?}");
        assert!(name[2] >= 24.0 && name[0] + name[2] <= acts[0] + 0.6, "{wide}: {name:?} under {acts:?}");
        assert!(now[0] + now[2] <= acts[0] + 0.6, "{wide}: {now:?} under {acts:?}");
        assert!(acts[0] + acts[2] <= row[0] + row[2] + 0.6 && row[3] == 30.0, "{wide}: {acts:?} in {row:?}");
        s.still(&format!("buttons-in-the-talk-{wide}"));
    }
}

/// A failure, a stop and a completed answer in the same turn. Each choice belongs to one helper, also after reopening.
#[test]
fn a_helpers_answer_survives_stopping_and_dismissing_its_neighbors() {
    let mut s = talk(&format!(
        "{}help h0 say Checking the till.\nhelp h0 done Three receipts.\nhelp h1 fail Shop closed.\nhold\nsay Finished.",
        many(3).1
    ));
    s.until("one of three failed", |s| {
        s.says(".over-sign.broke") == "1 failed" && s.window.nova.desk.helpers_of(thing(s)).len() == 3
    });
    let home = thing(&s);
    let [done, failed, working] = ["h0.rs", "h1.rs", "h2.rs"].map(|name| {
        s.window.nova.desk.helpers_of(home).into_iter().find(|it| it.does.contains(name)).unwrap().thing.unwrap()
    });
    assert!(s.all(".crew-glass").is_empty());
    s.watch();
    s.until("one to stop and one to leave", |s| {
        s.all(".crew-glass .helper-stop").len() == 1 && s.all(".crew-glass [data-does=without]").len() == 1
    });
    s.run(300.0);
    s.shot("before-choosing");
    s.press(".crew-glass [data-does=without]");
    s.until("only the failure was dismissed", |s| {
        s.window.nova.desk.thing(failed).unwrap().without && s.all(".crew-glass .helps").len() == 2
    });
    s.press(".crew-glass .helper-stop");
    s.until("one stopped", |s| {
        s.window.nova.desk.thing(working).unwrap().undecided() && s.all(".helper-stop").is_empty()
    });
    assert_eq!(s.log().lines().filter(|it| it.starts_with("stop help-")).collect::<Vec<_>>(), ["stop help-h2"]);
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("the answer", |s| s.says(".answer").contains("Finished.") && s.window.nova.desk.running().is_empty());
    let mut s = s.again();
    s.until("the pinned list remembers the one choice left", |s| {
        s.all(".crew-glass .helps").len() == 1 && s.says(".crew-glass").contains("h2.rs")
    });
    let d = &s.window.nova.desk;
    assert!(
        d.thing(failed).unwrap().without && d.thing(working).unwrap().undecided() && !d.thing(done).unwrap().without
    );
    assert_eq!(d.helpers(home), 0);
    assert!(d.waits_for_help(home).is_empty());
    s.window.nova.act(|d| d.look_beside(home, done));
    s.until("the helper's own page", |s| s.says(".answer").contains("Checking the till."));
    s.run(400.0);
    s.shot("answer-after-restart");
    assert_eq!(s.says(".answer").matches("Three receipts.").count(), 1, "{}", s.says(".answer"));
}

/// Several who help are told with one message to their session, and each has it once. There is no box for all of them: what
/// one takes back stands in the box of the session.
#[test]
fn what_several_were_told_comes_back_to_their_session() {
    let mut s = talk(&format!("{}help h1 done Fine.\nwait", many(5).1));
    s.watch();
    // Who is done has no line there (decided 118).
    s.until("they are there", |s| !s.all("#crew-see").is_empty() && s.all(".helps").len() == 4);
    assert!(s.all("#crew-tell").is_empty());
    let home = thing(&s);
    let works = |s: &Screen| {
        let all = s.window.nova.desk.helpers_of(home).into_iter().filter(|it| it.took.is_none());
        all.filter_map(|it| it.thing).collect::<Vec<_>>()
    };
    // Their lines come first, and then their own talks.
    s.until("the four that work", |s| works(s).len() == 4);
    let to = works(&s);
    s.window.nova.act(|d| d.say_to_all(&to, "Leave out the tea"));
    s.until("its session has them", |s| {
        s.each(".row-mine .hop") == ["To Look at h0.rs, Look at h2.rs and 2 moreLeave out the tea"]
    });
    s.until("it waits", |s| s.each(".row-mine .arrives") == ["QueuedSend nowUndo"]);
    // Copy has what the person wrote.
    use nova_desk::Is;
    let row = s.window.nova.desk.talk(home).find(|it| matches!(&it.is, Is::Said(it) if it.to.is_some())).unwrap();
    assert_eq!(super::rows::says(&s.window.nova, home, &row), "Leave out the tea");
    // On the page of each stands what it is to hear.
    s.until("they wait for it", |s| {
        s.window.nova.desk.waits_to_be_told(to[1]).iter().any(|it| it.1 == "Leave out the tea")
    });
    s.window.nova.act(|d| d.typed(home, "The milk stays"));
    s.press(".row-mine .arrives .act:last-child");
    s.until("the line says so", |s| s.each(".row-mine .arrives") == ["Canceled"]);
    // The engine says that it was taken back, and then that this is done.
    s.until("its words are in the box", |s| s.window.nova.desk.paper(home).text == "Leave out the tea The milk stays");
    assert_eq!(s.window.nova.desk.front(), nova_desk::View::Thing(home));
}

/// Two long names pushed "and 2 more" out of sight.
#[test]
fn where_there_is_no_room_the_names_give_way_and_never_the_number() {
    let mut s = talk("wait");
    let names = ["Look at every price in the shop", "Read the letters of the whole year", "Till", "Tax"];
    s.say(&nova_model::for_helpers(&names, true, "Leave out the tea and everything else that nobody bought this week"));
    s.until("it stands there", |s| !s.all(".hop-more").is_empty());
    for wide in [1440.0, 900.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(300.0);
        s.still(&format!("handed-on-{wide}"));
        let (names, more, says) = (s.one(".hop-names"), s.one(".hop-more"), s.one(".hop-says"));
        assert!(s.window.ui.max_scroll(names).x >= 1.0, "the names have room at {wide}");
        assert_eq!(
            (s.says(".hop-more").trim(), s.window.ui.max_scroll(more).x < 1.0),
            ("and 2 more", true),
            "at {wide}"
        );
        let ([at, _, broad, _], [says, _, room, _]) = (s.rect(more), s.rect(says));
        assert!(broad > 50.0 && at + broad <= says && room > 60.0, "at {wide}: {at} {broad}, then {says} {room}");
    }
}

/// Words to one helper that were taken back stood in the box of its session, and the next Enter said them to that.
#[test]
fn words_to_a_helper_that_are_taken_back_go_into_its_box() {
    let mut s = talk(&format!("{}wait", many(2).1));
    s.watch();
    let home = thing(&s);
    let its = |s: &Screen| s.window.nova.desk.helping(home).into_iter().find(|it| it.does.contains("h1"))?.thing;
    // Their lines come first, and then their own talks.
    s.until("two work", |s| s.all(".helps").len() == 2 && its(s).is_some());
    let helper = its(&s).unwrap();
    s.until("it has its row", |s| s.window.nova.desk.thing(helper).is_some());
    s.window.nova.act(|d| d.say(helper, "Leave out the tea"));
    s.until("it waits", |s| s.each(".row-mine .arrives") == ["QueuedSend nowUndo"]);
    s.press(".row-mine .arrives .act:last-child");
    s.until("it is back in the box of the helper", |s| {
        s.window.nova.desk.paper(helper).text == "Leave out the tea" && !s.all(".looks-on .field").is_empty()
    });
    assert_eq!(s.window.nova.desk.paper(home).text, "");
    s.run(300.0);
    s.still_at("taken-back-one-1440", 1440.0, 900.0);
    // The keyboard is there too.
    s.types(" and the milk");
    s.key(Key::Enter, Modifiers::default());
    s.until("the helper is to hear it", |s| {
        s.window
            .nova
            .desk
            .waits_to_be_told(helper)
            .iter()
            .any(|it| it.1.contains("Leave out the tea") && it.1.contains("and the milk"))
    });
}

/// One that the person stopped is not done: the talk, its block, the pill and the page of all say done and stopped apart, and
/// where nothing failed and not all is done there is no sign.
#[test]
fn who_was_stopped_is_not_counted_as_done() {
    // Within the program of the session.
    let mut s = talk(&format!("{}hold\nhelp h1 done Fine.\nsay So far.\nwait", many(2).1));
    s.watch();
    s.until("two work", |s| s.all(".helper-stop").len() == 2);
    s.run(300.0);
    s.press_with(s.all(".helper-stop")[0], PointerButton::Primary);
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("the talk says both", |s| s.says(".helpers-done").starts_with("1 of 2 helpers done, 1 stopped"));
    s.run(300.0);
    s.still("stopped-inside");
    assert!(s.all(".helpers-done .sign-done, .helpers-done .sign-wrong").is_empty());
    assert!(
        s.says(".sent-says").ends_with("1 stopped") && !s.says(".helpers-done").contains("0 s"),
        "{}",
        s.says(".helpers-done")
    );
    s.press(".helpers-done");
    s.until("a line for each", |s| s.all(".helped").len() == 2);
    let line = s.all(".helped")[0];
    assert!(
        s.window.ui.text_content(line).contains("Stopped")
            && s.window.ui.query_all_in(line, ".sign-done, .sign-wrong").unwrap().is_empty(),
        "{}",
        s.window.ui.text_content(line)
    );

    // And those that are sessions by themselves.
    let start = |name: &str, words: &str| format!("tool start {{\"words\": \"{words}\", \"name\": \"{name}\"}}\n");
    // The person stops the last one at work, or before its program has taken a word.
    let early = start("Letter", "wait").replace("}\n", ", \"model\": \"slow\"}\n");
    for (order, letter) in [("at-work", start("Letter", "wait")), ("before", early)] {
        let mut s = talk(&format!(
            "{}{}{}say Three are on it.",
            start("Prices", "say Fine."),
            start("Till", "fail No answer"),
            letter
        ));
        s.watch();
        s.until("one works", |s| {
            s.all(".crew-glass .helper-stop").len() == 1 && s.says(".job-done").contains("1 failed")
        });
        s.run(300.0);
        s.press(".crew-glass .helper-stop");
        s.until("the block says all three", |s| {
            s.says(".job-name") == "1 of 3 helpers done" && s.says(".job-done").starts_with("1 failed, 1 stopped")
        });
        // Each has a line in the talk that says what came of it, and the way to all of them is there once.
        s.until("what came of each", |s| {
            ["Failed: No answer", "Stopped"]
                .iter()
                .all(|says| s.each(".row-hops .hop-says").iter().any(|it| it == says))
        });
        // What they bring begins a turn of the session. They stay all the same, until the person begins something.
        s.until("it has heard of all", |s| {
            s.says(".job-name").starts_with("1 of 3") && s.window.nova.desk.running().is_empty()
        });
        s.run(500.0);
        s.press(".crew-switch");
        s.run(300.0);
        assert_eq!((s.says(".over-sign.broke"), s.all(".crew-glass").len()), ("1 failed".into(), 0));
        s.still(&format!("stopped-block-{order}"));
        // Those that help lay over them until now. The messages of one session are open on a press, and the way to all of them
        // stands under those.
        s.run(400.0);
        s.press_with(s.all(".row-hops .work-line")[0], PointerButton::Primary);
        s.until("a way to all", |s| s.says(".hop-every").ends_with(" messages"));
        s.press_with(s.all(".row-hops .work-line")[0], PointerButton::Primary);
    }
}

const ANSWERS: [&str; 2] = ["Prices is right.", "Till is right."];

/// Two that help answer in the same moment, when the test says so. `more`: what the talk does after it began them.
fn two_who_answer(more: &str) -> Screen {
    let start = |name: &str| {
        format!("tool start {}\n", serde_json::json!({"words": format!("hold\nsay {name} is right."), "name": name}))
    };
    talk(&format!("{}{}{more}say Two are on it.", start("Prices"), start("Till")))
}

/// What comes before the turn is over belongs to it, so its block has the way to both answers and no row stands below.
#[test]
fn both_answers_that_come_in_the_turn_that_began_them_can_be_read_from_its_block() {
    let mut s = two_who_answer("hold over\n");
    s.until("both work", |s| s.window.nova.desk.running().len() == 3);
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("both answered", |s| s.each(".job .hop-all") == ["4 messages"]);
    std::fs::write(s.folder().join("over"), "").unwrap();
    s.until("all are done", |s| s.window.nova.desk.running().is_empty());
    assert_eq!((s.each(".job .hop-all"), s.all(".row-hops").len()), (vec!["4 messages".to_owned()], 0));
    s.run(400.0);
    s.press(".job .hop-all");
    s.until("all four", |s| s.all(".trace-row").len() == 4);
    let rows = s.each(".trace-row");
    assert!(ANSWERS.iter().all(|it| rows.iter().any(|row| row.contains(it))), "{rows:?}");
    s.run(400.0);
    s.shot("messages-of-both");
}

/// Beside a block stands how many messages are of those in it, they open, and one press more shows all of the session.
#[test]
fn the_messages_of_a_block_are_its_own_and_all_of_the_session_are_one_press_away() {
    // They answer once the turn that began them is over. Those that come before stand at its block, as above.
    let mut s = two_who_answer("");
    let here = thing(&s);
    let rests = nova_model::Mark::Working { work: nova_model::Work::Help };
    s.until("only they work", |s| s.window.nova.desk.thing(here).is_some_and(|it| it.mark == rests));
    std::fs::write(s.folder().join("go"), "").unwrap();
    // Under the messages of one of them, once they are open, the way leads to all.
    s.until("both answered", |s| s.all(".row-hops .work-head").len() == 2 && s.window.nova.desk.running().is_empty());
    let lines = s.each(".hop-line");
    assert!(ANSWERS.iter().all(|it| lines.iter().any(|line| line.contains(it))), "{lines:?}");
    s.press_with(s.all(".row-hops .work-line")[0], PointerButton::Primary);
    s.until("a way to all", |s| s.says(".hop-every") == "All 4 messages");
    let waits = serde_json::json!({"words": "wait", "name": "Letter"});
    s.window.nova.focus_box();
    s.run(64.0);
    s.say(&format!("tool start {waits}\nsay One more."));
    s.until("the new block has its own", |s| s.each(".job .hop-all") == ["1 message"]);
    s.run(400.0);
    s.press(".job .hop-all");
    s.until("one of five", |s| s.all(".trace-row").len() == 1 && s.says(".trace-head .digits") == "1 message");
    assert!(s.each(".trace-row").iter().all(|it| it.contains("Letter")), "{:?}", s.each(".trace-row"));
    s.run(400.0);
    s.shot("messages-of-a-block");
    s.press(".trace-all-of");
    s.until("all five", |s| s.all(".trace-row").len() == 5 && s.all(".trace-all-of").is_empty());
}

/// With forty or a hundred at work one of them takes a step. That one is built again, in the row and in "See all", and no other.
#[test]
fn a_step_of_one_builds_only_that_one() {
    for count in [40, 100] {
        let mut s = talk(&format!("{}hold\nhelp h1 run npm test\nwait", many(count).1));
        s.until("they are there", |s| s.says(".talk-says") == format!("Waiting for {count} helpers"));
        // Those at work, all with a line.
        let names = |s: &Screen| s.each(".helpers-name");
        s.watch();
        let home = thing(&s);
        s.window.nova.act(|d| d.view_beside(home, nova_desk::View::Helpers(home)));
        s.until("all of them", |s| names(s).len() == count && s.all(".crew-glass .helps").len() == count);
        s.run(600.0);
        let gpu = crate::tests::gpu();
        let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
        s.window.ui.scene(&gpu, &mut renderer);
        s.window.ui.take_paint_counts();
        crate::tests::BUILT.set(0);
        std::fs::write(s.folder().join("go"), "").unwrap();
        s.until("its step", |s| {
            s.each(".helper-step").iter().any(|it| it == "Running npm test")
                && s.each(".helpers-word").iter().filter(|it| *it == "Running npm test").count() == 1
        });
        s.window.ui.scene(&gpu, &mut renderer);
        let (built, drawn) = (crate::tests::BUILT.get(), s.window.ui.take_paint_counts());
        println!("STEP {count}: {built} built, {drawn:?}");
        // The step begins, and its session says a moment later that it waits.
        assert!((2..=8).contains(&built), "{built} were built of {count}");
        // Only those near the sight are laid out, which is what most of the work was. Whoever goes to the end finds the last.
        let laid =
            |s: &mut Screen, what: &str| s.all(what).into_iter().map(|it| s.rect(it)[3] > 0.0).collect::<Vec<_>>();
        for (list, one) in
            [(".helpers-list", ".helpers-line .helpers-name"), (".crew-glass .crew-row", ".crew-glass .helper-name")]
        {
            let there = laid(&mut s, one);
            let near = there.iter().filter(|it| **it).count();
            assert!(
                there.len() == count && there[0] && near < 48 && (count < 100 || !there[count - 1]),
                "{near} of {count} are laid out in {list}"
            );
            let list = s.one(list);
            let scrolls = std::iter::successors(Some(list), |it| s.window.ui.node(*it).parent)
                .find(|it| {
                    let far = s.window.ui.max_scroll(*it);
                    far.x.max(far.y) > 1.0
                })
                .unwrap();
            let far = s.window.ui.max_scroll(scrolls);
            s.window.ui.set_scroll(scrolls, far.x, far.y);
            s.run(300.0);
            let far = s.window.ui.max_scroll(scrolls);
            s.window.ui.set_scroll(scrolls, far.x, far.y);
            s.run(300.0);
            assert!(laid(&mut s, one)[count - 1], "the last of {count} is not there at the end");
        }
        s.still(&format!("end-of-{count}"));
    }
}

/// A session on another computer, which goes away: who helps there stays in sight, with since when and no light, and nothing
/// that one could press to end them. Which computer that is says the line over the box, once for all of them (decided 67).
#[test]
fn helpers_on_a_computer_that_went_away_say_so() {
    let mut s = tower_goes(&["Check the addresses", "Write the letter"]);
    s.watch();
    s.until("their lines", |s| s.all(".helps").len() == 2);
    s.run(300.0);
    assert!(s.all(".helps .gone").is_empty(), "{:?}", s.each(".helps"));
    assert!(
        s.all(".helps :is(.shines, .step-lit), .helper-stop").is_empty()
            && s.all(".helps .helper-time .clock").len() == 2,
        "{}",
        s.text()
    );
    assert_eq!(s.each(".talk-relay b"), ["Tower is offline"], "the line says it, also when nobody watches them");
    s.still_at("story-14-away", 1440.0, 900.0);
}

/// The same is true of the session itself: its box has no light and no Stop, and says who is away and that what one
/// sends waits.
#[test]
fn a_session_whose_computer_went_away_has_no_light_and_no_stop() {
    let mut s = tower_goes(&[]);
    s.until("it says so", |s| s.each(".talk-relay b") == ["Tower is offline"]);
    s.run(300.0);
    assert!(
        s.all(".edge-light, .send.stops, .talk-now .shines").is_empty()
            && s.says(".talk-relay").contains("Messages will be sent when it's back online"),
        "{}",
        s.text()
    );
    s.still_at("story-14-session", 1440.0, 900.0);
}

/// A session at work on the computer Tower, with these helpers in its program, and then that computer goes away.
fn tower_goes(names: &[&str]) -> Screen {
    use nova_model::{
        Down, Host, HostId, Kind, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Work, Workspace, WorkspaceId,
    };
    let (mut s, now) = (Screen::new(), crate::nova::now());
    let road = "ssh:tower";
    let space = WorkspaceId::new();
    let works = |name: &str, from| Thing {
        from,
        inside: from.is_some(),
        mark: Mark::Working { work: Work::Run },
        line: "Running npm test".into(),
        ..Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), now - 120_000)
    };
    let home = works("The letter", None);
    let to = home.id;
    let mut rows: Vec<Row> = names.iter().map(|it| Row::Thing(works(it, Some(to)))).collect();
    rows.extend([Row::Thing(home), Row::Workspace(Workspace::new(space, "letters".into(), None, now))]);
    let host = Host {
        id: HostId::new(),
        name: "Tower".into(),
        system: "linux".into(),
        laptop: false,
        made: None,
        version: "1".into(),
    };
    s.window.nova.act(|d| {
        d.link(road);
        d.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear(road, Down::Rows { rev: 9, rows, anew: true });
        d.go(nova_desk::View::Thing(to));
        d.hear(road, Down::Items { thing: to, rev: 9, items: vec![], older: Some(false), anew: true });
        d.hear(road, Down::Bye { words: nova_model::AWAY.into() });
    });
    s
}

/// Where only one of two has room, a press on a helper shows its page, and its box leads back. In the list its session is
/// the one that one is in.
#[test]
fn in_a_narrow_window_a_helper_stands_in_the_place_of_its_session() {
    let mut s = talk(&format!("{}wait", many(3).1));
    s.window.ui.set_viewport(560.0, 900.0, 1.0);
    s.watch();
    s.until("the cards", |s| s.all(".helps").len() == 3);
    s.run(300.0);
    s.goes_to(s.all(".helper")[0]);
    s.until("its page", |s| !s.all(".looks-on .field").is_empty());
    s.run(300.0);
    assert!(s.all(".helps .helper").is_empty(), "its session is still there");
    // One arrow, to the list. From there the one in the head of the pane leads to the session.
    assert!(s.all(".pane-head .other").is_empty(), "two arrows");
    s.press(".helpers-back");
    s.until("the list", |s| s.all(".helpers-line").len() == 3 && s.all(".looks-on").is_empty());
    s.run(300.0);
    s.press(".pane-head .other");
    s.until("back", |s| s.all(".looks-on").is_empty() && s.all(".helps .helper").len() == 3);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    s.goes_to(s.all(".helper")[0]);
    s.until("beside each other", |s| s.all(".talk").len() == 2 && !s.all(".looks-on").is_empty());
    s.run(300.0);
    assert_eq!(s.all(".session.on").len(), 1, "no session is the one that one is in");
}

/// One that is done says what it found, and where the ones at work say their time it says "Done", and a minute later how long ago
/// that was (185). How long it took is under the pointer.
#[test]
fn a_line_of_one_that_is_done_has_its_time_too() {
    let mut s = Screen::new();
    job(&mut s, 2, 1);
    let lines = s.each(".job .helper");
    assert!(lines[0].contains("Found 2 places") && lines[0].contains("Done"), "{lines:?}");
    let times: Vec<_> = s.all(".job .helper-time").into_iter().map(|it| s.rect(it)).collect();
    assert!(times.len() == 2 && times[0][0] + times[0][2] == times[1][0] + times[1][2], "{times:?}");
}

/// They are no answer to what the session asks at that moment: its question stays.
#[test]
fn words_to_a_helper_answer_no_question_of_its_session() {
    let mut s =
        asked(&format!("{}hold\nask rm old.txt\nwait", asks(&["a Explore | Check the prices | Read all of them."])));
    s.watch();
    // Its line comes first, and then its own talk.
    let its = |s: &Screen| s.window.nova.desk.helping(thing(s)).first().and_then(|it| it.thing);
    s.until("one works", |s| s.all(".helps").len() == 1 && its(s).is_some());
    let session = thing(&s);
    let helper = its(&s).unwrap();
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it asks", |s| !s.all(".question").is_empty());
    s.window.nova.act(|d| d.look_beside(session, helper));
    s.until("its box", |s| !s.all(".looks-on .field").is_empty());
    s.run(300.0);
    s.press(".looks-on .field");
    s.types("yes");
    s.key(Key::Enter, Modifiers::default());
    s.until("its session has them", |s| s.each(".row-mine .hop") == ["To Check the pricesyes"]);
    s.run(500.0);
    assert!(!s.all(".question").is_empty() && !s.window.nova.desk.questions(session).is_empty(), "{}", s.text());
}

/// Also in a narrow pane each has its line, and all of it stands within the block.
#[test]
fn in_a_narrow_pane_each_keeps_its_line() {
    let mut s = Screen::new();
    job(&mut s, 3, 0);
    s.window.ui.set_viewport(420.0, 900.0, 1.0);
    s.run(300.0);
    let block = s.rect(s.one(".job"));
    let lines: Vec<_> = s.all(".job .helper").into_iter().map(|it| s.rect(it)).collect();
    // What the pointer lights up reaches out by ten on both sides, so that signs and times stand on the edges of the talk.
    assert!(
        lines.len() == 3
            && lines
                .iter()
                .all(|it| it[3] == 30.0 && it[0] + 10.0 >= block[0] && it[0] + it[2] - 10.0 <= block[0] + block[2]),
        "{lines:?} in {block:?}"
    );
}

/// The glass is a choice of the person for each session. It stays while they type and scroll and after a restart, moves
/// nothing in the talk, and the last words can be scrolled clear of it. Nothing opens it by itself.
#[test]
fn who_helps_is_watched_in_the_session_where_the_person_chose_it() {
    let mut s = talk(&format!(
        "say {}\n{}wait",
        "One more line of what was found out about the till.\\n\\n".repeat(30),
        many(3).1
    ));
    s.until("a sign", |s| s.says(".talk-says") == "Waiting for 3 helpers" && !s.all(".answer p").is_empty());
    let last = |s: &mut Screen| {
        let it = *s.all(".answer p").last().unwrap();
        s.rect(it)
    };
    s.run(500.0);
    // The talk goes to its end in its own time, and the last pixel of that is no jump.
    s.until("it stands", |s| {
        let at = s.one(".talk-scroll");
        s.window.ui.node(at).scroll.y == s.window.ui.max_scroll(at).y
    });
    let words = last(&mut s);
    assert_eq!((s.all(".helps").len(), s.rect(s.one(".box-above"))[3]), (0, 28.0), "one line");
    s.watch();
    s.run(300.0);
    assert_eq!((s.all(".helps").len(), last(&mut s)[1]), (3, words[1]), "nothing in the talk jumps");
    s.types("Leave out the tea");
    s.wheel(".talk-scroll", 9e4);
    s.run(300.0);
    let (glass, end) = (s.rect(s.one(".crew-glass")), last(&mut s));
    assert!(end[1] + end[3] <= glass[1], "{end:?} behind {glass:?}");
    let was = thing(&s);
    s.press("#new-tab");
    s.say(&format!("{}wait", many(2).1));
    s.until("not in another session", |s| {
        s.says(".talk-says") == "Waiting for 2 helpers" && s.all(".helps").is_empty()
    });
    let mut s = s.again();
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(was)));
    s.until("after a restart", |s| s.all(".helps").len() == 3);
    s.window.ui.focus(s.all(".helper")[0]);
    s.key(Key::Escape, Modifiers::default());
    s.until("the keyboard closes it", |s| s.all(".crew-glass").is_empty());
    let switch = s.one(".crew-switch");
    assert_eq!(
        s.window.ui.focused(),
        Some(switch),
        "{:?} {}",
        s.window.ui.attr(switch, "id").and_then(|it| it.text().map(|it| it.into_owned())),
        s.says(".box-above")
    );
}

/// What opens over the box is as high as its words, which is no whole number of pixels at every size, and on Windows at none. The
/// talk behind it went up by one for that.
#[test]
fn what_opens_over_the_box_moves_no_line_of_the_talk_at_any_size() {
    let mut s = talk(&format!(
        "say {}\n{}wait",
        "One more line of what was found out about the till.\\n\\n".repeat(30),
        many(3).1
    ));
    s.until("a sign", |s| s.says(".talk-says") == "Waiting for 3 helpers" && !s.all(".answer p").is_empty());
    let last = |s: &mut Screen| {
        let it = *s.all(".answer p").last().unwrap();
        s.rect(it)[1]
    };
    let mut moved = vec![];
    for size in nova_desk::SIZES {
        s.window.nova.act(|d| d.show_size(size));
        s.run(900.0);
        let was = last(&mut s);
        for open in [true, false] {
            s.press(".crew-switch");
            s.run(400.0);
            assert_eq!(s.all(".crew-glass:not(.bye)").len(), usize::from(open), "at {size}");
            let now = last(&mut s);
            if (now - was).abs() > 0.1 {
                moved.push(format!("at {size}, open {open}: from {was} to {now}"));
            }
        }
    }
    assert!(moved.is_empty(), "{moved:#?}");
}

/// The letters of Windows make a glass of so and so many dots and a half. The talk went up by one for that, each time that it
/// was opened (#730).
#[test]
fn the_glass_with_who_helps_moves_no_talk_whatever_height_its_letters_have() {
    let mut s = talk(&format!(
        "say {}\n{}wait",
        "One more line of what was found out about the till.\\n\\n".repeat(30),
        many(3).1
    ));
    s.until("a sign", |s| s.says(".talk-says") == "Waiting for 3 helpers" && !s.all(".answer p").is_empty());
    let mut wrong = vec![];
    for scale in [1.0, 1.5] {
        s.window.ui.set_viewport(1440.0, 900.0, scale);
        for more in 0..6 {
            let more = more as f32 / 6.0;
            s.window.ui.add_sheet("letters", &format!(".crew-glass {{ padding-bottom: {}px; }}", 6.0 + more));
            s.run(900.0);
            let y = |s: &mut Screen| {
                let it = *s.all(".answer p").last().unwrap();
                s.rect(it)[1]
            };
            let was = y(&mut s);
            assert!(s.all(".crew-glass").is_empty());
            for open in [true, false] {
                let switch = s.one(".crew-switch");
                s.press_with(switch, PointerButton::Primary);
                s.over_nothing();
                for _ in 0..60 {
                    s.run(8.0);
                    let now = y(&mut s);
                    if now != was && !wrong.contains(&(scale, more, open, was, now)) {
                        wrong.push((scale, more, open, was, now));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "scale, more, opens, was, is: {wrong:#?}");
}

/// The page of the helper that asks, beside its session. Its question stands there then, and the row is over the box.
fn beside_who_asks(s: &mut Screen) {
    s.until("its question", |s| !s.all(".question-of").is_empty());
    let session = thing(s);
    let asks = s.window.nova.desk.who_asks(session);
    s.window.nova.act(|d| d.look_beside(session, asks));
}

/// Who needs the person makes the sign speak, in blue, and opens nothing.
#[test]
fn the_sign_says_that_one_needs_the_person_and_opens_nothing() {
    let start = |name: &str, words: &str| format!("tool start {{\"words\": \"{words}\", \"name\": \"{name}\"}}\n");
    let mut s = asked(&format!("{}hold\n{}wait", many(8).1, start("Asks for the key", "ask rm old.txt")));
    s.until("eight are at it", |s| s.says(".talk-says") == "Waiting for 8 helpers");
    std::fs::write(s.folder().join("go"), "").unwrap();
    beside_who_asks(&mut s);
    s.until("the sign says it", |s| s.says(".over-sign.calls-you") == "1 needs you");
    s.run(500.0);
    assert!(s.all(".crew-glass").is_empty(), "it opened by itself");
    s.watch();
    assert!(
        s.says(".crew-glass .helps").starts_with("Asks for the key")
            && s.all(".crew-glass .helps.calls-you").len() == 1
    );
}

/// Hover is local to the page on screen. A press, on the other hand, belongs to the session.
fn waiting_helpers() -> Screen {
    let mut s = talk(&format!("{}hold\nhelp h2 fail Shop closed.\nwait", many(3).1));
    s.until("three at work", |s| s.says(".talk-says") == "Waiting for 3 helpers");
    s.over_nothing();
    s.run(400.0);
    s
}

#[test]
fn helpers_and_plan_open_centered_over_their_own_box() {
    for (mut s, plan) in [
        (waiting_helpers(), false),
        (
            talk(
                "plan Check the reservation, Compare the remaining options with the earlier quote and confirm availability, Prepare a reply\nhold",
            ),
            true,
        ),
    ] {
        let panel = if plan { ".over-slot .plan-glass" } else { ".crew-glass" };
        if plan {
            s.until("the list", |s| !s.all(".step-now").is_empty());
            s.no_side();
            s.press(".step-now");
        } else {
            s.watch();
        }
        s.until("the open panel", |s| !s.all(panel).is_empty());
        for width in [1440.0, 900.0, 480.0] {
            s.window.ui.set_viewport(width, 800.0, 1.0);
            s.run(600.0);
            s.shot(&format!("{}-{width}", if plan { "plan" } else { "helpers" }));
            if !plan {
                let roles = s.each(".crew-glass .helper-now");
                assert_eq!(roles, ["Working"; 3], "what its program calls a helper nobody else knows");
            }
            let [x, y, w, _] = s.rect(s.one(".box"));
            let [a, top, b, h] = s.rect(s.one(panel));
            assert!(
                top + h <= y + 0.5 && a >= x && (a + b / 2.0 - x - w / 2.0).abs() <= 1.0,
                "{panel}: {a} + {b} over {x} + {w}"
            );
        }
    }
}

fn tab_by_number(s: &mut Screen, number: char) {
    s.key(Key::Char(number), Modifiers { primary: true, ..Modifiers::default() });
    s.run(400.0);
}

#[test]
fn a_hover_over_helpers_ends_when_their_tab_leaves() {
    let mut s = waiting_helpers();
    let home = thing(&s);
    s.press("#new-tab");
    s.say("say Another session.");
    s.until("another session", |s| s.says(".answer").contains("Another session."));
    tab_by_number(&mut s, '1');
    assert_eq!(thing(&s), home);
    s.over(s.one(".crew-switch"));
    s.run(900.0);
    assert_eq!(s.all(".crew-glass .helps").len(), 3);
    assert!(!super::crew::watched(&s.window.nova, home));
    tab_by_number(&mut s, '2');
    assert_ne!(thing(&s), home);
    s.over_nothing();
    tab_by_number(&mut s, '1');
    assert_eq!(thing(&s), home);
    s.shot("hover-return");
    assert!(s.all(".crew-glass, .over-view.open").is_empty(), "an unpinned list came back");
}

#[test]
fn a_hover_over_helpers_works_on_the_first_visit_after_a_keyboard_close() {
    let mut s = waiting_helpers();
    s.watch();
    s.over_nothing();
    s.run(400.0);
    s.window.ui.focus(s.one(".crew-switch"));
    s.key(Key::Enter, Modifiers::default());
    s.run(400.0);
    assert!(s.all(".crew-glass").is_empty());
    s.over(s.one(".crew-switch"));
    s.run(500.0);
    assert!(s.all(".crew-glass").is_empty());
    s.run(200.0);
    assert_eq!(s.all(".crew-glass .helper").len(), 3, "one visit should be enough");
}

#[test]
fn a_hover_over_helpers_can_be_interrupted_before_opening_or_closing() {
    let mut s = waiting_helpers();
    s.press("#new-tab");
    tab_by_number(&mut s, '1');
    s.over(s.one(".crew-switch"));
    s.run(60.0);
    tab_by_number(&mut s, '2');
    s.over_nothing();
    tab_by_number(&mut s, '1');
    assert!(s.all(".crew-glass").is_empty(), "an old timer opened it");
    s.window.ui.set_reduced_motion(true);
    s.press(".talk-scroll");
    s.over(s.one(".crew-switch"));
    s.run(640.0);
    let high = s.rect(s.one(".over-in"))[3];
    assert!(high > 0.0 && high == s.rect(s.one(".crew-glass"))[3]);
    s.over_nothing();
    s.run(60.0);
    s.over(s.all(".crew-glass .helper")[1]);
    s.run(300.0);
    assert_eq!(s.rect(s.one(".over-in"))[3], high, "the pending close stole the glass");
    s.over_nothing();
    s.run(200.0);
    assert_eq!(s.rect(s.one(".over-in"))[3], 0.0);
    assert!(s.all(".over-view.open").is_empty());
}

#[test]
fn a_hover_over_helpers_ends_when_see_all_moves_the_box() {
    let mut s = waiting_helpers();
    s.over(s.one(".crew-switch"));
    s.run(900.0);
    let (x, y) = s.middle(s.one("#crew-see"));
    s.press("#crew-see");
    s.until("the list beside it", |s| s.all(".helpers-line").len() == 3);
    s.run(600.0);
    assert!(s.window.ui.hit_test(x, y).and_then(|it| s.window.ui.closest(it, ".box-above")).is_none());
    s.shot("hover-beside");
    assert!(s.all(".crew-glass, .over-view.open").is_empty(), "the box moved out from under the pointer");
}

#[test]
fn a_hover_over_helpers_ends_when_open_moves_the_box() {
    let mut s = waiting_helpers();
    s.window.ui.set_viewport(4320.0, 900.0, 1.0);
    s.run(300.0);
    s.over(s.one(".crew-switch"));
    s.run(900.0);
    let first = s.all(".crew-glass .helper")[0];
    let (x, y) = s.middle(first);
    s.press_with(first, PointerButton::Primary);
    s.until("its page", |s| s.all(".talk").len() == 2 && !s.all(".looks-on").is_empty());
    s.run(600.0);
    s.shot("hover-open-wide");
    assert!(s.window.ui.hit_test(x, y).and_then(|it| s.window.ui.closest(it, ".box-above")).is_none());
    assert!(s.all(".crew-glass, .over-view.open").is_empty());
}

#[test]
fn a_hover_over_helpers_is_new_when_the_tab_comes_back() {
    let mut s = waiting_helpers();
    let home = thing(&s);
    s.press("#new-tab");
    s.types("Half a sentence");
    tab_by_number(&mut s, '1');
    s.over(s.one(".crew-switch"));
    s.run(900.0);
    assert_eq!(s.all(".crew-glass .helper").len(), 3);
    let ctrl = Modifiers { primary: true, ..Modifiers::default() };
    s.key(Key::Tab, ctrl);
    s.run(400.0);
    assert_ne!(s.window.nova.here(), Some(home));
    s.over_nothing();
    s.key(Key::Tab, ctrl);
    s.run(400.0);
    assert_eq!(thing(&s), home);
    assert!(s.all(".crew-glass").is_empty());
    s.over(s.one(".crew-switch"));
    s.run(900.0);
    assert_eq!(s.all(".crew-glass .helper").len(), 3);
}

#[test]
fn a_hover_over_helpers_expands_both_buttons_without_pinning() {
    let mut s = waiting_helpers();
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("two ways to see them", |s| {
        s.says(".over-sign.broke") == "1 failed" && s.says(".talk-says") == "Waiting for 2 helpers"
    });
    s.run(300.0);
    s.over(s.one(".over-sign.crew-switch"));
    s.run(900.0);
    assert_eq!(s.all(".crew-glass").len(), 1);
    let buttons = ".talk-runs, .over-sign.crew-switch";
    assert_eq!(s.all(buttons).len(), 2);
    for it in s.all(buttons) {
        let attr = |name: &str| s.window.ui.attr(it, name).unwrap().text().unwrap().into_owned();
        assert_eq!(attr("aria-expanded"), "true");
        assert_eq!(attr("aria-pressed"), "false");
        assert_eq!(attr("title"), "Keep open");
    }
    s.press(".talk-runs");
    s.over_nothing();
    s.run(500.0);
    assert_eq!(s.all(".box-above [aria-pressed=true][aria-expanded=true]").len(), 2);
    assert_eq!(s.all(".box-above [title='Hide helpers']").len(), 2);
    s.press(".crew-switch");
    s.run(500.0);
    assert_eq!(s.all(".box-above [aria-pressed=false][aria-expanded=false][title='Show helpers']").len(), 2);
}

#[test]
fn the_box_and_the_foot_of_the_talk_stay_still_when_the_helpers_glass_closes() {
    let mut s = talk(&format!("say {}\n{}wait", "It goes on, and on.\\n\\n".repeat(30), many(3).1));
    s.until("three at work", |s| s.says(".talk-says") == "Waiting for 3 helpers");
    s.press(".talk-scroll");
    s.over_nothing();
    s.run(500.0);
    assert!(s.all(":root.by-key").is_empty() && !s.window.ui.reduced_motion);
    let dock = s.one(".dock");
    let height = |s: &mut Screen| {
        // The soft ground round the box (decided 134) lies at the foot of the talk, 64 high. It is no part of what opens, and stays.
        let before = Some(stencil_ui::css::PseudoElement::Before);
        let foot = s.window.ui.children(dock).iter().copied().find(|it| s.window.ui.node(*it).pseudo == before);
        let ([_, y, _, h], [_, top, _, high]) = (s.rect(foot.expect("the foot of the talk")), s.rect(dock));
        assert_eq!((h, y + h), (64.0, top + high));
        s.rect(s.one(".box"))[1]
    };
    let closed = height(&mut s);
    s.over(s.one(".crew-switch"));
    s.run(900.0);
    s.shot("fade-open");
    let open = height(&mut s);
    s.over_nothing();
    s.run(80.0);
    assert_eq!(s.all(".over-view.open").len(), 1);
    let mut samples = vec![];
    for _ in 0..18 {
        s.frame();
        if s.all(".over-view.open").is_empty() {
            if samples.is_empty() {
                s.shot("fade-start");
            }
            if samples.len() == 2 {
                s.shot("fade-middle");
            }
            let glass = s.one(".over-view");
            let alpha =
                s.window.ui.node(glass).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0);
            samples.push((s.rect(s.one(".over-in"))[3], height(&mut s), s.window.ui.visible(glass), alpha));
        }
    }
    s.run(400.0);
    assert_eq!(height(&mut s), closed);
    assert!(
        samples.iter().any(|&(h, _, visible, a)| h > 1.0 && visible && a > 0.0 && a < 1.0) && open == closed,
        "open {open}, closed {closed}, frames {samples:?}"
    );
    assert!(
        samples[0].1 == open && samples.iter().all(|&(_, y, _, _)| y == closed),
        "open {open}, closed {closed}, frames {samples:?}"
    );
}

/// A failure stays in place under the pointer. The next time we look it must stand first.
fn helper_order_after(leave: &str) {
    let mut s = waiting_helpers();
    if leave == "tab" {
        s.press("#new-tab");
        s.say("say Another session.");
        s.until("another session", |s| s.says(".answer").contains("Another session."));
        tab_by_number(&mut s, '1');
    }
    let home = thing(&s);
    s.watch();
    s.over(s.all(".crew-glass .helper")[1]);
    let first = |s: &Screen| s.each(".crew-glass .helps")[0].clone();
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("third failed", |s| s.says(".crew-glass").contains("Shop closed."));
    s.run(300.0);
    assert!(first(&s).contains("h0.rs"), "the list moved under the pointer");
    if leave == "tab" {
        tab_by_number(&mut s, '2');
        assert_ne!(thing(&s), home);
        s.over_nothing();
        tab_by_number(&mut s, '1');
        assert!(super::crew::watched(&s.window.nova, home));
    } else {
        if leave == "escape" {
            s.window.ui.focus(s.all(".crew-glass .helper")[1]);
            s.key(Key::Escape, Modifiers::default());
        } else {
            s.window.ui.focus(s.one(".crew-switch"));
            s.key(Key::Enter, Modifiers::default());
        }
        s.run(400.0);
        assert!(s.all(".crew-glass").is_empty() && !super::crew::watched(&s.window.nova, home));
        s.over_nothing();
        s.watch();
    }
    s.run(400.0);
    s.shot(&format!("order-{leave}"));
    assert!(first(&s).contains("h2.rs"), "after {leave}: {:?}", s.each(".crew-glass .helps"));
}

#[test]
fn helper_order_after_escape() {
    helper_order_after("escape");
}
#[test]
fn helper_order_after_switch() {
    helper_order_after("switch");
}
#[test]
fn helper_order_after_tab() {
    helper_order_after("tab");
}

/// While the pointer is over the row nobody changes place. When it goes, who is done goes to the end.
#[test]
fn nobody_changes_place_under_the_pointer() {
    let mut s = talk(&format!("{}hold\nhelp h0 done Fine.\nwait", many(3).1));
    s.watch();
    s.until("three cards", |s| s.all(".helps").len() == 3);
    s.run(300.0);
    s.over(s.all(".helps")[1]);
    s.run(100.0);
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("one is done", |s| s.all(".helps.crew-over").len() == 1);
    assert!(s.each(".helps")[0].starts_with("Look at h0.rs"), "{:?}", s.each(".helps"));
    s.over(s.one(".field"));
    // It went behind the others until 31 December (decided 118).
    s.until("it goes", |s| s.each(".helps").len() == 2 && s.each(".helps").iter().all(|it| !it.contains("h0.rs")));
}

/// The sign says in red that one failed, and its hint why and how long it took.
#[test]
fn one_that_failed_says_why_and_how_long_it_took() {
    let mut s = talk(&format!("{}help h0 fail The shop is shut.\nhelp h1 done Fine.\nwait", many(3).1));
    s.watch();
    s.until("two have ended", |s| s.all(".helps.broke").len() == 1 && s.all(".helps").len() == 2);
    s.run(300.0);
    assert_eq!(s.says(".over-sign.broke"), "1 failed");
    let hint =
        s.window.ui.attr(s.one(".broke .helper"), "title").and_then(|it| it.text()).unwrap_or_default().into_owned();
    // Under a second nobody waited.
    let at = thing(&s);
    let took = s.window.nova.desk.helpers_of(at).iter().find(|it| it.failed).and_then(|it| it.took).unwrap();
    assert!(hint.contains("Took ") == (took >= 1_000) && hint.contains("The shop is shut."), "{hint}");
}

/// Of a swarm the line says how many still run and the glass how far it is, with the field of all over the lines, never higher
/// than half the talk. When all are done it goes.
#[test]
fn a_swarm_has_one_field_and_scrolls_inside() {
    let (names, asked) = many(15);
    let done: String = names.iter().map(|it| format!("help {it} done Fine.\n")).collect();
    let mut s = talk(&format!(
        "{asked}help h3 done Fine.\nhold\n{}sleep 1500\nsay And on.\nwait",
        done.replace("help h3 done Fine.\n", "")
    ));
    s.until("how many run", |s| s.says(".talk-says") == "Waiting for 14 helpers");
    s.watch();
    s.until("the comb", |s| s.all(".helps").len() == 14 && s.says(".crew-sum").starts_with("1 of 15helpers done"));
    s.run(300.0);
    let (glass, field, talk) = (s.rect(s.one(".crew-glass")), s.rect(s.one(".comb")), s.rect(s.one(".talk-scroll")));
    assert!(
        field[3] > 40.0 && field[1] < s.rect(s.all(".helps")[0])[1] && glass[3] <= talk[3] / 2.0 + 1.0,
        "{field:?} in {glass:?} of {talk:?}"
    );
    let list = s.one(".crew-list");
    assert!(s.window.ui.max_scroll(list).y > 100.0, "the rest scrolls inside");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it goes on", |s| s.says(".answer").contains("And on."));
    s.run(300.0);
    assert!(s.all(".crew-glass").is_empty(), "{}", s.says(".crew-glass"));
}

/// At either width the last helper scrolls clear of the waiting line, including its activity.
#[test]
fn the_last_helper_of_a_swarm_scrolls_wholly_into_view() {
    for wide in [900.0, 1440.0] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        job(&mut s, 20, 5);
        s.watch();
        s.run(400.0);
        let rows = s.all(".crew-list .helper");
        assert_eq!(rows.len(), 15);
        let (last, list) = (*rows.last().unwrap(), s.one(".crew-list"));
        let [_, top, _, height] = s.rect(list);
        let bottom = (top + height).min(s.rect(s.one(".talk-now"))[1]);
        assert!(s.window.ui.max_scroll(list).y > 0.0 && s.window.ui.node(list).scroll.y == 0.0);
        s.wheel(".crew-list", 100_000.0);
        s.run(400.0);
        assert_eq!(s.window.ui.node(list).scroll.y, s.window.ui.max_scroll(list).y);
        let [_, y, _, h] = s.rect(last);
        assert!(h > 0.0 && y >= top && y + h <= bottom, "{wide}: row {y}..{} in {top}..{bottom}", y + h);
        let activity = s.window.ui.query_all_in(last, ".helper-now").unwrap()[0];
        let (x, y) = s.middle(activity);
        assert_eq!(s.window.ui.hit_test(x, y).and_then(|it| s.window.ui.closest(it, ".helper")), Some(last));
        s.shot(&format!("signs-swarm-end-{wide}"));
    }
}

/// The lines that ask helpers within the program of the pretend agent.
fn asks(all: &[&str]) -> String {
    all.iter()
        .map(|it| it.split_once(' ').unwrap())
        .map(|(name, order)| format!("help {name} asks {order}\n"))
        .collect()
}

/// Who needs the person has the blue question everywhere, on the line of a helper too, there at the foot of its icon. Who works has
/// an arc there.
#[test]
fn a_helper_that_asks_has_the_sign_of_all_that_ask() {
    let start = |name: &str, words: &str| format!("tool start {{\"words\": \"{words}\", \"name\": \"{name}\"}}\n");
    let mut s = asked(&format!(
        "{}{}{}wait",
        start("Asks for the key", "ask rm old.txt"),
        start("Checks the prices", "wait"),
        start("Writes the letter", "wait")
    ));
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    beside_who_asks(&mut s);
    s.watch();
    s.until("one asks", |s| s.all(".crew-glass .helps").len() == 3 && s.all(".crew-glass .helps.calls-you").len() == 1);
    assert_eq!(
        (
            s.all(".crew-glass .calls-you .who > .needs").len(),
            s.all(".crew-glass .who > .runs").len(),
            s.all(".crew-glass .who").len()
        ),
        (1, 2, 3)
    );
    assert!(s.says(".crew-glass .calls-you").contains("Needs you"));
    s.run(600.0);
    let looks = s.rect(s.all(".crew-glass .who.works")[0]).map(|v| v as usize * 2);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..12 {
        let (image, [x, y, w, h]) = (s.image(), looks);
        seen.insert(
            (y..y + h)
                .flat_map(|y| &image.pixels[y * image.width as usize + x..][..w])
                .map(|it| it.0[0])
                .collect::<Vec<_>>(),
        );
        s.run(210.0);
    }
    assert!(seen.iter().all(|it| it.iter().any(|v| *v > 100)), "the icons are seen");
    // Until 28 December they stood still: "let those guys move". Now an arc goes round at the foot of each that is at work.
    assert!(seen.len() > 1, "the arc goes round");
}

/// A helper that broke says so with its sign and its reason, and the ones that are well do not.
#[test]
fn a_helper_that_broke_does_not_look_done() {
    let mut s = talk(&format!(
        "{}help a fail The till is shut.\nhelp b done All is well.\nsay So far.\nwait",
        asks(&["a Explore | Read the till | x", "b Explore | Check the prices | x"])
    ));
    s.until("both are done", |s| s.says(".helpers-done").starts_with("1 of 2 helpers done, 1 failed"));
    s.press(".helpers-done");
    s.until("a line for each", |s| s.all(".helped").len() == 2);
    assert_eq!(s.all(".helped.broke").len(), 1);
    assert!(s.says(".helped.broke").contains("The till is shut."), "{}", s.says(".helped.broke"));
}

/// Those that are done have one line, which opens into them.
#[test]
fn many_helpers_that_are_done_fold_into_one_line() {
    let names = ["a", "b", "c", "d", "e", "f", "g"];
    let asked = asks(&names.map(|it| format!("{it} Explore | Look at {it}.rs | x")).each_ref().map(|it| it.as_str()));
    let done: String = names.iter().map(|it| format!("help {it} done Fine.\n")).collect();
    // While it goes on each is a step of its work. Once it speaks they have one line.
    let mut s = talk(&format!("{asked}{done}say So far.\nwait"));
    s.until("one line", |s| s.says(".helpers-done").starts_with("7 helpers done"));
    assert!(s.all(".helpers-done").len() == 1 && s.all(".helped").is_empty());
    s.press(".helpers-done");
    s.until("all of them", |s| s.all(".helped").len() == 7);
    s.press(".helpers-done");
    s.until("one line again", |s| s.all(".helped").is_empty());
}

/// Six who help while the talk goes on, at 900 and 1440, and two seconds of it, ten pictures for each.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_work() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    let start = |name: &str, words: &str| format!("tool start {{\"words\": \"{words}\", \"name\": \"{name}\"}}\n");
    let mut s = Screen::new();
    s.asks_first();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    let helpers = [
        ("Reads the till", "full 40\\nsay The till closes at eight.\\nhold"),
        ("Checks the prices", "full 7\\nrun npm run prices\\nwait"),
        (
            "Writes the letter to every customer of the shop",
            "full 12\\nrun npm run letters -- --all --with-names\\nwait",
        ),
        ("Looks at the tests", "read pay.test.ts\\nhold"),
        ("Asks for the key", "ask rm old.txt"),
        ("Rounds", "full 91\\nwait"),
    ];
    let steps = "plan Look at the till, Check the prices, Write to the customers, Run it, Tell what changed\nsay I put six on it and go on with the rounding.\nread pay.ts, cart.ts, shop.ts\nran npm test => 12 passed\nedit round.ts one\nread a.ts, b.ts, c.ts\nran npm run lint => 0 errors\nread d.ts\nrun npm run build\nwait";
    s.say(&format!("{}{steps}", helpers.map(|(name, words)| start(name, words)).concat()));
    s.watch();
    s.until("six help", |s| {
        s.all(".helps").len() == 6 && !s.all(".told-quiet").is_empty() && !s.all(".calls-you").is_empty()
    });
    s.run(1500.0);
    s.shots("work", &[(900.0, 900.0), (1440.0, 900.0)], 500.0);
    // Written down only afterwards, so that they are a tenth of a second apart.
    let mut strip = vec![];
    s.live(2_000.0, |s, at| {
        if at >= strip.len() as f64 * 100.0 {
            if strip.len() == 10 {
                std::fs::write(s.folder().join("go"), "").unwrap();
            }
            strip.push((at, s.image()));
        }
    });
    for (n, (at, image)) in strip.iter().enumerate() {
        println!("strip {n:02} at {at:.0} ms");
        stencil_image::write_png(&folder.join(format!("strip-{n:02}.png")), image.width, image.height, &image.pixels)
            .unwrap();
    }
    s.press(".told-quiet");
    s.run(400.0);
    s.shot("rest-open");
}

/// "Every step stays. What failed is red in its line for good. At the end nothing folds" (LEAD, 30 December, #730): what failed is
/// put right, its open place closes, and no line of its work ever comes down for that. Until then all of it went into one line.
#[test]
fn what_failed_and_is_put_right_moves_nothing_over_it() {
    let long = "say One.\nread a.ts\nsay Two.\nread b.ts\nsay Three.\nread c.ts\nsay Four.\nread d.ts\nsay Five.\n";
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 900.0, 1.0);
    s.say(&format!("{long}read e.ts, f.ts, g.ts\nran npm test => 2 failed\nran npm run lint => 1 failed\nhold\nran npm test => 12 passed\nran npm run lint => 0 errors\nsay It is green, and all of it stands where it stood before.\nwait"));
    s.until("it is red", |s| s.says(".told-now:not(.bye)").contains("1 failed"));
    s.run(1500.0);
    // The last three stand, and one line counts the others (#755, number 182).
    let steps = s.each(".told-does");
    assert!(steps.len() == 3 && steps[1].ends_with("2 failed") && steps[2].ends_with("1 failed"), "{steps:?}");
    let red = s.one(".told-quiet");
    std::fs::write(s.folder().join("go"), "").unwrap();
    let mut way = vec![];
    s.live(1_500.0, |s, _| way.push(s.rect(red)[1]));
    assert_eq!((s.all(".told-now").len(), s.all(".told-quiet").len()), (3, 1), "{}", s.text());
    assert!(s.all(".told-quiet.wrong").is_empty(), "all of it was put right: {}", s.text());
    assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.6), "it came down: {way:?}");
}

/// The same while its place closes and the end is still on its way: the talk was held at a part of a pixel then, its end lies on
/// whole ones, and all lines went up and down by one in turns. Which part it is goes by the time between two pictures: with these
/// three it came down each time.
#[test]
fn what_closes_while_the_end_is_on_its_way_lets_no_line_tremble() {
    let long = "say One.\nread a.ts\nsay Two.\nread b.ts\nsay Three.\nread c.ts\nsay Four.\nread d.ts\nsay Five.\n";
    let mut wrong = vec![];
    for step in [12.0, 14.0, 17.0] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1000.0, 900.0, 1.0);
        s.say(&format!("{long}read e.ts, f.ts, g.ts\nran npm test => 2 failed\nran npm run lint => 1 failed\nhold\nran npm test => 12 passed\nran npm run lint => 0 errors\nsay It is green, and all of it stands where it stood before.\nwait"));
        s.until("it is red", |s| s.says(".told-now:not(.bye)").contains("1 failed"));
        s.run(1500.0);
        let red = s.one(".told-quiet");
        std::fs::write(s.folder().join("go"), "").unwrap();
        // The words after the last step need a moment to come as well.
        let from = std::time::Instant::now();
        s.comes("the last step", |s| {
            s.says(".told-quiet").contains("ran 1 command") && from.elapsed().as_millis() > 500
        });
        let mut way = vec![s.rect(red)[1]];
        for _ in 0..90 {
            s.frame_at(s.now + step);
            way.push(s.rect(red)[1]);
        }
        if way.windows(2).any(|it| it[1] > it[0] + 0.6) {
            wrong.push(format!("{step} ms: {way:?}"));
        }
    }
    assert!(wrong.is_empty(), "it came down: {wrong:#?}");
}

/// The turn is over while its end is still on its way. The line over the box goes, and the talk gets the room of it in that same
/// picture. That was reckoned from the part of a pixel on which it stood, and what one read came down by one.
#[test]
fn a_turn_that_ends_while_its_end_is_on_its_way_brings_no_line_down() {
    let long = "say One.\nread a.ts\nsay Two.\nread b.ts\nsay Three.\nread c.ts\nsay Four.\nread d.ts\nsay Five.\n";
    let (mut wrong, mut parts) = (vec![], 0);
    // At a larger size the height of the talk is no whole number, and it came down in each of the last five on a Mac.
    for (many, larger) in [(6, 0), (5, 2), (2, 3), (3, 3), (4, 3), (6, 3), (7, 3)] {
        let step = 17.0;
        let mut s = Screen::new();
        s.window.ui.set_viewport(1000.0, 520.0, 1.0);
        s.window.nova.act(|d| (0..larger).for_each(|_| d.resize(1)));
        // Words with nothing after them would be its answer, and all before that would go into one line.
        s.say(&format!("{long}read e.ts\nhold\nran npm test => 12 passed\nran npm run lint => 0 errors\nhold over"));
        // What the person wrote says all of this as well.
        let told = |s: &Screen| s.says(".talk-row:not(.row-mine)");
        s.until("the step after the last words", |s| told(s).contains("Five.") && told(s).contains("e.ts"));
        s.run(1500.0);
        let is = |it: &NodeId| s.window.ui.text_content(*it).contains("Four.");
        let row = s.all(".row-heads").into_iter().find(is).unwrap();
        let (before, from) = (told(&s), std::time::Instant::now());
        s.goes_on("go");
        // The second of the two needs a moment to come as well.
        s.comes("the last steps", |s| told(s) != before && from.elapsed().as_millis() > 500);
        for _ in 0..many {
            s.frame_at(s.now + step);
        }
        let mut way = vec![s.rect(row)[1]];
        let y = s.window.ui.node(s.one(".talk-scroll")).scroll.y;
        parts += usize::from(y.fract() > 0.02 && y.fract() < 0.98);
        s.goes_on("over");
        s.comes("it is over", |s| s.window.nova.desk.running().is_empty());
        way.push(s.rect(row)[1]);
        // A second after its end all of the turn goes into one line, and this one is gone.
        for _ in 0..60 {
            s.frame_at(s.now + step);
            if !s.window.ui.is_attached(row) {
                break;
            }
            way.push(s.rect(row)[1]);
        }
        assert!(way.len() > 40, "{many} pictures, {larger} larger: it was gone after {}", way.len());
        if way.windows(2).any(|it| it[1] > it[0] + 0.6) {
            wrong.push(format!("{many} pictures, {larger} larger: {way:?}"));
        }
    }
    assert!(parts >= 4, "only {parts} of seven stood on a part of a pixel, and that is what this is about");
    assert!(wrong.is_empty(), "it came down: {wrong:#?}");
}

/// A long turn that thinks, reads, runs, asks helpers and writes. In every picture of it one line at the most says what goes
/// on, and nothing that this line says stands in the talk as well. Pictures of five moments with `NOVA_PICTURES`.
#[test]
fn what_goes_on_is_said_once_in_a_long_turn() {
    let think = "think The rows come twice, so somebody asks for them twice.\nsleep 220\n";
    let run = |it: &str, out: &str| format!("run {it}\nsleep 600\nran {it} => {out}\n");
    let first = format!(
        "say I read how the orders are shown.\n{think}read orders.ts, row.ts, list.ts\n{}{}search order.id, shown\n",
        run("git show main:orders.ts", "89 lines"),
        run("npm run lint", "0 errors")
    );
    let second = format!(
        "say The rows are drawn twice. I ask two others.\nhelp a asks Explore | Reads the till | Read it\nhelp b asks Explore | Checks the prices | Check them\nsleep 300\n{think}read till.ts\nhelp a done The till is right.\nhelp b done So are the prices.\n"
    );
    let third = format!(
        "say I mend it.\nedit round.ts one\\ntwo\n{}{think}edit pay.ts one\n{}",
        run("npm test", "2 failed"),
        run("npm test", "12 passed")
    );
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 800.0, 1.0);
    s.say(&format!("{first}{second}{third}say The rows are drawn once now."));
    let pairs = |it: &str| {
        let words: Vec<_> = it.split([' ', ',', '.', ':']).filter(|it| !it.is_empty()).map(str::to_lowercase).collect();
        words.windows(2).map(|it| it.join(" ")).collect::<std::collections::HashSet<_>>()
    };
    let doing = [
        "Running",
        "Reading",
        "Thinking",
        "Searching",
        "Editing",
        "Changing",
        "Asking",
        "Waiting",
        "Waiting",
        "Writing",
    ];
    let (mut saw, mut says) = (std::collections::BTreeSet::new(), String::new());
    let mut moments = vec!["Use Git", "npm run lint", "Waiting for 2 helpers", "Run tests"];
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !(s.says(".answer").contains("drawn once now") && !s.window.nova.desk.paper(thing(&s)).works) {
        assert!(std::time::Instant::now() < end, "never over: {}", s.text());
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let now = s.says(".talk-says");
        let rows: Vec<_> = s.each(".talk-rows :is(.work-line, .took, .told-quiet)");
        let does = s.each(".told-now:not(.bye) .told-what");
        let lines =
            rows.iter().filter(|it| doing.iter().any(|does| it.starts_with(does)) || it.contains("at work")).count()
                + s.all(".talk-does").len();
        assert!(lines <= 1, "{lines} lines say what goes on: {now} and {rows:?}");
        // "Every step stays" (#730): each once, but for the tests, which ran twice.
        let once: Vec<_> = does.iter().filter(|it| !it.contains("tests")).collect();
        assert_eq!(once.iter().collect::<std::collections::HashSet<_>>().len(), once.len(), "{does:?}");
        // The step itself says it in the same words: "The row over the box says what it does in the words of the step" (#730).
        let twice: Vec<_> = rows.iter().flat_map(|it| pairs(it)).filter(|it| pairs(&now).contains(it)).collect();
        let counts = s.each(".over-sign");
        assert!(
            !now.split(' ').any(|it| counts.iter().any(|count| count == it)),
            "a number is said twice: {counts:?} in {now}"
        );
        assert!(twice.is_empty(), "said twice: {twice:?} in {now} and {rows:?}");
        assert!(!rows.iter().any(|it| it.starts_with("Thought")), "what it thought has a line of its own: {rows:?}");
        if now != says {
            saw.insert(now.clone());
            says = now.clone();
        }
        if moments
            .iter()
            .position(|it| now.contains(it) || does.iter().any(|does| does == it))
            .map(|at| moments.remove(at))
            .is_some()
        {
            s.shot(&format!("long-turn-{}", 4 - moments.len()));
        }
    }
    s.shot("long-turn-5");
    assert!(moments.is_empty() && saw.len() > 4, "it was looked at while it went on: {moments:?} of {saw:?}");
    s.run(1_600.0);
    assert_eq!(
        (s.all(".in-story").len(), s.all(".took").len()),
        (0, 1),
        "over, it is one line (99, #743): {}",
        s.text()
    );
    opens_work(&mut s);
    assert_eq!(
        (
            s.all(".told-chapter").len(),
            s.all(".told-quiet").len(),
            s.all(".told-thought").len(),
            s.all(".helped").len()
        ),
        (3, 1, 3, 2),
        "a name and what it thought for each stretch, three of a kind in one line, and who helped: {:?}",
        s.each(".talk-row:not(.row-mine)")
    );
}

/// Three stretches of an hour of work, as an agent really words its commands, while it goes on and once it is over.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_activity() {
    let git = |n: usize| {
        format!(
            "ran cd /home/shop/till && git -C /home/shop/till show origin/pr/16:tests/orders-{n}.test.ts > /tmp/out-{n}.log 2>&1 => 89 lines\n"
        )
    };
    let many = |n: usize, of: &dyn Fn(usize) -> String| (0..n).map(of).collect::<String>();
    let first = format!(
        "say I read how the orders are shown on both branches.\n{}search order\\.id, \\.shown\\(\n{}",
        many(4, &git),
        many(12, &|n| format!("read src/orders/row-{n}.ts\n{}", git(n + 4)))
    );
    let second = format!(
        "say The rows are drawn twice. I look where that comes from.\n{}ran npm test -- orders => 2 failed\n{}",
        many(20, &|n| format!("search (order\\.id|\\.order|\\.shown\\({n}\n")),
        many(6, &|n| format!("read src/till/{n}.ts\n"))
    );
    let third = format!(
        "say I mend it in one place.\nedit round.ts one\\ntwo\\nthree\nedit pay.ts one\\ntwo\n{}ran npm test -- pay => 12 passed\nrun cd /home/shop/till && npm run build -- --all > /tmp/build.log 2>&1\nhold\n",
        many(5, &|n| format!("read src/pay/{n}.ts\n"))
    );
    let mut s = talk(&format!("{first}{second}{third}say The rows are drawn once now, and the tests pass."));
    s.until("it builds", |s| s.window.nova.desk.commands(thing(s)).len() == 1 && s.says(".talk-says") == "Working");
    s.run(1500.0);
    s.shots("activity", &[(900.0, 900.0), (1440.0, 900.0)], 500.0);
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it is over", |s| s.window.nova.desk.button(thing(s)) == Round::Rests);
    // Sent something, one looks elsewhere, and what it did is put away.
    s.say("say Good.");
    s.until("it is put away", |s| !s.all(".took").is_empty());
    s.press(".took");
    s.shots("activity-over", &[(900.0, 900.0), (1440.0, 900.0)], 500.0);
    let first = s.all(".told-chapter[aria-expanded=\"false\"]")[0];
    s.press_with(first, PointerButton::Primary);
    s.shots("activity-over-open", &[(900.0, 900.0), (1440.0, 900.0)], 500.0);
}

/// The name of a file in an answer is one piece on one line, and a press on it is about that file.
#[test]
fn the_name_of_a_file_is_one_piece_and_can_be_pressed() {
    let mut s = talk(
        "say The hours are in `docs/plans/opening-hours-of-the-shop-in-winter.md` and the prices in `prices.csv`, and `desk.rows` is code.",
    );
    s.until("an answer", |s| s.says(".answer").contains("is code"));
    for width in [1000.0, 760.0, 700.0, 660.0, 620.0] {
        s.window.ui.set_viewport(width, 800.0, 1.0);
        s.run(100.0);
        let all = s.all(".answer code");
        let high: Vec<_> = all.into_iter().map(|it| s.rect(it)[3]).collect();
        assert!(high.len() == 3 && high.iter().all(|it| *it < 26.0), "{high:?} at {width}");
    }
    assert_eq!(s.says(".answer code[data-go]"), "docs/plans/opening-hours-of-the-shop-in-winter.md\nprices.csv");
}

/// What follows a name that is longer than a line stands behind it, and not alone below.
#[test]
fn a_name_longer_than_a_line_goes_on_in_the_words() {
    let mut s = talk(
        "say One is red: `an_agent_is_added_chosen_signed_out_and_removed_with_two_presses_each_and_comes_back` and [the page](https://example.com).",
    );
    s.until("an answer", |s| s.says(".answer").contains("the page"));
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    s.run(100.0);
    let [name, next] = [".answer code", ".answer a"].map(|it| s.rect(s.one(it)));
    assert!(name[3] > 30.0 && next[1] < name[1] + name[3], "{name:?} and then {next:?}");
}

/// For those who still ask for it so: `Screen::still`.
pub fn takes() -> impl FnMut(&mut Screen, &str) {
    |s, name| s.still(name)
}

fn models() -> Screen {
    let mut s = Screen::new();
    s.until("a model", |s| !s.all(".model").is_empty());
    s.press(".model");
    s.run(200.0);
    s
}

#[test]
fn a_model_is_found_by_typing_and_enter_takes_it() {
    let mut s = models();
    let name = s.window.ui.text_content(*s.all(".model-one").last().unwrap());
    s.types(&name);
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert!(s.all(".models").is_empty());
    assert_eq!(s.says(".model-name"), name);
}

#[test]
fn a_star_puts_a_model_on_top() {
    let mut s = models();
    let last = *s.all(".model-one").last().unwrap();
    let (name, star) = (s.window.ui.text_content(last), *s.all(".model-star").last().unwrap());
    s.press_with(star, PointerButton::Primary);
    s.run(100.0);
    assert_eq!(s.window.ui.text_content(s.all(".models-of")[0]), "Favorites");
    assert_eq!(s.window.ui.text_content(s.all(".model-one")[0]), name);
}

#[test]
fn the_models_stand_above_the_box_and_end_where_it_ends() {
    let mut s = talk("say One line");
    s.until("an answer", |s| s.says(".answer").contains("One line"));
    s.press(".model");
    s.run(200.0);
    let (sheet, paper) = (s.one(".models"), s.one(".box"));
    let (sheet, paper) = (s.window.ui.rect(sheet).raw(), s.window.ui.rect(paper).raw());
    assert!(sheet.y + sheet.h <= paper.y, "{sheet:?} hides what is typed in {paper:?}");
    assert!((sheet.x + sheet.w - paper.x - paper.w).abs() < 1.0, "{sheet:?} over {paper:?}");
    // In a new tab the box stands higher, and there they may open below it.
    let mut s = models();
    let (sheet, paper) = (s.one(".models"), s.one(".box"));
    let (sheet, paper) = (s.window.ui.rect(sheet).raw(), s.window.ui.rect(paper).raw());
    assert!(sheet.y + sheet.h <= paper.y || sheet.y >= paper.y + paper.h - 8.0, "{sheet:?} hides {paper:?}");
}

/// The slider stands last on the sheet, and is the first that a low window would cut.
#[test]
fn the_sheet_is_whole_in_a_low_window() {
    for high in [640.0, 800.0, 900.0] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1280.0, high, 1.0);
        s.until("a model", |s| !s.all(".model").is_empty());
        s.press(".model");
        s.run(300.0);
        let sheet = s.one(".models");
        let r = s.window.ui.rect(sheet).raw();
        assert!(r.y >= 8.0 && r.y + r.h <= high - 8.0, "from {} to {} of {high}", r.y, r.y + r.h);
    }
}

/// Held, the knob is under the pointer in the very next picture; let go, it goes to its stop, and the desk knows.
#[test]
fn the_knob_is_where_the_pointer_is() {
    let mut s = models();
    let (slider, knob) = (s.one(".slider"), s.one(".slider-knob"));
    let r = s.window.ui.rect(slider).raw();
    let (y, pointer, mods) = (r.y + r.h / 2.0, Pointer::default(), Modifiers::default());
    let button = PointerButton::Primary;
    let middle = |s: &mut Screen| {
        let r = s.window.ui.rect(knob).raw();
        r.x + r.w / 2.0
    };
    let start = middle(&mut s);
    s.does(InputEvent::PointerMove { x: start, y, pointer, mods });
    s.does(InputEvent::PointerDown { x: start, y, button, clicks: 1, pointer, mods });
    s.frame();
    for part in [0.2, 0.55, 0.9, 0.31] {
        let x = r.x + 12.0 + part * (r.w - 24.0);
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.frame();
        let at = middle(&mut s);
        assert!((at - x).abs() < 0.6, "the knob at {at}, the pointer at {x}");
        // Also when the sheet is drawn anew meanwhile, because its engine said something.
        s.window.nova.act(|d| d.find_model(""));
        s.frame();
        let at = middle(&mut s);
        assert!((at - x).abs() < 0.6, "after news the knob is at {at}, the pointer at {x}");
    }
    let x = r.x + r.w - 12.0;
    s.does(InputEvent::PointerMove { x: x - 5.0, y, pointer, mods });
    s.does(InputEvent::PointerUp { x: x - 5.0, y, button, pointer, mods });
    s.run(400.0);
    let at = middle(&mut s);
    assert!((at - x).abs() < 0.6, "at its stop: {at}, {x}");
    let c = s.window.nova.desk.choosing().unwrap();
    assert_eq!(c.effort, c.efforts().len() - 1);
}

/// A slider of five steps, in the place of one that is there: the pretend agent has two.
fn five_steps(s: &mut Screen, place: NodeId, step: usize) {
    s.all(".hard").into_iter().for_each(|old| s.window.ui.remove(old));
    let steps = ["minimal", "low", "medium", "high", "max"].map(String::from);
    super::slider::draw(&mut s.window.ui, place, &steps, step);
    s.run(400.0);
}

#[test]
fn a_dot_stands_at_each_place_where_the_knob_stops() {
    let mut s = Screen::new();
    // Not on the sheet: a late word of the engine draws that again, with the two steps of its agent.
    let (body, place) = (s.window.ui.body(), s.window.ui.create(Tag::Div));
    s.window.ui.set_style(place, "position: fixed; top: 100px; left: 100px; width: 340px");
    s.window.ui.append(body, place);
    let middle = |s: &mut Screen, node| {
        let r = s.window.ui.rect(node).raw();
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    };
    for step in 0..5 {
        five_steps(&mut s, place, step);
        let (dots, knob) = (s.all(".slider-pill i"), s.one(".slider-knob"));
        assert_eq!(dots.len(), 5);
        let (dot, knob) = (middle(&mut s, dots[step]), middle(&mut s, knob));
        assert!(
            (dot.0 - knob.0).abs() < 0.6 && (dot.1 - knob.1).abs() < 0.6,
            "step {step}: dot {dot:?}, knob {knob:?}"
        );
    }
}

/// Pictures of every state at three widths, to be looked at: `NOVA_PICTURES=<folder>`, run with `--ignored`.
/// What goes on stands above the box, what is over in the talk, each once.
#[test]
fn each_step_is_a_line_while_it_works_and_what_goes_on_stands_above_the_box() {
    let mut s = talk(
        "plan Read the code, Mend it, Run the checks\nread src/pay.ts\nran npm test => 12 passed\nrun npm run pay\nwait",
    );
    s.until("it runs", |s| runs(s, 1, "npm run pay"));
    s.run(1200.0);
    // It has its own line, in words or as the command that it is (#730).
    assert_eq!(s.each(".told-now:not(.bye) .told-what"), ["Read pay.ts", "Run tests", "npm run pay"]);
    assert!(s.all(".told-quiet").is_empty(), "the line that counts comes with the fourth (#755, number 182)");
    assert_eq!(
        (s.says(".step-now"), strokes(&s)),
        ("Mend it".into(), vec![[1, 1, 1]]),
        "how far it is say the strokes"
    );
    assert!(s.all(".took").is_empty(), "it is not over");
    // The list of the agent opens from there, by pointer and by key.
    s.press(".step-now");
    s.until("the list", |s| s.text().contains("Mend it"));
}

/// How many steps each sign of a plan in sight says are done, at work and to come.
fn strokes(s: &Screen) -> Vec<[usize; 3]> {
    s.all(".talk-now .plan-strokes").into_iter().map(|it| crate::plans::strokes::says(&s.window.ui, it)).collect()
}

/// "Even though that one is done it is just like a plan format": the last tick takes the line with it, also while the answer
/// is still written. What came of the turn stands over the answer, once (125).
#[test]
fn over_the_box_nothing_stays_of_what_is_done() {
    let mut s = talk(
        "plan Read the code, Mend it\nedit src/pay.ts one\\ntwo\nran npm test => 12 passed\nplan +Read the code, +Mend it\nsay Both are done.\nhold",
    );
    s.until("the answer", |s| s.says(".answer").contains("Both are done."));
    s.run(400.0);
    let line = s.says(".talk-now");
    assert!(!s.all(".talk-does").is_empty(), "it still works: {line}");
    assert!(s.all(".step-now, .talk-came").is_empty(), "{line}");
    assert!(!line.contains("Mend it") && !line.contains("+5") && !line.contains("changed"), "{line}");
}

/// What a command prints while it runs opens over the line that says so, by pointer and by key, and stays at its end until
/// one scrolls up. One that prints nothing has nothing to open.
#[test]
fn a_press_on_what_runs_shows_what_it_prints() {
    let lines: Vec<_> = (1..=60).map(|n| format!("line {n}")).collect();
    let mut s = talk(&format!("run npm test => {}\nhold", lines.join("\\n")));
    s.until("it runs", |s| runs(s, 1, "Run tests"));
    for key in [false, true] {
        if key {
            let line = s.one(".talk-runs");
            s.window.ui.focus(line);
            s.key(Key::Enter, Modifiers::default());
        } else {
            s.press(".talk-runs");
        }
        s.until("what it prints", |s| s.says(".prints").ends_with("line 60"));
        s.run(100.0);
        let out = s.one(".prints-out");
        let (now, end) = (s.window.ui.node(out).scroll.y, s.window.ui.max_scroll(out).y);
        assert!(end > 100.0 && (end - now).abs() < 1.0, "{now} of {end}");
        s.key(Key::Escape, Modifiers::default());
        s.until("it is gone", |s| s.all(".prints").is_empty());
    }
    let mut s = talk("run npm test\nhold");
    s.until("it runs", |s| runs(s, 1, "Run tests"));
    s.press(".talk-runs");
    s.run(200.0);
    assert!(s.all(".prints").is_empty() && s.all(".talk-runs .arrow").is_empty());
}

/// A command in the middle of a turn has its cross at the end of its line. It ends that one, and the agent goes on. It comes
/// with the pointer or the keyboard: at rest the square of the box is the only thing there that stops.
#[test]
fn a_command_in_the_middle_of_a_turn_is_stopped_at_the_end_of_its_line() {
    let mut s = talk("run npm test => 3 of 9\nhold\nsay I go on without it.");
    s.until("it runs", |s| runs(s, 1, "Run tests"));
    s.run(300.0);
    let (line, stop, square) = (
        s.rect(s.one(".talk-runs")),
        s.rect(s.one(".talk-does .line-stop")),
        s.rect(s.one(".talk-does .line-stop .ico")),
    );
    assert!(
        (line[1] + line[3] / 2.0 - square[1] - square[3] / 2.0).abs() < 0.6,
        "{square:?} in the middle of {line:?}"
    );
    assert!(line[0] + line[2] <= stop[0] && square[2] == square[3] && square[2] < 16.0, "{line:?} {stop:?} {square:?}");
    let stop = s.one(".talk-does .line-stop");
    let seen =
        |s: &Screen| s.window.ui.node(stop).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0);
    s.over_nothing();
    s.run(100.0);
    assert_eq!(seen(&s), 0.0, "at rest");
    assert_eq!(s.window.ui.attr(stop, "aria-label").unwrap().text().unwrap(), "Stop npm test", "who listens hears it");
    s.over(s.one(".talk-says"));
    s.run(100.0);
    assert_eq!(seen(&s), 1.0, "the pointer is on its line");
    s.over_nothing();
    s.key(Key::Tab, Modifiers { shift: true, ..Modifiers::default() });
    for _ in 0..20 {
        if s.window.ui.focused() == Some(stop) {
            break;
        }
        s.key(Key::Tab, Modifiers { shift: true, ..Modifiers::default() });
    }
    s.run(100.0);
    assert_eq!((s.window.ui.focused(), seen(&s)), (Some(stop), 1.0), "the keyboard comes to it");
    // The same in the head of what it prints.
    s.press(".talk-runs");
    s.until("what it prints", |s| s.says(".prints").contains("3 of 9"));
    assert_eq!(s.all(".prints-head .line-stop").len(), 1);
    s.key(Key::Escape, Modifiers::default());
    s.until("it is gone", |s| s.all(".prints").is_empty());
    let before = s.rect(s.one(".talk-now"))[1];
    s.press(".talk-does .line-stop");
    s.until("it has ended", |s| {
        s.all(".talk-does .line-stop").is_empty() && s.window.nova.desk.commands(thing(s)).is_empty()
    });
    assert!(s.window.nova.desk.paper(thing(&s)).works, "the turn goes on");
    assert_eq!(s.rect(s.one(".talk-now"))[1], before, "nothing moved");
}

/// A long command has its words in the talk. What the line over the box says ends before its Stop and never lies under it, and
/// that stands where the one of the last command stood.
#[test]
fn the_stop_of_a_long_command_stands_free_and_in_one_place() {
    let mut stood = vec![];
    // The first prints nothing yet, so no arrow stands between the two.
    for (command, prints, says) in [
        ("cat docs/contracts/*.md | sort | uniq -c | head -400 && echo === && ", "", "cat docs/contracts/*.md"),
        (
            // Of the same kind, since the row says the words of the step (#730), and its Stop stands right behind them.
            "du -a src tests docs target | sort -n | uniq -c | tail -400 && echo === && ",
            " => 3 of 9",
            "du -a src tests",
        ),
    ] {
        let mut s = talk(&format!("run {}echo CONTRACTS{prints}\nhold", command.repeat(4)));
        s.until("it runs", |s| runs(s, 1, says));
        for wide in [420.0, 560.0, 900.0, 1500.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            s.run(300.0);
            let [words, line] = [".talk-says", ".talk-now"].map(|it| s.rect(s.one(it)));
            let square = s.rect(s.one(".talk-does .line-stop > *"));
            // Its words stand in the talk, and have all the room of their line (#755, number 182).
            assert!(s.says(".told-what").starts_with(says) && s.window.ui.max_scroll(s.one(".told-what")).x > 0.0);
            // Its drawing has 3 of its 16 before the square.
            assert!(
                words[0] + words[2] + 10.0 <= square[0] + square[2] * 3.0 / 16.0,
                "{wide}: {words:?} under {square:?}"
            );
            // It stands right behind them.
            assert!(
                square[2] == square[3] && square[0] + square[2] <= line[0] + line[2],
                "{wide}: {square:?} in {line:?}"
            );
            assert!(square[0] - words[0] - words[2] < 40.0, "{wide}: {square:?} belongs to {words:?}");
            stood.push(square[0]);
        }
        s.window.ui.set_viewport(900.0, 900.0, 2.0);
        s.run(300.0);
        s.shot("long-command");
    }
    assert_eq!(stood[..4], stood[4..], "it jumps from one command to the next");
}

/// Of several at once each has its own, where the line opens.
#[test]
fn of_several_commands_each_has_its_own_stop() {
    let mut s = talk("run npm test\nrun cargo build => Compiling\nhold");
    s.until("both run", |s| runs(s, 2, "Run tests"));
    assert!(s.all(".talk-does .line-stop").is_empty(), "which of them would that be");
    s.press(".talk-runs");
    s.until("both", |s| s.all(".prints-one").len() == 2);
    let first = s.all(".prints-head .line-stop")[0];
    s.press_with(first, PointerButton::Primary);
    s.until("one has ended", |s| s.all(".prints-head .line-stop").len() == 1);
    s.until("the other runs", |s| runs(s, 1, "Build the project"));
    let stop =
        s.window.ui.attr(s.one(".talk-does .line-stop"), "aria-label").and_then(|it| Some(it.text()?.into_owned()));
    assert_eq!(stop.as_deref(), Some("Stop cargo build"));
}

/// "At the end nothing folds. It is folded when they come back later from elsewhere" (LEAD, 30 December, #730): so what one sees who
/// was elsewhere meanwhile.
pub fn later(s: &mut Screen) {
    let it = thing(s);
    s.window.nova.act(|d| d.stand(it, u64::MAX));
    s.run(400.0);
}

/// A turn with all of this that is over, which somebody comes back to and opens.
fn hears_over(s: &mut Screen, bodies: impl IntoIterator<Item = Body>) {
    let ended = Body::Ended(Ended { why: Why::Done, took: 9_000, ..Ended::default() });
    hears(s, bodies.into_iter().chain([ended]));
    later(s);
    s.press(".took");
    s.run(400.0);
}

/// Opens the turns that are put away, then each thing they set out to do, then the line for all else: all as a press does.
/// Each part of a turn is shut until one opens it: "you can open all of it" (99, #743).
pub fn opens_parts(s: &mut Screen) {
    for _ in 0..40 {
        let shut = ".told-chapter[aria-expanded=\"false\"]";
        let Some(it) = s.all(shut).first().copied() else { return };
        s.window.ui.click(it);
        s.run(300.0);
    }
}

pub fn opens_work(s: &mut Screen) {
    s.run(100.0);
    for what in [".took", ".told-chapter", ".told-quiet"] {
        // One that opens can put another one out of sight, and that has another node when it is back.
        for _ in 0..40 {
            let Some(it) = s.all(&format!("{what}[aria-expanded=\"false\"]")).first().copied() else { break };
            s.window.ui.click(it);
            s.run(300.0);
        }
        assert!(s.all(&format!("{what}[aria-expanded=\"false\"]")).is_empty(), "{what} does not open");
    }
}

/// The step says in the talk what it does, and the line over the box only that it works (#755, number 182). So many commands run.
fn runs(s: &Screen, many: usize, says: &str) -> bool {
    s.says(".talk-says") == "Working"
        && s.window.nova.desk.commands(thing(s)).len() == many
        && s.says(".told-now:not(.bye)").contains(says)
}

/// Three with long names over the box: two are over, and the last one runs.
pub fn commands() -> Screen {
    let names = ["build --release", "test --workspace", "doc --no-deps"];
    let all = names.map(|it| format!("run cargo {it} {}", "--target-dir target/shared ".repeat(5)));
    let mut s = talk(&format!("{}\nhold", all.join("\n")));
    s.until("all three run", |s| runs(s, 3, "cargo doc --no-deps"));
    s.press(".talk-runs");
    s.until("all three", |s| s.all(".prints-one").len() == 3);
    for left in [2, 1] {
        let first = s.all(".prints-head .line-stop")[0];
        s.press_with(first, PointerButton::Primary);
        s.until("it has ended", |s| s.all(".prints-head .line-stop").len() == left);
    }
    s.over_nothing();
    s.run(400.0);
    s
}

/// The end of a long command is 12 before its time, and all times end on one edge, whether it runs or is over.
#[test]
fn the_times_of_several_commands_end_on_one_edge_and_no_name_reaches_them() {
    let mut s = commands();
    let stands = |s: &mut Screen| {
        let rects = |s: &mut Screen, what: &str| s.all(what).into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
        let (names, times) = (rects(s, ".prints-of"), rects(s, ".prints-note"));
        assert_eq!((names.len(), times.len()), (3, 3), "{}", s.says(".prints"));
        for (name, time) in names.iter().zip(&times) {
            assert!(name[0] + name[2] + 11.5 <= time[0], "{name:?} into {time:?}");
        }
        let ends: Vec<_> = times.iter().map(|it| it[0] + it[2]).collect();
        assert!(ends.iter().all(|it| (it - ends[0]).abs() < 0.6), "{ends:?}");
        ends[0]
    };
    stands(&mut s);
    s.window.ui.set_viewport(900.0, 700.0, 2.0);
    s.run(300.0);
    s.shot("commands-after");
    let one = stands(&mut s);
    let last = s.one(".prints-head .line-stop");
    s.press_with(last, PointerButton::Primary);
    s.until("all are over", |s| s.all(".prints-head .line-stop").is_empty());
    s.over_nothing();
    s.run(400.0);
    assert_eq!(stands(&mut s), one, "they moved as the last one ended");
}

/// It is said without where its log goes, and what is in that log stands under it. What prints nothing has no empty place,
/// and one that is over says how it ended while the other goes on.
#[test]
fn a_command_that_prints_into_a_file_shows_the_end_of_that_file() {
    let folder = tempfile::tempdir().unwrap();
    let log = folder.path().join("pi1.log");
    std::fs::write(&log, "\u{1b}[32m3 of 9\u{1b}[0m\n10%\r90%\n").unwrap();
    let whole = format!("npm test --prefix harness > {} 2>&1", log.display());
    let mut s = talk(&format!("run {whole}\nrun cargo build\nhold"));
    // What writes into a file has no name, because nobody knows that it only ran the tests. So it shows itself (#730).
    s.until("both run", |s| runs(s, 2, "npm test --prefix harness") && s.each(".told-now:not(.bye)").len() == 2);
    s.run(300.0);
    let line = s.rect(s.one(".talk-now"));
    s.press(".talk-runs");
    s.run(400.0);
    assert_eq!(
        (s.each(".prints-of"), s.each(".prints-out")),
        (vec!["npm test --prefix harness".to_owned(), "cargo build".into()], vec!["3 of 9\n90%".to_owned()])
    );
    let [prints, view, now] = [".prints", ".over-view", ".talk-now"].map(|it| s.rect(s.one(it)));
    assert!(
        prints[1] + prints[3] <= now[1] && prints[0] == view[0] && prints[2] == view[2],
        "{prints:?} in {view:?} over {now:?}"
    );
    let first = s.one(".prints-of[title*=harness]");
    assert_eq!(s.window.ui.attr(first, "title").and_then(|it| it.text()).as_deref(), Some(&*whole));
    assert_eq!(
        (s.all(".prints-head .clock").len(), s.all(".prints-head .line-stop").len()),
        (2, 2),
        "each has its time and its Stop"
    );
    std::fs::write(&log, "9 of 9\n").unwrap();
    s.run(1_100.0);
    assert_eq!(s.says(".prints-out"), "9 of 9");
    // One ends: the line under them says other words then, and neither lies on the other.
    let second = s.all(".prints-head .line-stop")[1];
    s.press_with(second, PointerButton::Primary);
    s.until("it says how it ended", |s| {
        s.all(".prints-head .line-stop").len() == 1 && s.says(".prints").contains("cargo buildStopped")
    });
    s.run(400.0);
    let [view, now, prints] = [".over-view", ".talk-now", ".prints"].map(|it| s.rect(s.one(it)));
    assert!(now == line && prints[1] + prints[3] <= now[1], "{prints:?} over {now:?}, which was {line:?}");
    assert!(
        view[0] == prints[0] && view[2] == prints[2] && view[0] <= now[0] && now[0] + now[2] <= view[0] + view[2],
        "{view:?} around {now:?}"
    );
}

/// Where a file lies is asked when a row is drawn anew, and not in each picture that the window makes.
#[test]
fn an_answer_with_many_links_asks_for_no_file_while_nothing_changes() {
    let looked = || crate::files::LOOKED.replace(0);
    // What the engine says in the middle of it has the row drawn once more. In one of three rounds it says nothing.
    let still = |s: &mut Screen| {
        let mut round = || {
            looked();
            (0..60).for_each(|_| s.frame());
            looked()
        };
        [round(), round(), round()].into_iter().min().unwrap()
    };
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let links: String = (0..200).map(|n| format!("- [part {n}](src/part-{n}.rs)\n")).collect();
    let text = format!("{links}\n![one](one.png)\n\n```pictures\none.png\ntwo.png\n```\n");
    looked();
    hears(&mut s, [Body::Words { text, done: true }]);
    assert_eq!(looked(), 3, "each picture is looked for once when the answer is drawn");
    s.run(1_000.0);
    assert_eq!(still(&mut s), 0, "the answer stands still");
    let folder = tempfile::tempdir().unwrap();
    let log = folder.path().join("pi1.log");
    std::fs::write(&log, "3 of 9\n").unwrap();
    let mut s = talk(&format!("run npm test > {}\nhold", log.display()));
    s.until("it runs", |s| runs(s, 1, "npm test"));
    s.run(1_000.0);
    assert!(looked() > 0, "the file of the command was looked for");
    assert_eq!(still(&mut s), 0, "the command says nothing new");
}

/// The log is there, so only the way it is written can be the reason.
#[test]
fn a_log_on_another_computer_is_not_looked_for() {
    let folder = tempfile::tempdir().unwrap();
    let log = folder.path().join("pi1.log");
    std::fs::write(&log, "3 of 9\n").unwrap();
    let s = talk("say Good");
    let into = |name: &str| super::prints::into(&s.window.nova, thing(&s), &format!("npm test > {name}"));
    assert!(into(&log.to_string_lossy()).is_some());
    let far = if cfg!(windows) { "//nobody.invalid/there".to_owned() } else { format!("/{}", log.display()) };
    assert!(into(&far).is_none());
}

/// Codex needs a yes of macOS for its own program. The step says so, and leads to both places where that stands.
#[test]
fn a_step_that_macos_did_not_allow_leads_to_its_settings() {
    let mut s = talk("say I look at it.");
    s.until("it is done", |s| !s.window.nova.desk.paper(thing(s)).works && s.says(".answer").contains("I look at it."));
    let call = Call {
        tool: Tool::Other("Computer".into()),
        target: "Calendar".into(),
        state: nova_model::CallState::Failed,
        result: nova_model::NOT_LET.into(),
        out: "Computer Use permissions are missing".into(),
        ..Call::default()
    };
    let thing = thing(&s);
    let body = Body::Call(call);
    let at = crate::nova::now();
    let item = Item { id: ItemId::new(), thing, n: 1, rev: 50, at, run: None, stands: None, body };
    s.window.nova.act(|d| {
        d.hear(nova_desk::HERE, Down::Items { thing, rev: 50, items: vec![item], older: Some(false), anew: true })
    });
    s.run(400.0);
    assert_eq!(s.says(".not-let p"), nova_desk::words::of_note(nova_model::NOT_LET));
    assert!(s.all(".gave-last").is_empty(), "the words of its program say less");
    s.shot("not-let");
    s.window.ui.set_viewport(460.0, 700.0, 1.0);
    s.run(300.0);
    s.shot("not-let-narrow");
    for at in 0..2 {
        let button = s.all(".not-let .act")[at];
        s.press_with(button, PointerButton::Primary);
        s.run(100.0);
    }
    let opened = &s.window.nova.see::<crate::over::rights::Page>().opened;
    assert_eq!(opened[..], [nova_windows::Right::Press, nova_windows::Right::See]);
    assert!(s.window.nova.see::<crate::over::rights::Page>().asked.is_empty(), "Nova wants nothing for itself");
}

/// A command that was told to end and runs on, since then.
fn stays(s: &mut Screen, since: i64) {
    let call = Call {
        tool: Tool::Run,
        target: "python3 server.py".into(),
        result: nova_model::NOT_ENDED.into(),
        ..Call::default()
    };
    let thing = thing(s);
    let item =
        Item { id: ItemId::new(), thing, n: 1, rev: 50, at: since, run: None, stands: None, body: Body::Call(call) };
    s.window.nova.act(|d| {
        d.hear(nova_desk::HERE, Down::Items { thing, rev: 50, items: vec![item], older: Some(false), anew: true })
    });
    s.run(400.0);
}

/// The line says so, and has the way that is left.
#[test]
fn a_command_that_cannot_be_ended_by_itself_offers_to_stop_the_turn() {
    let mut s = talk("say I test it.\nwait");
    s.until("it works", |s| s.says(".answer").contains("I test it."));
    stays(&mut s, crate::nova::now() - 65_000);
    assert_eq!(s.says(".talk-stays"), "Couldn't stop itStop the agent");
    // That it works keeps its room. With less of it the time goes, then the sentence, and the way out stays.
    for (wide, time, why) in [(1440.0, true, true), (640.0, false, true), (400.0, false, false)] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        let says = s.one(".talk-does .talk-says");
        // Which one it is says its row, in the letters of code (#755, number 182).
        assert_eq!(s.says(".told-now .told-command"), "python3 server.py");
        assert_eq!(
            (s.window.ui.text_content(says).as_str(), s.window.ui.max_scroll(says).x),
            ("Working", 0.0),
            "at {wide}"
        );
        let there = [".talk-since", ".talk-why", ".talk-stays .act"].map(|it| s.rect(s.one(it))[2] > 0.0);
        assert_eq!(there, [time, why, true], "at {wide}");
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    // Nobody knows since when: no time at all.
    stays(&mut s, 0);
    assert_eq!(s.says(".talk-since"), "");
    s.press(".talk-stays .act");
    s.until("all of it", |s| !s.window.nova.desk.paper(thing(s)).works);
}

/// The agent is at this command, and these words wait for its end.
fn waits_for(s: &mut Screen, command: &str, text: &str) {
    let words = Body::Words { text: "I look.".into(), done: true };
    let call = Call { tool: Tool::Run, target: command.into(), ..Call::default() };
    let said = Said {
        by: Who::Me,
        text: text.into(),
        files: vec![],
        pick: None,
        sent: Sent::Waiting,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    };
    let thing = thing(s);
    // What the agent does belongs to its turn. What waits belongs to none yet.
    let run = Some(nova_model::RunId::new());
    let items = [(run, words), (run, Body::Call(call)), (None, Body::Said(said))].into_iter().zip(1..);
    let items = items
        .map(|((run, body), n)| Item { id: ItemId::new(), thing, n, rev: 50, at: n as i64, run, stands: None, body })
        .collect();
    s.window
        .nova
        .act(|d| d.hear(nova_desk::HERE, Down::Items { thing, rev: 50, items, older: Some(false), anew: true }));
    s.run(400.0);
}

#[test]
fn a_message_that_waits_says_for_what_and_offers_two_ways() {
    let mut s = talk("say I test it.\nwait");
    s.until("it works", |s| s.says(".answer").contains("I test it."));
    waits_for(&mut s, "npm test", "And the docs");
    // The reason belongs below the pending words, with the full command in the tip.
    // Its name stands in the tip: it may be as long as a page.
    assert_eq!(waits(&s), ["And the docs / After this step"]);
    let tip = s.window.ui.attr(s.one(".waits-note"), "title").and_then(|it| Some(it.text()?.into_owned()));
    assert_eq!(tip.as_deref(), Some("Waiting for npm test"));
    assert!(!s.all(".waits-now").is_empty());
}

/// A command of three lines took all of it, and one letter of the message was left.
#[test]
fn beside_a_long_command_one_still_reads_what_waits() {
    let command = "python3 make.py && cd \"new\" && node --check shift/shift.js && node --check shift/day.js && grep -n seat shift/*.js && npm test -- --all";
    let mut s = talk("say I look.\nwait");
    s.until("it works", |s| s.says(".answer").contains("I look."));
    waits_for(&mut s, command, "And write down in the docs how one moves a seat from the first shift to the second");
    assert_eq!(s.says(".waits-note"), "After this step");
    for wide in [1440.0, 560.0, 400.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        let [line, says, note] = [".waits-line", ".waits-says", ".waits-note"].map(|it| s.rect(s.one(it)));
        assert!(says[2] >= line[2] * 0.55, "{wide}: the message has {} of {}", says[2], line[2]);
        assert!(note[2] <= line[2] + 0.5, "{wide}: the note takes {} of {}", note[2], line[2]);
        assert!(says[1] + says[3] <= note[1] + 0.5, "{wide}: {says:?} runs into {note:?}");
        assert!(note[0] + note[2] <= line[0] + line[2] + 0.5, "{wide}: {note:?} leaves {line:?}");
    }
    let tip = s.window.ui.attr(s.one(".waits-note"), "title").and_then(|it| Some(it.text()?.into_owned()));
    assert!(tip.as_deref().is_some_and(|it| it.starts_with("Waiting for python3 make.py")), "{tip:?}");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_runs_and_what_waits() {
    for wide in [1440.0, 640.0] {
        let mut s = talk("say I look at the tests first, then I change how an order is sent.\nwait");
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.until("it works", |s| s.says(".answer").contains("I look at the tests"));
        // The pretended agent takes what one sends into its turn, so only what the engine says can wait.
        s.live(500.0, |_, _| ());
        waits_for(&mut s, "npm test", "And write it down in the docs");
        assert_eq!(s.says(".waits-note"), "After this step");
        s.run(600.0);
        s.still(&format!("waits-{wide}"));
        let mut s = talk("say I start the server and try it.\nwait");
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.until("it works", |s| s.says(".answer").contains("I start the server"));
        stays(&mut s, crate::nova::now() - 65_000);
        s.run(600.0);
        s.still(&format!("stays-{wide}"));
    }
}

/// The whole list comes out of the box over its line, with its parts by name and how much of each is done.
#[test]
fn the_list_opens_over_its_line_and_names_its_parts() {
    let mut s = talk("plan Look: Read it, Find the cause / Mend: Give it an id\nrun npm test\nhold");
    s.until("the step", |s| !s.all(".step-now").is_empty());
    s.no_side();
    s.press(".step-now");
    s.until("the list", |s| !s.all(".plan-glass").is_empty());
    s.run(300.0);
    assert_eq!(
        s.all(".plan-part").into_iter().map(|it| s.window.ui.text_content(it)).collect::<Vec<_>>(),
        ["Look1/2", "Mend0/1"]
    );
    let [list, line, paper] = [".sheet", ".talk-now", ".box"].map(|it| s.rect(s.one(it)));
    assert!(list[0] == paper[0] && list[2] == paper[2] && list[1] + list[3] == line[1], "{list:?} over {line:?}");
}

#[test]
fn a_job_with_more_files_is_one_quiet_line_with_their_names() {
    let mut s = talk("edit b.md one\nedit a.md one\\ntwo\nsay Done.");
    s.until("its line", |s| !s.all(".changed").is_empty());
    assert_eq!(s.says(".changed"), "a.md+2b.md+1");
    // More than fit are counted, and one is there however long its name is.
    let long = "a_name_that_goes_on_and_on_for_longer_than_one_line_has_room_for.md";
    let mut s = talk(&format!("edit {long} one\\ntwo\nedit b.md one\nedit c.md one\nsay Done."));
    s.until("its line", |s| !s.all(".changed").is_empty());
    // What one sees, wide and narrow: every file is a name or counted, none twice, in one line of which nothing hangs out.
    for (wide, sees) in [(1440.0, format!("{long}+2 b.md+1 c.md+1")), (640.0, format!("{long}+2 and 2 more"))] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        assert_eq!(s.sees(".changed > *").join(" "), sees, "at {wide}");
        let (line, talk) = (s.one(".changed"), s.one(".row-files"));
        assert!(s.rect(line)[2] <= s.rect(talk)[2] && s.rect(line)[3] == 28.0);
        let cut = s.all(".changed .fades").into_iter().any(|it| s.window.ui.max_scroll(it).x >= 1.0);
        assert_eq!(cut, wide < 1000.0, "only where there is no room for it a name gives way");
    }
    let heard = s.window.ui.attr(s.one(".changed"), "aria-label").and_then(|it| it.text().map(|it| it.into_owned()));
    assert_eq!(heard, Some(format!("3 files changed: {long}, b.md, c.md")));
}

/// The words of the talk and those in the box stand on the same two edges, however wide the window is. Between the box and the
/// end stands where the session is. In a wide room it was 116 high until 26 December: a touch too much of a whole screen.
#[test]
fn the_box_goes_with_the_words_which_grow_in_a_wide_room_and_has_a_line_under_it() {
    let mut s = talk(
        "say Some words that go on for much longer than any line of six hundred and eighty points can ever be, so that they break and fill it to its very end.",
    );
    s.until("an answer", |s| s.says(".answer").contains("very end") && s.all(".talk-now").is_empty());
    for (window, wide, high) in [(1280.0, 704.0, 88.0), (1512.0, 800.0, 106.0), (1920.0, 800.0, 106.0)] {
        s.window.ui.set_viewport(window, 800.0, 1.0);
        s.run(100.0);
        let mut at = |what: &str| s.window.ui.rect(s.one(what)).raw();
        let (pane, paper, answer) = (at(".talk"), at(".box"), at(".answer"));
        assert_eq!((paper.w, paper.h, answer.w), (wide, high, wide - 24.0));
        assert_eq!(answer.x, paper.x + 12.0);
        assert_eq!(pane.y + pane.h - paper.y - paper.h, 36.0);
    }
}

/// Also in a pane that is narrower than both, and where everything is drawn larger. What the person says ends before the
/// buttons that lie over the corner of a talk without a head, where the column reaches there.
#[test]
fn the_words_of_the_talk_and_of_the_box_stand_on_one_edge_at_every_width() {
    let mut s = talk(
        "ran cargo test => 12 passed\nsay Some words that go on for much longer than any line of six hundred and eighty points can ever be, so that they break and fill it to its very end.",
    );
    s.until("an answer", |s| s.says(".answer").contains("very end") && !s.window.nova.desk.paper(thing(s)).works);
    comes_back(&mut s);
    opens_work(&mut s);
    for (size, wide) in [(1.0, 420.0), (1.0, 600.0), (1.0, 704.0), (1.0, 740.0), (1.0, 1100.0), (1.5, 900.0)] {
        if size > 1.0 {
            s.window.nova.act(|d| (0..3).for_each(|_| d.resize(1)));
        }
        // The pane is as wide as the window leaves it.
        let mut window = wide + 300.0;
        for _ in 0..3 {
            s.window.ui.set_viewport(window, 800.0, 1.0);
            s.run(100.0);
            window += wide - s.window.ui.rect(s.one(".talk")).raw().w;
        }
        let mut at = |what: &str| s.window.ui.rect(s.one(what)).raw();
        assert!((at(".talk").w - wide).abs() < 1.0, "{} for {wide}", at(".talk").w);
        let field = at(".field");
        let (from, to) = (field.x + 12.0 * size, field.x + field.w - 12.0 * size);
        for what in [".answer", ".took", ".told-does"] {
            assert!((at(what).x - from).abs() < 0.6, "{what} at {} and the box at {from}, {wide} wide", at(what).x);
        }
        for what in [".answer", ".row-mine .bubble"] {
            let it = at(what);
            let buttons = at(".talk").x + at(".talk").w - 96.0 * size;
            let to = if what == ".answer" { to } else { to.min(buttons) };
            assert!((it.x + it.w - to).abs() < 0.6, "{what} to {} and the box to {to}, {wide} wide", it.x + it.w);
        }
    }
}

/// What an agent does with a page has the picture of a page. What failed has the cross of every step that failed in its place (#755,
/// number 182).
#[test]
fn a_step_on_a_page_has_the_picture_of_a_page() {
    let mut s = talk(
        "tool open {\"what\": \"http://127.0.0.1:9/shop\"}\ntool run {\"page\": \"no such page\", \"program\": \"return 1\"}\nsay Done",
    );
    s.until("it rests", |s| s.says(".answer").contains("Done") && !s.window.nova.desk.paper(thing(s)).works);
    later(&mut s);
    opens_work(&mut s);
    s.until("both steps", |s| s.all(".told-does").len() == 2);
    let steps = s.says(".told-does");
    assert!(steps.contains("Open 1") && steps.contains("Work on"), "{steps}");
    let shows = |root| stencil_icons::IconHandle { root }.current(&s.window.ui);
    let signs = s.all(".told-does svg").into_iter().filter(|it| s.window.ui.closest(*it, ".arrow").is_none());
    assert_eq!(signs.map(shows).collect::<Vec<_>>(), [Some(Icon::Globe.any()), Some(Icon::Wrong.any())]);
}

/// In a narrow window the buttons of a talk without a head lie over its upper corner, and the words of a line are read as they go by
/// there.
#[test]
fn the_line_of_all_work_ends_before_the_buttons_in_the_corner() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    // What it names in its line can be long.
    let tools = [Tool::Write, Tool::Search, Tool::Read, Tool::Run, Tool::Web];
    let did = tools.map(|tool| {
        Body::Call(Call {
            tool,
            target: "a-file-with-a-very-long-name-that-nobody-reads.ts".into(),
            state: nova_model::CallState::Done,
            ..Call::default()
        })
    });
    hears(&mut s, did.into_iter().chain([Body::Words { text: "Done".into(), done: true }]));
    for (wide, cut) in [(480.0, true), (1440.0, false)] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(400.0);
        let (line, says) = (s.all(".told-does")[0], s.all(".told-does .fades")[0]);
        assert_eq!(
            s.window.ui.max_scroll(says).x > 1.0,
            cut,
            "{wide}: long enough to reach there: {}",
            s.says(".told-does")
        );
        if cut {
            let ([x, _, w, _], [buttons, ..]) = (s.rect(says), s.rect(s.one(".pane.on .head-floats > .pane-head")));
            // The last 14 of it are where the words go out.
            assert!(x + w - 14.0 <= buttons, "{wide}: it ends at {} and the buttons begin at {buttons}", x + w - 14.0);
            // What a step says at its end stands at one edge with that of all others (decided 64).
            let [line, answer] = [line, s.one(".row-answer .answer")].map(|it| s.rect(it));
            assert!((line[0] + line[2] - answer[0] - answer[2]).abs() < 1.0, "{line:?} {answer:?}");
        }
    }
}

/// What runs beside it has its number in the button, and rooms and names bring others: they are wider in one pane than in the
/// next. The room that is kept free is as wide as they are there, and no wider.
#[test]
fn a_talk_leaves_the_buttons_as_much_room_as_they_have() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    s.window.ui.set_viewport(480.0, 900.0, 1.0);
    let button = s.all(".pane.on .head-floats button")[0];
    for wide in ["", "width: 90px", "width: 140px", ""] {
        s.window.ui.set_style(button, wide);
        s.run(600.0);
        let left = s.rect(s.one(".pane.on .head-floats > .pane-head"))[0];
        // What the person says stands at the right, up to that room.
        let [x, _, w, _] = s.rect(s.all(".row-mine .said")[0]);
        assert!((left - x - w - 24.0).abs() < 1.0, "{wide}: it ends at {} and the buttons begin at {left}", x + w);
    }
}

/// All words in here, with where each line of them ends.
fn lines_in(doc: &stencil_ui::Document, at: NodeId) -> Vec<[f32; 2]> {
    let children = doc.children(at);
    if children.is_empty() {
        let end = doc.text_content(at).len();
        let rects = doc.text_rects(stencil_ui::TextPos::new(doc, at, 0), stencil_ui::TextPos::new(doc, at, end));
        return rects.into_iter().map(|it| [it.y, it.x + it.w]).collect();
    }
    children.iter().flat_map(|it| lines_in(doc, *it)).collect()
}

/// The buttons of a talk without a head lie over its upper corner. Whatever stands first in it leaves them their room, what is
/// under them has all of its own, and it is as high after one was somewhere else.
#[test]
fn what_stands_first_in_a_talk_leaves_the_buttons_their_room() {
    const LONG: &str = "The receipt rounds each line by itself and the till rounds only once at the end, so the two of them \
        differ by a cent whenever three lines end in a half, and that is what the person who answered it saw on that day.";
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let words = |text: String| Body::Words { text, done: true };
    let long = LONG.replace(' ', "_");
    let from = Body::Said(Said {
        by: Who::Agent(nova_model::ThingId::new()),
        text: LONG.into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    });
    for (what, first) in [
        ("words", words(format!("{LONG}\n\n{LONG}"))),
        ("a heading", words(format!("## {LONG}\n\n{LONG}"))),
        ("a list", words(format!("- {LONG}\n- {LONG}"))),
        ("code", words(format!("```\n{long}\n```\n\n{LONG}"))),
        ("a table", words(format!("| One | Two |\n|---|---|\n| {LONG} | {LONG} |\n\n{LONG}"))),
        ("what another one asks", from),
    ] {
        let more = (0..30).flat_map(|_| [words(LONG.into()), Body::Note("A note".into())]);
        hears(&mut s, [first].into_iter().chain(more));
        for wide in [480.0, 900.0, 1440.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(400.0);
            s.wheel(".talk-scroll", -100_000.0);
            s.run(400.0);
            let row = s.all(".talk-row")[0];
            let [left, top, _, high] = s.rect(s.one(".pane.on .head-floats > .pane-head"));
            let (row_at, all) = (s.rect(row), lines_in(&s.window.ui, row));
            assert!(!all.is_empty() && row_at[1] < top + high, "{what} at {wide}: {row_at:?}");
            // A long line of code goes on under the edge of its block.
            let blocks = s.window.ui.query_all_in(row, ".code, .tbl, .bubble").unwrap();
            let ends: Vec<[f32; 2]> = if blocks.is_empty() {
                all.iter().copied().filter(|it| it[0] < top + high).collect()
            } else {
                let rects = blocks.into_iter().map(|it| s.rect(it));
                rects.filter(|it| it[1] < top + high).map(|it| [it[1], it[0] + it[2]]).collect()
            };
            assert!(ends.iter().all(|it| it[1] <= left + 0.6), "{what} at {wide}: {ends:?} and the buttons at {left}");
            if what == "words" {
                let under = all.iter().filter(|it| it[0] >= top + high).map(|it| it[1]).fold(0.0, f32::max);
                let column = s.rect(s.all(".talk-row .answer")[1]);
                assert!(under > column[0] + column[2] - 90.0, "{wide}: under them it ends at {under} in {column:?}");
            }
            let stand = |s: &mut Screen| {
                let rows = s.all(".talk-row");
                rows.into_iter().take(3).map(|it| s.rect(it)).collect::<Vec<_>>()
            };
            let was = stand(&mut s);
            for by in [600.0, 100_000.0, -100_000.0] {
                s.wheel(".talk-scroll", by);
                s.run(400.0);
            }
            assert_eq!(stand(&mut s), was, "{what} at {wide}: it and those under it stand where they stood");
        }
    }
}

/// Six pages, a file, a command and two that did not open, as an agent leaves them.
fn opened() -> Screen {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let did = |name: &str, no: Option<&str>| {
        Body::Did(Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: What::Opened,
            thing: None,
            name: name.into(),
            no: no.map(Into::into),
            picture: None,
            set: None,
            said: None,
        })
    };
    let ran = |target: &str| {
        Body::Call(Call {
            tool: Tool::Run,
            target: target.into(),
            state: nova_model::CallState::Done,
            ..Call::default()
        })
    };
    const FULL: &str = "12 pages and terminals that you opened are still open. Use one of them.";
    let mut all = vec![ran("npm test"), ran("npm run build")];
    all.extend(["shop.example/prices", "shop.example/docs", "shop.example/terms"].map(|it| did(it, None)));
    all.push(did("https://realtimeagents.org/skydive-index/", Some(FULL)));
    all.push(did("https://realtimeagents.org/blog/introducing-realtime-bench-1-5/", Some(FULL)));
    all.push(Body::Words { text: "Three of them are open.".into(), done: true });
    hears_over(&mut s, all);
    s
}

/// The sign of "Opened" was a speech bubble, twice in one head, and its tip said the line again.
#[test]
fn what_was_opened_has_the_sign_of_what_it_is_and_no_tip_that_says_it_again() {
    let mut s = opened();
    let shows = |s: &Screen, what: &str| {
        let is = |root| stencil_icons::IconHandle { root }.current(&s.window.ui);
        s.all(what).into_iter().map(is).collect::<Vec<_>>()
    };
    let bubble = Some(Icon::MessageSquare.any());
    opens_work(&mut s);
    s.run(400.0);
    let signs = shows(&s, ".told-does svg");
    assert!(signs.contains(&Some(Icon::Globe.any())) && !signs.contains(&bubble));
    let title = |s: &mut Screen, it| {
        s.over(it);
        s.window.ui.attr(it, "title").and_then(|it| Some(it.text()?.into_owned()))
    };
    let said = s.all(".told-does")[0];
    assert_eq!(title(&mut s, said), None, "it says again what stands there");
    let find = |s: &Screen, says: &str| {
        s.all(".told-does").into_iter().find(|it| s.window.ui.text_content(*it).contains(says)).unwrap()
    };
    let shut = find(&s, "skydive");
    assert!(s.window.ui.text_content(shut).starts_with("Open realtimeagents.org/skydive-index"), "{}", s.text());
    assert_eq!(title(&mut s, shut).as_deref(), Some("https://realtimeagents.org/skydive-index/"), "the whole address");
    s.press_with(shut, PointerButton::Primary);
    s.run(300.0);
    assert!(s.says(".told-came").contains("are still open"), "{}", s.text());
    // Cut off, it says all of it.
    s.window.ui.set_viewport(420.0, 700.0, 1.0);
    s.run(400.0);
    let long = find(&s, "introducing");
    s.over_nothing();
    let says = title(&mut s, long);
    assert!(says.as_ref().is_some_and(|it| it.contains("realtimeagents.org/blog/introducing")), "{says:?}");
}

/// An agent puts away what it is done with. Who presses on it wants to see it.
#[test]
fn a_press_on_a_page_that_was_put_away_brings_it_back() {
    let mut s = talk("tool open {\"what\": \"http://127.0.0.1:9/shop\"}\nsay Done");
    s.until("it rests", |s| s.says(".answer").contains("Done") && !s.window.nova.desk.paper(thing(s)).works);
    let page = s.window.nova.desk.things().find(|it| matches!(it.kind, nova_model::Kind::Page { .. })).unwrap().id;
    s.window.nova.act(|d| d.settle(page, true));
    s.until("it is away", |s| s.window.nova.desk.thing(page).is_some_and(|it| it.settled));
    later(&mut s);
    opens_work(&mut s);
    s.press(".row-live .told-does");
    s.until("it is back", |s| s.window.nova.desk.thing(page).is_some_and(|it| !it.settled));
    s.until("and in sight", |s| {
        s.window.nova.desk.tab().is_some_and(|t| t.pane_of(nova_desk::View::Thing(page)).is_some())
    });
}

/// `NOVA_PICTURES=<folder>`: what was opened, closed and open, in both dark frames.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_was_opened() {
    let mut s = opened();
    for frame in ["night", "ultra"] {
        if frame == "ultra" {
            assert!(s.window.nova.act(|d| d.set("frame", "ultra")));
        }
        s.shots(&format!("opened-{frame}"), &[(860.0, 600.0), (1440.0, 600.0)], 500.0);
        if frame == "night" {
            s.press(".told-quiet");
            s.run(400.0);
            let shut =
                s.all(".row-work .work-line").into_iter().find(|it| s.window.ui.text_content(*it).contains("skydive"));
            s.press_with(shut.unwrap(), PointerButton::Primary);
            s.over_nothing();
            s.shots("opened-all-night", &[(860.0, 700.0), (1440.0, 700.0)], 500.0);
        }
    }
}

/// Presses the head that is there, at its left where only words stand, and in its middle.
fn folds_at_its_head(s: &mut Screen, open: &str) {
    s.run(400.0);
    let head = s.one(".over-view.open .over-fold");
    let [left, top, wide, high] = s.rect(head);
    assert!(high >= 24.0 && wide > 300.0, "{open}: {wide} by {high}");
    for part in [0.1, 0.5] {
        let under = s.window.ui.hit_test(left + wide * part, top + high / 2.0);
        assert_eq!(under, Some(head), "{open}: something lies over its head");
    }
    s.press_with(head, PointerButton::Primary);
    s.over_nothing();
    s.until("it folds", |s| s.all(".over-view.open").is_empty());
}

/// "Should be able to just click at the top of it as well, just minimize, instead of finding the bottom button again."
#[test]
fn whatever_opens_over_the_box_folds_at_its_head() {
    // Who helps.
    let mut s = talk(&format!("{}run npm test\nwait", many(3).1));
    s.until("all who help", |s| s.all(".crew-switch .who").len() == 3);
    s.press(".crew-switch");
    s.until("the glass", |s| !s.all(".crew-glass").is_empty());
    folds_at_its_head(&mut s, "who helps");
    // What a command says, and a button in that head still does its own.
    let mut s = talk("run npm test => line 1\\nline 2\nhold");
    s.until("it runs", |s| !s.all(".talk-runs:not([disabled])").is_empty());
    s.press(".talk-runs");
    s.until("what it says", |s| !s.all(".prints").is_empty());
    s.press(".prints-head .line-stop");
    s.run(400.0);
    assert!(!s.all(".prints").is_empty(), "a button in the head folded it");
    folds_at_its_head(&mut s, "a command");
    // What it thinks.
    let mut s = talk("think The tests call it again.\nhold");
    s.until("what it thinks now", |s| s.says(".talk-now").contains("Thinking"));
    s.press(".talk-runs");
    s.until("its thought", |s| !s.all(".prints-out").is_empty());
    folds_at_its_head(&mut s, "a thought");
    // Commands that run on, and pages stand in the same list.
    let mut s = talk("behind npm run dev => Ready on port 3000\nbehind npm run types => No errors\nsay The shop runs.");
    s.until("what runs on", |s| !s.all(".over-kinds .over-sign").is_empty());
    s.press(".over-kinds .over-sign");
    s.until("the list of them", |s| !s.all(".going").is_empty());
    folds_at_its_head(&mut s, "what runs on");
    // The agent's own list.
    let mut s = talk("plan Look at the till, Check the prices, Run it\nrun npm test\nhold");
    s.until("its list", |s| !s.all(".step-now").is_empty());
    s.no_side();
    s.press(".step-now");
    s.until("all of the list", |s| !s.all(".plan-list-all .plan-items").is_empty());
    folds_at_its_head(&mut s, "a list");
}

/// One thing gets the room of the line over the box, and that is what runs now (#747). What does not fit beside it whole goes in
/// one order: the words of the plan, then the keys beside who waits. The strokes that say how far the plan is stay.
#[test]
fn what_runs_now_has_the_room_of_the_line_over_the_box() {
    let mut s = talk("choose Red, Blue");
    s.until("it asks", |s| !s.window.nova.desk.questions(thing(s)).is_empty());
    s.press("#new-tab");
    s.run(300.0);
    let plan = "Read the photos, Mend the form, Run the tests";
    s.say(&format!("plan {plan}\nsay I look at how the photos load.\nrun npm run measure\nhold"));
    s.until("it measures", |s| s.says(".told-now").contains("measure") && !s.all(".key-leads").is_empty());
    let mut all = vec![];
    for wide in [1440.0, 1100.0, 1000.0, 900.0, 800.0, 700.0, 640.0, 560.0] {
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.run(400.0);
        let sees = |s: &mut Screen, what: &str| s.all(what).iter().any(|it| s.rect(*it)[2] > 0.0);
        let (step, keys) = (sees(&mut s, ".step-now .fades"), sees(&mut s, ".key-leads .tab-key"));
        let says = s.one(".talk-now .talk-says");
        let cut = s.window.ui.scroll_size(says).w - s.rect(says)[2] > 0.5;
        assert!(sees(&mut s, ".step-now .plan-strokes"), "at {wide} nobody sees how far the plan is");
        assert!(!cut || !step && !keys, "at {wide} the words of what runs are cut beside others: {step} {keys}");
        assert!(keys || !step, "at {wide} the keys went before the words of the plan");
        all.push((s.rect(s.one(".talk-now"))[2], usize::from(!step) + usize::from(!keys)));
    }
    // The list at the left goes in a small window, and the line gets longer again.
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    assert!(all.is_sorted_by_key(|it| it.1), "with less room more stands there: {all:?}");
    assert!(all.iter().any(|it| it.1 == 0) && all.iter().any(|it| it.1 > 0), "it says nothing: {all:?}");
}

/// The words of the plan stand there whole or not at all: "Mend the photo" stood beside "1 waits for you" (#747).
#[test]
fn the_words_of_the_plan_are_whole_or_not_there() {
    let mut s = talk("choose Red, Blue");
    s.until("it asks", |s| !s.window.nova.desk.questions(thing(s)).is_empty());
    s.press("#new-tab");
    s.run(300.0);
    s.say("plan Mend the photos of the whole catalogue, Mend the form\nrun npm test ## Run it\nhold");
    s.until("it runs", |s| s.says(".told-now").contains("Run") && !s.all(".key-leads").is_empty());
    let (mut whole, mut gone) = (0, 0);
    for wide in (540..1440).step_by(60) {
        s.window.ui.set_viewport(wide as f32, 800.0, 1.0);
        s.run(400.0);
        let step = s.one(".step-now .fades");
        let has = s.rect(step)[2];
        assert!(has < 0.5 || s.window.ui.scroll_size(step).w - has < 0.5, "at {wide} they are cut: {has}");
        if has < 0.5 { gone += 1 } else { whole += 1 }
    }
    assert!(whole > 0 && gone > 0, "it says nothing: {whole} {gone}");
}

/// While its turn goes on the line over the box has its list. With a question that line goes, and the list came into the talk
/// over all that one read there and pushed it down, for as long as the question stood (#747).
#[test]
fn a_question_brings_no_list_into_the_talk() {
    let mut s = talk(
        "plan Measure it, Mend it, Run the tests\nsay I look at it.\nrun npm run measure\nhold\nchoose Red, Blue\nhold last\nsay Good.",
    );
    s.until("it measures", |s| s.says(".told-now").contains("measure"));
    s.run(400.0);
    // It is there all the time, and has no room while the line says it.
    let list = |s: &mut Screen| {
        let mut all = s.all(".talk .card-name");
        all.retain(|it| s.rect(*it)[3] > 0.0);
        all.into_iter().map(|it| s.window.ui.text_content(it)).collect::<String>()
    };
    assert_eq!(list(&mut s), "");
    let was = s.rect(s.one(".talk-rows .bubble"))[1];
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it asks", |s| !s.window.nova.desk.questions(thing(s)).is_empty());
    s.run(600.0);
    let is = s.rect(s.one(".talk-rows .bubble"))[1];
    assert_eq!((list(&mut s).as_str(), is), ("", was), "what stood there is pushed down");
    s.types("1");
    s.key(Key::Enter, Modifiers::default());
    s.until("it goes on", |s| s.window.nova.desk.questions(thing(s)).is_empty());
    s.run(600.0);
    assert_eq!(list(&mut s), "");
    std::fs::write(s.folder().join("last"), "").unwrap();
    s.until("it is over", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.run(900.0);
    assert!(list(&mut s).starts_with("The agent's list"), "what it did not do stays to be seen: {}", s.text());
}

/// In a small window the page of a helper covers its session. When that asks something one reads it there, and one press goes to
/// the question (#747).
#[test]
fn a_question_behind_the_page_of_a_helper_is_said_on_that_page() {
    let mut s = talk(&format!("{}help h0 behind\nhold\nchoose Red, Blue", many(1).1));
    s.window.ui.set_viewport(860.0, 700.0, 1.0);
    let id = thing(&s);
    s.until("it helps", |s| s.window.nova.desk.helping(id).iter().any(|it| it.thing.is_some()));
    s.run(300.0);
    let helper = s.window.nova.desk.helping(id)[0].thing.unwrap();
    crate::helpers::goes(&mut s.window.nova, id, helper);
    s.until("its page", |s| !s.all(".looks-on .field").is_empty());
    s.run(400.0);
    assert!(s.all(".looks-now .key-leads").is_empty(), "nothing waits yet");
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it asks", |s| !s.window.nova.desk.questions(id).is_empty());
    s.run(400.0);
    assert_eq!(s.each(".looks-now .key-leads"), ["1 waiting for you"]);
    s.shot("behind-a-helper");
    s.press(".looks-now .key-leads");
    s.run(500.0);
    assert!(s.each(".question").concat().contains("Blue"), "{}", s.text());
    assert!(s.all(".looks-on").is_empty(), "the page is over the question still");
}

/// "2 helpers are still running" (#747): one stopped the session, and those it had asked work on for nobody. That is no waiting, and one press
/// ends them.
#[test]
fn who_goes_on_after_a_stop_is_said_and_one_press_ends_them() {
    let mut s = talk(&format!("{}help h0 behind\nhelp h1 behind\nhold", many(2).1));
    s.until("both help", |s| s.window.nova.desk.helping(thing(s)).iter().filter(|it| it.took.is_none()).count() == 2);
    let id = thing(&s);
    s.window.nova.act(|d| d.stop(id));
    s.until("its own turn is over", |s| s.says(".told-end").starts_with("Stopped"));
    s.run(400.0);
    assert_eq!(
        (s.says(".talk-says").as_str(), s.each(".talk-now .stops-them")),
        ("2 helpers are still running", vec!["Stop them".into()])
    );
    s.shot("helpers-go-on");
    s.press(".talk-now .stops-them");
    s.until("nobody works any more", |s| s.window.nova.desk.waits_for_help(id).is_empty());
    s.run(400.0);
    assert!(s.all(".talk-now .stops-them").is_empty(), "{}", s.says(".talk-now"));
}

/// "See all" opens the page with all of them beside the talk. The card that has the same ones over the box goes (#747).
#[test]
fn to_see_all_who_help_takes_their_card_along() {
    let mut s = talk(&format!("{}run npm test\nwait", many(3).1));
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.until("all who help", |s| s.all(".crew-switch .who").len() == 3);
    s.press(".crew-switch");
    s.until("the glass", |s| !s.all(".crew-glass").is_empty());
    s.run(400.0);
    s.press("#crew-see");
    s.over_nothing();
    s.until("all of them beside the talk", |s| s.all(".helpers-line").len() == 3);
    s.run(400.0);
    assert!(s.all(".crew-glass").is_empty(), "the same three stand there twice");
}

/// Who opens one of them with the mouse has the keyboard in the box still. The next Escape closes what they opened, and a second
/// one by habit asks before it stops anything (#747).
#[test]
fn escape_in_the_box_closes_what_is_open_over_it_and_stops_nothing() {
    for (name, says, press) in [
        ("who helps", format!("{}run npm test\nwait", many(3).1), ".crew-switch"),
        ("a command", "run npm test => line 1\\nline 2\nhold".to_owned(), ".talk-runs:not([disabled])"),
        ("a list", "plan Look at the till, Check the prices, Run it\nrun npm test\nhold".to_owned(), ".step-now"),
        (
            "what runs on",
            "behind npm run dev => Ready on port 3000\nbehind npm run types => No errors\nrun npm test\nhold"
                .to_owned(),
            ".over-kinds .over-sign",
        ),
    ] {
        let mut s = talk(&says);
        // With more room the list goes to the side of the talk.
        s.window.ui.set_viewport(860.0, 700.0, 1.0);
        s.until("its switch", |s| !s.all(press).is_empty());
        s.run(400.0);
        s.press(press);
        s.over_nothing();
        s.until("it is open", |s| !s.all(".over-view.open .over-fold").is_empty());
        s.run(400.0);
        let asks = |s: &Screen| s.window.nova.desk.asks_stop(thing(s));
        s.key(Key::Escape, Modifiers::default());
        s.run(400.0);
        assert!(s.all(".over-view.open").is_empty() && !asks(&s), "{name}: {}", s.says(".talk-now"));
        s.key(Key::Escape, Modifiers::default());
        s.run(100.0);
        assert!(asks(&s) && s.window.nova.desk.paper(thing(&s)).works, "{name}: now it is for the agent");
    }
}

/// What a session watches is not in sight while it asks something, or once nobody helps any more. Then no Escape is lost to it.
#[test]
fn escape_is_for_the_agent_when_nothing_is_open_in_sight() {
    let mut s = talk(
        "help a asks Explore | Check the prices | Read them.\nhelp a behind\nhold\nhelp a done 4\nrun npm test\nwait",
    );
    s.until("a helper", |s| !s.all(".crew-switch").is_empty());
    s.watch();
    s.over_nothing();
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("nobody helps any more", |s| s.all(".crew-glass").is_empty() && s.all(".crew-switch").is_empty());
    s.run(400.0);
    s.window.nova.focus_box();
    s.run(50.0);
    s.key(Key::Escape, Modifiers::default());
    s.run(100.0);
    assert!(s.window.nova.desk.asks_stop(thing(&s)), "{}", s.says(".talk-now"));
}

/// `NOVA_PICTURES=<folder>`: the heads, with the pointer on them.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_heads_that_fold() {
    for (name, says, press) in [
        ("helpers", format!("{}run npm test\nwait", many(3).1), ".crew-switch"),
        ("command", "run npm test => line 1\\nline 2\nhold".to_owned(), ".talk-runs:not([disabled])"),
        ("list", "plan Look at the till, Check the prices, Run it\nrun npm test\nhold".to_owned(), ".step-now"),
        (
            "runs-on",
            "behind npm run dev => Ready on port 3000\nbehind npm run types => No errors\nsay The shop runs."
                .to_owned(),
            ".over-kinds .over-sign",
        ),
    ] {
        let mut s = talk(&says);
        s.until("its switch", |s| !s.all(press).is_empty());
        if press == ".step-now" {
            s.no_side();
        }
        s.press(press);
        s.until("it is open", |s| !s.all(".over-view.open .over-fold").is_empty());
        for frame in ["night", "ultra"] {
            if frame == "ultra" {
                assert!(s.window.nova.act(|d| d.set("frame", "ultra")));
            }
            s.window.ui.set_viewport(860.0, 600.0, 2.0);
            s.run(500.0);
            let head = s.one(".over-view.open .over-fold");
            s.over(head);
            s.run(300.0);
            s.shot(&format!("folds-{name}-{frame}"));
        }
    }
}

/// Nobody pulls at the box: it grows with its words up to its limit, and then they scroll in it.
#[test]
fn the_box_grows_with_its_words_and_nothing_at_it_is_dragged() {
    let mut s = talk("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello") && !s.window.nova.desk.paper(thing(s)).works);
    assert!(s.all(".box [role=separator]").is_empty());
    let rest = high(&mut s);
    let at = s.window.ui.rect(s.one(".box")).raw();
    drags(&mut s, (at.x + 40.0, at.y), 1, (at.x + 40.0, at.y - 200.0), false);
    s.run(50.0);
    assert_eq!(high(&mut s), rest);
    let mut all = vec![];
    for _ in 0..14 {
        s.types("a line of it");
        s.does(stencil_ui::InputEvent::Command(stencil_ui::EditCommand::InsertNewline));
        s.run(50.0);
        all.push(high(&mut s));
    }
    assert!(all[3] > rest && all[13] == all[12], "{rest} then {all:?}");
    let field = s.one(".field");
    assert!(s.window.ui.max_scroll(field).y > 20.0, "the rest scrolls");
}

/// What Nova has in hand stands over its box, also while Nova itself rests, and a press leads there. What comes of it stands
/// under the wish it answers.
#[test]
fn what_nova_has_in_hand_stands_over_its_box_and_each_result_under_its_wish() {
    let mut s = messenger();
    for (name, does) in
        [("Hotel in Oslo", "wait"), ("Piano", "wait"), ("Taxes", "sleep 5000\\nsay They are due in April")]
    {
        s.say(&format!(
            "> Look after this: {name}\ntool start {{\"words\": \"{does}\", \"name\": \"{name}\"}}\nsay {name}, on it"
        ));
        s.until("it is on its list, and Nova rests", |s| {
            s.window.nova.desk.errands().iter().any(|it| it.what == name) && !s.window.nova.desk.paper(thing(s)).works
        });
    }
    s.watch();
    s.until("Nova rests, and three go on", |s| {
        s.all(".crew-glass .helps").len() == 3 && !s.window.nova.desk.paper(thing(s)).works
    });
    let says = s.says(".crew-glass");
    assert!(says.contains("Hotel in Oslo") && says.contains("Taxes") && says.contains("Piano"), "{says}");
    s.until("one is done", |s| {
        s.all(".crew-glass .helps").len() == 2 && s.says(".messenger").contains("They are due in April")
    });
    assert!(!s.says(".crew-glass").contains("Taxes"));
    let quote = s.one(".answers-to");
    assert!(s.window.ui.text_content(quote).contains("Look after this: Taxes"));
    s.run(400.0);
    let answer = s.all(".bubbles").into_iter().last().unwrap();
    assert!(s.rect(quote)[1] < s.rect(answer)[1], "the wish stands over the answer");
    let nova = thing(&s);
    s.goes_to(s.all(".crew-glass .helper")[0]);
    s.until("its session", |s| {
        s.window
            .nova
            .here()
            .is_some_and(|it| it != nova && s.window.nova.desk.thing(it).unwrap().name == "Hotel in Oslo")
    });
}

/// Nova sees to its own memory. In its talk nothing says how full that is, and nothing asks for a press.
#[test]
fn novas_own_talk_says_nothing_of_its_memory() {
    let mut s = messenger();
    s.say("full 90\nsay More");
    s.until("it rests", |s| s.all(".messenger .answer").len() > 1 && !s.window.nova.desk.paper(thing(s)).works);
    s.run(300.0);
    let says = s.says(".talk");
    assert!(s.all(".edge").is_empty() && !says.contains("Context") && !says.contains('%'), "{says}");
    assert_eq!(s.window.nova.desk.act_of(thing(&s), "/compact"), None);
}

#[test]
#[ignore = "needs a graphics card, and somebody who looks"]
fn pictures() {
    let long = "say The middle of the talk has words that are long enough to break into a second line at every width, and a [link](/tmp/notes.md).\\n\\n- one\\n- two\\n\\n`code` and more.";
    let many = format!(
        "say {}",
        (1..60)
            .map(|n| format!("- Line {n} of a long answer, which runs on under the box"))
            .collect::<Vec<_>>()
            .join("\\n")
    );
    let states: [(&str, &str, &str); 8] = [
        ("under", &many, ".answer li"),
        ("empty", "", ".field"),
        (
            "answered",
            "ran cargo test => 12 passed\nread src/main.rs\nedit src/lib.rs pub fn pay() {\\n    charge(1);\\n}\nfull 40\nsay All of it is **done** in `src/lib.rs`.",
            ".row-files, .answer",
        ),
        (
            "works",
            "full 62\nplan Read the code, Mend the payment, Run the checks\nran cargo test => 12 passed\nrun cargo build --release\nhold",
            ".step-now",
        ),
        ("asks", "say Before it\nask rm -r old", ".question"),
        (
            "choose",
            "say Before it\nfree The left one: as it was before, The right one: new and wider, Neither of them",
            ".question",
        ),
        ("words", long, ".answer li"),
        (
            "opened",
            "ran cargo test => 12 passed\nedit src/lib.rs pub fn pay() {\\n    charge(1);\\n}\nsay Done.",
            ".work-line",
        ),
    ];
    for (name, says, until) in states {
        let mut s = Screen::new();
        s.asks_first();
        if !says.is_empty() {
            s.say(says);
        }
        s.until(name, |s| !s.all(until).is_empty());
        s.run(1500.0);
        if name == "opened" {
            s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works);
            for line in s.all(".work-line") {
                s.press_with(line, PointerButton::Primary);
            }
            s.run(300.0);
        }
        s.shots(name, &[(420.0, 800.0), (1000.0, 800.0), (1440.0, 800.0)], 120.0);
    }
    let mut s = messenger();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(400.0);
    s.shot("messenger");
    let mut s = models();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(400.0);
    s.shot("models");
    let slider = s.one(".slider");
    s.window.ui.focus(slider);
    s.key(Key::End, Modifiers::default());
    s.run(400.0);
    s.shot("models-hardest");
    let sheet = s.window.ui.parent(s.one(".hard")).unwrap();
    five_steps(&mut s, sheet, 3);
    s.shot("models-five");
}

fn field(s: &Screen) -> NodeId {
    s.one(".field")
}

fn value(s: &Screen) -> String {
    s.window.ui.input_value(field(s)).to_owned()
}

fn high(s: &mut Screen) -> f32 {
    s.window.ui.rect(s.one(".box")).raw().h
}

#[test]
fn tab_writes_the_rest_of_the_word_and_moves_nothing_before_that() {
    let mut s = Screen::new();
    s.types("what is the ");
    let before = high(&mut s);
    s.types("differ");
    assert_eq!(s.says(".quiet .fades"), "ence");
    // It begins behind the caret, which stays in sight.
    let (quiet, field) = (s.one(".quiet"), field(&s));
    let line = s.window.ui.field_lines(field).pop().unwrap();
    let quiet = s.window.ui.rect(quiet).raw();
    assert!((quiet.x - line.stops.last().unwrap().1 - 1.0).abs() < 0.1, "{quiet:?} {line:?}");
    assert_eq!(high(&mut s), before, "it moved");
    assert!(s.all(".quiet .tab-key").is_empty(), "only the words, as drawn");
    s.key(Key::Tab, Modifiers::default());
    assert_eq!((value(&s), s.says(".quiet .fades")), ("what is the difference ".into(), String::new()));
    let here = thing(&s);
    assert_eq!(s.window.nova.desk.paper(here).text, "what is the difference ", "and the desk has it");
    assert_eq!(s.window.ui.focused(), Some(field), "one writes on");
    s.does(InputEvent::Command(EditCommand::Undo));
    assert_eq!(value(&s), "what is the differ", "one step back");
}

/// Every way of a paste ends in the same event of the kit, whatever key it had, and what is let go there comes at once too.
#[test]
fn a_message_with_something_pasted_in_it_is_not_learned() {
    let learned = |does: &dyn Fn(&mut Screen)| {
        let mut s = Screen::new();
        does(&mut s);
        s.for_an_agent();
        s.key(Key::Enter, Modifiers::default());
        s.run(48.0);
        assert_eq!(value(&s), "", "it is sent");
        s.window.nova.desk.has_habits()
    };
    let back = |s: &mut Screen| s.does(InputEvent::Command(EditCommand::DeleteBackward));
    assert!(learned(&|s| s.types("show me the page")));
    assert!(
        learned(&|s| {
            s.types("what is the differ");
            s.key(Key::Tab, Modifiers::default());
            assert_eq!(value(s), "what is the difference ");
            s.types("here");
        }),
        "a word that Nova wrote is theirs"
    );
    assert!(!learned(&|s| s.does(InputEvent::Paste("wibbly wobbly words".into()))));
    assert!(
        !learned(&|s| {
            s.does(InputEvent::Paste("wibbly wobbly words".into()));
            back(s);
            assert_eq!(value(s), "wibbly wobbly word");
        }),
        "changed"
    );
    assert!(!learned(&|s| {
        s.types("look at ");
        s.does(InputEvent::Paste("wibbly words".into()));
        s.types(" again");
    }));
    assert!(
        !learned(&|s| {
            s.does(InputEvent::Paste("wibbly wobbly words".into()));
            s.does(InputEvent::Command(EditCommand::SelectAll));
            back(s);
            assert_eq!(value(s), "");
            s.does(InputEvent::Command(EditCommand::Undo));
            assert_eq!(value(s), "wibbly wobbly words");
            s.types(".");
        }),
        "taken out and brought back"
    );
    assert!(
        learned(&|s| {
            s.does(InputEvent::Paste("wibbly wobbly words".into()));
            s.does(InputEvent::Command(EditCommand::SelectAll));
            back(s);
            assert_eq!(value(s), "");
            s.types("show me the page");
        }),
        "the box was empty since"
    );
}

/// Ten messages with words offered and none taken is a no, until the next day.
#[test]
fn words_that_nobody_takes_rest_and_one_tab_keeps_them() {
    let mut s = Screen::new();
    let mut message = |takes: bool| {
        s.types("what is the differ");
        let offered = s.says(".quiet .fades") == "ence";
        if takes {
            s.key(Key::Tab, Modifiers::default());
        } else {
            s.types("ence");
        }
        s.for_an_agent();
        s.key(Key::Enter, Modifiers::default());
        s.run(48.0);
        offered
    };
    for n in 0..20 {
        assert!(message(n == 9), "message {n}");
    }
    assert!(!message(false), "ten in a row since one was taken");
}

#[test]
fn tab_passes_a_suggestion_that_does_not_fit() {
    let mut s = Screen::new();
    s.types("what is the differ");
    assert_eq!(s.says(".quiet .fades"), "ence");
    let field = field(&s);
    let caret = s.window.ui.field_lines(field).pop().unwrap().stops.last().unwrap().1;
    let width = caret - s.window.ui.rect(field).raw().x + 32.0;
    s.window.ui.set_style(field, format!("width: {width}px"));
    s.run(48.0);
    assert_eq!(s.says(".quiet .fades"), "");
    assert_eq!(s.window.ui.focused(), Some(field));
    // Since 25 December it turns between the web and an agent there.
    let meant = s.says(".ways .goes.at");
    s.key(Key::Tab, Modifiers::default());
    assert_eq!(value(&s), "what is the differ");
    assert_ne!(s.says(".ways .goes.at"), meant);
}

#[test]
fn tab_before_the_next_picture_takes_the_word_of_the_last_letter() {
    let mut s = Screen::new();
    let tab =
        InputEvent::KeyDown { key: Key::Tab, mods: Modifiers::default(), repeat: false, physical: Default::default() };
    "fix teh ".chars().for_each(|c| s.does(InputEvent::Text(c.into())));
    s.does(tab);
    assert_eq!(value(&s), "fix the ");
}

#[test]
fn a_slip_shows_the_right_word_and_goes_when_one_writes_on() {
    let mut s = Screen::new();
    // Clear ones are put right by themselves since 24 December. Who does not want that still sees them.
    s.window.nova.act(|d| d.help_or_not(nova_desk::Help::Slips));
    s.run(32.0);
    s.types("I recieve ");
    assert_eq!(s.says(".quiet .fades"), "receive");
    assert_eq!(s.all(".quiet svg").len(), 1, "with an arrow, so that it is not read as the next word");
    s.types("it");
    assert_eq!(s.says(".quiet .fades"), "");
    let meant = s.says(".ways .goes.at");
    s.key(Key::Tab, Modifiers::default());
    assert_eq!(value(&s), "I recieve it", "nothing is changed that was not shown");
    assert_ne!(s.says(".ways .goes.at"), meant, "Tab turns between an agent and the web");
}

#[test]
fn a_correction_after_an_accent_keeps_the_caret_before_the_next_word() {
    let mut s = Screen::new();
    s.types("café world");
    let at = field(&s);
    s.window.ui.select_input_range(at, 5, 5);
    s.types("teh ");
    assert_eq!(value(&s), "café the world");
    assert_eq!(s.window.ui.node(at).input().caret(), "café the ".len());
    s.backspace();
    assert_eq!(value(&s), "café teh world");
    s.types("whole ");
    assert_eq!(value(&s), "café teh whole world");
}

#[test]
fn a_clear_slip_is_right_once_one_writes_on_and_the_backspace_brings_back_what_was_written() {
    let mut s = Screen::new();
    s.types("I recieve ");
    assert_eq!((value(&s).as_str(), s.says(".quiet .fades").as_str()), ("I receive ", "recieve"));
    s.types("it and teh ");
    assert_eq!(value(&s), "I receive it and the ");
    s.backspace();
    assert_eq!((value(&s).as_str(), s.says(".quiet .fades").contains("teh")), ("I receive it and teh ", false));
    // It was wanted so: it stays, also when the space comes a second time.
    s.backspace();
    assert_eq!(value(&s), "I receive it and teh");
    s.types(" way ");
    assert_eq!(value(&s), "I receive it and teh way ");
    assert_eq!(s.window.nova.desk.paper(thing(&s)).text, "I receive it and teh way ");
    // What is pasted is as somebody else wrote it.
    s.does(InputEvent::Text("a recieve ".into()));
    s.run(32.0);
    assert!(value(&s).ends_with("a recieve "), "{}", value(&s));
}

#[test]
fn an_answer_that_offers_something_leaves_the_next_words_in_the_box() {
    let mut s = talk("say It works. Want me to run the tests?");
    s.until("the talk", |s| s.all(".talk.fresh").is_empty());
    s.run(48.0);
    let before = high(&mut s);
    s.until("the next words", |s| !s.all(".next").is_empty());
    s.run(300.0);
    assert_eq!(s.says(".next .fades"), "Yes, run the tests");
    assert_eq!(high(&mut s), before, "it moved");
    s.key(Key::Tab, Modifiers::default());
    assert_eq!(value(&s), "Yes, run the tests");
    assert_eq!(s.all(".bubble").len(), 1, "it is not sent");
}

/// It comes a moment after the end, from its program, and never under letters that stand there by then.
#[test]
fn what_its_program_thinks_of_stands_in_the_box_as_well() {
    let mut s = talk("say It works.\noffers check the test");
    s.until("the next words", |s| !s.all(".next").is_empty());
    assert_eq!(s.says(".next .fades"), "check the test");
    let before = high(&mut s);
    s.key(Key::Tab, Modifiers::default());
    assert_eq!((value(&s).as_str(), high(&mut s)), ("check the test", before));
    s.key(Key::Enter, Modifiers::default());
    s.until("the next answer", |s| s.says(".answer").contains("You said") && !s.window.nova.desk.paper(thing(s)).works);
    s.run(200.0);
    assert!(s.all(".next").is_empty(), "that was after the answer before");

    s.say("say Good.\noffers push it");
    s.until("the end", |s| s.says(".answer").contains("Good.") && !s.window.nova.desk.paper(thing(s)).works);
    s.types("n");
    s.run(800.0);
    assert!(s.all(".next").is_empty());
    s.does(InputEvent::Command(EditCommand::DeleteBackward));
    s.run(32.0);
    assert_eq!((value(&s).as_str(), s.all(".next").len()), ("", 0), "that was a no");
}

#[test]
fn typing_sends_the_next_words_away() {
    let mut s = Screen::new();
    s.say("say It works. Want me to run the tests?");
    s.until("the next words", |s| !s.all(".next").is_empty());
    s.types("n");
    assert!(s.all(".next").is_empty());
    s.does(InputEvent::Command(EditCommand::DeleteBackward));
    s.run(32.0);
    assert_eq!((value(&s).as_str(), s.all(".next").len()), ("", 0), "that was a no");
}

#[test]
fn the_files_of_the_project_are_finished_by_name() {
    let mut s = Screen::new();
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("src")).unwrap();
    std::fs::write(folder.path().join("src/reconciler_table.rs"), "").unwrap();
    super::projects::of(&mut s.window.nova, folder.path());
    s.run(64.0);
    s.works_in(&folder.path().file_name().unwrap().to_string_lossy());
    s.window.nova.focus_box();
    s.run(32.0);
    s.types("open reconciler");
    s.until("its name", |s| s.says(".quiet .fades") == "_table.rs");
    s.key(Key::Tab, Modifiers::default());
    assert_eq!(value(&s), "open reconciler_table.rs ");
}

#[test]
fn both_can_be_switched_off() {
    let mut s = Screen::new();
    s.window.nova.act(|d| d.help_or_not(nova_desk::Help::Words));
    s.window.nova.act(|d| d.help_or_not(nova_desk::Help::Next));
    s.types("what is the differ");
    assert_eq!(s.says(".quiet .fades"), "");
    s.key(Key::Char('a'), Modifiers { primary: true, ..Modifiers::default() });
    s.say("say It works. Want me to run the tests?");
    s.until("it rests", |s| s.says(".answer").contains("tests?") && !s.window.nova.desk.paper(thing(s)).works);
    s.run(100.0);
    assert!(s.all(".next").is_empty());
}

/// The finger is down on a link while the last words come.
#[test]
fn a_link_is_pressed_while_the_answer_ends() {
    let mut s = talk("say One thought.\\n\\nSee [the notes](gone/notes.md) and the rest of it");
    s.until("a link", |s| !s.all(".answer a").is_empty());
    let link = s.one(".answer a");
    let at = s.window.ui.rect(link).raw();
    let (x, y, pointer, mods) = (at.x + at.w / 2.0, at.y + at.h / 2.0, Pointer::default(), Modifiers::default());
    let button = PointerButton::Primary;
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    s.does(InputEvent::PointerDown { x, y, button, clicks: 1, pointer, mods });
    s.until("it has ended", |s| s.all(".talk-now").is_empty() && s.says(".answer").contains("the rest of it"));
    s.run(400.0);
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    s.run(64.0);
    assert!(
        s.text().contains("Can't find gone/notes.md"),
        "the press was lost; the same link: {}",
        s.all(".answer a") == [link]
    );
}

/// What the program asks the computer for goes to its clipboard.
fn edits(s: &mut Screen, all: &[EditCommand]) {
    all.iter().for_each(|it| s.does(InputEvent::Command(*it)));
    s.run(32.0);
}

fn chosen(s: &Screen) -> String {
    let input = s.window.ui.node(field(s)).input();
    let (from, to) = (input.caret().min(input.anchor()), input.caret().max(input.anchor()));
    input.value()[from..to].into()
}

/// The keys with which one works on text, as this computer has them. Nova takes none of them for itself.
#[test]
fn the_keys_of_text_are_left_to_the_text() {
    let mut s = Screen::new();
    s.types("one two three");
    let mac = cfg!(target_os = "macos");
    let held = |primary, secondary, alt| Modifiers { primary, secondary, alt, ..Modifiers::default() };
    let (first, word) =
        (held(true, false, false), if mac { held(false, false, true) } else { held(true, false, false) });
    let mut all: Vec<_> = "acvxz".chars().map(|c| (Key::Char(c), first)).collect();
    all.push((Key::Char('z'), Modifiers { shift: true, ..first }));
    let ways = [Key::Left, Key::Right];
    for mods in [word, Modifiers::default()] {
        all.extend(ways.iter().chain(&[Key::Backspace, Key::Delete]).map(|key| (*key, mods)));
        all.extend(ways.iter().map(|key| (*key, Modifiers { shift: true, ..mods })));
    }
    if mac {
        all.extend([Key::Left, Key::Right, Key::Up, Key::Down, Key::Backspace].map(|key| (key, first)));
        all.extend([Key::Up, Key::Down].map(|key| (key, word)));
        // Not Control T any more: with it one opens a new tab in the half of a split (158), and it changed no text before.
        all.extend("aebfpnhdky".chars().map(|c| (Key::Char(c), held(false, true, false))));
    } else {
        all.extend([(Key::Char('y'), first), (Key::Home, first), (Key::End, first)]);
    }
    for (key, mods) in all {
        let event = InputEvent::KeyDown { key, mods, repeat: false, physical: Default::default() };
        assert!(!s.takes(event), "Nova took {key:?} with {mods:?}");
    }
    s.run(64.0);
    assert_eq!((value(&s).as_str(), s.all(".pane").len()), ("one two three", 1));
}

#[test]
fn words_are_chosen_copied_cut_and_put_in_again() {
    use EditCommand::*;
    let mut s = Screen::new();
    s.types("one two three");
    edits(&mut s, &[MoveWordLeft { extend: true }, Copy]);
    assert_eq!((chosen(&s).as_str(), s.clipboard().as_deref()), ("three", Some("three")));
    edits(&mut s, &[Cut]);
    assert_eq!((value(&s).as_str(), s.clipboard().as_deref()), ("one two ", Some("three")));
    edits(&mut s, &[MoveDocStart { extend: false }]);
    s.does(InputEvent::Paste("three\nand ".into()));
    s.run(32.0);
    assert_eq!(value(&s), "three\nand one two ", "with its lines");
    let here = thing(&s);
    assert_eq!(s.window.nova.desk.paper(here).text, value(&s), "and the desk has it");
    edits(&mut s, &[SelectAll, Copy]);
    assert_eq!(s.clipboard(), Some(value(&s)));
    s.types("x");
    assert_eq!(value(&s), "x", "what is chosen gives way");
}

#[test]
fn every_step_can_be_taken_back_and_done_again() {
    use EditCommand::*;
    let mut s = Screen::new();
    s.types("one two");
    edits(&mut s, &[DeleteWordBackward]);
    assert_eq!(value(&s), "one ");
    s.does(InputEvent::Paste("three".into()));
    let mut seen = vec![value(&s)];
    for it in [Undo, Undo, Redo, Redo] {
        edits(&mut s, &[it]);
        seen.push(value(&s));
    }
    assert_eq!(seen, ["one three", "one ", "one two", "one ", "one three"]);
    let here = thing(&s);
    assert_eq!(s.window.nova.desk.paper(here).text, "one three", "and the desk goes with it");
}

#[test]
fn one_goes_by_word_and_to_the_ends() {
    use EditCommand::*;
    let mut s = Screen::new();
    s.types("one two, three");
    let extend = false;
    let mut at = vec![];
    for it in [
        MoveWordLeft { extend },
        MoveWordLeft { extend },
        MoveWordRight { extend },
        MoveLineStart { extend },
        MoveLineEnd { extend },
    ] {
        edits(&mut s, &[it]);
        at.push(s.window.ui.node(field(&s)).input().caret());
    }
    // A word to the right ends behind it on a Mac and before the next one elsewhere.
    let right = if cfg!(target_os = "macos") { 7 } else { at[2] };
    assert_eq!(at, [9, 4, right, 0, 14]);
}

/// So many presses at the same place, and then to another one with the button held.
fn drags(s: &mut Screen, from: (f32, f32), clicks: u32, to: (f32, f32), shift: bool) {
    let (button, pointer, mods) =
        (PointerButton::Primary, Pointer::default(), Modifiers { shift, ..Modifiers::default() });
    s.does(InputEvent::PointerMove { x: from.0, y: from.1, pointer, mods });
    for clicks in 1..=clicks {
        if clicks > 1 {
            s.does(InputEvent::PointerUp { x: from.0, y: from.1, button, pointer, mods });
        }
        s.does(InputEvent::PointerDown { x: from.0, y: from.1, button, clicks, pointer, mods });
    }
    s.does(InputEvent::PointerMove { x: to.0, y: to.1, pointer, mods });
    s.does(InputEvent::PointerUp { x: to.0, y: to.1, button, pointer, mods });
    s.run(32.0);
}

#[test]
fn the_pointer_chooses_letters_a_word_and_a_line_in_the_box() {
    let mut s = Screen::new();
    s.types("one two three");
    s.does(InputEvent::Text("\n".into()));
    s.types("four");
    let field = field(&s);
    let lines = s.window.ui.field_lines(field);
    // The middle of a line at the letter with this number.
    let at = |line: usize, letter: usize| (lines[line].stops[letter].1, lines[line].rect.y + lines[line].rect.h / 2.0);
    drags(&mut s, at(0, 4), 1, at(0, 9), false);
    assert_eq!(chosen(&s), "two t");
    drags(&mut s, at(0, 5), 2, at(0, 5), false);
    assert_eq!(chosen(&s).trim_end(), "two");
    drags(&mut s, at(0, 5), 3, at(0, 5), false);
    assert_eq!(chosen(&s).trim_end(), "one two three");
    // A press, and a second one with Shift takes all between.
    drags(&mut s, at(0, 8), 1, at(0, 8), false);
    assert_eq!(chosen(&s), "");
    drags(&mut s, at(1, 4), 1, at(1, 4), true);
    assert_eq!(chosen(&s), "three\nfour");
    let extend = true;
    edits(
        &mut s,
        &[
            EditCommand::MoveDocStart { extend: false },
            EditCommand::MoveRight { extend },
            EditCommand::MoveRight { extend },
        ],
    );
    assert_eq!(chosen(&s), "on");
    edits(&mut s, &[EditCommand::MoveDown { extend }]);
    assert_eq!(chosen(&s), "one two three\nfo", "with its line");
}

#[test]
fn words_of_two_thoughts_are_chosen_and_copied_together() {
    let mut s = talk("say One thought.\\n\\nAnother one.");
    s.until("both", |s| s.all(".answer p").len() == 2 && s.all(".talk-now").is_empty());
    s.run(400.0);
    let all: Vec<_> = s.all(".answer p").into_iter().map(|it| s.window.ui.rect(it).raw()).collect();
    let (from, to) = ((all[0].x + 1.0, all[0].y + 11.0), (all[1].x + all[1].w - 1.0, all[1].y + 11.0));
    drags(&mut s, from, 1, to, false);
    s.key(Key::Char('c'), Modifiers { primary: true, ..Modifiers::default() });
    let copied = s.clipboard().unwrap_or_default();
    assert_eq!(copied.split_whitespace().collect::<Vec<_>>().join(" "), "One thought. Another one.");
}

/// A hand seldom begins on the first letter: from beside it, or from below the last line, the words are chosen as well.
#[test]
fn words_are_chosen_by_a_hand_that_begins_beside_them() {
    let mut s = talk("say Nothing is read twice.");
    s.until("an answer", |s| s.says(".answer").contains("twice") && !s.all(".told").is_empty());
    s.run(400.0);
    let words = s.one(".answer p");
    let [x, y, wide, high] = s.rect(words);
    let (first, last) = ((x + 1.0, y + high / 2.0), (x + wide - 1.0, y + high / 2.0));
    let from = [(x - 1.0, first.1), (x - 20.0, first.1), (x + wide + 10.0, last.1), (x + wide - 1.0, y + high + 4.0)];
    for (from, to) in from.into_iter().zip([last, last, first, first]) {
        drags(&mut s, from, 1, to, false);
        let chosen = stencil_ui::input::selection_text(&s.window.ui);
        assert_eq!(chosen, "Nothing is read twice.", "from {from:?} to {to:?}, the words at {x} {y}");
    }
}

/// Two presses choose the word, in an answer as well as in the box.
#[test]
fn a_word_is_chosen_with_the_pointer_and_copied() {
    let mut s = talk("say Payments");
    s.until("an answer", |s| s.says(".answer").contains("Payments"));
    s.run(400.0);
    s.types("half");
    let words = s.window.ui.query_all(".answer p").unwrap()[0];
    let at = s.window.ui.rect(words).raw();
    let (x, y, pointer, mods) = (at.x + 12.0, at.y + at.h / 2.0, Pointer::default(), Modifiers::default());
    let button = PointerButton::Primary;
    s.does(InputEvent::PointerMove { x, y, pointer, mods });
    for clicks in 1..=2 {
        s.does(InputEvent::PointerDown { x, y, button, clicks, pointer, mods });
        s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    }
    s.run(64.0);
    assert_eq!(stencil_ui::input::selection_text(&s.window.ui), "Payments");
    s.key(Key::Char('c'), Modifiers { primary: true, ..mods });
    assert_eq!(s.clipboard().as_deref(), Some("Payments"));
    s.does(InputEvent::KeyDown { key: Key::Char('w'), mods, repeat: false, physical: Default::default() });
    s.types("way");
    assert_eq!(value(&s), "halfway", "and one writes on at once");
}

/// "The hexagon rotation thing in list should come above the chatbox" (1 January). It is one sign whatever the agent does, and the
/// words beside it say what that is. Before, the cells wrote while the answer came, and turned while the model thought.
#[test]
fn over_the_box_one_sign_stands_for_all_kinds_of_work() {
    // It thinks for a while first, or a busy machine draws its first picture of it when it writes already.
    let mut s = talk("sleep 500\nsay One two three four five six seven eight nine ten eleven twelve\nsleep 700");
    let cells = |s: &Screen| {
        let sign = s.all(".talk-now .talk-does .glyph").first().copied()?;
        Some((sign, s.window.ui.painted::<crate::signs::Cells>(sign).is_some()))
    };
    let mut seen = vec![];
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while seen.last().is_none_or(|(says, _)| says != "Writing") {
        assert!(std::time::Instant::now() < end, "never: {seen:?}");
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let Some(now) = cells(&s).map(|it| (s.says(".talk-does .fades"), it)) else { continue };
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    assert!(seen.len() > 1, "it did more than one thing: {seen:?}");
    assert!(seen.iter().all(|(_, (sign, cells))| !cells && *sign == seen[0].1.0), "one sign that goes on: {seen:?}");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_is_offered() {
    let long =
        "say Want me to go through every file of the project and tell you which of them are not used by anybody?";
    for (name, says, types) in [
        ("rest", "", "what is the differ"),
        ("right", "", "please do not recieve "),
        ("second-line", "", "a first line\nand then what is the differ"),
        (
            "end-of-line",
            "",
            "there are a good many words in this line and at the end of it stands a very long one, namely the informa",
        ),
        ("next", "say It works. Want me to run the tests?", ""),
        ("next-long", long, ""),
    ] {
        let mut s = Screen::new();
        if !says.is_empty() {
            s.say(says);
            s.until("the next words", |s| !s.all(".next").is_empty());
        }
        types.split('\n').enumerate().for_each(|(n, line)| {
            if n > 0 {
                s.does(InputEvent::Text("\n".into()));
            }
            s.types(line);
        });
        s.shots(name, &[(420.0, 800.0), (1000.0, 800.0), (1440.0, 800.0)], 400.0);
    }
}

/// The scene of `docs/ideas/match/window.html`, to lay beside it: an agent at work, half a sentence, and what Tab offers.
#[test]
#[ignore = "a picture to look at"]
fn the_picture_to_match() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1100.0, 760.0, 2.0);
    s.say("full 40\nsay Both presses made a new payment, because each one asked for its own key. I now make the key once, when the page opens, and send it with every press.\nwait");
    s.until("it is at work", |s| s.says(".answer").contains("every press"));
    s.types("then press it like an impat");
    s.run(400.0);
    s.shot("ours");
}

/// The hand is on the keys already. Nothing that is only typed says yes.
#[test]
fn the_first_tab_from_an_empty_box_goes_to_the_first_answer() {
    let mut s = asked("ask rm -r old");
    s.until("a question", |s| !s.all(".question .pill").is_empty());
    s.run(500.0);
    let (tab, none) = (Key::Tab, Modifiers::default());
    let at =
        |s: &Screen| s.window.ui.focused().map(|it| s.window.ui.text_content(it).trim().to_owned()).unwrap_or_default();
    s.types("1");
    assert_eq!((value(&s).as_str(), s.all(".question").len()), ("1", 1), "a bare number answers nothing");
    s.key(tab, none);
    assert!(!["Allow", "Don't allow"].contains(&&*at(&s)), "with words in the box Tab stays what it is");
    s.window.nova.focus_box();
    s.run(48.0);
    s.does(InputEvent::Command(EditCommand::DeleteBackward));
    s.run(48.0);
    let mut seen = vec![];
    for _ in 0..3 {
        s.key(tab, none);
        seen.push(at(&s));
    }
    assert_eq!(seen[..2], ["Allow", "Don't allow"], "{seen:?}");
    assert_eq!(seen[2], "Always allow this", "the yes for more than this once is the last one");
    s.key(tab, none);
    assert_eq!(s.window.ui.focused(), Some(field(&s)), "and back to the box");
    s.key(tab, none);
    s.key(Key::Enter, none);
    s.until("it was allowed", |s| s.all(".question").is_empty());
}

/// "The meter updates on its own and the % mixes with what the model does": the number has one place, under the box, and the
/// line on the box shows it, and says it to the pointer. The words of what the agent does now have a light, and since
/// "no shimmer shots there" the line has one, too, while it works.
#[test]
fn how_full_the_context_is_stands_in_one_place_and_the_line_says_only_that() {
    let mut s = talk("full 16\nsay Done");
    s.until("its context", |s| s.says(".says-context") == "Context16%");
    s.say("full 40\nwait");
    s.until("more of it", |s| s.says(".says-context") == "Context40%" && !s.all(".talk-does").is_empty());
    assert_eq!(s.says(".dock").matches('%').count(), 1, "{}", s.says(".dock"));
    let moves =
        |s: &Screen, it| s.window.ui.node(it).style().computed.get(stencil_ui::css::Property::AnimationName).clone();
    let lit =
        |s: &Screen, what: &str| s.all(what).into_iter().filter(|it| moves(s, *it) != moves(s, s.one(".box"))).count();
    assert_eq!((lit(&s, ".talk-says"), lit(&s, ".edge, .edge *")), (1, 1), "where a light runs");
    let says = |s: &Screen| {
        s.window.ui.attr(s.one(".edge"), "title").and_then(|it| it.text().map(|it| it.into_owned())).unwrap_or_default()
    };
    assert!(says(&s).starts_with("Context 40%, 80k of 200k"), "{}", says(&s));
    // Once at the end of a step, softly, and then it stands however long that agent works.
    s.run(500.0);
    let stands = s.rect(s.one(".edge-used"));
    for _ in 0..90 {
        s.frame();
        assert_eq!(s.rect(s.one(".edge-used")), stands);
    }
    s.press(".send");
    s.until("it rests", |s| !s.window.nova.desk.paper(thing(s)).works && s.all(".edge-light").is_empty());
    s.say("full 90\nsay More");
    s.until("nearly full", |s| s.says(".says-context") == "Context90%" && !s.window.nova.desk.paper(thing(s)).works);
    assert!(!s.all(".says-context.nearly").is_empty());
    s.press(".says-context");
    s.run(300.0);
    let all = s.says(".foot-more");
    assert!(all.contains("180k of 200k") && !all.contains('.'), "{all}");
    s.press(".memory-now");
    s.until("it has room again", |s| s.says(".says-context") == "Context9%");
}

/// Else the words beside a number twitch with each of its digits.
#[test]
fn a_number_that_changes_moves_nothing_beside_it() {
    let mut s = talk(&format!("plan a, b, c, d, e, f, g, h, i, j, k, l\n{}run npm test\nwait", many(1).1));
    s.watch();
    s.until("it works", |s| {
        [".talk-says", ".step-now .plan-strokes", ".helper .clock", ".helper-stop", ".session .end .clock"]
            .iter()
            .all(|it| !s.all(it).is_empty())
    });
    // Each is looked at where it ends.
    s.window.ui.reduced_motion = true;
    s.run(32.0);
    let mut stands = |number: &str, beside: &str, all: &[&str]| {
        let (number, beside) = (s.one(number), s.one(beside));
        // Each is written as Nova does it: what counts is one word, and other numbers roll.
        let time = s.window.ui.has_class(number, "clock");
        let mut was = None;
        for says in all {
            if time {
                s.window.ui.toggle_class(number, "long", !says.ends_with(" s") || says.contains("min"));
                s.window.ui.set_text(number, says);
            } else {
                crate::count::bare(&mut s.window.ui, number, says);
            }
            assert_eq!(s.window.ui.text_content(number), *says);
            let [x, _, wide, _] = s.rect(beside);
            assert_eq!(*was.get_or_insert((x, wide)), (x, wide), "beside {says}");
        }
    };
    let long: Vec<_> = [9, 10, 59, 60, 65, 599, 600, 2_888, 3_600, 36_000, 86_399]
        .map(|it| nova_desk::words::counts(it * 1_000))
        .to_vec();
    assert_eq!(
        long,
        ["9 s", "10 s", "59 s", "1 min", "1 min 5 s", "9 min 59 s", "10 min", "48 min", "1 h", "10 h", "23 h 59 min"]
    );
    let long: Vec<_> = long.iter().map(|it| &**it).collect();
    // Once in a turn it takes other room, at a minute. It did at ten and at an hour as well.
    stands(".talk-since .clock", ".talk-says", &long[..3]);
    stands(".talk-since .clock", ".talk-says", &long[3..]);
    // At the end of a line the first of these words is enough.
    let short: Vec<_> = [9, 59, 65, 599, 3_599, 3_600, 86_399].map(|it| nova_desk::words::clock(it * 1_000)).to_vec();
    assert_eq!(short, ["9 s", "59 s", "1 min", "9 min", "59 min", "1 h", "23 h"]);
    stands(".helper .clock", ".helper-now", &short.iter().map(|it| &**it).collect::<Vec<_>>());
    stands(".session .end .clock", ".session .end", &short.iter().map(|it| &**it).collect::<Vec<_>>());
}

/// The engine says that it works, and the light is on its way over these words. Until then the line is that of a message on
/// its way, and now and then it is made anew with the first word of the engine, and its light begins again.
fn lit(s: &mut Screen) {
    s.until("it works", |s| s.window.nova.desk.paper(thing(s)).works && !s.all(".talk-says").is_empty());
    // However long that took, the light is where it is a tenth of a second after its beginning.
    while !(100.0..120.0).contains(&crate::clock::light(&s.window.ui)) {
        s.frame();
    }
}

/// One light in the talk. It goes on its way whatever the words under it say, as fast over few as over many, and with "less
/// motion" there is none.
#[test]
fn the_light_goes_on_when_the_words_change() {
    let mut s = talk("wait");
    lit(&mut s);
    let glides = |it: &AnimInfo| matches!(&it.kind, AnimKind::Css { name } if name == "at-work");
    let lights = |s: &Screen| {
        let talk = s.all(".talk *");
        let all: Vec<_> =
            s.window.ui.animations().into_iter().filter(|it| talk.contains(&it.node) && glides(it)).collect();
        assert_eq!(all.len(), 1, "{all:?}");
        (all[0].id, all[0].current)
    };
    let (is, mut was) = lights(&s);
    let words = s.window.ui.children(s.one(".talk-says"))[0];
    for says in
        ["Hm", "Reading a file with quite a long name.rs", "Running npm test", "Waiting for the answer of the model"]
    {
        s.window.ui.set_text(words, says);
        s.run(160.0);
        let (still, at) = lights(&s);
        assert!(still == is && (100.0..260.0).contains(&(at - was)), "{says}: {was} to {at}");
        was = at;
    }
    s.window.ui.set_reduced_motion(true);
    s.run(50.0);
    assert!(!s.window.ui.animations().iter().any(glides));
}

/// "On full screen the chat box seems a little limited, really hard to see and keep track of", and later "a tad too thick
/// vertically": there it is higher and its letters are larger, and the third line makes it grow. On 26 December its field
/// came down from 80 to 70, a touch lower.
#[test]
fn in_a_wide_room_the_box_is_higher_and_grows_with_the_third_line() {
    let mut s = talk("full 16\nsay Done");
    s.until("its context", |s| s.says(".says-context") == "Context16%");
    let high = |s: &mut Screen, wide: f32| {
        s.window.ui.set_viewport(wide, 1000.0, 1.0);
        s.run(200.0);
        [".field", ".box"].map(|it| s.rect(s.one(it))).map(|it| [it[2], it[3]])
    };
    assert_eq!(high(&mut s, 1440.0)[0][1], 52.0, "one line of 22 and its air");
    for (wide, most, line) in [(1600.0, 800.0, 24.0), (1920.0, 800.0, 24.0)] {
        let [field, paper] = high(&mut s, wide);
        assert!(field[1] == 70.0 && field[1] >= 16.0 + 2.0 * line && paper[0] == most, "{field:?} in {paper:?}");
    }
    let id = thing(&s);
    s.window.nova.act(|d| d.typed(id, "one\ntwo\nthree"));
    assert_eq!(high(&mut s, 1600.0)[0][1], 16.0 + 3.0 * 24.0);
}

#[test]
fn a_project_is_renamed_and_taken_off_where_it_is_chosen() {
    let mut s = Screen::new();
    let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    for it in &folders {
        super::projects::of(&mut s.window.nova, it.path());
        // Nobody makes two in one moment, and the newer one stands first. It only goes to the engine while pictures are drawn.
        let made = std::time::Instant::now();
        s.until("a moment later", |_| made.elapsed() > std::time::Duration::from_millis(200));
    }
    let names =
        |s: &Screen| s.window.nova.desk.projects().iter().map(|p| (p.id, p.name.to_owned())).collect::<Vec<_>>();
    let [(one, _), (two, other)] = <[_; 2]>::try_from(names(&s)).unwrap();
    s.run(64.0);
    // By pointer: the menu goes, the name stands on glass, and nothing was chosen.
    s.press("#new-project");
    let dots = s.all(".project-more");
    assert_eq!((dots.len(), s.all(".folder-now").len()), (2, 1), "it goes into the first one when nobody chooses");
    s.press_with(dots[1], PointerButton::Primary);
    s.choose("Rename");
    s.run(400.0);
    let chosen = |s: &Screen| super::projects::chosen(&s.window.nova.desk.paper(thing(s))).map(str::to_owned);
    assert_eq!(chosen(&s), None);
    s.types("Shop");
    s.key(Key::Enter, Modifiers::default());
    s.run(400.0);
    assert_eq!(names(&s), [(one, "Shop".to_owned()), (two, other.clone())]);
    assert!(s.all("#naming").is_empty() && s.all(".sheet:not(.bye)").is_empty(), "{:?}", s.says(".sheet"));
    s.types("a");
    assert_eq!(value(&s), "a", "the box has the keyboard again");
    // By key, and the one that was chosen: the box asks for another. With words in it "Project" is not under it any more.
    s.press("[id^=project-]");
    s.types("shop");
    s.key(Key::Enter, Modifiers::default());
    s.run(200.0);
    assert_eq!(s.says("button.word"), "Shop");
    s.press("button.word");
    assert_eq!(s.each(".folder-name")[0], "Shop", "the one that the box names is first");
    assert_eq!(s.all(".folder-now").len(), 1, "and has the tick");
    s.key(Key::Tab, Modifiers::default());
    for _ in 0..8 {
        if !s.all(".project-more:focus").is_empty() {
            break;
        }
        s.key(Key::Tab, Modifiers::default());
    }
    assert_eq!(s.window.ui.focused(), Some(s.all(".project-more")[0]));
    s.key(Key::Enter, Modifiers::default());
    s.choose("Remove from list, keep sessions");
    s.run(400.0);
    assert_eq!(names(&s).iter().map(|it| it.0).collect::<Vec<_>>(), [two]);
    assert_eq!((chosen(&s), s.says("button.word")), (None, other), "none is chosen, and it goes into what is left");
}

/// Nova tells its own folder by what it is. A person can call one of theirs by any word.
#[test]
fn a_folder_that_is_called_no_project_is_chosen_by_its_own_name() {
    let mut s = Screen::new();
    let all = tempfile::tempdir().unwrap();
    let folder = all.path().join(nova_desk::words::NO_PROJECT);
    std::fs::create_dir(&folder).unwrap();
    let id = super::projects::of(&mut s.window.nova, &folder);
    let new = thing(&s);
    s.window.nova.act(|d| d.choose_project(new, id));
    s.run(64.0);
    assert_eq!(s.says("button.word"), "No project");
    s.press("button.word");
    assert_eq!(s.each(".folder-name")[0], "No project");
    s.types("home");
    s.run(64.0);
    assert!(!s.each(".folder-name").contains(&"No project".to_owned()), "{:?}", s.each(".folder-name"));
}

/// Older messages come while one goes up. What one reads stays where it is, and nobody has to go down again for more.
#[test]
fn a_throw_goes_up_to_the_first_word_of_a_long_talk_and_never_jumps() {
    let mut s = Screen::new();
    let lines: Vec<_> = (0..900).map(|n| format!("say Line {n}.")).collect();
    s.does(InputEvent::Text(lines.join("\n") + "\nwait"));
    s.key(Key::Enter, Modifiers::default());
    s.until("the last line", |s| s.says(".answer").contains("Line 899."));
    // The window opens again: only the end of the talk is here.
    let mut s = s.again();
    s.until("its end", |s| s.says(".answer").contains("Line 899."));
    s.run(200.0);
    let first = |s: &mut Screen| {
        let scroll = s.one(".talk-scroll");
        let from = top(s, scroll);
        let mut all = s.all(".answer");
        all.retain(|it| top(s, *it) >= from);
        let line =
            |it| s.window.ui.text_content(it).trim().strip_prefix("Line ")?.strip_suffix('.')?.parse::<i32>().ok();
        all.into_iter().filter_map(line).min().expect("a line in sight")
    };
    let (mut at, scroll) = (first(&mut s), s.one(".talk-scroll"));
    let (x, y) = s.middle(scroll);
    let (precise, phase, momentum, mods) = (true, ScrollPhase::default(), ScrollPhase::default(), Modifiers::default());
    for push in 0.. {
        // A push for every picture, so that what comes meets one that is on its way. The engine answers in real time.
        s.does(InputEvent::Wheel { x, y, dx: 0.0, dy: -400.0, precise, phase, momentum, mods });
        s.frame();
        std::thread::sleep(std::time::Duration::from_millis(3));
        let now = first(&mut s);
        assert!((0..=20).contains(&(at - now)), "from line {at} to line {now} with one push");
        at = now;
        if at == 0 {
            break;
        }
        assert!(push < 400, "it stands at line {at} and goes no further");
    }
}

/// What an agent looks at stands large in its talk as it happens: a second look folds the first into it without moving what
/// one reads, unfolding shows the older picture, and pressing the picture opens the page itself.
#[test]
fn what_an_agent_looks_at_stands_in_its_talk_and_moves_nothing() {
    let mut s = talk("say Checking the shop.\nwait");
    // So wide has room for one pane, and the page is not in sight.
    s.window.ui.set_viewport(890.0, 900.0, 1.0);
    s.until("words", |s| s.says(".answer").contains("Checking the shop."));
    let t = thing(&s);
    // A real page in the desk so pressing the picture opens it.
    let kind = nova_model::Kind::Page { url: "https://shop.example".into(), profile: nova_model::Profile::Agents };
    let page = s.window.nova.act(|d| d.start_beside(t, kind, "Tallow"));
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(t)));
    s.run(100.0);
    let shot = |name: &str, dot: [u8; 4]| {
        let path = s.window.nova.data.join(name);
        let pixels = vec![stencil_ui::color::Rgba8(dot); 640 * 400];
        stencil_image::write_png(&path, 640, 400, &pixels).unwrap();
        path.to_string_lossy().into_owned()
    };
    let (p1, p2) = (shot("look1.png", [240, 240, 240, 255]), shot("look2.png", [40, 120, 220, 255]));
    let words = Body::Words { text: "Checking the shop.".into(), done: true };
    let look1 = Body::Did(Did {
        sign_in: None,
        drew: None,
        sorted: None,
        leads: None,
        shown: false,
        url: None,
        what: What::Read,
        thing: Some(page),
        name: "Tallow".into(),
        no: None,
        picture: Some(p1.clone()),
        set: None,
        said: None,
    });
    let look2 = Body::Did(Did {
        sign_in: None,
        drew: None,
        sorted: None,
        leads: None,
        shown: false,
        url: None,
        what: What::Ran,
        thing: Some(page),
        name: "Tallow".into(),
        no: None,
        picture: Some(p2.clone()),
        set: None,
        said: None,
    });
    hears(&mut s, [words.clone(), look1.clone()]);
    s.until("the large picture", |s| !s.all(".seen-shot").is_empty());
    s.run(200.0);
    let shot_rect = s.rect(s.one(".seen-shot"));
    assert!(shot_rect[2] >= 360.0 && shot_rect[3] >= 220.0, "large enough to read: {shot_rect:?}");
    assert!(s.all(".seen-more").is_empty(), "only one look so far");

    // A second look replaces the picture in place and never moves what stands above it.
    let (answer, shot) = (s.one(".answer"), s.one(".seen-shot"));
    let (answer_before, shot_before) = (top(&mut s, answer), s.rect(shot));
    hears(&mut s, [words, look1, look2]);
    s.run(200.0);
    assert_eq!(s.all(".seen-shot").len(), 1, "one picture row for both looks");
    let (answer, shot) = (s.one(".answer"), s.one(".seen-shot"));
    assert!((top(&mut s, answer) - answer_before).abs() < 0.6, "what one reads did not move");
    assert!((s.rect(shot)[3] - shot_before[3]).abs() < 0.6, "the picture kept its size");
    assert!(s.says(".seen-more").contains("1 earlier"), "{}", s.says(".seen-more"));
    assert!(s.all(".seen-old").is_empty(), "older one is folded until pressed");

    // Pressing "1 earlier" unfolds the earlier picture without moving the header above it.
    let head = s.one(".work-line");
    let head_before = top(&mut s, head);
    s.press(".seen-more");
    s.run(200.0);
    assert_eq!(s.all(".seen-old").len(), 1, "the older picture is shown");
    let head = s.one(".work-line");
    assert!((top(&mut s, head) - head_before).abs() < 0.6, "unfolding did not jump the header");

    // Pressing the large picture opens the page itself.
    s.press(".seen-shot");
    s.run(200.0);
    assert_eq!(s.window.nova.desk.front(), nova_desk::View::Thing(page), "opened the page itself");
    let _ = t;
}

/// What an agent does by itself after an answer stood right under the line of its time. It has the room of a new question, and
/// that line, which one sees by pointing at the answer, does not lie on it.
#[test]
fn what_comes_after_an_answer_has_air_to_its_time() {
    let mut s = talk("say One");
    s.until("it rests", |s| s.says(".answer") == "One" && !s.window.nova.desk.paper(thing(s)).works);
    let (thing, at) = (thing(&s), crate::nova::now());
    let ended = || Body::Ended(Ended { why: Why::Done, took: 42_000, ..Ended::default() });
    let words = |it: &str| Body::Words { text: it.into(), done: true };
    let items = [words("Two"), ended(), words("Three"), ended()].into_iter().zip(1..);
    let items = items
        .map(|(body, n)| Item { id: ItemId::new(), thing, n, rev: 50, at, run: None, stands: None, body })
        .collect();
    s.window
        .nova
        .act(|d| d.hear(nova_desk::HERE, Down::Items { thing, rev: 50, items, older: Some(false), anew: true }));
    s.run(400.0);
    let [told, next, first] = [s.all(".told")[0], s.all(".answer p")[1], s.all(".answer p")[0]].map(|it| s.rect(it));
    // 3 of a line of an answer are its own, over the letters and under them, as in every line of a talk (`beat.md`).
    assert!((next[1] + 3.0 - (first[1] + first[3] - 3.0) - 24.0).abs() <= 1.0, "{first:?} {next:?}");
    assert!(told[1] + told[3] / 2.0 + 8.0 <= next[1] + 2.0, "{told:?} {next:?}");
}

#[test]
fn the_light_reuses_the_still_parts_of_the_window() {
    let mut s = talk(
        "tool start {\"name\":\"One\",\"words\":\"wait\"}\ntool start {\"name\":\"Two\",\"words\":\"wait\"}\ntool start {\"name\":\"Three\",\"words\":\"wait\"}\nwait",
    );
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.watch();
    s.until("three cards", |s| s.all(".crew-glass .helps").len() == 3);
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    s.run(1000.0);
    let all: Vec<_> = (0..20)
        .map(|_| {
            s.frame();
            s.window.ui.scene(&gpu, &mut renderer);
            let it = s.window.ui.take_paint_counts();
            (it.recorded, it.reused)
        })
        .collect();
    let kept = all.iter().filter(|it| it.1 >= 3).count();
    assert!(kept >= 10, "tabs, list and helpers kept their recordings in {kept} of 20 pictures (made, kept): {all:?}");
}

/// An agent works on a page: `looks` of the talk, with a page of its own that has a name and an address.
fn looks_at(s: &mut Screen, name: &str, pictures: &[&str]) -> nova_model::ThingId {
    let t = thing(s);
    let kind = nova_model::Kind::Page {
        url: "https://www.shop.example/orders?day=1".into(),
        profile: nova_model::Profile::Agents,
    };
    let page = s.window.nova.act(|d| d.start_beside(t, kind, name));
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(t)));
    says_looks(s, t, Some(page), name, pictures);
    page
}

pub(super) fn says_looks(
    s: &mut Screen,
    t: nova_model::ThingId,
    page: Option<nova_model::ThingId>,
    name: &str,
    pictures: &[&str],
) {
    says_looks_from(s, nova_desk::HERE, t, page, name, pictures);
}

/// The same from the computer at the end of this road.
pub(super) fn says_looks_from(
    s: &mut Screen,
    road: &str,
    t: nova_model::ThingId,
    page: Option<nova_model::ThingId>,
    name: &str,
    pictures: &[&str],
) {
    let look = |it: &str| {
        Body::Did(Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: What::Ran,
            thing: page,
            name: name.into(),
            no: None,
            picture: Some(it.into()),
            set: None,
            said: None,
        })
    };
    let words = [Body::Words { text: "I look into it.".into(), done: true }];
    let bodies: Vec<_> = words.into_iter().chain(pictures.iter().map(|it| look(it))).collect();
    let items = bodies.into_iter().zip(1..).map(|(body, n)| Item {
        id: ItemId(uuid::Uuid::from_u128(u128::from(n) + 77)),
        thing: t,
        n,
        rev: 500 + pictures.len() as u64,
        at: crate::nova::now(),
        run: None,
        stands: None,
        body,
    });
    let down = Down::Items {
        thing: t,
        rev: 500 + pictures.len() as u64,
        items: items.collect(),
        older: Some(false),
        anew: true,
    };
    s.window.nova.act(|d| d.hear(road, down));
    s.run(200.0);
}

/// A page in one colour with something dark in it, as the engine gives it.
pub fn page_png(s: &Screen, name: &str, dot: [u8; 4]) -> String {
    let path = s.window.nova.data.join(name);
    let dots: Vec<_> = (0..1280 * 800)
        .map(|n| {
            if (n / 1280) % 90 < 14 && n % 1280 > 90 && n % 1280 < 90 + (n / 1280 / 90) * 70 + 300 {
                [60, 60, 66, 255]
            } else {
                dot
            }
        })
        .map(stencil_ui::color::Rgba8)
        .collect();
    stencil_image::write_png(&path, 1280, 800, &dots).unwrap();
    path.to_string_lossy().into_owned()
}

/// While it works there is one picture as wide as the words, and a line until there is one. It stands still, whatever it
/// shows. At rest it is small, and a press opens those before it.
#[test]
fn one_sees_what_an_agent_has_in_front_of_it_in_one_place() {
    let mut s = talk("say I look into it.\nwait");
    s.until("words", |s| s.says(".answer").contains("I look into it."));
    let (t, size) = (thing(&s), [1280.0, 800.0]);
    // So wide has room for one pane, and the page is not in sight.
    s.window.ui.set_viewport(890.0, 900.0, 1.0);
    let page = looks_at(&mut s, "Orders", &[""]);
    let place = |s: &mut Screen| {
        let node = s.one(".seen-shot");
        s.rect(node)
    };
    assert_eq!(
        (s.all(".seen-shot").len(), s.says(".sees .thing")),
        (0, "shop.example, Orders".into()),
        "without a picture it is a line"
    );
    let mut stands = [0.0; 4];
    let paths = [page_png(&s, "a.png", [240, 240, 240, 255]), page_png(&s, "b.png", [200, 220, 250, 255])];
    let shows = |s: &Screen| s.window.nova.see::<super::sees::Sees>().shows(t);
    for (n, path) in (1..).zip(&paths) {
        let bytes = std::fs::read(path).unwrap();
        super::sees::does(&mut s.window.nova, t, format!("Typing into {n}"));
        super::sees::presses(&mut s.window.nova, t, [640.0, 200.0]);
        super::sees::came(&mut s.window.nova, t, Some(size), move || bytes);
        s.until("the picture", |s| shows(s) == Some(n));
        let stage = s.one(".seen-shot .seen-stage");
        assert_eq!(super::sees::held_images(&s.window.ui, stage), n as usize, "both images during the fade");
        // One that follows sooner is there at once (`live_tests`), and this is about one that fades.
        s.run(1_100.0);
        let held = super::sees::held_images(&s.window.ui, stage);
        println!("live preview: {held} image(s) at rest after frame {n}");
        assert_eq!(held, 1, "release the old image after the fade");
        if n == 1 {
            stands = place(&mut s);
            assert!(stands[2] > 400.0 && (stands[2] / stands[3] - 1.6).abs() < 0.02, "{stands:?}");
        }
        assert_eq!((s.says(".sees-does"), place(&mut s)), (format!("Typing into {n}"), stands), "nothing moves");
        assert_eq!(s.says(".talk-says"), "Working", "it is said in one place (#755, number 182)");
        let ring = s.one(".seen-ring");
        let [x, y, w, h] = s.rect(ring);
        assert!(
            (x + w / 2.0 - stands[0] - stands[2] / 2.0).abs() < 1.0
                && (y + h / 2.0 - stands[1] - stands[3] / 4.0).abs() < 1.0,
            "where it pressed"
        );
    }
    // With room for the page beside its talk it is seen there, and here a small one is enough, which goes on too.
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    let small = place(&mut s);
    assert!(!s.all(".page-room").is_empty() && small[2] < 300.0, "{small:?}");
    assert_eq!((s.says(".sees-does"), s.all(".seen-ring").len()), ("Typing into 2".into(), 1));
    // In the background it has a sign over the box, and is not shown large here a second time.
    let was = s.window.nova.desk.thing(page).unwrap().clone();
    let its = nova_model::Thing { from: Some(t), rev: was.rev + 1_000, ..was };
    s.window
        .nova
        .act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows: vec![nova_model::Row::Thing(its)], anew: false }));
    s.window.nova.act(|d| d.put_behind(page));
    s.run(400.0);
    let small = place(&mut s);
    assert!(s.all(".page-room").is_empty() && s.all(".over-sign").len() == 1 && small[2] < 300.0, "{small:?}");
    s.window.nova.act(|d| d.watch(page));
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(t)));
    s.window.ui.set_viewport(890.0, 900.0, 1.0);
    s.run(400.0);
    assert_eq!(place(&mut s), stands);
    // One look is over and the next begins: the same place, and the last picture until there is another.
    looks_at(&mut s, "Orders", &[&paths[0], ""]);
    assert_eq!((s.all(".seen-shot").len(), place(&mut s)), (1, stands));
    // It rests.
    s.window.nova.act(|d| d.stop(t));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    looks_at(&mut s, "Orders", &[&paths[0], &paths[1]]);
    s.until("a small one", |s| !s.all(".sees-small").is_empty());
    s.run(300.0);
    let small = place(&mut s);
    assert!(small[2] < stands[2] * 0.6 && s.all(".seen-ring").is_empty() && s.all(".seen-old").is_empty(), "{small:?}");
    assert_eq!(shows(&s), None, "nothing is kept of it");
    s.press(".seen-shot");
    s.run(200.0);
    assert_eq!(s.all(".seen-old").len(), 1);
}

/// Work whose beginning nobody knows says no time, and never one of fifty years.
#[test]
fn work_without_a_beginning_says_no_time() {
    let mut s = talk("say One\nwait");
    s.until("words", |s| s.says(".answer").contains("One"));
    let t = thing(&s);
    let at_work = |s: &mut Screen, at: i64| {
        let item = Item {
            id: ItemId::new(),
            thing: t,
            n: 1,
            rev: 500,
            at,
            run: None,
            stands: None,
            body: Body::Words { text: "One".into(), done: true },
        };
        s.window.nova.act(|d| {
            d.hear(
                nova_desk::HERE,
                Down::Items { thing: t, rev: 500, items: vec![item], older: Some(false), anew: true },
            )
        });
        s.run(1200.0);
        s.says(".talk-since")
    };
    assert!(at_work(&mut s, crate::nova::now()).ends_with(" s"));
    assert_eq!(at_work(&mut s, 0), "");
}

/// Only while its talk is in sight are pictures made at all, and with less motion nothing rings.
#[test]
fn nobody_who_does_not_look_is_shown_anything_and_less_motion_has_no_ring() {
    let mut s = talk("say I look into it.\nwait");
    s.until("words", |s| s.says(".answer").contains("I look into it."));
    let t = thing(&s);
    s.window.ui.set_reduced_motion(true);
    looks_at(&mut s, "Orders", &[""]);
    let bytes = std::fs::read(page_png(&s, "a.png", [240, 240, 240, 255])).unwrap();
    super::sees::presses(&mut s.window.nova, t, [640.0, 200.0]);
    super::sees::came(&mut s.window.nova, t, Some([1280.0, 800.0]), move || bytes);
    s.until("the picture", |s| !s.all(".seen-ring").is_empty());
    s.frame();
    let ring = s.one(".seen-ring");
    assert_eq!(s.window.ui.node(ring).style().computed.number(stencil_ui::css::Property::Opacity), Some(0.0));
    assert!(super::sees::followed(&s.window.nova, t));
    s.window.nova.unseen = true;
    assert!(!super::sees::followed(&s.window.nova, t), "a window that nobody sees");
    s.window.nova.unseen = false;
    s.press("#new-tab");
    assert!(!super::sees::followed(&s.window.nova, t), "another tab is in front");
}

/// Not run by itself: how long the window takes for the picture in which a new one comes, with the graphics card.
#[test]
#[ignore = "measures, on an idle computer"]
fn how_long_a_new_picture_takes() {
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let mut s = talk("say I look into it.\nwait");
    s.until("words", |s| s.says(".answer").contains("I look into it."));
    let t = thing(&s);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    looks_at(&mut s, "Orders", &[""]);
    let paths = [page_png(&s, "a.png", [240, 240, 240, 255]), page_png(&s, "b.png", [200, 220, 250, 255])];
    let mut all = vec![];
    for n in 1..=40u32 {
        let bytes = std::fs::read(&paths[n as usize % 2]).unwrap();
        super::sees::came(&mut s.window.nova, t, Some([1280.0, 800.0]), move || bytes);
        std::thread::sleep(std::time::Duration::from_millis(120));
        let began = std::time::Instant::now();
        s.frame();
        s.window.ui.prepare_images(&mut renderer, &gpu);
        all.push(began.elapsed().as_secs_f64() * 1000.0);
        s.run(200.0);
        assert_eq!(s.window.nova.see::<super::sees::Sees>().shows(t), Some(n));
    }
    all.sort_by(f64::total_cmp);
    println!("preview mean over {} pictures: {:.3} ms", all.len(), all.iter().sum::<f64>() / all.len() as f64);
    println!("TOOK ms: middle {:.2}, the slowest {:.2?}", all[20], &all[35..]);
}

/// What the person has to do stands there in the colour for that, and the picture stays large until it is done.
#[test]
fn a_page_that_waits_for_the_person_says_so_over_its_picture() {
    let mut s = talk("say I look into it.\nchoose Yes, No\nwait");
    s.until("it asks", |s| !s.all(".question").is_empty());
    looks_at(&mut s, "Orders", &[""]);
    s.until("the page says so", |s| {
        s.says(".sees-does.asks") == "Needs you" && s.all(".sees-does .needs .ico").len() == 1
    });
}

/// Not a check of looks: `NOVA_PICTURES=<folder>` gets how it begins, works, waits and is done, and two at once.
#[test]
#[ignore = "leaves pictures for somebody to look at"]
fn pictures_of_what_an_agent_sees() {
    let shot = |s: &mut Screen, name: &str| {
        for (w, h) in [(1440.0, 900.0), (900.0, 700.0)] {
            s.window.ui.set_viewport(w, h, 2.0);
            s.run(400.0);
            // Files are read on a thread of their own.
            for _ in 0..4 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                s.run(300.0);
            }
            if name == "presses" {
                let t = thing(s);
                super::sees::presses(&mut s.window.nova, t, [420.0, 330.0]);
                s.run(120.0);
            }
            s.shot(&format!("sees-{name}-{w}"));
        }
    };
    let sees = |s: &mut Screen, t: nova_model::ThingId, path: &str, says: &str| {
        let bytes = std::fs::read(path).unwrap();
        super::sees::does(&mut s.window.nova, t, says.into());
        super::sees::presses(&mut s.window.nova, t, [420.0, 330.0]);
        super::sees::came(&mut s.window.nova, t, Some([1280.0, 800.0]), move || bytes);
        s.until("the picture", |s| s.window.nova.see::<super::sees::Sees>().shows(t).is_some());
    };
    let mut s = talk("say I look into it.\nwait");
    s.until("words", |s| s.says(".answer").contains("I look into it."));
    let paths = [page_png(&s, "a.png", [240, 240, 240, 255]), page_png(&s, "b.png", [200, 220, 250, 255])];
    let one = thing(&s);
    looks_at(&mut s, "Orders", &[""]);
    shot(&mut s, "begins");
    sees(&mut s, one, &paths[0], "Typing into Name");
    shot(&mut s, "works");
    shot(&mut s, "presses");
    let mut s = talk("say I look into it.\nwait");
    s.until("words", |s| s.says(".answer").contains("I look into it."));
    let one = thing(&s);
    s.press("#new-tab");
    s.say("say The other one\nwait");
    s.until("words", |s| s.says(".answer").contains("The other one"));
    let other = thing(&s);
    let pane = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act(|d| d.put_down(nova_desk::Hold::Thing(one), nova_desk::Onto::Pane(pane, nova_desk::Side::Right)));
    s.run(300.0);
    std::thread::sleep(std::time::Duration::from_millis(500));
    s.run(500.0);
    says_looks(&mut s, one, None, "Order form", &[""]);
    says_looks(&mut s, other, None, "Stock list", &[""]);
    sees(&mut s, one, &paths[0], "Typing into Name");
    sees(&mut s, other, &paths[1], "Presses Save");
    assert_eq!(s.each(".sees-does"), ["Presses Save", "Typing into Name"], "each its own");
    shot(&mut s, "two");
    let mut s = talk("say I look into it.\nchoose Yes, No\nwait");
    s.until("it asks", |s| !s.all(".question").is_empty());
    looks_at(&mut s, "Orders", &[""]);
    let t = thing(&s);
    sees(&mut s, t, &paths[0], "");
    shot(&mut s, "waits");
    let mut s = talk("say I look into it.");
    s.until("it rests", |s| !s.all(".told").is_empty());
    s.run(1000.0);
    let paths = [page_png(&s, "a.png", [240, 240, 240, 255]), page_png(&s, "b.png", [200, 220, 250, 255])];
    looks_at(&mut s, "Orders", &[&paths[0], &paths[1], &paths[0]]);
    s.run(600.0);
    shot(&mut s, "done");
    s.press(".seen-shot");
    s.run(600.0);
    shot(&mut s, "opened");
}

#[test]
fn the_light_stops_painting_past_the_words_and_returns_on_time() {
    use stencil_ui::css::Property;
    let mut s = talk("wait");
    lit(&mut s);
    let says = s.one(".talk-says");
    let positions = |s: &Screen| s.window.ui.node(says).style().computed.get(Property::BackgroundPosition).clone();
    let first = positions(&s);
    s.run(300.0);
    assert_ne!(positions(&s), first);
    s.run(1300.0);
    let beyond = positions(&s);
    s.run(400.0);
    assert_eq!(positions(&s), beyond);
    s.run(650.0);
    assert_ne!(positions(&s), beyond);
}

/// A word is one thing to draw. A rule that looked into the row for a table had the whole talk styled anew with each.
#[test]
fn a_word_that_comes_styles_nothing_but_itself() {
    let mut s = talk("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let mut next = streams(&mut s);
    for _ in 0..600 {
        next(&mut s);
    }
    let (line, list) = (*s.all(".answer.live li").last().unwrap(), s.one(".talk-rows"));
    let doc = &mut s.window.ui;
    doc.rect(list);
    doc.take_flush_times();
    let word = doc.create(Tag::Span);
    doc.append_text(word, "word");
    doc.append(line, word);
    doc.rect(list);
    let all = doc.take_flush_times().restyled;
    assert!((1..10).contains(&all), "{all} for one word");
}

#[test]
fn what_went_wrong_has_its_way_on_where_it_is_read() {
    let mut s = Screen::new();
    s.say("fail Credit balance is too low");
    s.until("the way on", |s| !s.all(".goes-on button").is_empty());
    assert!(s.says(".ended").contains("Credit balance is too low"));
    assert_eq!(s.each(".goes-on button"), ["Retry"]);
    let way = s.one(".goes-on button");
    assert!(s.rect(way)[2] < 100.0, "as wide as its words: {:?}", s.rect(way));
    s.press(".goes-on button");
    s.until("it is taken", |s| s.all(".goes-on button").is_empty());
}

/// What Nova did by itself is one quiet line, and what it cannot mend one plain line with its button. `NOVA_PICTURES` keeps it.
#[test]
fn a_request_that_failed_is_one_plain_line_or_mended_with_a_quiet_one() {
    let mut s = Screen::new();
    s.say("full 62\nsay I added the receipt");
    s.until("the first answer", |s| s.all(".answer").len() == 1 && s.window.nova.desk.running().is_empty());
    s.say("refuse anew 400 tool_result without its tool_use\nsay It rounds up now");
    s.until("the second answer", |s| s.all(".answer").len() == 2 && s.window.nova.desk.running().is_empty());
    assert!(s.says(".talk").contains("started fresh with a summary."), "{}", s.says(".talk"));
    assert!(s.all(".goes-on button").is_empty(), "nobody has to help");
    s.run(600.0);
    s.shots("mended", &[(860.0, 700.0), (1440.0, 900.0)], 400.0);
    for (fails, says, button) in [
        ("401 OAuth token has expired for somebody@example.com", "Your Pretend sign-in expired.", "Sign in"),
        ("It broke at https://api.example.com/v1", "It broke at ***", "Retry"),
    ] {
        s.say(&format!("fail {fails}"));
        s.until(button, |s| s.each(".goes-on button").first().is_some_and(|it| it == button));
        assert!(s.says(".talk").contains(says) && !s.says(".ended").contains("example"), "{}", s.says(".talk"));
        s.run(600.0);
        // The reason and what helps belong together, and do not touch.
        let (why, ways) = (*s.all(".ended").last().unwrap(), s.all(".goes-on button")[0]);
        let (why, ways) = (s.rect(why), s.rect(ways));
        let between = ways[1] - (why[1] + why[3]);
        assert!((between - 12.0).abs() < 0.6, "{button}: {between}");
        s.shots(&button.replace(' ', "-").to_lowercase(), &[(860.0, 700.0), (1440.0, 900.0)], 400.0);
    }
}

/// The button leads to what helps, and the choice there is the last press.
#[test]
fn a_model_one_does_not_have_and_a_folder_that_is_gone_are_two_presses_from_going_on() {
    let mut s = Screen::new();
    s.say("fail There's an issue with the selected model (fine). It may not exist or you may not have access to it. Run /model to pick a different model.");
    s.until("the way on", |s| s.each(".goes-on button") == ["Choose another model"]);
    assert_eq!(s.says(".ended"), "Your plan doesn't include this model, or it's no longer available.");
    s.press(".goes-on button");
    s.until("the models", |s| !s.all(".model-one").is_empty());
    let other = s
        .all(".model-one")
        .into_iter()
        .find(|it| s.window.ui.text_content(*it).to_lowercase().contains("lost"))
        .expect("another one");
    s.press_with(other, PointerButton::Primary);
    s.until("it goes on", |s| s.all(".goes-on button").is_empty() && s.log().contains("Go on where you stopped."));
    s.run(400.0);
    assert!(s.all(".models").is_empty(), "and the list does not lie over the answer");

    // A path that is typed, or Enter at once: on top is a folder where one can work.
    for typed in [true, false] {
        let mut s = Screen::new();
        s.until("the engine", |s| s.window.nova.desk.nova().is_some());
        let disk = tempfile::tempdir().unwrap();
        let [shop, moved] = ["shop", "moved"].map(|it| disk.path().join(it));
        [&shop, &moved].into_iter().for_each(|it| std::fs::create_dir(it).unwrap());
        let thing = s.window.nova.here().unwrap();
        if !typed {
            crate::talk::projects::begin(&mut s.window.nova, thing, &moved);
            s.until("a second one", |s| s.window.nova.desk.projects().iter().any(|it| it.name == "moved"));
        }
        crate::talk::projects::begin(&mut s.window.nova, thing, &shop);
        s.run(200.0);
        s.say("say Open");
        s.until("an answer there", |s| s.says(".answer").contains("Open"));
        s.press("#new-tab");
        // Windows keeps a folder for as long as a program is in it, and an agent stays in its own for a while.
        s.window.nova.act(|d| d.delete(thing));
        s.until("the folder is gone", |_| std::fs::remove_dir(&shop).is_ok());
        s.say("say Paid");
        s.until("the way on", |s| s.each(".goes-on button") == ["Choose a folder"]);
        // The name says which. Where it lay is for the pointer.
        s.until("why", |s| !s.all(".ended").is_empty());
        for it in s.all(".ended") {
            assert_eq!(s.window.ui.text_content(it), "The folder shop no longer exists.");
            assert!(
                s.window
                    .ui
                    .attr(it, "title")
                    .and_then(|it| it.text())
                    .is_some_and(|it| it.contains(&*shop.to_string_lossy()))
            );
        }
        s.shots("folder-gone", &[(900.0, 700.0), (1440.0, 900.0)], 400.0);
        s.press(".goes-on button");
        s.until("the folders", |s| !s.all(".folders").is_empty());
        s.until("the disk said what is gone", |s| !s.says(".folders").contains("shop"));
        s.run(300.0);
        s.shots("folder-choose", &[(900.0, 700.0), (1440.0, 900.0)], 400.0);
        assert!(!s.says(".folders").contains("shop"), "nobody can work there: {}", s.says(".folders"));
        if typed {
            s.types(&moved.display().to_string());
            // The disk answers when it can, and Enter opens only what one sees.
            s.until("its line", |s| s.says(".folder-row.on .folder-name") == "moved");
        }
        s.key(Key::Enter, Modifiers::default());
        s.until("it is done there", |s| s.says(".answer").contains("Paid"));
    }
}

/// One button said "Send again" and the one under it "Send it again", and both did the same.
#[test]
fn a_message_that_was_not_sent_has_one_button_for_that() {
    let mut s = Screen::new();
    s.until("the engine and its agents", |s| s.window.nova.desk.nova().is_some() && !s.all(".box .model").is_empty());
    s.press(".box .model");
    s.until("the models", |s| !s.all(".model-one").is_empty());
    let broken = s
        .all(".model-one")
        .into_iter()
        .find(|it| s.window.ui.text_content(*it).to_lowercase().contains("broken"))
        .expect("the one that does not begin");
    s.press_with(broken, PointerButton::Primary);
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    s.say("say Paid");
    s.until("its card", |s| {
        let desk = &s.window.nova.desk;
        desk.needs()
            .iter()
            .filter_map(|it| desk.card(*it, None))
            .any(|it| it.answers.iter().any(|it| it.words == "Send again"))
    });
    s.run(300.0);
    s.shots("not-sent", &[(900.0, 700.0), (1440.0, 900.0)], 400.0);
    // Its row in the list says what is wrong, and is no button for that.
    let all = s
        .all("button:not(.what)")
        .into_iter()
        .map(|it| s.window.ui.text_content(it))
        .filter(|it| it.contains("again"))
        .collect::<Vec<_>>();
    assert_eq!(all, ["Send again"], "{}", s.text());
}

/// What sends it stands at the message, and what mends the cause under the turn that failed. Of one that went there and broke
/// later nothing stands at the message.
#[test]
fn what_mends_the_cause_is_the_only_other_button_of_a_message_that_was_not_sent() {
    let mut s = Screen::new();
    s.until("the engine and its agents", |s| s.window.nova.desk.nova().is_some() && !s.all(".box .model").is_empty());
    s.press(".box .model");
    s.until("the models", |s| !s.all(".model-one").is_empty());
    let all = s.all(".model-one");
    let broken = all.into_iter().find(|it| s.window.ui.text_content(*it).to_lowercase().contains("broken"));
    s.press_with(broken.expect("the one that does not begin"), PointerButton::Primary);
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    s.say("say Paid");
    s.until("what helps", |s| !s.all(".goes-on button").is_empty());
    assert_eq!(
        (s.each(".goes-on button"), s.each(".arrives button")),
        (vec!["Sign in".into()], vec!["Send again".into()])
    );

    let mut s = talk("fail It broke in the middle");
    s.until("what helps", |s| !s.all(".goes-on button").is_empty());
    assert_eq!((s.each(".goes-on button"), s.each(".arrives button").len()), (vec!["Retry".to_owned()], 0));
}

/// The pointer on the line gets its numbers, and a mark says where the agent makes room by itself. `NOVA_PICTURES` keeps it.
#[test]
fn the_line_of_the_context_answers_the_pointer_and_shows_where_it_compacts() {
    let mut s = talk("full 40\nwait");
    s.until("its context", |s| s.says(".says-context") == "Context40%" && !s.all(".edge-light").is_empty());
    let [line, mark] = [".edge", ".edge-shortens"].map(|it| s.rect(s.one(it)));
    assert!((mark[0] - line[0] - 0.8 * line[2]).abs() < 1.0, "{mark:?} on {line:?}");
    if std::env::var_os("NOVA_PICTURES").is_some() {
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        for n in 0..12 {
            s.shot(&format!("edge-{n}"));
            s.run(130.0);
        }
    }
    s.over_nothing();
    s.run(900.0);
    let line = s.one(".edge");
    s.over(line);
    s.run(1500.0);
    let mut layer = stencil_kit::TooltipLayer::default();
    assert!(layer.sync(&mut s.window.ui), "it has a hint");
    s.run(400.0);
    let says = s.says(".tooltip");
    assert_eq!(
        says,
        "Context 40%, 80k of 200k, compacts automatically at 80%. Instructions 2k, tools 6k, files 20k, messages 52k"
    );
}

/// For now: what the glass over a talk and questions look like.
#[test]
#[ignore = "for looking at"]
fn looks_of_the_glass() {
    let long = (1..=24).map(|n| format!("Part {n}. The till takes the order once now, and a second press while it is on its way does nothing, which is what the shop asked for in the letter of Monday. The old rows are read as before.")).collect::<Vec<_>>().join("\\n\\n");
    let start = |name: &str| format!("tool start {{\"words\": \"wait\", \"name\": \"{name}\"}}\n");
    for (name, ask) in [
        ("rest", String::new()),
        ("mates", format!("{}{}{}wait", start("Reads the till"), start("Checks the prices"), start("Writes the letter"))),
        ("choose", "choose Who gets the money back when a gift is returned? The giver: as the bank wants it, Who returns it: as a voucher, Nobody".into()),
        ("long", "choose How shall the old prices go over? Copy them once and keep the old table for a month: safest and it costs a little space, Move them now and drop the old table: done today but there is no way back, Leave them".into()),
        ("two", "choose Shall I send it now? Send it, Not yet".into()),
        ("ask", "ask rm -rf build/old && cargo build --release".into()),
    ] {
        let mut s = Screen::new();
        s.asks_first();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        if let Ok(look) = std::env::var("NOVA_LOOK") { s.window.ui.add_sheet("look", &look); }
        s.say(&format!("say {long}"));
        s.until("it rests", |s| s.says(".answer").contains("Part 24") && !s.window.nova.desk.paper(thing(s)).works);
        if !ask.is_empty() { s.say(&ask); }
        s.until("it stands", |s| match name {
            "rest" => true,
            "mates" => s.all(".waits-one").len() == 3,
            _ => !s.all(".question").is_empty(),
        });
        s.run(900.0);
        s.wheel(".talk-scroll", if name == "mates" { -520.0 } else { -330.0 });
        s.run(600.0);
        if name == "mates" {
            // Compare the two surfaces over the same words.
            assert!(s.all(".crew-glass, .over-view.open").is_empty());
            s.shot("g-mates-before");
            s.watch();
            // Each has a line in the talk, too.
            s.until("three helpers in the glass", |s| s.all(".crew-glass .helps").len() == 3);
            s.run(600.0);
        }
        s.shot(&format!("g-{name}"));
        if name == "mates" {
            let line = s.one(".session");
            s.over(line);
            s.run(1500.0);
            s.shot("g-card");
        }
    }
}

/// A real turn as a list: what it says, thinks, reads, runs again and again, and changes.
fn long_turn(rounds: usize) -> String {
    let mut all = String::from("think Where is it?\n");
    let says = [
        "I will look at where the order is sent first.",
        "The tests call it twice. Let me check the reader before I change it.",
        "Now I'll count a press once.",
        "Let me try it on a phone.",
        "Now let me run all tests.",
    ];
    for n in 0..rounds {
        all += &format!(
            "say {}\n",
            if n < says.len() { says[n].to_owned() } else { format!("Let me go through part {n}.") }
        );
        all += &format!("read src/a{n}.ts\nread src/b{n}.ts\nread src/c{n}.ts\nthink Hm.\n");
        all += &format!("ran rg \"charge(\" src/{n} => 6 places\nran npm test => 2 failed\nran npm test => 2 failed\n");
        all += if n == 3 { "ran adb install app => 1 failed\n" } else { "" };
        all += &format!("edit src/pay{n}.ts one\\ntwo\\nthree\nran npm test => {} passed\n", 14 + n);
    }
    all + "say A second tap is ignored now, so nobody pays twice."
}

/// "Probably the messiest thing I have ever seen": 42 steps in one flat list. Opened it is one line for each thing that it
/// set out to do. The last ones that changed something stand open, and a press opens or shuts one and nothing else.
#[test]
fn a_turn_that_is_opened_shows_its_chapters_and_a_press_opens_one() {
    let mut s = talk(&long_turn(5));
    s.until("it rests", |s| {
        s.all(".answer").last().is_some_and(|it| s.window.ui.text_content(*it).contains("A second tap"))
            && !s.window.nova.desk.paper(thing(s)).works
    });
    comes_back(&mut s);
    // There is room for three lines of what is opened under each of them.
    s.window.ui.set_viewport(1440.0, 1000.0, 1.0);
    s.run(100.0);
    let lines = |s: &Screen| s.each(".told-chapter");
    let open = |s: &Screen| {
        s.all(".told-chapter").into_iter().map(|it| s.window.ui.matches(it, "[aria-expanded=true]")).collect::<Vec<_>>()
    };
    s.press(".took");
    s.run(400.0);
    let chapters = lines(&s);
    assert_eq!(chapters.len(), 5, "{chapters:#?}");
    // In the words that stood there while it worked (#755, number 182).
    let names = [
        "I will look at where the order is sent first.",
        "The tests call it twice. Let me check the reader before I change it.",
        "Now I'll count a press once.",
        "Let me try it on a phone.",
        "Now let me run all tests.",
    ];
    assert!(chapters.iter().zip(names).all(|(is, name)| is.starts_with(name)), "{chapters:#?}");
    // What failed and was never put right has a cross, and says so.
    assert_eq!(
        s.all(".told-chapter.wrong").into_iter().map(|it| s.window.ui.text_content(it)).collect::<Vec<_>>(),
        ["Let me try it on a phone.1 failed"]
    );
    let whole = s.says(".talk-row:not(.row-mine)");
    assert!(!whole.contains("npm") && !whole.contains("rg "), "{whole}");
    assert_eq!(open(&s), [false; 5], "each part is shut until one opens it (99, #743)");
    // Each is 30 high and the press does not move what was pressed.
    for at in [1, 1, 0] {
        let line = s.all(".told-chapter")[at];
        let (was, before) = (s.rect(line), open(&s));
        assert_eq!(was[3], 30.0);
        s.press_with(line, PointerButton::Primary);
        s.run(400.0);
        assert_eq!(
            s.rect(line)[1],
            was[1],
            "it stays under the pointer: {was:?}, {at}, box {:?}",
            s.rect(s.one(".dock"))
        );
        let turned: Vec<_> = (0..5).filter(|it| open(&s)[*it] != before[*it]).collect();
        assert_eq!(turned, [at], "that one and no other");
    }
    opens_parts(&mut s);
    // In each the lines of its steps, as they stood there while it worked, and three of a kind in a row in one (#755, number 182).
    let steps = s.each(".told-does");
    let of = |it: &str| steps.iter().filter(|says| says.starts_with(it)).count();
    assert_eq!((of("Edit pay"), of("Run tests"), of("Search the project")), (5, 15, 5), "{steps:?}");
    assert_eq!(s.each(".told-quiet"), ["Read 3 files"; 5]);
    assert!(steps.iter().any(|it| it.ends_with("15 passed")), "{steps:?}");
    assert_eq!(s.says(".talk-row:not(.row-mine)").matches("The tests call it twice.").count(), 1);
    assert_eq!(s.says(".talk-row:not(.row-mine)").matches("Let me check").count(), 1, "its name says it");
    // One comes back and it is still open; closing the head closes all.
    s.wheel(".talk-scroll", -100_000.0);
    s.run(300.0);
    s.press(".took");
    s.run(300.0);
    assert!(s.all(".told-chapter").is_empty());
    s.press(".took");
    s.run(300.0);
    assert_eq!(lines(&s), chapters);
}

/// For looking at, also with today's code: a turn of 120 steps, opened, and one chapter of it.
#[test]
#[ignore = "for looking at"]
fn pictures_of_an_opened_turn() {
    let mut s = talk(&long_turn(12));
    s.until("it rests", |s| {
        s.all(".answer").last().is_some_and(|it| s.window.ui.text_content(*it).contains("A second tap"))
            && !s.window.nova.desk.paper(thing(s)).works
    });
    comes_back(&mut s);
    s.press(".took");
    s.run(400.0);
    for (name, press) in [("opened", None), ("chapter", Some(".told-chapter")), ("step", Some(".told-quiet"))] {
        if let Some(what) = press {
            let line = s.all(&format!("{what}[aria-expanded=\"false\"]"))[0];
            s.press_with(line, PointerButton::Primary);
            s.run(400.0);
        }
        for wide in [1440.0, 900.0, 390.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(300.0);
            s.wheel(".talk-scroll", -100_000.0);
            s.run(300.0);
            s.shot(&format!("{name}-{wide}"));
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(200.0);
    }
}

/// What a real program sent in one recorded turn, as the talk has it. Only for looking at: the drivers read it with more care.
fn recorded(name: &str) -> Vec<Body> {
    use nova_model::{CallState, Changes};
    let text = std::fs::read_to_string(format!("../crates/nova-agents/tests/seen/{name}.jsonl")).unwrap();
    let string = |it: &serde_json::Value| it.as_str().unwrap_or_default().to_owned();
    let call =
        |tool, target: String| Call { tool, target, state: CallState::Done, took: Some(1_200), ..Call::default() };
    let (mut all, mut ids) = (vec![], std::collections::HashMap::new());
    for line in text.lines().filter_map(|it| serde_json::from_str::<serde_json::Value>(it).ok()) {
        let item = &line["params"]["item"];
        match line["method"].as_str().filter(|it| *it == "item/completed").and(item["type"].as_str()) {
            Some("reasoning") => all.push(Body::Thought {
                text: item["summary"][0].as_str().unwrap_or_default().into(),
                took: Some(1_000),
            }),
            Some("agentMessage") => all.push(Body::Words { text: string(&item["text"]), done: true }),
            Some("fileChange") => {
                let (path, diff) = (string(&item["changes"][0]["path"]), string(&item["changes"][0]["diff"]));
                let lines = |sign| diff.lines().filter(|it| it.starts_with(sign)).count() as u32;
                all.push(Body::Call(Call {
                    changes: Some(Changes { files: 1, added: lines('+'), removed: lines('-') }),
                    out: diff.clone(),
                    ..call(Tool::Write, path)
                }));
            }
            _ => {}
        }
        if !line["parent_tool_use_id"].is_null() {
            continue;
        }
        for it in line["message"]["content"].as_array().into_iter().flatten() {
            match it["type"].as_str() {
                Some("thinking") => all.push(Body::Thought { text: string(&it["thinking"]), took: Some(3_000) }),
                Some("text") if line["type"] == "assistant" => {
                    all.push(Body::Words { text: string(&it["text"]), done: true })
                }
                Some("tool_use") => {
                    ids.insert(string(&it["id"]), all.len());
                    let of = |key: &str| string(&it["input"][key]);
                    all.push(Body::Call(match it["name"].as_str() {
                        Some("Read") => call(Tool::Read, of("file_path")),
                        Some("Edit") => Call {
                            changes: Some(Changes { files: 1, added: 2, removed: 1 }),
                            ..call(Tool::Write, of("file_path"))
                        },
                        Some("Agent") => call(Tool::Agent, of("description")),
                        _ => call(Tool::Run, of("command")),
                    }));
                }
                Some("tool_result") => {
                    if let Some(Body::Call(call)) = ids.get(&string(&it["tool_use_id"])).and_then(|at| all.get_mut(*at))
                    {
                        call.out =
                            it["content"].as_str().or(it["content"][0]["text"].as_str()).unwrap_or_default().into();
                    }
                }
                _ => {}
            }
        }
    }
    all.push(Body::Ended(Ended { why: Why::Done, took: 94_000, ..Ended::default() }));
    all
}

/// These are the items of the talk, in one turn that is over and opened.
fn opens_a_turn(s: &mut Screen, all: Vec<Body>) {
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let (thing, run, start) = (thing(s), Some(nova_model::RunId::new()), crate::nova::now() - 100_000);
    let items = all
        .into_iter()
        .zip(1..)
        .map(|(body, n)| Item { id: ItemId::new(), thing, n, rev: 50, at: start + n as i64, run, stands: None, body })
        .collect();
    s.window
        .nova
        .act(|d| d.hear(nova_desk::HERE, Down::Items { thing, rev: 50, items, older: Some(false), anew: true }));
    s.run(400.0);
    comes_back(s);
    s.press(".took");
    s.run(400.0);
    // The part with the pictures, which is shut like all of them (99, #743).
    if let Some(it) = s.all(".told-chapter").get(1).copied() {
        s.press_with(it, PointerButton::Primary);
        s.run(400.0);
    }
}

/// What one looked at and what failed, in a turn that is over.
fn looked_and_failed(s: &Screen, pictures: usize) -> Vec<Body> {
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let ran = |target: &str, state, result: &str, out: &str| {
        Body::Call(Call {
            tool: Tool::Run,
            target: target.into(),
            state,
            result: result.into(),
            out: out.into(),
            ..Call::default()
        })
    };
    let names = [
        "The till before the tap",
        "Charged twice",
        "The list of the day",
        "The list after it",
        "The till on a phone that is held sideways",
    ];
    let look = |n: usize| {
        let picture = page_png(
            s,
            &format!("look{n}.png"),
            [[240, 240, 240, 255], [200, 220, 250, 255], [250, 225, 200, 255]][n % 3],
        );
        Body::Did(Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: What::Looked,
            thing: None,
            name: names[n % names.len()].into(),
            no: None,
            picture: Some(picture),
            set: None,
            said: None,
        })
    };
    let failed = "src/pay.ts:41:9 error TS2345: Argument of type 'string' is not assignable to parameter of type 'number' of the till\nFound 1 error.\nnpm ERR! code 1";
    let mut all = vec![
        words("Let me build it."),
        ran("npm run build", nova_model::CallState::Failed, "exit 1", &format!("> build\n{failed}")),
        ran("rg \"charge(\" src", nova_model::CallState::Done, "6 matches", "a"),
        words("Let me look at the page."),
    ];
    all.extend((0..pictures).map(look));
    all.extend([
        words("Now I'll count a press once."),
        ran("npm test", nova_model::CallState::Done, "14 passed", "14 passed"),
        words("It is charged once now."),
    ]);
    all.push(Body::Ended(Ended { why: Why::Done, took: 94_000, ..Ended::default() }));
    all
}

/// The owner saw grey boxes for a moment. A picture that is still read has its place, and nothing stands in it. When it comes
/// nothing moves. One that cannot be read is none.
#[test]
fn a_picture_that_is_still_read_is_only_its_place() {
    let mut s = Screen::new();
    let all = looked_and_failed(&s, 5);
    let path = |s: &Screen, n: usize| s.window.nova.data.join(format!("look{n}.png")).to_string_lossy().into_owned();
    let (slow, broken) = (path(&s, 3), path(&s, 4));
    std::fs::write(&broken, "no picture").unwrap();
    super::sees::takes_long(&mut s.window.nova, &slow);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    opens_a_turn(&mut s, all);
    let says = |s: &Screen| s.all(".seen-says").into_iter().map(|it| s.window.ui.text_content(it)).collect::<Vec<_>>();
    s.until("the broken one is gone", |s| says(s) == ["Charged twice", "The list of the day", "The list after it"]);
    s.until("the others", |s| {
        s.all(".seen-stage").into_iter().filter(|it| super::sees::drawn(&s.window.ui, *it).is_some()).count() == 2
    });
    let pane = s.all(".seen-pane")[2];
    let (at, answer) = (s.rect(pane), *s.all(".answer").last().unwrap());
    let below = s.rect(answer);
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let shows = |s: &mut Screen, renderer: &mut _| {
        let image = crate::tests::drawn(&mut s.window.ui, &gpu, renderer);
        crate::tests::dots(&image, at).into_iter().map(|it| it.0).collect::<std::collections::HashSet<_>>().len()
    };
    assert_eq!(shows(&mut s, &mut renderer), 1, "nothing but the ground");
    super::sees::forgets(&mut s.window.nova);
    // Its row is drawn again.
    for _ in 0..2 {
        s.press(".seen-strip .more-steps");
        s.run(300.0);
    }
    s.until("it is read", |s| super::sees::drawn(&s.window.ui, s.all(".seen-stage")[2]).is_some());
    assert!(shows(&mut s, &mut renderer) > 1);
    assert_eq!(
        (s.rect(s.all(".seen-pane")[2]), s.rect(*s.all(".answer").last().unwrap())),
        (at, below),
        "nothing moves"
    );
}

/// Its read ends when nothing else moves, or while its row is folded. No place waits for good.
#[test]
fn a_picture_that_was_read_late_comes_and_a_broken_one_goes() {
    let mut s = Screen::new();
    let all = looked_and_failed(&s, 5);
    let [first, slow, broken] =
        [0, 3, 4].map(|n| s.window.nova.data.join(format!("look{n}.png")).to_string_lossy().into_owned());
    for path in [&first, &slow, &broken] {
        super::sees::takes_long(&mut s.window.nova, path);
    }
    let read = |path: &str| Some(crate::files::Seen::read(std::path::Path::new(path), 320).unwrap());
    let drawn = |s: &Screen| {
        s.all(".seen-stage").into_iter().map(|it| super::sees::drawn(&s.window.ui, it).is_some()).collect::<Vec<_>>()
    };
    opens_a_turn(&mut s, all);
    s.until("the first of three", |s| drawn(s) == [true, false, false]);
    s.run(1_000.0);
    super::sees::was_read(&mut s.window.nova, (slow.clone(), 1), read(&slow));
    s.until("the late one", |s| drawn(s) == [true, true, false]);
    // This one ends while its place is folded away.
    s.press(".seen-strip .more-steps");
    s.until("all five", |s| drawn(s) == [false, true, true, true, false]);
    s.press(".seen-strip .more-steps");
    s.run(300.0);
    super::sees::was_read(&mut s.window.nova, (first.clone(), 1), read(&first));
    s.run(300.0);
    s.press(".seen-strip .more-steps");
    s.until("it was read meanwhile", |s| drawn(s) == [true, true, true, true, false]);
    s.press(".seen-strip .more-steps");
    s.run(1_000.0);
    super::sees::was_read(&mut s.window.nova, (broken, 1), None);
    s.until("the broken one is gone", |s| drawn(s) == [true, true, true]);
}

/// What stands there is with the graphics. Nova's own copy, for who goes to and fro, goes after a while, and then the file is
/// read again.
#[test]
fn a_picture_that_an_agent_looked_at_stands_there_without_a_copy_of_it() {
    use super::sees::copies;
    let mut s = Screen::new();
    let all = looked_and_failed(&s, 5);
    opens_a_turn(&mut s, all);
    let drawn = |s: &Screen| {
        let whole = |it: &_| super::sees::drawn(&s.window.ui, *it).is_some_and(|it| !it.starts_with("a tiny "));
        s.all(".seen-stage").into_iter().filter(whole).count()
    };
    s.until("the last three", |s| drawn(s) == 3);
    assert_eq!(copies(&s.window.nova).len(), 3);
    s.jump(crate::lately::STAYS + 1.0);
    assert_eq!((drawn(&s), copies(&s.window.nova).len()), (3, 0));
    for again in 0..2 {
        s.press(".seen-strip .more-steps");
        s.until("all five", |s| drawn(s) == 5);
        s.press(".seen-strip .more-steps");
        s.run(1_000.0);
        assert!(!copies(&s.window.nova).is_empty(), "{again}: who goes to and fro reads nothing twice");
        s.jump(crate::lately::STAYS + 1.0);
        assert_eq!((drawn(&s), copies(&s.window.nova).len()), (3, 0), "{again}");
    }
}

/// Each look that had once been the newest stayed in memory as large as it stood there: 32 MB in a window with an agent that
/// goes through pages, and nobody sees one of them large again.
#[test]
fn of_an_agent_that_goes_through_pages_only_the_last_looks_stay_in_memory() {
    use super::sees::{copies, drawn};
    let mut s = talk("say I look into it.\nwait");
    s.until("words", |s| s.says(".answer").contains("I look into it."));
    s.window.ui.set_viewport(890.0, 900.0, 1.0);
    let all: Vec<_> = (0..8).map(|n| page_png(&s, &format!("look{n}.png"), [240, 240, 240 - n, 255])).collect();
    for n in 1..=all.len() {
        looks_at(&mut s, "Orders", &all[..n].iter().map(String::as_str).collect::<Vec<_>>());
        s.until("the newest stands there large", |s| {
            let stage = s.all(".seen-shot .seen-stage").pop();
            stage
                .and_then(|it| drawn(&s.window.ui, it))
                .is_some_and(|it| it.starts_with("large") && it.ends_with(&all[n - 1]))
        });
    }
    let weigh: u32 = copies(&s.window.nova).iter().map(|[wide, high]| wide * high * 4).sum();
    assert!((4_000_000..13_000_000).contains(&weigh), "{weigh} bytes of what it looked at");
}

/// The one of a whole screen had half the dots that its place has, one of a long page a fifth, and one that rested as many as
/// if it still stood there large.
#[test]
fn a_look_has_as_many_dots_as_its_place() {
    use super::sees::copies;
    let mut s = talk("say I look into it.\nwait");
    s.until("words", |s| s.says(".answer").contains("I look into it."));
    let (t, dot) = (thing(&s), stencil_ui::color::Rgba8([240, 240, 240, 255]));
    s.window.ui.set_viewport(890.0, 900.0, 1.0);
    let [screen, long] = [("screen.png", 2_880, 1_800), ("long.png", 1_280, 4_000)].map(|(name, wide, high)| {
        let path = s.window.nova.data.join(name);
        stencil_image::write_png(&path, wide, high, &vec![dot; (wide * high) as usize]).unwrap();
        path.to_string_lossy().into_owned()
    });
    looks_at(&mut s, "Orders", &[&screen]);
    s.until("a whole screen", |s| copies(&s.window.nova) == [[1_600, 1_000]]);
    looks_at(&mut s, "Orders", &[&screen, &long]);
    s.until("a long page", |s| copies(&s.window.nova).contains(&[1_280, 800]));
    let stage = s.one(".seen-shot .seen-stage");
    let large = super::sees::drawn(&s.window.ui, stage);
    s.window.nova.act(|d| d.stop(t));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    looks_at(&mut s, "Orders", &[&screen, &long]);
    s.until("a small one", |s| !s.all(".sees-small").is_empty() && copies(&s.window.nova).contains(&[528, 330]));
    s.run(300.0);
    let stage = s.one(".seen-shot .seen-stage");
    assert_eq!(s.rect(stage)[2..], [240.0, 150.0], "a tile is larger");
    let small = super::sees::drawn(&s.window.ui, stage);
    assert!(small.is_some() && small != large, "the large one goes from its place");
}

/// The pictures of the last chapter that has some stand under it at once, three beside each other and 74 high. A press on
/// one opens it large. A command that failed says how, and its last three lines under it.
#[test]
fn an_opened_turn_shows_its_pictures_and_why_a_command_failed() {
    let mut s = Screen::new();
    let all = looked_and_failed(&s, 5);
    opens_a_turn(&mut s, all);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    let tiles = |s: &mut Screen| s.all(".seen-pane").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>();
    let three = tiles(&mut s);
    assert_eq!(three.len(), 3);
    assert!(three.iter().all(|it| it[3] == 74.0 && it[1] == three[0][1] && it[2] == three[0][2]), "{three:?}");
    assert!(three[0][0] < three[1][0] && three[1][0] < three[2][0], "{three:?}");
    let says = |s: &Screen| s.all(".seen-says").into_iter().map(|it| s.window.ui.text_content(it)).collect::<Vec<_>>();
    assert_eq!(says(&s), ["The list of the day", "The list after it", "The till on a phone that is held sideways"]);
    let ends: Vec<_> = s.all(".seen-says").into_iter().map(|it| s.rect(it)).collect();
    assert!(ends.windows(2).all(|it| it[0][0] + it[0][2] < it[1][0]), "no name runs into the next: {ends:?}");
    // Shut, its chapter says how many there are. Open again they are where they were, and those before them are one press away.
    let chapter = s.all(".told-chapter")[1];
    s.press_with(chapter, PointerButton::Primary);
    s.run(300.0);
    assert!(
        s.window.ui.text_content(chapter).ends_with("5 images") && tiles(&mut s).is_empty(),
        "{} {:?}",
        s.text(),
        tiles(&mut s)
    );
    s.press_with(chapter, PointerButton::Primary);
    s.run(300.0);
    assert_eq!(tiles(&mut s), three);
    s.press(".seen-strip .more-steps");
    s.run(300.0);
    assert_eq!((says(&s).len(), says(&s)[0].as_str()), (5, "The till before the tap"));
    // Why it failed, and no line runs over the edge.
    let build = s.all(".told-chapter")[0];
    assert!(s.window.ui.has_class(build, "wrong") && s.window.ui.text_content(build).ends_with("1 failed"));
    s.press_with(build, PointerButton::Primary);
    s.run(300.0);
    // It says so where it stood while it worked, with why under it.
    assert_eq!(s.all(".told-now .told-cross").len(), 1);
    let last = s.each(".told-says pre");
    assert_eq!(last.last().map(String::as_str), Some("npm ERR! code 1"), "{last:?}");
    assert_eq!(s.each(".told-does .told-wrong"), ["exit 1"]);
    assert!(s.rect(s.one(".told-says"))[2] <= 860.0);
    // Large: it opens beside the session.
    let tile = s.all(".seen-tile")[0];
    s.press_with(tile, PointerButton::Primary);
    s.until("the picture beside it", |s| s.window.nova.desk.tab().is_some_and(|it| it.panes().len() > 1));
}

/// For looking at.
#[test]
#[ignore = "for looking at"]
fn pictures_of_what_was_looked_at() {
    for many in [1, 5] {
        let mut s = Screen::new();
        let all = looked_and_failed(&s, many);
        opens_a_turn(&mut s, all);
        for wide in [1440.0, 900.0, 390.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(600.0);
            s.still(&format!("looked-{many}-{wide}"));
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(600.0);
        for at in 0..3 {
            let line = s.all(".told-chapter")[at];
            s.press_with(line, PointerButton::Primary);
            s.run(300.0);
        }
        s.run(600.0);
        s.still(&format!("looked-{many}-open"));
    }
}

/// One turn of an hour, made up: 60 steps with thoughts between them, two commands that run on behind, three helpers, a
/// question, an error that was mended, and four things that came of it. `until`: so much of it is there.
fn hour(s: &mut Screen, ago: i64, until: Option<usize>) {
    let asks = "The till charges twice when one taps fast. Find out why, mend it, look at the other tills too, and show me the page and a short report.";
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let (thing, run, start) = (thing(s), Some(nova_model::RunId::new()), crate::nova::now() - 3_600_000 - ago);
    s.window.nova.act(|d| d.rename(thing, "The till charges twice"));
    s.until("it has its name", |s| {
        s.window.nova.desk.thing(thing).is_some_and(|it| it.name == "The till charges twice")
    });
    s.run(300.0);
    let folder = std::env::temp_dir().join(format!("nova-hour-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = |name: &str, holds: &str| {
        let at = folder.join(name);
        std::fs::write(&at, holds).unwrap();
        nova_model::files::file_url(&at.to_string_lossy())
    };
    let words = |text: &str| Body::Words { text: text.into(), done: true };
    let think = |text: &str, took: i64| Body::Thought { text: text.into(), took: Some(took) };
    let call = |tool, target: &str, result: &str, took: i64| Call {
        tool,
        target: target.into(),
        result: result.into(),
        state: nova_model::CallState::Done,
        took: Some(took),
        ..Call::default()
    };
    let read = |target: &str| Body::Call(call(Tool::Read, target, "", 300));
    let search = |target: &str, many: &str| Body::Call(call(Tool::Search, target, many, 400));
    let ran = |target: &str, result: &str, took| {
        Body::Call(Call { out: format!("> {target}\n{result}"), ..call(Tool::Run, target, result, took) })
    };
    let wrote = |target: &str, added, removed| {
        Body::Call(Call {
            changes: Some(nova_model::Changes { added, removed, ..Default::default() }),
            ..call(Tool::Write, target, "", 200)
        })
    };
    let failed = |target: &str, out: &str| {
        Body::Call(Call {
            state: nova_model::CallState::Failed,
            out: out.into(),
            ..call(Tool::Run, target, "exit 1", 9_000)
        })
    };
    let behind = |target: &str| {
        Body::Call(Call {
            behind: true,
            state: nova_model::CallState::Running,
            took: None,
            out: format!("> {target}\nready"),
            ..call(Tool::Run, target, "", 0)
        })
    };
    let who = ["Checks the till at the door", "Checks the till in the garden", "Checks the web shop"]
        .map(|it| (nova_model::ThingId::new(), it));
    let asked = who.each_ref().map(|_| ItemId::new());
    let answer = |n: usize| {
        Body::Said(Said {
            by: Who::Agent(thing),
            text: format!("{} is done.", who[n].1),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![nova_model::Answered {
                to: asked[n],
                from: who[n].0,
                last: None,
                why: Some(Why::Done),
                line: "One tap, one charge. It uses the same button.".into(),
            }],
            left_out: false,
            chosen: vec![],
        })
    };
    let helper = |n: usize| {
        let (id, name) = who[n];
        Body::Did(Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: What::Helper,
            thing: Some(id),
            name: name.into(),
            no: None,
            picture: None,
            set: None,
            said: Some(nova_model::Sending {
                id: asked[n],
                line: format!("Look whether a fast second tap charges twice. {name}, and only that."),
                waits: until.is_some() && n != 1,
            }),
        })
    };
    let looked = |name: &str, n: usize| {
        Body::Did(Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: What::Looked,
            thing: None,
            name: name.into(),
            no: None,
            picture: Some(page_png(
                s,
                &format!("hour{n}.png"),
                [[240, 240, 240, 255], [200, 220, 250, 255], [250, 225, 200, 255]][n % 3],
            )),
            set: None,
            said: None,
        })
    };
    let choice = |label: &str, note: &str| nova_model::Choice { label: label.into(), note: note.into() };
    let ask = Body::Ask(Ask {
        id: AskId::new(),
        kind: AskKind::Choice {
            options: vec![
                choice("Lock the button", "Until the bank has answered"),
                choice("Count one tap", "Drop the second one"),
            ],
            many: false,
            free: true,
        },
        text: "Which way shall I mend it?".into(),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: nova_model::Wants::Word,
        state: AskState::Answered(nova_model::Answer::Picked(vec![0])),
    });
    let page = file("checkout.html", "<!doctype html><h1>Checkout</h1><p>Your basket: 3 things, 24.90</p>");
    let report = file(
        "report.md",
        "# Why the till charged twice\n\nA second tap came before the bank had answered.\n\n- Mended in pay.ts\n- The other tills are right\n",
    );
    let table = file("charges.csv", "day,charged twice\nMonday,4\nTuesday,7\nWednesday,0\n");
    let mut all = vec![
        Body::Said(Said {
            by: Who::Me,
            text: asks.into(),
            files: vec![],
            pick: None,
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        }),
        think("**Looking for the charge**\n\nThe charge must be made somewhere in the page of the till.", 8_000),
        words("I'll look for the place where it charges."),
        search("charge(", "6 places"),
        read("src/pay.ts"),
        read("src/cart.ts"),
        read("src/till/button.tsx"),
        read("src/bank/client.ts"),
        search("onPress", "14 places"),
        think("**The button does not wait**\n\nIt calls pay() and stays as it is.", 21_000),
        words("The button can be pressed again before the bank has answered. I start the page and try it."),
        behind("npm run dev"),
        behind("npm run types -- --watch"),
        looked("The till before the tap", 0),
        looked("Charged twice", 1),
        ran("curl -s localhost:3000/api/charges", "2 charges", 600),
        think("**Two ways to mend it**\n\nEither the button is locked or the second tap is dropped.", 34_000),
        ask,
        words("Three helpers look at the other tills while I mend this one."),
        helper(0),
        helper(1),
        helper(2),
        think("**A lock that opens again**\n\nAlso when the bank says no.", 17_000),
        words("Now I lock the button until the bank has answered."),
        read("src/till/state.ts"),
        wrote("src/till/state.ts", 12, 2),
        wrote("src/till/button.tsx", 9, 4),
        wrote("src/pay.ts", 21, 3),
        ran("npm run types", "0 errors", 6_000),
        failed(
            "npm test -- pay",
            "src/pay.test.ts\n  charges once\n    expected 1, got 2\n    at pay.test.ts:41\n1 failed, 13 passed",
        ),
        think(
            "**The test taps faster than the state changes**\n\nSo the lock has to be there at once, not after the next picture.",
            41_000,
        ),
        words("One test still charges twice: the lock comes one picture too late. I set it at once."),
        read("src/pay.test.ts"),
        read("src/till/lock.ts"),
        wrote("src/till/lock.ts", 18, 0),
        wrote("src/pay.ts", 6, 9),
        ran("npm test -- pay", "14 passed", 9_000),
        answer(1),
        words("It is charged once now. Next the whole shop."),
    ];
    for n in 0..9 {
        all.push(read(&format!("src/shop/page{n}.tsx")));
        if n % 3 == 0 {
            all.push(ran(&format!("npm test -- shop/page{n}"), "8 passed", 4_000));
        }
        if n % 4 == 1 {
            all.push(wrote(&format!("src/shop/page{n}.tsx"), 3, 3));
        }
    }
    all.extend([
        think("**All pages use the same button**\n\nSo they are right as well.", 12_000),
        words("I try it on the page and on a phone."),
        looked("One tap", 2),
        looked("Two fast taps", 0),
        looked("On a phone", 1),
        ran("curl -s localhost:3000/api/charges", "1 charge", 500),
        words("Last the report and the numbers of the week."),
        read("data/charges.json"),
        wrote("report.md", 24, 0),
        wrote("charges.csv", 8, 0),
        answer(0),
        answer(2),
        wrote("checkout.html", 40, 0),
        ran("npm test", "212 passed", 48_000),
        ran("npm run lint", "", 7_000),
        ran("git diff --stat", "9 files", 100),
    ]);
    let whole = all.len();
    if let Some(until) = until {
        all.truncate(until);
        if let Some(Body::Call(it)) = all.last_mut() {
            (it.state, it.took, it.result) = (nova_model::CallState::Running, None, String::new());
        }
    } else {
        all.push(words("A second tap came before the bank had answered, so the till charged twice. The button is locked now from the first tap until the bank says yes or no.\n\n- **The other tills** are right: all of them use the same button.\n- **Tests:** 212 passed, one of them new. It taps twice within a picture.\n- The two commands still run: the page on port 3000 and the check of the types.\n\nThe report has the charges of the week. On Tuesday seven people paid twice: they should get their money back."));
        all.push(Body::Ended(Ended {
            why: Why::Done,
            took: 3_600_000,
            made: vec!["http://localhost:3000/".into(), page, report, table],
            ..Ended::default()
        }));
    }
    let part = 3_600_000 / whole as i64;
    let model = s.window.nova.desk.thing(thing).unwrap().clone();
    let works = Mark::Working { work: Work::Run };
    let rows = who.iter().enumerate().map(|(n, (id, name))| {
        let over = until.is_none() || n == 1;
        nova_model::Row::Thing(nova_model::Thing {
            id: *id,
            rev: 1 << 40,
            name: (*name).into(),
            from: Some(thing),
            mark: if over { Mark::Idle } else { works },
            line: if over { "One tap, one charge" } else { "Running npm test" }.into(),
            made: start + 20 * part,
            touched: start + 40 * part,
            ..model.clone()
        })
    });
    let mut rows: Vec<_> = rows.collect();
    rows.push(nova_model::Row::Thing(nova_model::Thing {
        rev: 1 << 40,
        name: "The till charges twice".into(),
        mark: if until.is_some() { works } else { Mark::Idle },
        touched: start + 3_600_000,
        line: String::new(),
        ..model
    }));
    let items = all
        .into_iter()
        .zip(1..)
        .map(|(body, n)| Item {
            id: if let Body::Ask(ask) = &body { ItemId(ask.id.0) } else { ItemId::new() },
            thing,
            n,
            rev: 701,
            at: start + n as i64 * part,
            run,
            stands: None,
            body,
        })
        .collect();
    s.window.nova.act(|d| {
        d.hear(nova_desk::HERE, Down::Rows { rev: 1 << 40, rows, anew: false });
        d.hear(nova_desk::HERE, Down::Items { thing, rev: 701, items, older: Some(false), anew: true });
    });
    s.run(600.0);
    let it = s.window.nova.desk.thing(thing).unwrap();
    assert_eq!((it.rev, it.mark), (1 << 40, if until.is_some() { works } else { Mark::Idle }));
}

/// The line says what the session does, and that it only waits for those who help.
#[test]
fn the_line_says_what_it_does_or_that_it_waits_for_who_helps() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(900.0, 900.0, 1.0);
    hour(&mut s, 0, Some(60));
    assert_eq!((s.says(".talk-says"), s.all(".crew-glass .helps").len()), ("Waiting for 2 helpers".into(), 0));
    let run =
        Call { tool: Tool::Run, target: "npm test".into(), state: nova_model::CallState::Running, ..Call::default() };
    let new = Item {
        id: ItemId::new(),
        thing: thing(&s),
        n: 61,
        rev: 702,
        at: crate::nova::now(),
        run: None,
        stands: None,
        body: Body::Call(run),
    };
    s.window.nova.act(|d| {
        d.hear(nova_desk::HERE, Down::Items { thing: new.thing, rev: 702, items: vec![new], older: None, anew: false })
    });
    s.run(400.0);
    // Its row says what runs now, the line that it works (#755, number 182), and nothing over the box says what it said before that (LEAD, 31 December, #747).
    assert_eq!(s.each(".told-now:not(.bye) .told-what").last().map(String::as_str), Some("Run tests"));
    assert_eq!(s.says(".talk-says"), "Working");
}

/// Sixty minutes of one command: the line says what, since when, and for how long it has printed nothing. A command behind has
/// the same in its menu.
#[test]
fn a_command_that_runs_for_an_hour_says_when_it_last_printed() {
    let min = 60_000;
    for (name, ago, quiet) in [("prints", 1, ""), ("quiet", 6, "No activity for 6 min")] {
        let mut s = talk("say I build it.\nwait");
        s.window.ui.set_viewport(900.0, 700.0, 2.0);
        s.until("words", |s| s.says(".answer").contains("I build it."));
        let now = crate::nova::now();
        let run = |target: &str, behind| {
            Body::Call(Call {
                tool: Tool::Run,
                target: target.into(),
                state: nova_model::CallState::Running,
                out: "one".into(),
                said: Some(now - ago * min),
                behind,
                ..Call::default()
            })
        };
        let thing = thing(&s);
        let items = (50..)
            .zip([run("npm run import", true), run("cargo build --release", false)])
            .map(|(n, body)| Item {
                id: ItemId::new(),
                thing,
                n,
                rev: 701,
                at: now - 60 * min,
                run: None,
                stands: None,
                body,
            })
            .collect();
        s.window
            .nova
            .act(|d| d.hear(nova_desk::HERE, Down::Items { thing, rev: 701, items, older: None, anew: false }));
        s.run(400.0);
        assert_eq!(
            (s.says(".talk-says"), s.says(".talk-since"), s.says(".talk-quiet")),
            // For as long as all of it. What runs says its row (#755, number 182).
            ("Working".into(), "1 h".into(), quiet.into())
        );
        assert_eq!(
            s.each(".told-now .told-what"),
            ["npm run import", "Build the project"],
            "each by its name, or as it is"
        );
        s.still(&format!("command-{name}"));
        s.press("[id^=runs-on-]");
        s.run(300.0);
        // Each such row has two lines: one that is not quiet runs.
        let stands = if quiet.is_empty() { "Running" } else { quiet };
        assert_eq!((s.says(".going-name"), s.says(".going-says")), ("npm run import".into(), stands.into()));
        s.still(&format!("command-{name}-behind"));
    }
}

/// Twelve, forty and a hundred, in four parts of the work. Who needs the person and who failed have a line over the parts, and
/// one press on a part shows the others of it, each once.
#[test]
fn of_a_swarm_in_parts_who_needs_one_and_who_failed_stand_first() {
    for count in [12, 40, 100] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        let (a, who) = job(&mut s, count, 0);
        // It really works. Else its engine says that it rests, and who helps one that rests is not over its box.
        s.say("wait");
        s.until("it works", |s| s.window.nova.desk.paper(a).works);
        let parts = ["Read the shops", "Check the prices", "Write the letters", "Try it on a phone"];
        let now = crate::nova::now();
        let rows = who
            .iter()
            .enumerate()
            .map(|(n, id)| {
                let it = s.window.nova.desk.thing(*id).unwrap().clone();
                let (mark, line) = match n {
                    5 => (Mark::Asks, "May I run rm?"),
                    7 | 10 => (Mark::Stopped, "The till is shut."),
                    _ if n % 9 == 4 => (Mark::Working { work: Work::Think }, "Read pay.rs"),
                    _ => (Mark::Working { work: Work::Run }, "Running npm test"),
                };
                let did = now - if n % 9 == 4 { 7 * 60_000 } else { 5_000 };
                nova_model::Row::Thing(nova_model::Thing {
                    rev: 700,
                    part: Some(parts[n % 4].into()),
                    made: now - 10 * 60_000,
                    did: Some(did),
                    mark,
                    line: line.into(),
                    ..it
                })
            })
            .collect();
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 700, rows, anew: false }));
        s.watch();
        s.run(500.0);
        let lines = s.each(".crew-list .helps");
        assert!(
            lines.len() == 7
                && lines[0].contains("Needs you")
                && lines[1..3].iter().all(|it| it.contains("The till is shut."))
                && lines[3].starts_with(parts[0]),
            "{lines:?} of {:?}",
            s.window
                .nova
                .desk
                .helping(a)
                .iter()
                .map(|it| (it.does.clone(), it.took, it.asks, it.part.clone()))
                .collect::<Vec<_>>()
        );
        assert_eq!(s.says(".over-sign"), "1 needs you");
        assert!(s.says(".session.on .wants").starts_with("May I"), "{}", s.says(".session.on"));
        s.still(&format!("swarm-{count}"));
        s.press_with(s.all(".crew-list .helper")[4], PointerButton::Primary);
        s.run(400.0);
        // Of that part one asks, and it stands over the parts already.
        assert_eq!(s.all(".crew-list .helps").len(), 7 + count / 4 - 1);
        // They stand a step in, under their part, and no bar lies over the button that stops one.
        let names = s.all(".crew-list .helper-name");
        let (part, first) = (s.rect(names[4])[0], s.rect(names[5])[0]);
        let list = s.one(".crew-list");
        let ([x, _, w, _], stop) = (s.rect(list), s.rect(s.all(".crew-list .helper-end")[0]));
        assert_eq!(
            (first - part, x + w - stop[0] - stop[2] >= 8.0),
            (25.0, true),
            "{count} helpers, stop at {stop:?} in {x} + {w}"
        );
        s.still(&format!("swarm-{count}-open"));
        // The last cards of a hundred have no layout until one scrolls to them.
        let end = s.window.ui.max_scroll(list);
        s.window.ui.set_scroll(list, 0.0, end.y);
        s.run(300.0);
        let last = names.len() - 1;
        assert_eq!(
            [last - 2, last - 1, last].map(|i| s.rect(names[i])[0]),
            [first, part, part],
            "the last helper and the next two parts"
        );
        if count != 100 {
            continue;
        }
        // A resize changes how far one can scroll. Go to the end at each width.
        for wide in [1440.0, 900.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(400.0);
            s.wheel(".crew-list", 100_000.0);
            s.run(400.0);
            let rows = s.all(".crew-list .helps");
            let part = s.part(rows[last], ".helper");
            let [_, y, _, h] = s.rect(part);
            assert!(h > 0.0 && y + h <= s.rect(s.one(".talk-now"))[1], "{wide}: last group at {y} + {h}");
            let stop = s.part(rows[last - 2], ".helper-stop");
            for (target, button) in [(s.part(part, ".helper-now"), part), (stop, stop)] {
                let (x, y) = s.middle(target);
                assert_eq!(
                    s.window.ui.hit_test(x, y).and_then(|it| s.window.ui.closest(it, "button")),
                    Some(button),
                    "{wide}: {x}, {y}"
                );
            }
            s.still(&format!("swarm-end-{wide}"));
        }
    }
}

/// The large picture of a page goes into the line that counts once its agent goes on (99, #743), and nothing over it moves for that.
/// Who has it out of sight, further up than the end, sees nothing move.
#[test]
fn a_picture_that_goes_into_the_line_moves_nothing_one_reads() {
    for up in [0.0, 160.0] {
        let mut s = talk("say I look into it.\nwait");
        s.until("words", |s| s.says(".answer").contains("I look into it."));
        s.window.ui.set_viewport(890.0, if up > 0.0 { 560.0 } else { 900.0 }, 1.0);
        let path = page_png(&s, "a.png", [240, 240, 240, 255]);
        let words = |text: &str| Body::Words { text: text.into(), done: true };
        let look = Body::Did(Did {
            sign_in: None,
            drew: None,
            sorted: None,
            leads: None,
            shown: false,
            url: None,
            what: What::Looked,
            thing: None,
            name: "The till".into(),
            no: None,
            picture: Some(path),
            set: None,
            said: None,
        });
        let ran = |n: usize| {
            Body::Call(Call {
                tool: if n.is_multiple_of(2) { Tool::Read } else { Tool::Run },
                target: format!("step{n}.ts"),
                state: nova_model::CallState::Failed,
                out: "one line\n".repeat(16),
                ..Call::default()
            })
        };
        let all: Vec<_> = (0..12)
            .map(|n| words(&format!("Before {n}.")))
            .chain([look])
            .chain((0..if up > 0.0 { 12 } else { 0 }).map(ran))
            .collect();
        let next = all.len() as u64 + 1;
        hears(&mut s, all);
        s.run(400.0);
        assert_eq!(s.all(".seen-shot").len(), usize::from(up == 0.0), "large while it is the newest: {}", s.text());
        s.wheel(".talk-scroll", 100_000.0);
        s.run(400.0);
        if up > 0.0 {
            s.wheel(".talk-scroll", -up);
            s.run(400.0);
            let scroll = s.one(".talk-scroll");
            let left = s.window.ui.max_scroll(scroll).y - s.window.ui.node(scroll).scroll.y;
            assert!(left > up - 1.0, "{left} from the end");
        }
        let line = |s: &mut Screen| {
            // Further up it is the last step that one reads, and at the end what stands over the picture.
            let what = if up > 0.0 { ".told-does" } else { ".talk-rows .answer" };
            let node =
                s.all(what).into_iter().filter(|it| !s.window.ui.text_content(*it).contains("report")).last().unwrap();
            s.rect(node)[1]
        };
        // Nothing folds under the pointer.
        s.over_nothing();
        let was = line(&mut s);
        let reads = |state| Body::Call(Call { tool: Tool::Read, target: "next.ts".into(), state, ..Call::default() });
        let new = if up > 0.0 {
            vec![words("Now the report.")]
        } else {
            vec![reads(nova_model::CallState::Done), reads(nova_model::CallState::Running)]
        };
        let item = |(at, body)| {
            let (thing, n) = (thing(&s), next + at as u64);
            Item { id: ItemId::new(), thing, n, rev: 51, at: n as i64, run: None, stands: None, body }
        };
        let items: Vec<_> = new.into_iter().enumerate().map(item).collect();
        let down = Down::Items { thing: thing(&s), rev: 51, items, older: None, anew: false };
        s.window.nova.act(|d| d.hear(nova_desk::HERE, down));
        s.run(400.0);
        let went = was - line(&mut s);
        assert!(
            if up > 0.0 { went.abs() < 1.0 } else { (0.0..60.0).contains(&went) },
            "{up} from the end it went {went}: {:?}",
            s.text()
        );
        if up == 0.0 {
            assert!(
                s.all(".seen-shot").is_empty()
                    && s.says(".talk-rows").contains("Look at The tillRead next.tsRead next.ts"),
                "{:?} {:?}",
                s.all(".seen-shot").into_iter().map(|it| s.rect(it)).collect::<Vec<_>>(),
                s.each(".told-what")
            );
        }
    }
}

/// The pictures of that hour are gone from the disk, and nobody remembers them.
fn not_kept(s: &mut Screen) {
    (0..3).for_each(|n| std::fs::remove_file(s.window.nova.data.join(format!("hour{n}.png"))).unwrap());
    super::sees::forgets(&mut s.window.nova);
}

#[test]
#[ignore = "for looking at"]
fn pictures_of_an_hour() {
    for (name, ago, until, opens) in [
        ("works", 0, Some(63), false),
        ("done", 0, None, false),
        ("open", 0, None, true),
        ("later", 86_400_000, None, false),
        ("gone", 86_400_000, None, true),
    ] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        hour(&mut s, ago, until);
        if opens || ago > 0 {
            comes_back(&mut s);
        }
        if name == "gone" {
            not_kept(&mut s);
        }
        if opens {
            s.press(".took");
            s.run(400.0);
        }
        for (wide, high) in [(1440.0, 900.0), (900.0, 900.0), (900.0, 2600.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.wheel(".talk-scroll", 100_000.0);
            s.run(400.0);
            s.until("its pictures", |s| {
                s.all(".seen-stage").into_iter().all(|it| super::sees::drawn(&s.window.ui, it).is_some())
            });
            s.still(&format!("{name}-{wide}{}", if high > 900.0 { "-whole" } else { "" }));
        }
        if name == "done" {
            s.window.ui.set_viewport(900.0, 900.0, 2.0);
            s.run(400.0);
            s.press("[id^=runs-on-]");
            s.run(400.0);
            s.still("runs-900");
        }
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_recorded_turns() {
    for name in ["claude", "codex", "claude-helpers"] {
        let mut s = Screen::new();
        opens_a_turn(&mut s, recorded(name));
        for wide in [1440.0, 900.0, 390.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(300.0);
            s.still(&format!("{name}-{wide}"));
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(300.0);
        for line in s.all(".told-chapter") {
            s.press_with(line, PointerButton::Primary);
            s.run(300.0);
        }
        s.still(&format!("{name}-all"));
    }
}

/// Not run by itself: a turn of 500 steps, in fifty chapters and in none, as it opens and as one scrolls through it.
#[test]
#[ignore = "measures, on an idle computer"]
fn how_long_an_opened_turn_of_500_steps_takes() {
    let step = |n: usize| {
        let (tool, target, result) = match n % 5 {
            0 | 1 => (Tool::Read, format!("src/a{n}.ts"), "9 lines"),
            2 => (Tool::Run, format!("rg {n} src"), "6 places"),
            3 => (Tool::Run, "npm test".into(), "14 passed"),
            _ => (Tool::Write, format!("src/pay{n}.ts"), ""),
        };
        Body::Call(Call {
            tool,
            target,
            result: result.into(),
            out: "one\ntwo\nthree".into(),
            state: nova_model::CallState::Done,
            took: Some(1_200),
            ..Call::default()
        })
    };
    for chapters in [50, 0] {
        let mut all = vec![];
        for n in 0..500 {
            if chapters > 0 && n % (500 / chapters) == 0 {
                all.push(Body::Words { text: format!("Let me go through part {n}."), done: true });
            }
            all.push(step(n));
        }
        all.extend([
            Body::Words { text: "Done.".into(), done: true },
            Body::Ended(Ended { why: Why::Done, took: 94_000, ..Ended::default() }),
        ]);
        let mut s = Screen::new();
        opens_a_turn(&mut s, all);
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(300.0);
        let took = |s: &mut Screen, does: &mut dyn FnMut(&mut Screen, usize)| {
            let mut all: Vec<f64> = (0..60)
                .map(|n| {
                    let began = std::time::Instant::now();
                    does(s, n);
                    s.frame();
                    began.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            all.sort_by(f64::total_cmp);
            format!("{:.2} in the middle, {:.2} at most", all[30], all[59])
        };
        let opens = took(&mut s, &mut |s, _| s.press(".took"));
        let one = took(&mut s, &mut |s, _| {
            let line = s.all(".work-line")[1];
            s.press_with(line, PointerButton::Primary);
        });
        let last = s.all(".more-steps").pop();
        if let Some(more) = last {
            s.press_with(more, PointerButton::Primary);
            s.run(300.0);
        }
        let scrolls = took(&mut s, &mut |s, n| s.wheel(".talk-scroll", if n < 30 { -90.0 } else { 90.0 }));
        println!("TOOK ms, {chapters} chapters: opening and closing {opens}; one line {one}; scrolling {scrolls}");
    }
}

/// Not run by itself: a long day in one talk, 500 steps in 30 turns. What each press costs, with what the graphics card gets.
/// `NOVA_STILL=1 quiet.sh cargo nextest run --run-ignored only -E 'test(how_long_a_day_of_30_turns_takes)' --no-capture`
#[test]
#[ignore = "measures, on an idle computer"]
fn how_long_a_day_of_30_turns_takes() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good") && !s.window.nova.desk.paper(thing(s)).works);
    let (it, start) = (thing(&s), crate::nova::now() - 30 * 1_200_000);
    let picture = page_png(&s, "day.png", [240, 240, 240, 255]);
    let words = |text: String| Body::Words { text, done: true };
    let step = |n: usize| {
        let (tool, target, result) = match n % 5 {
            0 | 1 => (Tool::Read, format!("src/a{n}.ts"), "9 lines"),
            2 => (Tool::Run, format!("rg {n} src"), "6 places"),
            3 => (Tool::Run, "npm test".into(), "14 passed"),
            _ => (Tool::Write, format!("src/pay{n}.ts"), ""),
        };
        Body::Call(Call {
            tool,
            target,
            result: result.into(),
            out: "one\ntwo\nthree".into(),
            state: nova_model::CallState::Done,
            took: Some(1_200),
            changes: (n % 5 == 4).then_some(nova_model::Changes { added: 4, removed: 1, ..Default::default() }),
            ..Call::default()
        })
    };
    let mut all: Vec<(Option<nova_model::RunId>, Body)> = vec![];
    let mut who = vec![];
    for turn in 0..30 {
        let run = Some(nova_model::RunId::new());
        all.push((
            run,
            Body::Said(Said {
                by: Who::Me,
                text: format!("Go on with part {turn}, and tell me what you found."),
                files: vec![],
                pick: None,
                sent: Sent::Taken,
                answers: vec![],
                left_out: false,
                chosen: vec![],
            }),
        ));
        for n in 0..17 {
            if n % 6 == 0 {
                all.push((run, words(format!("Let me go through piece {n} of part {turn}."))));
            }
            all.push((run, step(turn * 17 + n)));
        }
        // Three helped in each turn, and each has answered.
        let helps: Vec<_> = (0..3).map(|_| (nova_model::ThingId::new(), ItemId::new())).collect();
        all.extend(helps.iter().map(|(id, asked)| {
            (
                run,
                Body::Did(Did {
                    sign_in: None,
                    drew: None,
                    sorted: None,
                    leads: None,
                    shown: false,
                    url: None,
                    what: What::Helper,
                    thing: Some(*id),
                    name: "Checks a till".into(),
                    no: None,
                    picture: None,
                    set: None,
                    said: Some(nova_model::Sending {
                        id: *asked,
                        line: "Look whether it charges twice.".into(),
                        waits: false,
                    }),
                }),
            )
        }));
        all.extend(helps.iter().map(|(id, asked)| {
            (
                run,
                Body::Said(Said {
                    by: Who::Agent(it),
                    text: "It is done.".into(),
                    files: vec![],
                    pick: None,
                    sent: Sent::Taken,
                    answers: vec![nova_model::Answered {
                        to: *asked,
                        from: *id,
                        last: None,
                        why: Some(Why::Done),
                        line: "One tap, one charge.".into(),
                    }],
                    left_out: false,
                    chosen: vec![],
                }),
            )
        }));
        who.extend(helps);
        all.push((
            run,
            Body::Did(Did {
                sign_in: None,
                drew: None,
                sorted: None,
                leads: None,
                shown: false,
                url: None,
                what: What::Looked,
                thing: None,
                name: "The till".into(),
                no: None,
                picture: Some(picture.clone()),
                set: None,
                said: None,
            }),
        ));
        if turn < 29 {
            all.push((run, words(format!("Part {turn} is **right** now.\n\n- One tap, one charge\n- `pay.ts` holds the lock\n\n| Day | Twice |\n|---|---|\n| Monday | 4 |\n| Tuesday | 7 |\n\nWhat is left is the next part."))));
            all.push((run, Body::Ended(Ended { why: Why::Done, took: 1_100_000, ..Ended::default() })));
        }
    }
    let last = all.len() as u64;
    let run = all[all.len() - 1].0;
    let items: Vec<Item> = all
        .into_iter()
        .zip(1..)
        .map(|((run, body), n)| Item {
            id: ItemId::new(),
            thing: it,
            n,
            rev: 701,
            at: start + n as i64 * 40_000,
            run,
            stands: None,
            body,
        })
        .collect();
    let model = s.window.nova.desk.thing(it).unwrap().clone();
    s.window.nova.act(|d| {
        let mut rows: Vec<_> = who
            .iter()
            .map(|(id, _)| {
                nova_model::Row::Thing(nova_model::Thing {
                    id: *id,
                    rev: 1 << 40,
                    name: "Checks a till".into(),
                    from: Some(it),
                    mark: Mark::Idle,
                    line: "One tap, one charge".into(),
                    made: start,
                    touched: start + 1_000,
                    ..model.clone()
                })
            })
            .collect();
        rows.push(nova_model::Row::Thing(nova_model::Thing {
            rev: 1 << 40,
            mark: Mark::Working { work: Work::Run },
            ..model
        }));
        d.hear(nova_desk::HERE, Down::Rows { rev: 1 << 40, rows, anew: false });
        d.hear(nova_desk::HERE, Down::Items { thing: it, rev: 701, items, older: Some(false), anew: true });
    });
    s.run(400.0);
    comes_back(&mut s);
    s.run(400.0);
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let mut took = |s: &mut Screen, name: &str, does: &mut dyn FnMut(&mut Screen, usize) -> bool| {
        let mut all = vec![];
        for n in 0..120 {
            let began = std::time::Instant::now();
            let counts = does(s, n);
            s.frame();
            s.window.ui.scene(&gpu, &mut renderer);
            if counts {
                all.push(began.elapsed().as_secs_f64() * 1_000.0);
            }
        }
        all.sort_by(f64::total_cmp);
        println!(
            "TOOK {name}: {:.2} in the middle, {:.2} of 95 in 100, {:.2} at most",
            all[all.len() / 2],
            all[all.len() * 95 / 100],
            all[all.len() - 1]
        );
    };
    took(&mut s, "opening the talk", &mut |s, n| {
        s.window.nova.act(|d| d.go(if n % 2 == 0 { nova_desk::View::Control } else { nova_desk::View::Thing(it) }));
        n % 2 == 1
    });
    s.run(400.0);
    while s.all(".took").last().is_none_or(|it| s.window.ui.rect(*it).raw().y < 150.0) {
        s.wheel(".talk-scroll", -150.0);
        s.run(100.0);
    }
    took(&mut s, "unfolding a turn", &mut |s, n| {
        if n % 2 == 1 {
            s.run(300.0);
        }
        let line = *s.all(".took").last().unwrap();
        s.press_with(line, PointerButton::Primary);
        n % 2 == 0
    });
    s.run(400.0);
    took(&mut s, "to the top and back", &mut |s, n| {
        s.wheel(".talk-scroll", if n / 2 % 2 == 0 { -1_000_000.0 } else { 1_000_000.0 });
        n % 2 == 0
    });
    s.wheel(".talk-scroll", 1_000_000.0);
    s.run(400.0);
    took(&mut s, "scrolling", &mut |s, n| {
        s.wheel(".talk-scroll", if n < 60 { -90.0 } else { 90.0 });
        true
    });
    s.wheel(".talk-scroll", 1_000_000.0);
    s.window.nova.focus_box();
    s.run(400.0);
    let (id, mut rev, mut text) = (ItemId::new(), 702, String::new());
    took(&mut s, "a letter while it works", &mut |s, n| {
        text += "and one more word ";
        rev += 1;
        let item = if n % 10 == 9 {
            text.clear();
            Item {
                id: ItemId::new(),
                thing: it,
                n: last + 2 + n as u64 / 10,
                rev,
                at: crate::nova::now(),
                run,
                stands: None,
                body: step(n),
            }
        } else if n < 9 {
            Item {
                id,
                thing: it,
                n: last + 1,
                rev,
                at: crate::nova::now(),
                run,
                stands: None,
                body: Body::Words { text: text.clone(), done: false },
            }
        } else {
            s.takes(stencil_ui::InputEvent::Text("a".into()));
            return true;
        };
        s.window.nova.act(|d| {
            d.hear(nova_desk::HERE, Down::Items { thing: it, rev, items: vec![item], older: None, anew: false })
        });
        s.takes(stencil_ui::InputEvent::Text("a".into()));
        true
    });
    s.run(100.0);
    let field = s.one("textarea");
    assert_eq!(s.window.ui.input_value(field).len(), 120, "each letter came");
    assert!(s.all(".row-job").len() + s.all(".job").len() > 0);
}

/// Not run by itself: what the box learned from 50,000 messages, and what that costs as a box gets the cursor, at its first
/// letter, at the next one and as the message goes. Each with the picture after it.
#[test]
#[ignore = "measures, on an idle computer"]
fn how_long_the_box_takes_after_many_messages() {
    let mut s = Screen::new();
    let (verbs, things) = (["show", "make", "open", "check", "rename"], ["page", "header", "table", "price", "list"]);
    let one = |n: usize| {
        let part: String = [n / 676, n / 26, n].map(|it| (b'a' + (it % 26) as u8) as char).iter().collect();
        let text = format!("{} the {} of part {part} once more", verbs[n % 5], things[n / 5 % 5]);
        serde_json::json!({"Said": {"text": text, "project": null, "on": null, "at": crate::nova::now()}})
    };
    let all = serde_json::to_vec(&(0..50_000).map(one).collect::<Vec<_>>()).unwrap();
    s.window.nova.act(|d| _ = d.hear_shared("habits", &all));
    let mut took: [Vec<f64>; 4] = Default::default();
    for n in 0..40 {
        let mut times = |s: &mut Screen, at: usize, does: &dyn Fn(&mut Screen)| {
            let since = std::time::Instant::now();
            does(s);
            s.frame();
            took[at].push(since.elapsed().as_secs_f64() * 1000.0);
        };
        times(&mut s, 0, &|s| s.press("#new-tab"));
        s.run(400.0);
        times(&mut s, 1, &|s| s.does(InputEvent::Text("s".into())));
        times(&mut s, 2, &|s| s.does(InputEvent::Text("a".into())));
        s.types(&format!("y It is part {n}"));
        // Else they would rest after ten messages, and that costs nothing.
        s.window.nova.act(|d| {
            if let Some(it) = d.front().thing() {
                d.word_was(it, true)
            }
        });
        s.for_an_agent();
        times(&mut s, 3, &|s| s.key(Key::Enter, Modifiers::default()));
        s.until("it rests", |s| s.says(".answer").contains("It is part") && !s.window.nova.desk.paper(thing(s)).works);
    }
    for (what, mut all) in ["the cursor", "the first letter", "the next letter", "sending"].into_iter().zip(took) {
        all.sort_by(f64::total_cmp);
        println!("TOOK {what} after 50,000 messages: {:.2} in the middle, {:.2} of 95 in 100", all[20], all[37]);
    }
}

mod read;

/// "9 h ago" lay half under "Go on now".
#[test]
fn copy_and_the_time_have_their_own_place_over_what_one_can_press_at_a_limit() {
    let mut s = talk("say I begin.\nedit bread.md Rye\nlimit 300");
    s.until("its buttons", |s| !s.all(".goes-on .act").is_empty());
    s.run(600.0);
    let told = s.rect(s.one(".row-newest .told"));
    for it in s.all(".goes-on > *") {
        assert!(s.rect(it)[1] >= told[1] + told[3] - 2.0, "{told:?} {:?}", s.rect(it));
    }
}
