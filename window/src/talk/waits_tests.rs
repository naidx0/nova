//! What waits in the talk, with real presses and a real engine.

use nova_desk::Desk;
use stencil_ui::{InputEvent, Key, Modifiers, Pointer, PointerButton};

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
    assert_eq!(s.says(".talk-scroll").matches("say Two").count(), 1, "in one place only");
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
    s.until("and joins it", |s| lines(s) == ["say One\n\nsay Three", "say Two"]);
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

/// Removing the middle bubble slides the next into place. Earlier words and the composer stay still.
#[test]
fn the_list_moves_and_the_talk_stands_still() {
    let mut s = at_work(&["say One", "say Two", "say Three"]);
    let answer = s.all(".answer")[0];
    let stood = s.rect(answer)[1];
    // Where it is drawn: laid out it is there at once.
    let dock = s.rect(s.one(".dock"));
    let gap = s.rect(s.all(".waits-one")[1])[3];
    let top = |s: &Screen| s.window.ui.rect_now(*s.all(".waits-one").last().unwrap()).raw().y;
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
        assert_eq!(s.rect(s.one(".dock")), dock);
        assert_eq!(s.rect(answer)[1], stood, "the talk moved");
    }
    let end = *seen.last().unwrap();
    assert!((was - end - gap).abs() < 1.0, "from {was} to {end}");
    assert!(seen.windows(2).all(|it| it[1] <= it[0] + 0.1), "it goes one way: {seen:?}");
    assert!(seen.windows(2).all(|it| it[0] - it[1] < 14.0), "without a jump: {seen:?}");
    assert!(seen.iter().filter(|it| **it < was - 0.5 && **it > end + 0.5).count() >= 6, "{seen:?}");
}

/// Two that differ in height change their places once on the way of the hand, and once on its way back. Each change goes to the
/// engine, so where the hand lets go is no chance.
#[test]
fn one_that_is_pulled_over_a_higher_one_changes_its_place_once() {
    let long = "say Two\nsay b\nsay c\nsay d\nsay e";
    let mut s = at_work(&["say One", long]);
    let high = |s: &mut Screen, n: usize| {
        let it = s.all(".waits-one")[n];
        s.rect(it)[3]
    };
    let (one, two) = (high(&mut s, 0), high(&mut s, 1));
    assert!(two > 1.5 * one, "one is much higher: {one} and {two}");
    let (pointer, mods, button) = (Pointer::default(), Modifiers::default(), PointerButton::Primary);
    let says = s.all(".waits-says");
    let ((x, from), to) = (s.middle(says[0]), s.middle(says[1]).1 + two / 2.0);
    s.does(InputEvent::PointerMove { x, y: from, pointer, mods });
    s.does(InputEvent::PointerDown { x, y: from, button, clicks: 1, pointer, mods });
    let (steps, before) = (60, lines(&s));
    let (mut was, mut turns) = (before.clone(), vec![]);
    for (n, step) in (0..=steps).chain((0..steps).rev()).enumerate() {
        let y = from + (to - from) * step as f32 / steps as f32;
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.run(32.0);
        // The engine says the order, and at each end of the way it has the time for that.
        if step == steps || n == 2 * steps {
            s.until("the engine's word", |s| (lines(s) == before) != (step == steps));
        }
        let now = lines(&s);
        if now != was {
            turns.push(step);
            was = now;
        }
    }
    s.does(InputEvent::PointerUp { x, y: from, button, pointer, mods });
    assert_eq!(turns.len(), 2, "it changed at these steps of the way there and back: {turns:?}");
    assert_eq!(was, ["say One", long], "it is where it was");
}

/// What the agent writes comes in over them, and what the hand is about to press stays under it.
#[test]
fn what_one_is_about_to_press_stands_still_while_the_agent_writes() {
    let mut s = Screen::with(|folder| std::fs::write(folder.join("cannot-steer"), "").unwrap());
    let more = "sleep 150\nmore \\nOne more line of its answer.\n".repeat(12);
    s.say(&format!("say The till takes each order once now.\nhold\n{more}"));
    s.until("it works", |s| s.says(".answer").contains("The till"));
    s.say("say One");
    s.until("it waits", |s| lines(s).len() == 1);
    s.window.ui.set_viewport(580.0, 370.0, 1.0);
    let policy = s.window.ui.frame_policy();
    s.window.ui.set_frame_policy(stencil_ui::anim::FramePolicy { interacting: true, ..policy });
    s.run(1000.0);
    let line = s.one(".waits-line");
    s.over(line);
    s.run(200.0);
    let away = s.one(".waits-away");
    s.over(away);
    s.run(400.0);
    let at = |s: &Screen| s.window.ui.rect_now(away).raw().y;
    let (was, mut seen, many) = (at(&s), vec![], |s: &Screen| s.says(".answer").matches("One more line").count());
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it writes on", |s| many(s) > 0);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while many(&s) < 10 {
        assert!(std::time::Instant::now() < end, "it never wrote all of it");
        s.frame();
        seen.push(at(&s) - was);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let most = seen.iter().fold(0.0_f32, |most, it| most.max(it.abs()));
    assert!(s.window.ui.node(s.one(".talk-scroll")).scroll.y > 100.0, "the talk went on over it");
    assert!(most < 1.0, "it ran away by {most} points: {seen:?}");
}

fn queued_pair(first: &str) -> Screen {
    let mut s = at_work(&[first, "say Two"]);
    s.until("both messages acknowledged before delivery", |s| {
        let pending = s.window.nova.desk.said_waiting(thing(s));
        pending.len() == 2 && pending.iter().all(|it| it.now)
    });
    assert_eq!(lines(&s), [first, "say Two"]);
    s
}

#[test]
fn when_one_is_read_the_next_stays_in_place() {
    let mut s = queued_pair("hold second");
    let top = |s: &Screen| s.window.ui.rect_now(*s.all(".waits-one").last().unwrap()).raw().y;
    let was = top(&s);
    s.goes_on("go");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while lines(&s).len() == 2 {
        assert!(std::time::Instant::now() < end, "never read");
        s.stands();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(lines(&s), ["say Two"]);
    let mut seen = vec![was, top(&s)];
    for _ in 0..40 {
        next(&mut s);
        seen.push(top(&s));
    }
    s.goes_on("second");
    assert!(seen.windows(2).all(|it| (it[0] - it[1]).abs() < 14.0), "without a jump: {seen:?}");
}

#[test]
fn a_long_talk_follows_delivery_without_a_second_slide() {
    for hidden in [false, true] {
        let mut s = queued_pair("hold second\nsay a\nsay b\nsay c\nsay d\nsay e\nsay f\nsay g");
        s.window.ui.set_viewport(580.0, 370.0, 1.0);
        s.run(1000.0);
        let scroll = s.one(".talk-scroll");
        assert!(s.window.ui.node(scroll).scroll.y > 0.0);
        let last = *s.all(".waits-one").last().unwrap();
        let was = s.window.ui.rect_now(last).raw().y;
        if hidden {
            s.window.rate.covered = Some(|_| true);
            s.run(400.0);
            assert!(s.window.nova.unseen);
        }
        s.goes_on("go");
        if hidden {
            std::thread::sleep(std::time::Duration::from_millis(300));
            s.jump(240.0);
            s.window.rate.covered = Some(|_| false);
        }
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while lines(&s).len() == 2 {
            assert!(std::time::Instant::now() < end, "never read");
            s.stands();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(lines(&s), ["say Two"]);
        assert_eq!(s.one(".waits-one"), last);
        let now = s.window.ui.rect_now(last).raw().y;
        assert!((was - now).abs() < 14.0, "hidden {hidden}, from {was} to {now}");
        for _ in 0..40 {
            let by = crate::glide::off(&s.window.ui, last).y;
            assert!(by.abs() < 0.5, "hidden {hidden}, extra slide of {by}");
            next(&mut s);
        }
        let line = s.rect(s.one(".waits-says"));
        assert!(line[1] + line[3] <= s.rect(s.one(".dock"))[1]);
        s.goes_on("second");
    }
}

/// The answer gains a line in the same layout that drops the middle bubble.
#[test]
fn a_removal_still_glides_when_the_answer_grows() {
    let mut s = at_work(&["say One", "say Two", "say Three"]);
    let nodes = s.all(".waits-one");
    let (list, scroll) = (s.one(".waits-all"), s.one(".talk-scroll"));
    let doc = &mut s.window.ui;
    let first = doc.rect_now(nodes[0]).raw().y;
    let was = doc.rect_now(nodes[2]).raw().y;
    doc.remove(nodes[1]);
    doc.set_style(list, "margin-top: 20px");
    // Take both layout positions before moves: rect already includes a live translation after it.
    let first_end = doc.rect(nodes[0]).raw().y;
    let end = doc.rect(nodes[2]).raw().y;
    assert!(was - end > 30.0);
    super::waits::moves(doc, list, scroll);
    let above = first_end + crate::glide::off(doc, nodes[0]).y;
    assert!((above - first).abs() < 1.0, "first moved from {first} to {above}");
    let by = crate::glide::off(doc, nodes[2]).y;
    assert!((end + by - was).abs() < 1.0, "from {was} to {end} with {by}");
}

#[test]
fn a_removal_while_away_does_not_replay_the_whole_answer() {
    let mut s = at_work(&["say One", "say Two", "say Three"]);
    let thing = thing(&s);
    let middle = s.window.nova.desk.said_waiting(thing)[1].item;
    s.window.rate.covered = Some(|_| true);
    s.run(400.0);
    assert!(s.window.nova.unseen);
    act(&mut s, |desk| _ = desk.remove(thing, middle));
    s.until("removed in the desk", |s| s.window.nova.desk.said_waiting(thing).len() == 2);
    s.jump(240.0);
    let list = s.one(".waits-all");
    s.window.ui.set_style(list, "margin-top: 2000px");
    s.window.rate.covered = Some(|_| false);
    s.frame();
    assert_eq!(lines(&s), ["say One", "say Three"]);
    assert!(s.window.ui.max_scroll(s.one(".talk-scroll")).y > 1000.0);
    for node in s.all(".waits-one") {
        let by = crate::glide::off(&s.window.ui, node).y;
        assert!(by.abs() < 0.5, "replaying {by}px");
    }
}

/// Scrolling takes up the new line above the queue. Do not compensate it a second time.
#[test]
fn a_line_that_scrolled_away_does_not_move_the_first_bubble() {
    let mut s = at_work(&["say One", "say Two", "say Three"]);
    s.window.ui.set_viewport(580.0, 370.0, 1.0);
    s.run(800.0);
    let nodes = s.all(".waits-one");
    let (list, scroll) = (s.one(".waits-all"), s.one(".talk-scroll"));
    let doc = &mut s.window.ui;
    let y = doc.node(scroll).scroll.y;
    assert!(y > 0.0);
    doc.remove(nodes[1]);
    doc.set_style(list, "margin-top: 20px; padding-bottom: 100px");
    doc.rect(list);
    doc.set_scroll(scroll, 0.0, y + 20.0);
    super::waits::moves(doc, list, scroll);
    let by = crate::glide::off(doc, nodes[0]).y;
    assert!(by.abs() < 0.5, "first bubble moved by {by}");
}

#[test]
fn rewrapping_the_same_bubbles_never_replays_the_height_of_the_talk() {
    let mut s = at_work(&["say One", "say Two"]);
    let nodes = s.all(".waits-one");
    let (list, scroll) = (s.one(".waits-all"), s.one(".talk-scroll"));
    let doc = &mut s.window.ui;
    doc.set_style(list, "margin-top: 2000px");
    doc.set_style(nodes[0], "padding-bottom: 20px");
    doc.rect(list);
    super::waits::moves(doc, list, scroll);
    for node in nodes {
        let by = crate::glide::off(doc, node).y;
        assert!(by.abs() < 0.5, "replaying {by}px");
    }
}

/// However many wait, the conversation keeps its full viewport and its only scrollbar.
#[test]
fn many_of_them_scroll_with_the_talk() {
    let mut s = at_work(&["say One"]);
    let dock = s.rect(s.one(".dock"));
    let it = thing(&s);
    for n in 0..14 {
        act(&mut s, |d| {
            d.typed(it, &format!("say More {n}"));
            d.send(it, None);
        });
    }
    s.until("all wait", |s| lines(s).len() == 15);
    s.run(400.0);
    assert_eq!(s.all(".talk-scroll .waits-line").len(), 15);
    assert_eq!(s.rect(s.one(".dock")), dock);
    assert_eq!(s.window.ui.max_scroll(s.one(".waits-all")).y, 0.0);
    assert!(s.window.ui.max_scroll(s.one(".talk-scroll")).y > 0.0);
}

/// Its ground, and whether dots run around it.
fn looks(s: &Screen, node: stencil_ui::NodeId) -> (String, bool) {
    let style = &s.window.ui.node(node).style().computed;
    let ground = style.color(stencil_ui::css::Property::BackgroundColor).to_rgba8();
    (format!("{ground:?}"), s.window.ui.closest(node, ".waits-queued").is_some())
}

/// What goes into the work is a bubble like any other from the first picture on, and it is the same one when it was read. Only
/// what waits is pale and has dots (number 117).
#[test]
fn what_goes_into_the_work_is_a_whole_bubble_from_the_first_picture() {
    let mut s = Screen::new();
    s.say("between\nsay The till takes each order once now.\nhold");
    s.until("it works", |s| s.says(".answer").contains("The till"));
    let whole = looks(&s, s.one(".row-mine .bubble"));
    let it = thing(&s);
    act(&mut s, |d| {
        d.typed(it, "say The other till");
        d.send(it, None);
    });
    for picture in 0..60 {
        next(&mut s);
        let all = s.all(".waits-says");
        assert_eq!(all.len(), 1, "picture {picture}");
        assert_eq!(looks(&s, all[0]), whole, "picture {picture}");
        assert_eq!(s.says(".waits-note"), "Sent", "picture {picture}");
    }
    s.until("its agent has it", |s| s.window.nova.desk.said_waiting(it)[0].there);
    assert_eq!(looks(&s, s.one(".waits-says")), whole);
    let [x, _, w, h] = s.seen(s.one(".waits-says"));
    // One that is to wait.
    act(&mut s, |d| {
        d.typed(it, "say Later");
        d.send(it, Some(nova_model::How::Next));
    });
    s.until("both", |s| lines(s).len() == 2);
    let later = looks(&s, s.all(".waits-says")[1]);
    assert!(later.1 && later.0 != whole.0, "{later:?} {whole:?}");
    // Read: the same bubble, and no word under it.
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it was read", |s| s.all(".row-mine .bubble").len() >= 2);
    s.run(400.0);
    let read = s.all(".row-mine .bubble")[1];
    let [x2, _, w2, h2] = s.seen(read);
    assert_eq!((looks(&s, read), [x2, w2, h2]), (whole, [x, w, h]));
}

/// One line in the "+" of the box lets it wait. It is there while somebody works that would take it at once, and something is
/// written.
#[test]
fn one_line_in_the_plus_lets_it_wait() {
    const LINE: &str = "Send when it is done";
    let mut s = Screen::new();
    s.say("between\nsay The till takes each order once now.\nhold");
    s.until("it works", |s| s.says(".answer").contains("The till"));
    let it = thing(&s);
    let plus = format!("#plus-{it}");
    s.press(&plus);
    s.until("the menu", |s| !s.all(".pop").is_empty());
    assert!(!s.says(".pop").contains(LINE), "nothing is written: {}", s.says(".pop"));
    key(&mut s, Key::Escape, Modifiers::default());
    s.run(300.0);
    act(&mut s, |d| d.typed(it, "say Later"));
    s.press(&plus);
    s.until("the line", |s| s.says(".pop").contains(LINE));
    s.choose(LINE);
    s.until("it waits", |s| s.window.nova.desk.said_waiting(it).iter().any(|it| it.text == "say Later" && !it.sent));
    assert_eq!((s.typed(".box .field"), s.each(".waits-next")), ("", vec!["Queued".into()]));

    // This one takes nothing before it is done, and the box says so.
    let mut s = at_work(&[]);
    let it = thing(&s);
    act(&mut s, |d| d.typed(it, "say Later"));
    s.press(&format!("#plus-{it}"));
    s.until("the menu", |s| !s.all(".pop").is_empty());
    assert!(!s.says(".pop").contains(LINE), "{}", s.says(".pop"));
    assert_eq!(s.says(".reads-late"), "Reads it when it is done");
}

/// As a person sees it: one that was sent into the turn, one that is written in, and two behind it.
fn posed() -> Screen {
    let mut s = Screen::new();
    s.say("between\nsay The till takes each order once now. I am looking at the letters that came since Monday.\nhold");
    s.until("it works", |s| s.says(".answer").contains("The till"));
    s.say("Use the till of the shop and not the one of the bakery");
    s.until("it is with the agent", |s| s.says(".waits-note") == "Sent");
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
    s.until("four wait", |s| lines(s).len() == 4);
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
        key(&mut s, Key::Escape, Modifiers::default());
        act(&mut s, |d| d.typed(it, "And close the till at six"));
        s.press(&format!("#plus-{it}"));
        s.run(300.0);
        s.still(&format!("waits-{look}-480-5-plus"));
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
