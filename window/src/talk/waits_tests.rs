//! What waits at the box, with real presses and a real engine.

use nova_desk::Desk;
use stencil_ui::css::Property;
use stencil_ui::{Key, Modifiers, NodeId, PointerButton, TextPos};

use super::tests::thing;
use crate::tests::Screen;

const ALT: Modifiers = Modifiers { alt: true, alt_right: false, shift: false, primary: false, secondary: false };

/// One that hears nothing until it is done, and these said behind it.
fn at_work(says: &[&str]) -> Screen {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    s.say("say The till takes each order once now.\nhold");
    s.until("it works", |s| s.says(".answer").contains("The till"));
    for (at, text) in says.iter().enumerate() {
        s.say(text);
        s.until("it waits", |s| lines(s).len() == at + 1);
    }
    let policy = s.window.ui.frame_policy();
    s.window.ui.set_frame_policy(stencil_ui::anim::FramePolicy { interacting: true, ..policy });
    s.run(400.0);
    s
}

fn lines(s: &Screen) -> Vec<String> {
    s.each(".waits-says")
}

fn act(s: &mut Screen, does: impl FnOnce(&mut Desk)) {
    s.window.nova.act(does);
}

/// The next picture of a screen that draws 120 in a second.
fn next(s: &mut Screen) {
    s.pictures.invalidate();
    s.frame_at(s.now + 1000.0 / 120.0);
}

fn key(s: &mut Screen, key: Key, mods: Modifiers) {
    s.key(key, mods);
    s.run(100.0);
}

#[test]
fn they_stand_in_their_order_and_a_hand_and_keys_change_it() {
    let mut s = at_work(&["say One", "say Two", "say Three"]);
    assert_eq!(lines(&s), ["say One", "say Two", "say Three"]);
    assert!(!s.says(".talk-scroll").contains("say Two"), "in one place only");
    let all = s.all(".waits-says");
    let (from, to) = (s.middle(all[2]), s.middle(all[0]));
    s.pulls(from, (to.0, to.1 - 8.0));
    s.until("it was pulled up", |s| lines(s) == ["say Three", "say One", "say Two"]);
    assert!(s.all(".waits-field").is_empty(), "a pull is no press");
    let third = s.all(".waits-says")[0];
    s.window.ui.focus(third);
    key(&mut s, Key::Down, ALT);
    s.until("a key does it too", |s| lines(s) == ["say One", "say Three", "say Two"]);
    key(&mut s, Key::Up, Modifiers { shift: true, ..ALT });
    s.until("and joins it", |s| lines(s) == ["say One", "say Two"]);
    let it = thing(&s);
    assert_eq!(s.window.nova.desk.said_waiting(it)[0].text, "say One\n\nsay Three");
    // All of it is heard once, in this order.
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("all is read", |s| lines(s).is_empty() && s.window.nova.desk.running().is_empty());
}

#[test]
fn one_is_written_in_where_it_stands_and_the_box_keeps_its_words() {
    let mut s = at_work(&["say One", "say Two"]);
    s.types("Meanwhile");
    let first = s.all(".waits-says")[0];
    s.press_with(first, PointerButton::Primary);
    s.until("one writes in it", |s| s.typed(".waits-field") == "say One");
    s.types(" and a half");
    key(&mut s, Key::Escape, Modifiers::default());
    assert_eq!(lines(&s), ["say One", "say Two"], "as it was");
    let first = s.all(".waits-says")[0];
    s.press_with(first, PointerButton::Primary);
    s.until("again", |s| !s.all(".waits-field").is_empty());
    s.types(" and a half");
    // Another window knows only what the engine has heard. Before that the turn may end first, and it would be read.
    let (other, it) = (std::cell::RefCell::new(s.beside()), thing(&s));
    s.until("the engine knows what is written in it", |_| {
        let mut other = other.borrow_mut();
        other.frame();
        let held = other.window.nova.desk.thing(it).and_then(|it| it.waiting.held.as_ref());
        held.is_some_and(|it| it.draft.text == "say One and a half")
    });
    // While it is written in it does not go, and neither does the one behind it.
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("the turn is over", |s| s.says(".waits-note") == "Waits until you are done");
    s.run(500.0);
    assert!(!s.log().contains("say One") && !s.log().contains("say Two"), "{}", s.log());
    s.press(".waits-keep");
    s.until("both are answered, as changed", |s| {
        let all = s.each(".answer").join(" ");
        all.contains("One and a half") && all.contains("Two")
    });
    assert_eq!(s.typed(".box .field"), "Meanwhile");
}

#[test]
fn the_arrow_out_of_the_empty_box_goes_from_the_last_to_the_first() {
    let mut s = at_work(&["say One", "say Two"]);
    for text in ["say Two", "say One"] {
        key(&mut s, Key::Up, Modifiers::default());
        assert_eq!(s.typed(".waits-field"), text);
    }
    key(&mut s, Key::Down, Modifiers::default());
    assert_eq!(s.typed(".waits-field"), "say Two");
    key(&mut s, Key::Down, Modifiers::default());
    assert!(s.all(".waits-field").is_empty(), "behind the last one is the box");
    s.types("Hm");
    assert_eq!(s.typed(".box .field"), "Hm");
}

#[test]
fn what_is_removed_comes_back_with_undo_and_the_menu_has_all_with_its_key() {
    let mut s = at_work(&["say One", "say Two"]);
    let first = s.all(".waits-says")[0];
    s.over(first);
    let away = s.all(".waits-away")[0];
    s.press_with(away, PointerButton::Primary);
    s.until("it is gone", |s| lines(s) == ["say Two"]);
    assert_eq!(s.typed(".box .field"), "", "it is in no box");
    let undo = s.window.nova.way().expect("Undo").1;
    undo(&mut s.window.nova);
    s.until("it is back where it stood", |s| lines(s) == ["say One", "say Two"]);
    let second = s.all(".waits-says")[1];
    s.press_with(second, PointerButton::Secondary);
    s.until("the menu", |s| !s.all(".pop:not(.closing) .mi").is_empty());
    let all = s.each(".pop:not(.closing) .mi");
    let names = ["Send now", "Change", "Up", "Join with the one before", "Remove"];
    assert!(all.len() == 5 && names.iter().zip(&all).all(|(name, it)| it.trim().starts_with(name)), "{all:?}");
    assert!(all.iter().zip(names).all(|(it, name)| it.trim().len() > name.len()), "each with its key: {all:?}");
    let up = s.all(".pop:not(.closing) .mi")[2];
    s.press_with(up, PointerButton::Primary);
    s.until("it went up", |s| lines(s) == ["say Two", "say One"]);
}

/// One press on each of what stands in the one that is written in.
#[test]
fn its_files_and_its_model_are_changed_with_it() {
    let mut s = at_work(&["say One"]);
    let it = thing(&s);
    let item = s.window.nova.desk.said_waiting(it)[0].item;
    act(&mut s, |d| {
        d.edit(it, item);
        d.edited(it, |it| it.files.push("/tmp/offer.pdf".into()));
    });
    s.until("the file", |s| s.says(".waits-with .chip").contains("offer.pdf"));
    s.press(".waits-with .chip");
    s.until("it is away", |s| s.all(".waits-with .chip").is_empty());
    s.press(".waits-model");
    s.until("the models", |s| !s.all(".models .model-row, .models [role=option]").is_empty());
    let other = *s.all(".models [role=option]").last().unwrap();
    s.press_with(other, PointerButton::Primary);
    s.until("it has a model of its own", |s| s.window.nova.desk.edits(it).is_some_and(|it| it.1.pick.is_some()));
    act(&mut s, |d| _ = d.keep_edit(it));
    s.until("and keeps it", |s| s.window.nova.desk.said_waiting(it)[0].pick.is_some());
}

/// Nothing in the talk moves when the list comes, grows and goes, and its glass always stands on the box.
#[test]
fn the_list_moves_and_the_talk_stands_still() {
    let mut s = at_work(&["say One", "say Two", "say Three"]);
    let answer = s.all(".answer")[0];
    let stood = s.rect(answer)[1];
    // Where it is drawn: laid out it is there at once.
    let top = |s: &Screen| s.window.ui.rect_now(s.all(".waits-one")[0]).raw().y;
    let was = top(&s);
    let line = s.all(".waits-says")[1];
    s.over(line);
    let away = s.all(".waits-away")[1];
    s.press_with(away, PointerButton::Primary);
    // Its engine takes it away. Until it says so no time goes by here, so the way is seen from its beginning.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while lines(&s).len() == 3 {
        assert!(std::time::Instant::now() < end, "never gone");
        s.stands();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let mut seen = vec![top(&s)];
    for _ in 0..40 {
        next(&mut s);
        seen.push(top(&s));
        assert_eq!(s.rect(answer)[1], stood, "the talk moved");
    }
    let end = *seen.last().unwrap();
    assert!((end - was - 32.0).abs() < 1.0, "from {was} to {end}");
    assert!(seen.windows(2).all(|it| it[1] >= it[0] - 0.1), "it goes one way: {seen:?}");
    assert!(seen.windows(2).all(|it| it[1] - it[0] < 14.0), "without a jump: {seen:?}");
    assert!(seen.iter().filter(|it| **it > was + 0.5 && **it < end - 0.5).count() >= 6, "{seen:?}");
}

/// However many wait, the talk keeps two thirds.
#[test]
fn many_of_them_are_no_higher_than_a_third_of_the_pane() {
    let mut s = at_work(&["say One"]);
    let it = thing(&s);
    for n in 0..14 {
        act(&mut s, |d| {
            d.typed(it, &format!("say More {n}"));
            d.send(it, None);
        });
    }
    s.until("all wait", |s| lines(s).len() == 15);
    s.run(400.0);
    let (list, pane) = (s.one(".waits-place"), s.one(".inside"));
    let (list, pane) = (s.rect(list)[3], s.rect(pane)[3]);
    assert!(list <= pane / 3.0 + 1.0 && list > pane / 4.0, "{list} of {pane}");
}

/// As a person sees it: one that was sent into the turn, which stands in the talk, one that is written in, and two behind it.
fn posed() -> Screen {
    let mut s = Screen::new();
    s.say("between\nsay The till takes each order once now. I am looking at the letters that came since Monday.\nhold");
    s.until("it works", |s| s.says(".answer").contains("The till"));
    s.say("Use the till of the shop and not the one of the bakery");
    s.until("it is on its way", |s| s.says(".is-ghost .arrives").contains("On its way"));
    let it = thing(&s);
    for text in [
        "Then write the letter to the oven maker",
        "Look at the prices of flour once more, since March",
        "And tell me what is left to do",
    ] {
        act(&mut s, |d| {
            d.typed(it, text);
            d.send(it, Some(nova_model::How::Next));
        });
    }
    s.until("three wait", |s| lines(s).len() == 3);
    s
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_waits_at_the_box() {
    for look in ["night", "ultra"] {
        let mut s = posed();
        s.window.nova.act(|d| _ = d.set("frame", look));
        let it = thing(&s);
        for (wide, high) in [(1440.0, 900.0), (860.0, 800.0), (480.0, 800.0)] {
            s.still_at(&format!("waits-{look}-{wide}-1-all"), wide, high);
            let third = s.all(".waits-says")[2];
            s.over(third);
            s.run(200.0);
            s.still(&format!("waits-{look}-{wide}-2-pointed"));
            let second = s.window.nova.desk.said_waiting(it)[1].item;
            act(&mut s, |d| {
                d.edit(it, second);
                d.edited(it, |it| {
                    it.text += ",\nand ask what the new door costs";
                    it.files = vec!["/tmp/offer.pdf".into()];
                });
                d.typed(it, "What I am typing meanwhile stays here");
            });
            s.run(300.0);
            s.still(&format!("waits-{look}-{wide}-3-written-in"));
            act(&mut s, |d| {
                d.let_go(it);
                d.typed(it, "");
            });
            s.run(300.0);
        }
        let third = s.all(".waits-says")[2];
        s.press_with(third, PointerButton::Secondary);
        s.run(300.0);
        s.still(&format!("waits-{look}-480-4-menu"));
    }
}

/// With a file in it and in a narrow pane there is not room for all in one line. What ends it stays together, at the right.
#[test]
fn what_ends_a_change_stands_together_in_a_narrow_pane() {
    let mut s = posed();
    s.window.ui.set_viewport(480.0, 800.0, 2.0);
    s.run(300.0);
    let it = thing(&s);
    let second = s.window.nova.desk.said_waiting(it)[1].item;
    act(&mut s, |d| {
        d.edit(it, second);
        d.edited(it, |it| it.files = vec!["/tmp/offer.pdf".into()]);
    });
    s.run(300.0);
    let [cancel, keep, all] = [".waits-cancel", ".waits-keep", ".waits-edit"].map(|it| {
        let at = s.one(it);
        s.rect(at)
    });
    assert!((cancel[1] + cancel[3] / 2.0 - keep[1] - keep[3] / 2.0).abs() < 1.0, "{cancel:?} {keep:?}");
    assert!(cancel[0] < keep[0] && all[0] + all[2] - keep[0] - keep[2] < 10.0, "{keep:?} in {all:?}");
}

/// As its computer says it when the window in which they were written is gone.
fn comes_too_late(s: &mut Screen, text: &str) {
    use nova_model::{Down, Row, waiting};
    let it = thing(s);
    let mut row = s.window.nova.desk.thing(it).unwrap().clone();
    let draft = waiting::Words { text: text.into(), ..Default::default() };
    let item = nova_model::ItemId::new();
    let held =
        waiting::Held { item, by: Default::default(), at: 1, draft, done: true, read: true, was: None, kept: None };
    row.waiting.held = Some(Box::new(held));
    act(s, |d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows: vec![Row::Thing(row)], anew: false }));
}

#[test]
fn new_words_that_came_too_late_stand_in_the_list_with_both_ways_out() {
    let mut s = at_work(&["say One"]);
    // Its engine knows nothing of it and may say its own row again at any moment: then it is said once more.
    let stands = |s: &mut Screen| {
        for _ in 0..50 {
            comes_too_late(s, "Use the oat milk");
            s.frame();
            if !s.all(".waits-changed").is_empty() {
                return;
            }
        }
        panic!("never there: {}", s.text());
    };
    stands(&mut s);
    let line = s.says(".waits-changed");
    for says in ["Use the oat milk", "Changed, not sent", "Send", "Take away"] {
        assert!(line.contains(says), "{says}: {line}");
    }
    assert_eq!(lines(&s), ["Use the oat milk", "say One"], "over what waits");
    for _ in 0..50 {
        s.run(300.0);
        if !s.all(".waits-changed").is_empty() {
            break;
        }
        stands(&mut s);
    }
    // No picture is drawn after it: its engine, which never had these words, says no to it, and that would stand there
    // instead. One that has them takes them away without a word.
    s.tap(".waits-drops-late");
    let undo = s.window.nova.way().expect("Undo").1;
    undo(&mut s.window.nova);
    s.until("they are in the box", |s| s.typed(".box .field") == "Use the oat milk");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_new_words_that_came_too_late() {
    for look in ["night", "ultra"] {
        let mut s = posed();
        s.window.nova.act(|d| _ = d.set("frame", look));
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(300.0);
            // Its engine knows nothing of it and may say its own row again at any moment.
            comes_too_late(&mut s, "Use the till of the bakery, and only that one, until the letter is written");
            s.still(&format!("late-{look}-{wide}"));
            let line = s.rect(s.one(".waits-changed"));
            let list = s.rect(s.one(".waits-all"));
            assert!(line[1] >= list[1] - 1.0, "it is in sight: {line:?} in {list:?}");
        }
    }
}

/// One comes, one is written in and kept, one is removed, one goes into the talk, at 120 pictures a second.
#[test]
#[ignore = "pictures to look at"]
fn film_of_what_waits_at_the_box() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = posed();
    s.window.ui.set_viewport(860.0, 700.0, 2.0);
    let policy = s.window.ui.frame_policy();
    s.window.ui.set_frame_policy(stencil_ui::anim::FramePolicy { interacting: true, ..policy });
    s.run(600.0);
    let it = thing(&s);
    s.over_nothing();
    let mut n = 0;
    let mut films = |s: &mut Screen| {
        for _ in 0..40 {
            next(s);
            s.picture(&folder.join(format!("{n:04}.png")));
            n += 1;
        }
    };
    act(&mut s, |d| {
        d.typed(it, "And lock the door");
        d.send(it, Some(nova_model::How::Next));
    });
    films(&mut s);
    let second = s.window.nova.desk.said_waiting(it)[1].item;
    act(&mut s, |d| _ = d.edit(it, second));
    films(&mut s);
    act(&mut s, |d| {
        d.edited(it, |it| it.text += ", today");
        d.keep_edit(it);
    });
    films(&mut s);
    act(&mut s, |d| _ = d.remove(it, second));
    films(&mut s);
    std::fs::write(s.folder().join("go"), "").unwrap();
    films(&mut s);
    films(&mut s);
}

/// One that reads between two steps, and is at one that lasts.
fn in_a_step() -> Screen {
    let mut s = Screen::new();
    s.say("between\nsay The till takes each order once now.\nhold\nsay It is done.");
    s.until("it works", |s| s.says(".answer").contains("The till"));
    s
}

/// What is said into the work stands at the end of the talk, pale, and not at the box. It can be taken back until it is read.
#[test]
fn words_into_the_work_are_pale_in_the_talk_until_they_are_read() {
    let mut s = in_a_step();
    let pale = |s: &Screen| s.each(".is-ghost .bubble");
    s.say("say Milk");
    assert_eq!((pale(&s), lines(&s).len()), (vec!["say Milk".to_owned()], 0), "from the press on");
    s.until("its program has it", |s| s.log().contains("has say Milk"));
    assert_eq!((pale(&s), lines(&s).len()), (vec!["say Milk".to_owned()], 0));
    let row = s.one(".is-ghost");
    assert_eq!(s.all(".talk-row").last(), Some(&row), "at the end");
    assert_eq!(s.says(".is-ghost .arrives"), "On its wayChangeTake back");
    let back = *s.all(".is-ghost .arrives .act").last().unwrap();
    s.press_with(back, PointerButton::Primary);
    s.until("it is in the box and nowhere else", |s| s.typed(".box .field") == "say Milk" && pale(s).is_empty());
    s.key(Key::Enter, Modifiers::default());
    s.until("it is on its way again", |s| pale(s).len() == 1);
    // The window says so before the program has it, and one that is done by then reads it as its next turn.
    s.until("its program has it again", |s| s.log().matches("has say Milk").count() == 2);
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it was read", |s| pale(s).is_empty() && s.says(".row-mine:has(.steered) .bubble") == "say Milk");
}

/// Read, only its paleness goes and the word under it is another one: that word ends where the one before ended.
#[test]
fn a_pale_one_becomes_a_full_one_in_its_place() {
    let mut s = in_a_step();
    s.say("say Milk");
    s.until("its program has it", |s| s.log().contains("has say Milk"));
    s.over_nothing();
    s.run(500.0);
    let paint = |s: &Screen, it: NodeId| s.window.ui.node(it).style().computed.number(Property::Opacity).unwrap_or(1.0);
    // Where its letters end, and not the room beside them.
    let ends = |s: &mut Screen, it: NodeId| {
        let letters = *s.window.ui.children(it).last().unwrap();
        let long = s.window.ui.text_content(letters).len();
        let [from, to] = [0, long].map(|at| TextPos::new(&s.window.ui, letters, at));
        s.window.ui.text_rects(from, to).iter().map(|it| it.x + it.w).fold(0.0, f32::max)
    };
    let (bubble, word) = (s.one(".is-ghost .bubble"), s.one(".is-ghost .arrives > span"));
    assert!((0.5..0.8).contains(&paint(&s, bubble)), "pale and still read: {}", paint(&s, bubble));
    let was = ends(&mut s, word);
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it was read", |s| !s.all(".row-mine .steered").is_empty());
    s.run(500.0);
    let word = s.one(".row-mine .steered");
    let row = s.all(".row-mine").into_iter().find(|it| s.window.ui.text_content(*it).contains("Milk")).unwrap();
    let bubble = s.window.ui.query_all_in(row, ".bubble").unwrap()[0];
    assert_eq!(paint(&s, bubble), 1.0);
    let is = ends(&mut s, word);
    assert!(was > 0.0 && (was - is).abs() < 0.5, "{was} {is}");
}

/// "Change" brings it to the box, where it is written in, and done it stands in the talk again with its new words.
#[test]
fn a_pale_one_is_written_in_at_the_box() {
    let mut s = in_a_step();
    s.say("say Milk");
    s.until("its agent has it", |s| s.window.nova.desk.said_waiting(thing(s)).iter().any(|it| it.there));
    let change = s.all(".is-ghost .arrives .act")[0];
    s.press_with(change, PointerButton::Primary);
    s.until("one writes in it", |s| s.typed(".waits-field") == "say Milk" && s.all(".is-ghost").is_empty());
    s.types(" and tea");
    s.key(Key::Enter, Modifiers::default());
    s.until("it stands there again", |s| {
        s.says(".is-ghost .bubble") == "say Milk and tea" && s.all(".waits-field").is_empty()
    });
}

/// With Ctrl and Shift it does not wait for the step that runs, though that takes a minute.
#[test]
fn enter_with_ctrl_and_shift_leaves_the_step_that_runs() {
    let mut s = Screen::new();
    s.say("between\nsay I test it.\nrun npm test\nsleep 60000");
    s.until("it works", |s| s.says(".answer").contains("I test it"));
    s.types("say Milk");
    let began = std::time::Instant::now();
    s.key(Key::Enter, Modifiers { primary: true, shift: true, ..Modifiers::default() });
    s.until("it is pale", |s| s.says(".is-ghost .bubble") == "say Milk");
    s.until("it was read", |s| s.each(".answer").iter().any(|it| it == "Milk"));
    assert!(began.elapsed() < std::time::Duration::from_secs(10), "{:?}", began.elapsed());
    assert!(s.all(".is-ghost").is_empty());
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_words_on_their_way() {
    let plays = serde_json::json!({
        "Why is the receipt one cent off?": "between\nsay I read the till and the receipt first, then I change the one that rounds twice.\nread src/till.ts, src/receipt.ts\nrun npm test\nhold\nsay The receipt rounds each line and adds then. I put one function in the place of both.\nwait",
    });
    for look in ["night", "dusk", "black", "ultra"] {
        let mut s = Screen::with(|folder| std::fs::write(folder.join("plays.json"), plays.to_string()).unwrap());
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.say("Why is the receipt one cent off?");
        s.until("it works", |s| s.says(".talk").contains("rounds twice"));
        s.say("Look at the tax as well, it rounds too");
        s.say("And write down in the notes what you changed, with the old and the new sum for each line, so that the bakery can check it");
        s.until("both have left", |s| {
            s.window.nova.desk.said_waiting(thing(s)).iter().filter(|it| it.there).count() == 2
        });
        let it = thing(&s);
        act(&mut s, |d| {
            d.typed(it, "Then look at the prices of flour");
            d.send(it, Some(nova_model::How::Next));
        });
        let sizes = [(1440.0, 900.0), (900.0, 800.0), (480.0, 800.0)];
        for (wide, high) in sizes {
            s.over_nothing();
            s.still_at(&format!("pale-{look}-{wide}-1-on-its-way"), wide, high);
        }
        crate::nova::WALL.set(Some(crate::nova::now() + 3_100));
        s.window.nova.act(|_| {});
        s.until("the step keeps them", |s| s.says(".is-ghost .arrives").contains("After this step"));
        for (wide, high) in sizes {
            s.over_nothing();
            s.still_at(&format!("pale-{look}-{wide}-2-after-this-step"), wide, high);
            let last = *s.all(".is-ghost .bubble").last().unwrap();
            s.over(last);
            s.run(300.0);
            s.still(&format!("pale-{look}-{wide}-3-pointed"));
        }
        crate::nova::WALL.set(None);
        std::fs::write(s.folder().join("go"), "").unwrap();
        s.until("they were read", |s| s.all(".is-ghost").is_empty());
        for (wide, high) in sizes {
            s.over_nothing();
            s.still_at(&format!("pale-{look}-{wide}-4-read"), wide, high);
        }
    }
}

/// Sixty pictures a second, in a folder: `ffmpeg` makes the film. `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "a film"]
fn film_of_words_on_their_way() {
    let plays = serde_json::json!({
        "Why is the receipt one cent off?": "between\nthink The till and the receipt round in two places.\nsay I read both places first, then I change the one that rounds twice.\nread src/till.ts, src/receipt.ts\nhold\nsay The receipt rounds each line and adds then. I put one function in the place of both.\nrun npm test\nwait",
        "Leave the tests and look at the shop first": "say I leave the tests and look at the shop.\nrun npm run shop\nwait",
    });
    let mut s = Screen::with(|folder| std::fs::write(folder.join("plays.json"), plays.to_string()).unwrap());
    s.window.ui.set_viewport(1000.0, 760.0, 2.0);
    s.say("Why is the receipt one cent off?");
    s.until("it works", |s| s.says(".talk").contains("rounds twice"));
    s.run(900.0);
    let mut n = 0;
    let mut rolls = |s: &mut Screen, seconds: f64| {
        for _ in 0..(seconds * 60.0) as usize {
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 60.0);
            s.shot(&format!("ghost-{n:04}"));
            n += 1;
        }
    };
    let none = Modifiers::default();
    let types = |s: &mut Screen, rolls: &mut dyn FnMut(&mut Screen, f64), text: &str| {
        for part in text.split_inclusive(' ') {
            s.types(part);
            rolls(s, 0.07);
        }
        rolls(s, 0.25);
    };
    rolls(&mut s, 0.5);
    types(&mut s, &mut rolls, "Look at the tax as well, it rounds too");
    s.key(Key::Enter, none);
    rolls(&mut s, 1.6);
    types(&mut s, &mut rolls, "And write down in the notes what you changed");
    s.key(Key::Enter, none);
    rolls(&mut s, 1.6);
    // The second is wanted back.
    let last = *s.all(".row-mine.is-ghost").last().unwrap();
    s.over(last);
    rolls(&mut s, 0.8);
    let back = *s.window.ui.query_all_in(last, ".arrives .act").unwrap().last().unwrap();
    s.press_with(back, PointerButton::Primary);
    rolls(&mut s, 1.4);
    s.over_nothing();
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it was read", |s| s.all(".row-mine.is-ghost").is_empty());
    rolls(&mut s, 3.4);
    types(&mut s, &mut rolls, "Leave the tests and look at the shop first");
    s.key(Key::Enter, Modifiers { primary: true, shift: true, ..none });
    rolls(&mut s, 0.8);
    s.until("it left its step for it", |s| s.says(".talk").contains("I leave the tests"));
    rolls(&mut s, 3.0);
}
