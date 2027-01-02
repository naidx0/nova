use nova_desk::View;
use nova_model::routines::{Came, DoRoutine};
use stencil_ui::css::{Image, Property, Value};
use stencil_ui::{EditCommand, InputEvent, Key, Modifiers, PointerButton, TextPos};

use crate::tests::Screen;

#[test]
fn before_the_first_list_nova_is_not_away() {
    let mut s = Screen::new();
    let nova = &mut s.window.nova;
    nova.desk = nova_desk::Desk::open([], 0, [0; 16]);
    assert!(nova.desk.nova().is_none());
    assert_eq!(super::at_work(nova), None);
}

/// On a computer that starts slowly the first press on Nova only brought a sentence, and one had to press again.
#[test]
fn who_presses_on_nova_before_it_is_there_gets_it_when_it_is() {
    for (way, comes) in [(super::page as fn(&mut crate::nova::Nova), ".pane.on #itself"), (super::come, ".from-nova")] {
        let mut s = screen();
        // Its computer has said nothing yet.
        let nova = &mut s.window.nova;
        let known = std::mem::replace(&mut nova.desk, nova_desk::Desk::open([], 0, [0; 16]));
        way(nova);
        assert!(nova.note().is_some());
        nova.desk = known;
        s.run(300.0);
        assert_eq!(s.all(comes).len(), 1, "{comes}");
        assert_eq!(s.window.nova.note(), None, "nobody waits any longer");
    }
}

fn ctrl() -> Modifiers {
    Modifiers { primary: true, ..Modifiers::default() }
}

/// A talk in front, and Nova is known.
fn screen() -> Screen {
    let mut s = Screen::new();
    s.until("Nova is known", |s| s.window.nova.desk.nova().is_some());
    s.say("say The shop is mended.");
    s.until("an answer", |s| s.says(".answer").contains("mended"));
    s.until("it rests", |s| !s.window.nova.desk.paper(s.window.nova.here().unwrap()).works);
    s
}

/// Its talk over what is in front.
fn calls(s: &mut Screen) {
    s.key(Key::Char('j'), ctrl());
    s.run(300.0);
}

fn nova(s: &Screen) -> nova_model::ThingId {
    s.window.nova.desk.nova().unwrap()
}

#[test]
fn one_key_brings_novas_talk_over_the_list_and_the_same_key_puts_it_away() {
    let mut s = screen();
    let front = s.window.nova.desk.front();
    s.types("half a word");
    s.key(Key::Char('j'), ctrl());
    s.run(300.0);
    let glass = s.one(".from-nova");
    let [x, y, w, h] = s.rect(glass);
    assert_eq!([x, y, w, h], [8.0, 48.0, 398.0, 900.0 - 48.0 - 42.0]);
    // It types there at once, and what is in front stays with its own words.
    s.types("hell");
    // A letter that nothing has the keyboard for is for Nova too, and not for what lies under it.
    s.window.ui.blur();
    s.key(Key::Char('o'), Modifiers::default());
    s.types("o");
    assert_eq!(s.window.nova.desk.paper(nova(&s)).text, "hello");
    assert_eq!(s.window.nova.desk.front(), front);
    s.key(Key::Char('j'), ctrl());
    s.run(300.0);
    assert!(s.all(".from-nova").is_empty());
    s.types("!");
    let here = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(here).text, "half a word!");
    // What was typed there is there again. Escape and Ctrl+W close it, and nothing under it.
    let tabs = s.window.nova.desk.tabs().len();
    for key in [(Key::Escape, Modifiers::default()), (Key::Char('w'), ctrl())] {
        calls(&mut s);
        s.run(200.0);
        assert_eq!(s.window.nova.desk.paper(nova(&s)).text, "hello");
        s.key(key.0, key.1);
        s.run(200.0);
        assert!(s.all(".from-nova").is_empty(), "{key:?}");
    }
    assert_eq!(s.window.nova.desk.tabs().len(), tabs);
}

#[test]
fn what_is_in_front_goes_with_the_words_until_it_is_taken_off() {
    let mut s = screen();
    let name = s.window.nova.desk.look(s.window.nova.desk.front()).name.to_owned();
    s.key(Key::Char('j'), ctrl());
    s.run(300.0);
    s.say("say Yes.");
    s.until("its answer", |s| s.says(".from-nova .answer").contains("Yes."));
    assert!(s.log().contains(&format!("Open in front of me: [{name}](nova:")), "{}", s.log());
    let mine = s.says(".from-nova .row-mine .bubble");
    assert_eq!(mine, "say Yes.", "the person does not read the link");
    assert!(s.says(".from-nova .row-mine .under").contains(&name));
    s.until("it rests", |s| !s.window.nova.desk.paper(nova(s)).works);
    s.press(".from-nova .along");
    s.say("say Without.");
    s.until("its answer", |s| s.says(".from-nova .answer").contains("Without."));
    // What is written down about the first one goes along, with what was in front then.
    let log = s.log();
    let along = |line: &&str| {
        line.starts_with("say ") && line.split("What you are at:").next().unwrap().contains("Open in front of me")
    };
    assert_eq!(log.lines().filter(along).count(), 1, "{log}");
}

/// "Open my connections", said to the talk over the window: the list comes over it, and with its key the talk is there
/// again with what I had said.
#[test]
fn nova_opens_a_list_of_the_settings_for_me_and_its_key_leads_back() {
    let mut s = screen();
    s.key(Key::Char('j'), ctrl());
    s.run(300.0);
    for (n, (what, name)) in
        [("connections", "Connections"), ("keys", "Shortcuts"), ("settings", "Appearance")].into_iter().enumerate()
    {
        s.say(&format!(r#"tool app {{"do":"show","what":"{what}"}}"#));
        s.until(name, |s| {
            let there = if what == "connections" { !s.all(".shop").is_empty() } else { s.says(".set-head h2") == name };
            there && s.all(".from-nova").is_empty()
        });
        s.until("it rests", |s| !s.window.nova.desk.paper(nova(s)).works);
        s.key(Key::Char('j'), ctrl());
        s.until("its talk again", |s| !s.all(".from-nova textarea").is_empty() && s.all(".set").is_empty());
        s.run(300.0);
        assert_eq!(s.all(".from-nova .row-mine").len(), n + 1);
        let front = if what == "connections" { "In front: Connections." } else { "In front: Settings." };
        s.until("its answer", |s| s.says(".from-nova .answer").contains(front));
    }
    s.key(Key::Char('j'), ctrl());
    s.run(300.0);
    assert!(s.all(".from-nova").is_empty());
    assert_eq!(s.window.nova.desk.front(), View::Connections, "that one is a page, in a tab of its own");
}

#[test]
fn side_by_side_makes_a_pane_of_it_and_its_cross_takes_it_away() {
    let mut s = screen();
    let front = s.window.nova.desk.front();
    calls(&mut s);
    s.run(300.0);
    s.press("#reach-beside");
    s.run(300.0);
    let it = View::Thing(nova(&s));
    assert!(s.all(".from-nova").is_empty());
    assert_eq!(s.window.nova.desk.tab().unwrap().views(), [front, it]);
    // The keyboard is in its box, and not in the one that just went.
    s.types("hello");
    assert_eq!(s.window.nova.desk.paper(nova(&s)).text, "hello");
    // What Nova asks there is Nova's, and the talk beside it needs nobody.
    for _ in 0.."hello".len() {
        s.does(InputEvent::Command(EditCommand::DeleteBackward));
    }
    s.say("free 19:30, 21:00");
    s.until("it asks", |s| !s.all(".question .pill").is_empty());
    assert!(!s.window.nova.desk.tabs()[0].needs_you);
    // The key goes to it and, when it is there, takes it away.
    s.key(Key::Char('j'), ctrl());
    s.run(100.0);
    assert_eq!(s.window.nova.desk.tab().unwrap().views(), [front]);
    assert!(s.all(".from-nova").is_empty());
}

#[test]
fn who_answers_as_nova_is_chosen_on_the_glass_and_the_glass_stays() {
    let mut s = screen();
    calls(&mut s);
    s.run(300.0);
    s.types("half a word");
    let model = format!("#model-{}", nova(&s));
    let [x, _, w, h] = s.rect(s.one(&model));
    let glass = s.rect(s.one(".from-nova"));
    assert!(h <= 28.0 && w <= 120.0 && x + w < glass[0] + glass[2], "as small as in any box: {w} by {h}");
    s.press(&model);
    s.run(300.0);
    let [left, top, wide, high] = s.rect(s.one(".reach-models"));
    let [_, y, ..] = s.rect(s.one(".from-nova .box"));
    assert!(
        left >= glass[0] && left + wide <= glass[0] + glass[2] && top > glass[1] && top + high <= y,
        "it covers neither the box nor what is beside the glass"
    );
    // A press on another one takes it, and Escape puts away the list alone.
    let was = s.window.nova.desk.pick_of(nova(&s)).unwrap();
    let other = s.all(".reach-models .model-row:not(.on) .model-one")[0];
    s.press_with(other, stencil_ui::PointerButton::Primary);
    let now = s.window.nova.desk.pick_of(nova(&s)).unwrap();
    assert_ne!((was.agent, was.model), (now.agent, now.model));
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert!(s.all(".reach-models").is_empty() && s.all(".from-nova").len() == 1);
    s.types("!");
    assert_eq!(s.window.nova.desk.paper(nova(&s)).text, "half a word!", "the keyboard is in the box again");
    // By a press beside it as well, and with the same press that brought it.
    for beside in [".from-nova .reach-name", &model] {
        s.press(&model);
        s.run(300.0);
        assert_eq!(s.all(".reach-models").len(), 1);
        s.press(beside);
        s.run(300.0);
        assert!(s.all(".reach-models").is_empty() && s.all(".from-nova").len() == 1, "{beside}");
    }
}

#[test]
fn a_number_and_enter_answer_what_nova_asks_and_a_time_stays_a_time() {
    let mut s = screen();
    calls(&mut s);
    // So low that the talk is longer than its place.
    s.window.ui.set_viewport(1280.0, 440.0, 1.0);
    s.run(300.0);
    s.say("free 19:30, 21:00");
    s.until("it asks", |s| !s.all(".from-nova .question .pill").is_empty());
    s.run(400.0);
    // It stands under the last words and covers none of them.
    let mine = *s.all(".from-nova .row-mine .under").last().unwrap();
    let ([_, y, _, h], [_, asks, ..]) = (s.rect(mine), s.rect(s.one(".from-nova .question")));
    assert!(y + h <= asks + 0.5, "{} is under {asks}", y + h);
    s.window.ui.set_viewport(1280.0, 900.0, 1.0);
    s.run(100.0);
    assert_eq!(s.says(".from-nova .pill kbd"), "1\n2");
    s.types("2");
    assert_eq!(s.says(".from-nova .lit-one"), "21:002");
    s.types("1:30 is better");
    assert!(s.all(".from-nova .lit-one").is_empty(), "that is no number of an answer");
    for _ in 0.."1:30 is better".len() {
        s.does(InputEvent::Command(EditCommand::DeleteBackward));
    }
    s.key(Key::Enter, Modifiers::default());
    s.until("it is answered", |s| s.window.nova.desk.questions(nova(s)).is_empty());
    s.until("it says what", |s| s.says(".from-nova .answered").contains("21:00"));
    s.until("it says more", |s| s.all(".from-nova .bubble").len() > 2);
    s.run(200.0);
    let bubbles: Vec<_> = s.all(".from-nova .bubble").into_iter().map(|b| s.rect(b)).collect();
    assert!(bubbles.windows(2).all(|two| two[0][1] + two[0][3] + 4.0 <= two[1][1]), "{bubbles:?}");
}

/// It opens what I asked for while its talk lies over the window: its row stands in the talk, and when I close that I see it.
#[test]
fn what_nova_opened_under_its_talk_is_in_front_when_the_talk_goes() {
    let mut s = screen();
    calls(&mut s);
    s.say("tool open {\"what\": \"https://shop.example/plums\", \"asked\": true}\nsay The plums are there.");
    s.until("its answer", |s| s.says(".from-nova .answer").contains("The plums are there."));
    s.until("it rests", |s| !s.window.nova.desk.paper(nova(s)).works);
    s.run(600.0);
    for it in s.all(".from-nova .took") {
        s.window.ui.click(it);
    }
    s.run(400.0);
    let row = s.each(".from-nova .work-line");
    assert!(
        row.iter().any(|it| it.starts_with("Opened") && it.contains("shop.example")),
        "{row:?} in {}",
        s.says(".from-nova")
    );
    s.press("#reach-close");
    s.run(400.0);
    assert!(s.all(".from-nova").is_empty());
    let d = &s.window.nova.desk;
    let page = d.front().thing().and_then(|it| d.thing(it)).map(|it| it.kind.clone());
    assert!(matches!(&page, Some(nova_model::Kind::Page { url, .. }) if url.contains("shop.example")), "{page:?}");
}

/// `NOVA_PICTURES=<folder>`: what it opened stands as a row in its talk.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_what_nova_opened() {
    for theme in ["gray", "black"] {
        let mut s = screen();
        s.window.nova.act(|d| _ = d.set("frame", theme));
        calls(&mut s);
        s.say("tool open {\"what\": \"https://shop.example/plums\", \"asked\": true}\nsay The plums are there.");
        s.until("its answer", |s| s.says(".from-nova .answer").contains("The plums are there."));
        s.until("it rests", |s| !s.window.nova.desk.paper(nova(s)).works);
        s.run(600.0);
        s.shots(&format!("nova-opened-folded-{theme}"), &[(1440.0, 900.0)], 600.0);
        for it in s.all(".from-nova .took") {
            s.window.ui.click(it);
        }
        s.run(600.0);
        s.shots(&format!("nova-opened-{theme}"), &[(1440.0, 900.0), (480.0, 800.0)], 600.0);
    }
}

#[test]
fn its_edge_is_dragged_and_it_is_as_wide_the_next_time() {
    let mut s = screen();
    calls(&mut s);
    s.run(300.0);
    let wide = |s: &mut Screen| {
        let glass = s.one(".from-nova");
        s.rect(glass)[2]
    };
    let edge = |s: &mut Screen| {
        let grip = s.one(".reach-grip");
        s.middle(grip)
    };
    let (x, y) = edge(&mut s);
    s.pulls((x, y), (x + 100.0, y));
    s.run(50.0);
    assert_eq!(wide(&mut s), 498.0);
    s.press("#reach-close");
    s.run(300.0);
    calls(&mut s);
    s.run(300.0);
    assert_eq!(wide(&mut s), 498.0, "as one left it");
    let grip = s.one(".reach-grip");
    s.window.ui.focus(grip);
    s.key(Key::Right, Modifiers::default());
    s.run(50.0);
    assert_eq!(wide(&mut s), 522.0, "the arrows do it too");
    let (x, y) = edge(&mut s);
    s.pulls((x, y), (x + 4000.0, y));
    s.run(50.0);
    assert_eq!(wide(&mut s), 864.0, "what one is at stays in sight");
    let ((x, y), pointer, mods) = (edge(&mut s), stencil_ui::Pointer::default(), Modifiers::default());
    let button = stencil_ui::PointerButton::Primary;
    s.does(InputEvent::PointerDown { x, y, button, clicks: 2, pointer, mods });
    s.does(InputEvent::PointerUp { x, y, button, pointer, mods });
    s.run(50.0);
    assert_eq!(wide(&mut s), 398.0, "a double press puts it back");
}

/// Goes there with Tab, as somebody without a pointer does, and presses it.
fn by_key(s: &mut Screen, what: &str) {
    let to = s.one(what);
    for _ in 0..40 {
        if s.window.ui.focused() == Some(to) {
            s.key(Key::Enter, Modifiers::default());
            return s.run(300.0);
        }
        s.key(Key::Tab, Modifiers::default());
    }
    panic!("Tab never comes to {what}");
}

#[test]
fn everything_on_the_glass_is_pressed_by_pointer_and_by_key() {
    let ways: [fn(&mut Screen, &str); 2] = [
        |s, what| {
            s.press(what);
            s.run(300.0);
        },
        by_key,
    ];
    for press in ways {
        let mut s = screen();
        let front = s.window.nova.desk.front();
        calls(&mut s);
        // What one could begin with goes into the box, and nothing is sent.
        s.until("its talk is here", |s| !s.all(".reach-first button").is_empty());
        press(&mut s, ".reach-first button:first-of-type");
        assert_eq!(s.window.nova.desk.paper(nova(&s)).text, "What is everyone working on?");
        assert_eq!(s.window.nova.desk.rows(nova(&s)), 0);
        for _ in 0.."What is everyone working on?".len() {
            s.does(InputEvent::Command(EditCommand::DeleteBackward));
        }
        // Off and on again.
        press(&mut s, ".from-nova .along");
        assert_eq!(s.all(".from-nova .along.off").len(), 1);
        press(&mut s, ".from-nova .along");
        assert!(s.all(".from-nova .along.off").is_empty());
        s.say("free 19:30, 21:00");
        s.until("it asks", |s| !s.all(".from-nova .question .pill").is_empty());
        s.run(500.0);
        press(&mut s, ".from-nova .question .pill:last-child");
        s.until("it says what", |s| s.says(".from-nova .answered").contains("21:00"));
        // What went along is one press away, and stays in front.
        press(&mut s, ".from-nova .with-open");
        assert_eq!(s.window.nova.desk.front(), front);
        if s.all(".from-nova").is_empty() {
            calls(&mut s);
        }
        press(&mut s, "#reach-close");
        assert!(s.all(".from-nova").is_empty());
        calls(&mut s);
        press(&mut s, "#reach-beside");
        assert_eq!(s.window.nova.desk.tab().unwrap().views().len(), 2);
    }
}

/// Pictures to be looked at: `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "needs a graphics card, and somebody who looks"]
fn pictures() {
    let mut s = screen();
    s.window.ui.set_viewport(1280.0, 800.0, 2.0);
    calls(&mut s);
    s.run(500.0);
    s.shot("nova-first");
    s.say("say A quiet night. Refund rules is done.\\n\\nLaunch page stopped, its key is out of date.");
    s.until("its answer", |s| s.says(".from-nova .answer").contains("out of date"));
    s.until("it rests", |s| !s.window.nova.desk.paper(nova(s)).works);
    s.say("free 19:30, 21:00");
    s.until("it asks", |s| !s.all(".from-nova .question .pill").is_empty());
    s.run(900.0);
    s.shot("nova");
    let grip = s.one(".reach-grip");
    let (x, y) = s.middle(grip);
    s.pulls((x, y), (x + 120.0, y));
    s.run(300.0);
    s.shot("nova-wide");
    s.press("#reach-beside");
    s.run(900.0);
    s.shot("beside");
}

/// Its own place, as with a press on its face.
fn place(s: &mut Screen) {
    s.press("#nova-tile");
    s.run(300.0);
}

fn makes(s: &mut Screen, words: &str) -> nova_model::RoutineId {
    let words = words.to_owned();
    let many = s.window.nova.desk.routines().len();
    assert!(s.window.nova.act(|d| d.add_routine(&words)));
    s.until("the engine has it", |s| s.window.nova.desk.routines().get(many).is_some_and(|it| it.rev > 0));
    s.window.nova.desk.routines()[many].id
}

/// With large letters in a low window it opened at its end, and the face or the question was cut in half.
#[test]
fn before_the_first_word_nothing_of_novas_talk_is_cut_however_large_the_letters() {
    for (wide, high, size) in [(1440.0, 900.0, 100), (860.0, 600.0, 100), (860.0, 600.0, 150), (860.0, 600.0, 200)] {
        let mut s = screen();
        s.window.nova.act(|d| d.show_size(size));
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(300.0);
        calls(&mut s);
        s.until("its talk is here", |s| !s.all(".from-nova .reach-first").is_empty());
        s.run(600.0);
        let at = format!("{wide} by {high} at {size} %");
        s.shot(&format!("nova-first-{wide}-{high}-{size}"));
        let [bar, paper] = [".from-nova .reach-bar", ".from-nova .box"].map(|it| {
            let node = s.one(it);
            s.rect(node)
        });
        let ask = s.one(".from-nova .reach-first p");
        assert!(s.rect(ask)[3] > 0.0, "the question is there, {at}");
        let all = s.window.ui.children(s.one(".from-nova .reach-first")).to_vec();
        for it in all {
            let [_, y, _, h] = s.rect(it);
            assert!(h == 0.0 || y >= bar[1] + bar[3] - 0.5, "{at}: from {y} for {h} under the head {bar:?}");
            assert!(y + h <= paper[1] + 0.5, "{at}: from {y} for {h} behind the box {paper:?}");
        }
    }
}

/// Its face stood there twice, one above the other. The large one is where Nova shows itself, and the small one comes with
/// the first word.
#[test]
fn the_face_of_nova_is_in_its_empty_talk_once_and_goes_to_the_head_with_the_first_word() {
    let mut s = screen();
    calls(&mut s);
    s.until("its talk is here", |s| !s.all(".from-nova .reach-first").is_empty());
    s.run(300.0);
    let faces = |s: &Screen| [".reach-first", ".reach-name"].map(|it| s.all(&format!(".from-nova {it} .glyph")).len());
    assert_eq!((faces(&s), s.says(".from-nova .reach-name b")), ([1, 0], "Nova".into()));
    s.say("say One");
    s.until("an answer", |s| s.says(".from-nova").contains("One") && s.window.nova.desk.running().is_empty());
    s.run(300.0);
    assert_eq!(faces(&s), [0, 1]);
}

/// The first thing at the left is Nova. One press shows what it does by itself, and one more stops it.
#[test]
fn nova_stands_over_the_list_and_what_it_does_by_itself_is_stopped_with_two_presses() {
    let mut s = screen();
    let id = makes(&mut s, "Every day at 8 say Two orders");
    let left = s.one(".left");
    // As somebody in a list of chats: the face at the left, its words beside it.
    let [row, face, name, says] =
        ["#nova-tile", "#nova-tile .nova-face", "#nova-tile b", "#nova-tile .nova-says"].map(|it| {
            let node = s.one(it);
            s.rect(node)
        });
    let [_, ly, lw, _] = s.rect(left);
    // "Nova face larger in its current sidebar box, dont make the box itself bigger ... 36 might be nice": it was 28. Around
    // the same middle, so that neither the words nor the height of the row know of it. Still not taller than its two lines.
    let group = s.rect(s.window.ui.query_all_in(s.one("#default"), "span").unwrap()[0])[0];
    assert_eq!((row[3], face[0], face[2], name[0]), (52.0, group - 4.0, 36.0, group + 38.0));
    assert!(
        name[0] == says[0] && name[0] >= face[0] + face[2] + 6.0 && says[1] >= name[1] + name[3],
        "{name:?} over {says:?} beside {face:?}"
    );
    assert!(face[1] >= name[1] && face[1] + face[3] <= says[1] + says[3], "{face:?} beside {name:?} and {says:?}");
    let air = [face[0] - row[0], face[1] - row[1], row[1] + row[3] - face[1] - face[3]];
    assert_eq!(air, [8.0; 3], "as much beside it as over and under it");
    assert_eq!(says[0] + says[2], lw - 20.0, "it ends where every row ends");
    let list = s.rect(s.one(".left .list"))[1];
    assert!(row[1] >= ly && list > row[1] + row[3], "over all sessions: {row:?}, {list}");
    assert!(s.all("#nova").is_empty(), "one face, and not a second one over it");
    let tabs = s.window.nova.desk.tabs().len();
    place(&mut s);
    assert_eq!(s.window.nova.desk.front(), View::Thing(nova(&s)));
    assert_eq!(s.window.nova.desk.tabs().len(), tabs, "it is no tab");
    let [px, _, pw, _] = s.rect(s.one(".beside-nova"));
    assert_eq!((px + pw, pw), (1440.0, 320.0));
    let [tx, _, tw, _] = s.rect(s.one(".pane"));
    assert_eq!(tx + tw, px, "beside the talk, and not over it");
    let row = s.says(&format!("#itself-{id}"));
    assert!(row.starts_with("Say Two orders") && row.ends_with(" at 8:00"), "only its name and when: {row}");
    s.press(&format!("#switch-{id}"));
    s.until("it is off", |s| s.window.nova.desk.routines()[0].paused.is_some());
    s.run(100.0);
    // The same button shuts it, also for the next time.
    s.press("#itself");
    s.run(300.0);
    let [tx, _, tw, _] = s.rect(s.one(".pane"));
    assert_eq!(tx + tw, 1432.0);
    let mut s = s.again();
    place(&mut s);
    assert!(s.all(".nova-does").is_empty());
}

#[test]
fn a_routine_says_in_the_talk_that_it_was_made_and_that_it_ran_and_both_lead_to_it() {
    let mut s = screen();
    place(&mut s);
    s.say(r#"tool routine {"what":"say Two orders","when":"every day at 8"}"#);
    s.until("the piece", |s| s.says(".nova-piece").starts_with("Say Two orders"));
    s.until("it rests", |s| !s.window.nova.desk.paper(nova(s)).works);
    let id = s.window.nova.desk.routines()[0].id;
    // A press opens it where it stands, and what is changed is changed beside it.
    s.press(".nova-piece .entry");
    s.run(100.0);
    assert_eq!(s.says(".nova-piece .does-what"), "say Two orders");
    s.press(".nova-piece [data-does=change]");
    s.run(100.0);
    let row = format!("#itself-{id}");
    assert_eq!(s.all(&format!("{row}.open .does-form")).len(), 1);
    s.press(&format!("{row} [data-does=leave]"));
    assert!(s.says(&row).starts_with("Say Two orders"), "a line begins large, however it was said: {}", s.says(&row));
    s.press(&format!("{row} [data-does=\"now\"]"));
    s.until("it ran, and says why and what came of it", |s| {
        s.says(".itself-line").ends_with(", started by you") && s.says(".answer").contains("Two orders")
    });
    s.until("and there, too", |s| s.says(&format!("{row} .centre-runs")).contains("Two orders"));
    // Shut, the line brings it back with the row open.
    s.press("#itself");
    s.run(300.0);
    let last = *s.all(".itself-line").last().unwrap();
    s.press_with(last, stencil_ui::PointerButton::Primary);
    s.run(300.0);
    assert_eq!(s.all(&format!("{row}.open")).len(), 1);
    // In other words, and then away. The switch stops what comes, and this what goes on now.
    s.rewrites(&row, "Every hour", "sleep 60000");
    s.until("it is changed", |s| s.window.nova.desk.routine(id).unwrap().when.words() == "every hour");
    s.press(&format!("{row} [data-does=\"now\"]"));
    s.until("it is at it", |s| !s.all(&format!("{row} [data-does=\"stop\"]")).is_empty());
    s.press(&format!("{row} [data-does=\"stop\"]"));
    s.until("it stopped", |s| !s.all(&format!("{row} [data-does=\"now\"]")).is_empty());
    s.press(&format!("{row} [data-does=\"more\"]"));
    s.choose("Remove");
    s.until("it is gone", |s| s.window.nova.desk.routines().is_empty() && s.all(&row).is_empty());
}

/// There is no room for both, so it lies over the talk, and goes as everything does that lies over something.
#[test]
fn in_a_small_window_what_it_does_lies_over_the_talk() {
    let mut s = screen();
    s.window.ui.set_viewport(960.0, 700.0, 1.0);
    s.run(100.0);
    let id = makes(&mut s, "Every day at 8 say Two orders");
    place(&mut s);
    assert!(s.all(".nova-does").is_empty());
    for goes in ["Escape", "the button"] {
        s.press("#itself");
        s.run(300.0);
        let ([x, y, w, h], [_, by, _, bh]) = (s.rect(s.one(".sheet .nova-does")), s.rect(s.one("#itself")));
        assert!(y >= by + bh && x + w <= 960.0 && y + h <= 700.0, "under its button and all in the window");
        assert_eq!(s.all(&format!(".sheet #switch-{id}")).len(), 1);
        if goes == "Escape" {
            s.key(Key::Escape, Modifiers::default())
        } else {
            s.press("#itself")
        }
        s.run(300.0);
        assert!(s.all(".nova-does").is_empty(), "{goes}");
    }
    // Without a list at the left its face is in the strip.
    s.window.ui.set_viewport(800.0, 700.0, 1.0);
    s.run(100.0);
    assert_eq!((s.all("#nova").len(), s.all("#nova-tile").len()), (1, 0));
}

#[test]
fn the_face_over_the_list_says_what_it_does_or_said_last_and_calls_when_it_needs_me() {
    let mut s = screen();
    place(&mut s);
    s.say("say All is quiet.");
    s.until("its last words", |s| s.says(".nova-says") == "All is quiet.");
    assert!(s.all(".nova-face .needs").is_empty());
    assert!(!s.says(".nova-time").is_empty(), "and when that was");
    s.say("free 19:30, 21:00");
    s.until("it asks", |s| !s.all(".question .pill").is_empty() && s.all(".nova-face .needs").len() == 1);
    assert_eq!(s.all(".nova-face .glyph .needs .ico").len(), 1, "one sign, on the face itself");
    s.run(500.0);
    let [said, asked] = [".row-answer .bubble", ".question .asked"].map(|it| {
        let node = s.all(it)[0];
        s.rect(node)[0]
    });
    assert_eq!(asked, said, "what it asks begins where its words begin");
    assert_ne!(s.says(".nova-says"), "All is quiet.");
}

/// "Routines should not show on side rail as well at all ever."
#[test]
fn what_it_does_by_itself_has_no_row_at_the_left_whatever_becomes_of_it() {
    let mut s = screen();
    let rows = |s: &Screen| {
        s.window.ui.query_all_in(s.one(".left"), "button.head, .session, .nova-tile, [id^=\"kept-\"]").unwrap().len()
    };
    let before = rows(&s);
    for (what, came) in [("wait", "runs"), ("say Two orders", "done"), ("fail It broke", "wrong")] {
        let id = makes(&mut s, &format!("Every day at 8 {what}"));
        s.window.nova.act(|d| d.do_routine(nova_model::routines::DoRoutine::Now { id }));
        s.until(what, |s| {
            s.window.nova.desk.routines().iter().any(|it| {
                it.id == id
                    && it.runs.first().is_some_and(|run| {
                        came == match run.came {
                            Came::Runs => "runs",
                            Came::Done(_) => "done",
                            Came::Wrong(_) => "wrong",
                            _ => "",
                        }
                    })
            })
        });
        s.run(100.0);
        assert_eq!(rows(&s), before, "{what}: {}", s.window.ui.text_content(s.one(".left")));
    }
    // What a person has to answer is said on its own row.
    let id = makes(&mut s, "Every day at 9 choose Red, Green");
    s.window.nova.act(|d| d.do_routine(nova_model::routines::DoRoutine::Now { id }));
    s.until("it calls", |s| s.all("#nova-tile .needs").len() == 1);
    assert!(s.says("#nova-tile .nova-says").ends_with(" is waiting for you"), "{}", s.says("#nova-tile .nova-says"));
    assert_eq!(rows(&s), before);
}

/// Its face and its name stand in the middle, and of the two tabs under them the last one is there again.
#[test]
fn activity_and_library_are_two_tabs_and_the_last_one_comes_back() {
    let mut s = screen();
    place(&mut s);
    let middle = |s: &mut Screen, it: &str| {
        let [x, _, w, _] = s.rect(s.one(it));
        x + w / 2.0
    };
    let all = [".nova-who .glyph", ".nova-who h2", "#nova-role", ".side-tabs .several"].map(|it| middle(&mut s, it));
    assert!(all.iter().all(|it| (it - all[0]).abs() < 1.0), "{all:?}");
    assert_eq!(s.rect(s.one(".nova-who .glyph"))[2], 64.0);
    assert_eq!(s.each(".nova-does h3 .grows, .nova-does h3:not(:has(.grows))"), ["Now", "Instructions", "Routines"]);
    s.press("#nova-library");
    s.run(300.0);
    assert!(s.all("#nova-wants, #routines, .now-rests").is_empty());
    let mut s = s.again();
    place(&mut s);
    assert_eq!(s.says(".side-tabs [aria-checked=true]"), "Library");
    // Whoever is led to a routine sees the routines.
    crate::control::itself::show(&mut s.window.nova, None);
    s.run(300.0);
    assert_eq!((s.says(".side-tabs [aria-checked=true]"), s.all("#routines").len()), ("Activity".into(), 1));
}

/// Who works for Nova stands there with what they do, the newest first and three at most. At rest it says so.
#[test]
fn now_says_who_is_at_work_for_nova() {
    let mut s = screen();
    place(&mut s);
    assert!(s.says(".now-rests").ends_with("Idle"), "{}", s.says(".now-rests"));
    let start = |name: &str| format!("tool start {{\"words\": \"wait\", \"name\": \"{name}\"}}");
    s.say(&["Hotel", "Taxes", "Piano", "Garden", "Radio"].map(start).join("\n"));
    s.until("all five", |s| s.says("#now-more") == "2 more");
    assert_eq!(s.each(".now-name"), ["Radio", "Garden", "Piano"]);
    assert!(s.all(".now-rests").is_empty());
    let here = s.window.nova.desk.front();
    s.press_with(s.all(".now-one")[0], PointerButton::Auxiliary);
    s.run(300.0);
    let desk = &s.window.nova.desk;
    assert_eq!(desk.front(), here);
    assert!(desk.tabs().iter().any(|tab| !tab.here && tab.main.thing().and_then(|id| desk.thing(id)).is_some_and(|it| it.name == "Radio")));
    s.press_with(s.all(".now-one")[1], PointerButton::Primary);
    s.run(300.0);
    let there: Vec<_> = s
        .window
        .nova
        .desk
        .tab()
        .unwrap()
        .panes()
        .iter()
        .filter_map(|it| Some(s.window.nova.desk.thing(it.view.thing()?)?.name.clone()))
        .collect();
    assert_eq!(there, ["Nova", "Garden"], "beside its talk");
    s.press("#now-more");
    s.until("those that work", |s| s.window.nova.desk.front() == View::Control && s.says(".centre").contains("Hotel"));
}

/// Nova's role is written where it stands, is kept by itself and can be taken back.
#[test]
fn a_role_is_given_where_it_stands_and_taken_back() {
    let mut s = screen();
    place(&mut s);
    let role = |s: &Screen| s.window.nova.desk.own_words(nova_model::ROLE).to_owned();
    assert_eq!(s.says("#nova-role"), "Give Nova a role");
    s.press("#nova-role");
    s.run(100.0);
    s.types("Keeps the shop running");
    // Nobody pressed anything.
    s.run(1_200.0);
    assert_eq!(role(&s), "Keeps the shop running");
    s.key(Key::Enter, Modifiers::default());
    s.run(100.0);
    assert_eq!(s.says("#nova-role"), "Keeps the shop running");
    s.press("#nova-role");
    s.run(100.0);
    s.instead("x");
    s.press("#undo-role");
    s.run(100.0);
    assert_eq!((role(&s), s.all("#undo-role").len()), (String::new(), 0));
}

#[test]
fn instructions_show_three_lines_and_open_to_be_written() {
    let mut s = screen();
    let long =
        "Answer short.\nNever book before 10.\nPrices in kroner.\nWrite to customers as we do.\nNo exclamation marks.";
    s.window.nova.act(|d| d.write_own(nova_model::WANTS, long));
    place(&mut s);
    let wants = |s: &Screen| s.window.nova.desk.own_words(nova_model::WANTS).to_owned();
    let small = {
        let at = s.one("#nova-wants");
        s.rect(at)[3]
    };
    assert!(small < 72.0, "three lines: {small}");
    assert!(!s.says(".nova-about, .nova-does [id^=\"knows-\"]").contains("Answer short"));
    s.press("#nova-wants");
    s.run(100.0);
    let at = s.one(".own-field");
    assert!(s.rect(at)[3] >= 220.0);
    assert_eq!(s.typed(".own-field"), long);
    // Enter is a new line there. What goes without a word is kept as well.
    s.instead("Answer long.");
    s.key(Key::Enter, Modifiers::default());
    s.types("Really.");
    s.key(Key::Escape, Modifiers::default());
    s.run(100.0);
    assert_eq!(wants(&s), "Answer long.\nReally.");
    s.press("#undo-wants");
    s.run(100.0);
    assert_eq!(wants(&s), long);
    // How full it is one sees near the end, and there it ends.
    s.press("#nova-wants");
    s.run(100.0);
    assert!(s.all("#wants-full").is_empty());
    s.instead(&"a".repeat(nova_model::WANTS_LETTERS + 5));
    s.run(100.0);
    assert_eq!(s.says("#wants-full"), "4000 of 4000");
    s.does(InputEvent::Command(EditCommand::SelectAll));
    s.backspace();
    s.key(Key::Escape, Modifiers::default());
    s.run(100.0);
    assert_eq!(s.says("#nova-wants"), "What should Nova always keep in mind?");
}

/// With more than ten there is a line to find one, and the rest comes with a press.
#[test]
fn a_long_library_can_be_searched() {
    let mut s = screen();
    place(&mut s);
    let show = |n: usize| {
        format!(
            r#"tool show {{"as": "table", "title": "Offer {n:02}", "columns": ["What", "Price"], "rows": [["It", {n}]]}}"#
        )
    };
    s.say(&(1..=12).map(show).collect::<Vec<_>>().join("\n"));
    s.press("#nova-library");
    s.until("ten of them", |s| s.all(".piece").len() == 10 && s.says("#more-made") == "2 more");
    let more = s.one("#more-made");
    s.window.ui.scroll_into_view(more, stencil_ui::ScrollBlock::Nearest);
    s.run(100.0);
    s.press("#more-made");
    s.run(100.0);
    assert_eq!(s.all(".piece").len(), 12);
    let find = s.one("#find-made");
    s.window.ui.scroll_into_view(find, stencil_ui::ScrollBlock::Nearest);
    s.run(100.0);
    s.press("#find-made");
    s.types("offer 07");
    s.run(100.0);
    assert_eq!(s.all(".piece").len(), 1);
    s.instead("nothing of the kind");
    s.run(100.0);
    assert_eq!(s.says(".library .centre-lead"), "No results.");
}

/// What a session made for Nova stands in the library, a press opens it, and what is gone from the disk is not there.
#[test]
fn what_nova_made_stands_beside_its_talk() {
    let mut s = screen();
    place(&mut s);
    s.press("#nova-library");
    s.until("it knows what is there", |s| !s.all(".nova-does .centre-lead").is_empty());
    assert_eq!(s.says(".nova-does .centre-lead"), "Nothing here yet.");
    s.window.nova.focus_box();
    s.run(100.0);
    let does = "quiet report.md bread\\n\\nquiet plan.md bread\\n\\nsay It is in [the report](report.md) and [the plan](plan.md).";
    s.say(&format!("tool start {{\"words\": \"{}\", \"name\": \"Taxes\"}}\nsay On it.", does));
    s.until("both", |s| s.all(".piece").len() == 2);
    let row = s.says(".library");
    // Its card says from whom it is and when, each in a place of its own.
    assert!(row.contains("report.md") && s.each(".library .piece-from") == ["Taxes", "Taxes"], "{row}");
    s.say(r#"tool show {"as": "table", "title": "Hotels in Oslo", "columns": ["Hotel", "Price"], "rows": [["Nord", 900]]}"#);
    s.until("the table, too", |s| s.says(".library").contains("Hotels in Oslo"));
    assert!(s.window.ui.text_content(s.all(".piece")[0]).starts_with("Hotels in Oslo"), "the newest first");
    assert!(s.all("#find-made").is_empty(), "three need no search");
    let at = s.all(".piece").into_iter().position(|it| s.window.ui.text_content(it).contains("report.md")).unwrap();
    // What one seldom does with it stands behind one button of its card.
    s.press_with(s.all(".piece-more")[at], PointerButton::Primary);
    s.run(100.0);
    s.choose("Show in its folder");
    s.run(100.0);
    assert!(
        s.window.nova.went.last().is_some_and(|it| it.starts_with("show ") && it.ends_with("report.md")),
        "{:?}",
        s.window.nova.went
    );
    s.press_with(s.all(".piece-one")[at], PointerButton::Primary);
    s.until("it is open", |s| crate::files::tests::named(s) == "report.md");
}

/// What it knows and may do is a part of the Inbox, and one quiet line beside its talk leads there.
#[test]
fn what_it_knows_and_may_do_stands_in_the_inbox_and_is_changed_where_it_stands() {
    let mut s = screen();
    for text in ["Short answers", "The shop has two doors"] {
        s.window.nova.act(|d| _ = d.remember(0, text, None));
    }
    place(&mut s);
    assert!(
        s.all(".nova-does [id^=\"knows-\"], .nova-does .may, .nova-does input").is_empty(),
        "{}",
        s.says(".nova-does")
    );
    s.press("#nova-knows");
    s.until("all three parts", |s| {
        ["You", "What Nova decides automatically", "Agent permissions"]
            .iter()
            .all(|it| s.says(".nova-about").contains(it))
    });
    // The owner since: "one press opens a panel over the page with my sentences".
    s.press(".panel-opens");
    s.until("both sentences", |s| s.all("[id^=\"knows-\"]").len() == 2);
    // The panel is as high as the page, so one goes down to it.
    let may = s.one("#may-0");
    s.window.ui.scroll_into_view(may, stencil_ui::ScrollBlock::Center);
    s.run(200.0);
    s.press("#may-0");
    s.run(200.0);
    s.choose("Ask before commands");
    s.until("it is changed where it stands", |s| s.says("#may-0").ends_with("Ask before commands"));
    // A sentence, too: a press, other words, Enter.
    let id = s.window.nova.desk.memories().iter().find(|it| it.text == "Short answers").unwrap().id;
    let says = s.one(&format!("#knows-{id} .knows-says"));
    s.window.ui.scroll_into_view(says, stencil_ui::ScrollBlock::Center);
    s.run(200.0);
    s.press_with(says, PointerButton::Primary);
    s.run(100.0);
    s.instead("Long answers");
    s.key(Key::Enter, Modifiers::default());
    s.until("other words", |s| s.window.nova.desk.memories().iter().any(|it| it.text == "Long answers"));
}

/// "New" puts a plate into Nova's own box. What one says there becomes a routine, which stands in the talk as a piece to use.
#[test]
fn a_new_routine_is_said_in_novas_box_and_stands_in_the_talk_to_be_used() {
    let mut s = screen();
    place(&mut s);
    s.press("#new-routine");
    s.run(200.0);
    assert_eq!(s.says(".box .plate"), "Routine");
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(s.all(".row-mine").len(), 0, "without words nothing goes");
    // The caret stands in the box, and the plate says which time it understood.
    s.types("every day at 8 say Two orders");
    s.run(100.0);
    assert_eq!(s.says(".box .plate"), "RoutineEvery day at 8:00");
    s.key(Key::Enter, Modifiers::default());
    s.until("the routine", |s| s.window.nova.desk.routines().iter().any(|it| it.rev > 0));
    s.until("it stands in the talk", |s| s.says(".nova-piece").ends_with(" at 8:00"));
    assert_eq!(s.says(".row-mine .bubble"), "Routineevery day at 8 say Two orders");
    assert!(s.all(".box .plate").is_empty(), "the next words are only words");
    assert!(s.log().contains("make it with the tool routine"), "{}", s.log());
    s.until("it rests", |s| !s.window.nova.desk.paper(nova(s)).works);
    // The same row as beside it: used here, it is changed there.
    let id = s.window.nova.desk.routines()[0].id;
    s.press(".nova-piece .centre-switch");
    s.until("off in both", |s| {
        s.says(".nova-piece").ends_with(" orders8:00Turn on")
            && s.says(&format!("#itself-{id}")).ends_with(" ordersEvery day at 8:00")
    });
    s.press(".nova-piece .entry");
    s.press(".nova-piece [data-does=\"now\"]");
    s.until("what came of it", |s| s.says(".answer").contains("Two orders"));
}

const OLD: &str = "Quick check of the post (someone@example.com) in the signed-in browser. Search all that came since the check before, with what was read already. Name deadlines, answers that are owed and changed dates. Leave out what sells something. Post a short digest here with links, or one line when there is nothing.";
const NEW: &str = "Check someone@example.com in the signed-in browser and change nothing there. Look through all that came since the last check, or the past 48 hours the first time. Name answers that are owed, deadlines, meetings and bills. Leave out what sells something and what stands there unchanged. Post a short digest here with links, or one line when there is nothing.";

/// Two are taken away and the same is made twice, each for one time of the day, as an agent did it.
fn replaced(s: &mut Screen) {
    place(s);
    let ids = [makes(s, &format!("Every day at 9: {OLD}")), makes(s, &format!("Every day at 17: {OLD} Twice a day."))];
    let gone =
        ids.map(|id| format!(r#"call routine {{"which": "{}", "state": "gone"}}"#, nova_model::tools::short(id.0)));
    let new = [9, 17].map(|at| {
        format!(
            r#"call routine {{"name": "Gmail check", "what": "{NEW}", "when": "every day at {at}", "state": "paused"}}"#
        )
    });
    let does = format!("{}\n{}\nsay Both old ones are gone.", gone.join("\n"), new.join("\n"));
    let plays = serde_json::json!({ "Look at my mail at 9 and at 17": does });
    std::fs::write(s.folder().join("plays.json"), plays.to_string()).unwrap();
    s.say("Look at my mail at 9 and at 17");
    s.until("it rests", |s| {
        s.says(".talk").contains("Both old ones are gone.") && !s.window.nova.desk.paper(nova(s)).works
    });
    s.run(600.0);
}

/// "It's really bloated, too much." There were four cards, each with six lines and two large buttons.
#[test]
fn what_one_answer_did_with_routines_is_one_piece_with_one_undo() {
    let mut s = screen();
    replaced(&mut s);
    assert_eq!(s.all(".nova-piece").len(), 1);
    assert_eq!(s.each(".does-head > :first-child"), ["2 routines replaced by 1"]);
    assert_eq!(s.each(".nova-piece .does-one"), ["Gmail check9:00 and 17:00Turn on"]);
    assert_eq!(s.all(".nova-piece [data-does=undo]").len(), 1);
    assert!(s.all(".nova-piece [data-does=now], .does-what").is_empty(), "nothing else until it is opened");
    for wide in [1440.0, 860.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        let [x, _, w, h] = s.rect(s.one(".nova-piece .does-one"));
        assert!(s.all(".nova-piece .centre-switch").is_empty(), "one press for it, and not two");
        let switch = s.rect(s.one(".nova-piece [data-does=on]"));
        let name = s.rect(s.one(".nova-piece .entry-title"));
        // Only a name that is longer than its card fades, so that its time and its switch stay in it.
        let title = s.one(".nova-piece .entry-title");
        let letters = s.window.ui.children(title)[0];
        let [from, to] = [0, s.window.ui.text_content(letters).len()].map(|at| TextPos::new(&s.window.ui, letters, at));
        let ends = s.window.ui.text_rects(from, to).iter().map(|it| it.x + it.w).fold(0.0, f32::max);
        assert!(ends <= name[0] + name[2] - 13.5, "{wide}: a short name is whole: {ends} in {name:?}");
        assert!(
            h == 44.0 && switch[0] + switch[2] <= x + w + 0.5 && name[2] > 40.0,
            "one line at {wide}: {h} {switch:?} {name:?}"
        );
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
    // What is gone is one grey line that opens.
    s.press(".does-was");
    s.run(300.0);
    let gone = s.each(".does-gone p");
    assert!(
        gone.len() == 2 && gone[0].ends_with("Every day at 9:00") && gone[1].ends_with("Every day at 17:00"),
        "{gone:?}"
    );
    assert!(!s.says(".does-gone").contains('@'), "no name has an address: {gone:?}");
    // All that it does is read where it stands, and with the right button one can do the same.
    s.press(".nova-piece .entry");
    s.run(300.0);
    assert_eq!(s.says(".nova-piece .does-what"), NEW);
    assert_eq!(s.each(".nova-piece .centre-ways .act"), ["Run now", "Edit"]);
    s.press_with(s.one(".nova-piece .entry"), PointerButton::Secondary);
    s.run(200.0);
    assert_eq!(s.each(".pop:not(.closing) .mi"), ["Run now", "Edit"]);
    s.key(Key::Escape, Modifiers::default());
    s.run(200.0);
    // One press turns it on, and then it says when it comes. Its switch stands where that press was.
    let ends = |s: &mut Screen, it: &str| {
        let [x, _, w, _] = s.rect(s.one(it));
        x + w
    };
    let was = ends(&mut s, ".nova-piece [data-does=on]");
    s.press(".nova-piece [data-does=on]");
    s.until("it is on", |s| s.all(".nova-piece [data-does=on]").is_empty());
    s.run(100.0);
    assert!((ends(&mut s, ".nova-piece .centre-switch") - was).abs() < 1.0);
    assert_eq!(s.window.ui.focused(), Some(s.one(".nova-piece .centre-switch")), "who goes by keys is still there");
    s.until("and says when", |s| {
        let says = s.says(".nova-piece .does-one .entry-about");
        ["Today at 17:00", "Tomorrow at 9:00", "Today at 9:00"].contains(&&*says)
    });
    s.press(".nova-piece [data-does=undo]");
    let all = |s: &Screen| s.window.nova.desk.routines().iter().map(|it| it.sentence()).collect::<Vec<_>>();
    s.until("all of it is as before", |s| {
        let all = all(s);
        all.len() == 2
            && all.iter().all(|it| it.contains("Quick check"))
            && s.window.nova.desk.routines().iter().all(|it| it.rev > 0)
    });
    s.run(300.0);
    assert_eq!(
        (s.says(".nova-piece"), s.all(".nova-piece [data-does=undo]").len()),
        ("Undone. Your routines are restored".into(), 0)
    );
}

/// Number 123: "When you open a routine it should let you choose model, change time, simple format of everything in one."
#[test]
fn a_routine_opens_as_one_form_with_all_that_can_be_changed() {
    let mut s = screen();
    let id = makes(&mut s, "Every day at 9 say Two orders");
    place(&mut s);
    let row = format!("#itself-{id}");
    s.press(&format!("{row} .entry"));
    s.run(300.0);
    let all = |s: &Screen| ["#routine-what", "#routine-when", "#routine-name"].map(|it| s.typed(it).to_owned());
    assert_eq!(all(&s), ["Say Two orders", "Every day at 9:00", "Say Two orders"]);
    assert_eq!(s.says(&format!("{row} .does-who")), "Smallest capable model");
    let has = |s: &Screen, does: &str| s.all(&format!("{row} [data-does={does}]")).len();
    let nothing_new = |s: &Screen| (has(s, "save"), has(s, "leave"), has(s, "change"), has(s, "now")) == (0, 0, 0, 1);
    assert!(nothing_new(&s), "there is nothing to save yet");
    // What somebody else changed stands there at once.
    s.window.nova.act(|d| assert!(d.change_routine(id, ["Say Two orders", "every hour", "Say Three orders"])));
    s.until("the new words", |s| {
        s.typed("#routine-what") == "Say Three orders" && s.typed("#routine-when") == "Every hour"
    });
    // With the first letter it can be saved, and what one began stays, whatever comes in meanwhile.
    s.press("#routine-what");
    s.instead("say Four orders");
    s.run(100.0);
    assert_eq!((has(&s, "save"), has(&s, "leave"), has(&s, "now")), (1, 1, 0));
    s.press(&format!("#switch-{id}"));
    s.until("it is off", |s| s.window.nova.desk.routine(id).unwrap().paused.is_some());
    s.run(100.0);
    assert_eq!(s.typed("#routine-what"), "say Four orders");
    s.press(&format!("{row} [data-does=leave]"));
    s.run(100.0);
    assert!(nothing_new(&s) && all(&s)[0] == "Say Three orders", "{:?}", all(&s));
    // Enter in a line saves too, and the form stays open.
    s.press("#routine-when");
    s.instead("weekdays at 7");
    s.key(Key::Enter, Modifiers::default());
    s.until("it is saved", |s| s.window.nova.desk.routine(id).unwrap().when.words() == "weekdays at 7:00");
    s.run(300.0);
    assert!(nothing_new(&s) && all(&s)[1] == "Weekdays at 7:00", "{:?}", all(&s));
}

/// Nobody finds out by a message that a routine was in their mailbox: they say so, and under it stands what it never does.
#[test]
fn a_routine_reads_pages_as_me_only_where_i_turn_it_on() {
    let mut s = screen();
    let id = makes(&mut s, "Every day at 9 say Two orders");
    place(&mut s);
    s.press(&format!("#itself-{id} .entry"));
    s.run(300.0);
    let on = |s: &Screen| s.window.nova.desk.routine(id).unwrap().as_you;
    let line = format!("#itself-{id} .does-as-you");
    assert_eq!(
        s.says(&line),
        "Use your sign-ins on websitesIt can only read there. Posting, sending and buying are left to you."
    );
    assert!(!on(&s), "it is off to begin with");
    for now in [true, false] {
        s.press(&format!("#as-you-{id}"));
        s.until("the switch", |s| on(s) == now);
        s.run(100.0);
        let node = s.one(&format!("#as-you-{id}"));
        let checked = s.window.ui.attr(node, "aria-checked").and_then(|it| it.text());
        assert_eq!(checked.as_deref(), Some(&*now.to_string()));
    }
    assert!(s.window.nova.desk.routine(id).unwrap().paused.is_none(), "that is another switch");
}

/// Its name, its times and what it does are changed each in a field of its own, and what cannot be is said.
#[test]
fn a_routine_is_changed_in_three_fields() {
    let mut s = screen();
    let id = makes(&mut s, "Every day at 9 say Two orders");
    place(&mut s);
    let row = format!("#itself-{id}");
    s.press(&format!("{row} .entry"));
    s.run(300.0);
    s.press("#routine-when");
    assert_eq!(s.typed("#routine-when"), "Every day at 9:00");
    s.instead("when I like");
    s.press("[data-does=save]");
    s.run(100.0);
    assert!(s.window.nova.note().is_some_and(|it| it.contains(
        "Enter a time, like: every day at 8:00 and 17:00, Mondays at 9:30, every 15 minutes, when a check fails."
    )));
    s.press("#routine-when");
    s.instead("Weekdays at 9 AM and 5:30 PM");
    s.press("#routine-name");
    s.instead("Orders");
    s.press("#routine-what");
    s.instead("say Two orders\nsay And one more");
    s.key(Key::Enter, ctrl());
    s.until("all three", |s| {
        let it = s.window.nova.desk.routine(id).unwrap();
        it.called() == "Orders"
            && it.when.words() == "weekdays at 9:00 and 17:30"
            && it.what.contains("\nsay And one more")
    });
    s.run(300.0);
    assert!(s.all("[data-does=save]").is_empty() && s.says(&row).starts_with("Orders"));
    // Escape leaves it as it was.
    s.press("#routine-when");
    s.instead("Every hour");
    s.key(Key::Escape, Modifiers::default());
    s.run(100.0);
    assert!(s.all("[data-does=save]").is_empty());
    assert_eq!(s.typed("#routine-when"), "Weekdays at 9:00 and 17:30");
    assert_eq!(s.window.nova.desk.routine(id).unwrap().when.words(), "weekdays at 9:00 and 17:30");
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_routines() {
    let mut s = screen();
    replaced(&mut s);
    let sizes = [(1440.0, 900.0), (860.0, 900.0), (480.0, 900.0)];
    let both = |s: &mut Screen, name: &str| {
        for (theme, dark) in [("night", "night"), ("ultra", "ultra")] {
            s.window.nova.act(|d| _ = d.set("frame", theme));
            s.over_nothing();
            s.shots(&format!("routines-{name}-{dark}"), &sizes, 400.0);
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(400.0);
    };
    both(&mut s, "talk");
    s.press(".does-was");
    s.press(".nova-piece .entry");
    s.run(400.0);
    both(&mut s, "talk-open");
    s.press(".nova-piece [data-does=change]");
    s.run(400.0);
    both(&mut s, "form");
    // All of them beside the talk: one opened with its runs, one that lacks something.
    let mut s = screen();
    place(&mut s);
    let works = makes(&mut s, "Every day at 9 say Two orders came in, and one of them is urgent");
    let fails = makes(&mut s, "Every day at 8:30 fail The shop does not answer");
    makes(&mut s, "Every day at 17: check my gmail for what is new");
    s.window.nova.act(|d| {
        _ = d.change_routine(works, ["Orders", "every day at 9", "say Two orders came in, and one of them is urgent"])
    });
    for (id, runs) in [(works, 1), (works, 2), (fails, 1)] {
        s.window.nova.act(|d| d.do_routine(DoRoutine::Now { id }));
        s.until("it ran", |s| {
            let it = s.window.nova.desk.routine(id).unwrap();
            it.runs.len() == runs && it.runs.iter().all(|it| it.came != Came::Runs)
        });
    }
    s.run(400.0);
    both(&mut s, "all");
    // One of them is open at a time.
    for (id, name) in [(fails, "wrong"), (works, "open")] {
        s.press(&format!("#itself-{id} .entry"));
        s.run(400.0);
        both(&mut s, name);
    }
    s.press(&format!("#who-{works}"));
    s.run(400.0);
    s.still("routines-who");
}

/// What one sees of many before one is opened: one that did well, one that went wrong, one that lacks something, one that is
/// off, one with a long name and one with two times.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_list_of_routines() {
    // With the agents that people have.
    let mut s = Screen::with(|data| {
        crate::pages::second_hour_tests::desk(data);
        std::fs::write(data.join("plays.json"), r#"{"Mend the checkout": "say The checkout works again."}"#).unwrap();
    });
    s.until("Nova is known", |s| s.window.nova.desk.nova().is_some());
    s.say("Mend the checkout");
    s.until("an answer", |s| s.says(".answer").contains("works again"));
    place(&mut s);
    let orders = makes(&mut s, "Every day at 9 say Two orders came in, and one of them is urgent");
    let shop = makes(&mut s, "Every day at 8:30 fail The shop does not answer");
    makes(&mut s, "Every day at 17: check my gmail for what is new");
    let red = makes(&mut s, "When a check fails: say why it did");
    let week = makes(&mut s, "Fridays at 16: say what was done this week");
    let stock = makes(&mut s, "Every day at 9 and 17: say which teas run out before the next delivery comes");
    s.window.nova.act(|d| {
        for (id, name, when, what) in [
            (orders, "Orders", "every day at 9", "say Two orders came in, and one of them is urgent"),
            (shop, "Is the shop there", "every day at 8:30", "fail The shop does not answer"),
            (red, "Explain why a check failed", "when a check fails", "say why it did"),
            (week, "Summarize this week's work", "fridays at 16", "say what was done this week"),
            (stock, "Teas that run out before the next delivery", "every day at 9 and 17", "say which teas run out"),
        ] {
            assert!(d.change_routine(id, [name, when, what]));
        }
        d.do_routine(DoRoutine::Pause { id: red, paused: true });
    });
    for id in [orders, shop] {
        s.window.nova.act(|d| d.do_routine(DoRoutine::Now { id }));
        s.until("it ran", |s| {
            let it = s.window.nova.desk.routine(id).unwrap();
            !it.runs.is_empty() && it.runs.iter().all(|it| it.came != Came::Runs)
        });
    }
    let shots = |s: &mut Screen, name: &str, what: &str| {
        for wide in [1440.0, 860.0, 480.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(400.0);
            let over = s.all("#routines").is_empty();
            if over {
                s.press("#itself");
                s.run(400.0);
            }
            s.window.ui.scroll_into_view(s.one(what), stencil_ui::ScrollBlock::Start);
            s.over_nothing();
            s.run(600.0);
            s.still(&format!("153-{name}-{wide}"));
            if over {
                s.press("#itself");
                s.run(400.0);
            }
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(400.0);
    };
    s.window.nova.act(|d| d.make_panel(Some(472)));
    s.window.nova.changed(nova_desk::Show::Tabs);
    s.over_nothing();
    s.still_at("153-wide-night-1440", 1440.0, 900.0);
    s.window.nova.act(|d| d.make_panel(None));
    s.window.nova.changed(nova_desk::Show::Tabs);
    for look in ["night", "black", "dusk"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        shots(&mut s, &format!("list-{look}"), "#routines");
    }
    s.window.nova.act(|d| _ = d.set("frame", "night"));
    s.run(400.0);
    let line = format!("#itself-{orders} .entry");
    s.press(&line);
    shots(&mut s, "open-night", "#routines");
    s.press(&line);
    for n in 0..34 {
        makes(&mut s, &format!("Every day at {}:{:02} say count {n}", 6 + n % 12, n + 10));
    }
    shots(&mut s, "forty-night", "#routines");
}

/// All that stands beside its talk: instructions, a routine that is open and one that lacks something, a run, and more.
fn full(s: &mut Screen) -> nova_model::RoutineId {
    place(s);
    let works = makes(s, "Every day at 9 say Two orders came in");
    makes(s, "Every day at 17: check my gmail for what is new");
    s.window.nova.act(|d| {
        d.write_own(nova_model::WANTS, "Answer short. Never book before 10.");
        d.do_routine(DoRoutine::Now { id: works });
    });
    s.until("it ran", |s| s.window.nova.desk.routine(works).unwrap().runs.iter().any(|it| it.came != Came::Runs));
    s.press(&format!("#itself-{works} .entry"));
    s.run(600.0);
    works
}

/// Two files in its library, which is open.
fn makes_two(s: &mut Screen) {
    let does = "quiet report.md bread\\n\\nquiet plan.md bread\\n\\nsay It is in [the report](report.md) and [the plan](plan.md).";
    s.window.nova.focus_box();
    s.run(100.0);
    s.say(&format!("tool start {{\"words\": \"{does}\", \"name\": \"Taxes\"}}\nsay On it."));
    if s.all(".library").is_empty() {
        s.press("#nova-library");
    }
    s.until("both", |s| s.all(".piece").len() == 2);
}

/// "Or routines pop ups": heads stood further in than the plates under them.
#[test]
fn beside_the_talk_and_in_its_pieces_there_is_one_left_and_one_right_edge() {
    for part in ["open", "form", "library", "made"] {
        let mut s = screen();
        let id = full(&mut s);
        match part {
            "form" => {
                s.press("#routine-what");
                s.instead("say Three orders came in");
                s.one(&format!(".nova-does #itself-{id} [data-does=save]"));
            }
            "library" => {
                s.press("#nova-library");
                // Before that nobody knows what to say there.
                s.until("what it made is known", |s| s.window.nova.desk.knows_library());
            }
            "made" => makes_two(&mut s),
            _ => {}
        }
        for wide in [1440.0, 860.0, 480.0] {
            s.window.ui.set_viewport(wide, 1400.0, 1.0);
            s.run(400.0);
            // In a narrow window it lies over the talk.
            if s.all(".nova-does").is_empty() {
                super::shows_does(&mut s.window.nova);
                s.run(600.0);
            }
            let column = s.all(".nova-does")[0];
            // What a small picture shows has the edges that the file has, and the button for more lies over its corner and not
            // at an edge of the column. All else is asked as before.
            s.one_edge(
                column,
                ".nova-who, .side-tabs, .centre-new, .made-picture, .piece-more",
                &format!("{part} at {wide}"),
            );
        }
    }
    let mut s = screen();
    replaced(&mut s);
    s.press(".does-was");
    s.press(".nova-piece .entry");
    s.run(600.0);
    for wide in [1440.0, 860.0, 480.0] {
        s.window.ui.set_viewport(wide, 1400.0, 1.0);
        s.run(400.0);
        let piece = s.one(".nova-piece");
        s.one_edge(piece, "nothing", &format!("in the talk at {wide}"));
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_edges_beside_the_talk() {
    let mut s = screen();
    let id = full(&mut s);
    for part in ["open", "form", "library", "made"] {
        match part {
            "form" => {
                s.press("#routine-what");
                s.instead("say Three orders came in");
                s.one(&format!(".nova-does #itself-{id} [data-does=save]"));
            }
            "library" => s.press("#nova-library"),
            "made" => makes_two(&mut s),
            _ => {}
        }
        for (theme, dark) in [("night", "night"), ("ultra", "ultra")] {
            s.window.nova.act(|d| _ = d.set("frame", theme));
            s.over_nothing();
            s.shots(&format!("edges-{part}-{dark}"), &[(1440.0, 1000.0)], 500.0);
        }
    }
}

/// Each letter stands in its place, and nothing of it fades.
fn whole(s: &mut Screen, name: &str) {
    let name = s.one(name);
    let letters = s.window.ui.children(name)[0];
    let [from, to] = [0, s.window.ui.text_content(letters).len()].map(|at| TextPos::new(&s.window.ui, letters, at));
    let all = s.window.ui.text_rects(from, to);
    let [x, y, w, h] = s.rect(name);
    let says = s.window.ui.text_content(name);
    assert!(!all.is_empty() && all.iter().all(|it| it.x + it.w <= x + w + 0.5 && it.y + it.h <= y + h + 0.5), "{says}");
    let style = &s.window.ui.node(name).style().computed;
    let fades =
        matches!(style.get(Property::MaskImage), Value::Images(all) if matches!(all.first(), Some(Image::Linear(_))));
    assert!(!fades, "{says} fades");
}

/// So that the eye goes down one line: in a narrow list how often it comes stands under each name, also under one that had room
/// beside it, and in a wide list in a column of its own. Each name has one line. One that is longer ends softly there, and is whole
/// under the pointer and once its row is open.
#[test]
fn how_often_a_routine_comes_stands_in_the_same_place_for_all() {
    let mut s = screen();
    place(&mut s);
    let all = [
        ("Orders", "every day at 9"),
        ("Teas that run out before the next one", "every day at 9 and 17"),
        ("Shop", "fridays at 16"),
    ];
    let ids = all.map(|(name, when)| {
        // Two that do the same would be one.
        let what = format!("say {name}");
        let id = makes(&mut s, &format!("Every day at 9 {what}"));
        s.window.nova.act(|d| _ = d.change_routine(id, [name, when, &what]));
        id
    });
    s.until("their times", |s| s.says(".nova-does").contains("Fridays") && s.says(".nova-does").contains("and 17:00"));
    for (panel, under) in [(None, true), (Some(472), false)] {
        s.window.nova.act(|d| d.make_panel(panel));
        s.window.nova.changed(nova_desk::Show::Tabs);
        s.run(600.0);
        let (mut at, mut heads) = (vec![], vec![]);
        for id in ids {
            let title = format!("#itself-{id} .entry-title");
            let ends = {
                let (at, ui) = (s.one(&title), &s.window.ui);
                let letters = ui.children(at)[0];
                let [from, to] = [0, ui.text_content(letters).len()].map(|at| TextPos::new(ui, letters, at));
                ui.text_rects(from, to).iter().map(|it| it.x + it.w).fold(0.0, f32::max)
            };
            let tip = s.window.ui.attr(s.one(&title), "title").and_then(|it| it.text()).map(|it| it.into_owned());
            assert_eq!(tip.as_deref(), Some(&*s.says(&title)));
            let of = |s: &mut Screen, it: &str| s.rect(s.one(&format!("#itself-{id} {it}")));
            let [head, words, name, time, switch] =
                [".entry-head", ".entry-words", ".entry-title", ".entry-about", ".centre-switch"]
                    .map(|it| of(&mut s, it));
            assert!(head[3] >= 44.0 && name[3] < 20.0, "one line: {head:?} {name:?}");
            heads.push(head[3]);
            let is_short = s.says(&title).len() < 10;
            assert!(!is_short || ends <= name[0] + name[2] - 14.0, "a short name is whole: {ends} {name:?}");
            let [above, below] = [words[1] - head[1], head[1] + head[3] - words[1] - words[3]];
            assert!((above - below).abs() < 1.0, "as much room above as below: {head:?} {words:?}");
            assert_eq!(time[1] >= name[1] + name[3] - 0.5, under, "{name:?} {time:?}");
            at.push((time[0], name[0], switch[0]));
            // It stays where it is when its row opens.
            s.press(&format!("#itself-{id} .entry"));
            s.run(600.0);
            assert_eq!(of(&mut s, ".entry-about")[0], time[0]);
            whole(&mut s, &title);
            s.press(&format!("#itself-{id} .entry"));
            s.run(600.0);
        }
        assert!(at.iter().all(|it| *it == at[0]) && heads.iter().all(|it| *it == heads[0]), "{at:?} {heads:?}");
        assert_eq!(at[0].0 == at[0].1, under, "{at:?}");
    }
}

#[test]
fn the_plate_goes_with_backspace_its_cross_or_comes_by_its_word() {
    let mut s = screen();
    place(&mut s);
    let plate = |s: &Screen| s.all(".box .plate").len();
    s.press("#new-routine");
    s.run(100.0);
    s.backspace();
    s.run(100.0);
    assert_eq!(plate(&s), 0);
    s.press("#new-routine");
    s.run(100.0);
    s.press(".box .plate");
    s.run(100.0);
    assert_eq!(plate(&s), 0);
    s.types("/routine");
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert_eq!((plate(&s), s.window.nova.desk.paper(nova(&s)).text), (1, ""));
}

/// Whoever has no routine sees three ready ones. One press, and it stands there with what, when, a switch, and after a run
/// what came of it, which leads there.
#[test]
fn a_ready_routine_is_there_with_one_press_and_says_what_came_of_it() {
    let mut s = screen();
    place(&mut s);
    assert_eq!(s.all(".to-start").len(), 3);
    s.press_with(s.all(".to-start .pill")[0], PointerButton::Primary);
    s.until("it stands there", |s| s.window.nova.desk.routines().iter().any(|it| it.rev > 0));
    assert!(s.all(".to-start").is_empty());
    let id = s.window.nova.desk.routines()[0].id;
    let row = format!("#itself-{id}");
    let says = s.says(&row);
    assert!(says.starts_with("Summarize what came in overnight") && says.ends_with(" at 8:00"), "{says}");
    s.press(&format!("{row} .entry"));
    s.press(&format!("{row} [data-does=\"now\"]"));
    // Opened, the line of that run says it, and leads there. Closed, there is only its name and when it comes.
    s.until("what came of it", |s| {
        s.all(".centre-run").len() == 1 && !s.window.nova.desk.routines()[0].runs.iter().any(|it| it.came == Came::Runs)
    });
    let nova = nova(&s);
    s.press(&format!("{row} .entry"));
    s.run(300.0);
    assert!(s.all(".centre-run").is_empty() && s.says(&row) == says, "{}", s.says(&row));
    s.press(&format!("{row} .entry"));
    s.press(".centre-run");
    s.until("its run", |s| s.window.nova.here().is_some_and(|it| it != nova));
    // It is put away, and stands in the tab of Nova's talk.
    let run = s.window.nova.here().unwrap();
    s.until("it is put away", |s| s.window.nova.desk.thing(run).is_some_and(|it| it.settled));
    assert_eq!(s.window.nova.desk.tab().unwrap().views(), [View::Thing(nova), View::Thing(run)]);
}

/// Who does it is said in the opened routine, and one can choose another one there.
#[test]
fn an_opened_routine_says_who_does_it_and_one_can_choose() {
    let mut s = screen();
    place(&mut s);
    s.press_with(s.all(".to-start .pill")[0], PointerButton::Primary);
    s.until("it stands there", |s| s.window.nova.desk.routines().iter().any(|it| it.rev > 0));
    let id = s.window.nova.desk.routines()[0].id;
    let row = format!("#itself-{id}");
    s.press(&format!("{row} .entry"));
    s.run(300.0);
    assert!(s.says(&format!("{row} .does-who")).starts_with("Smallest capable model"));
    s.press(&format!("#who-{id}"));
    s.choose("broken");
    s.until("chosen", |s| s.window.nova.desk.routine(id).is_some_and(|it| it.chosen));
    s.run(300.0);
    assert!(s.says(&format!("{row} .does-who")).starts_with("broken"));
    s.press(&format!("#who-{id}"));
    s.choose("Smallest capable model");
    s.until("Nova chooses", |s| s.window.nova.desk.routine(id).is_some_and(|it| !it.chosen && it.pick.is_none()));
}

/// "If you're not editing a routine, just show the title, the frequency, and a toggle." Its switch turns it on and off and
/// opens nothing, a press on the line opens all of it, and a second one or Escape shuts it.
#[test]
fn a_line_of_a_routine_is_its_name_how_often_and_its_switch() {
    let mut s = screen();
    place(&mut s);
    let id = makes(&mut s, "Every day at 9 say Two orders");
    s.until("when it comes", |s| s.window.nova.desk.routines()[0].next.is_some());
    s.run(300.0);
    let row = format!("#itself-{id}");
    let open = |s: &Screen| s.all(&format!("{row}.open .does-form")).len() == 1;
    let only = |s: &Screen| {
        (s.says(&row), s.all(&format!("{row} button")).len(), s.all(&format!("{row} :is(.ico, .mark, svg)")).len())
    };
    let line = ("Say Two ordersEvery day at 9:00".to_owned(), 2, 0);
    assert_eq!(only(&s), line, "its name, how often, and a switch");
    for off in [true, false] {
        s.press(&format!("#switch-{id}"));
        s.until("the switch", |s| s.window.nova.desk.routine(id).unwrap().paused.is_some() == off);
        s.run(300.0);
        assert_eq!((only(&s), open(&s)), (line.clone(), false), "nothing opens, and it says the same");
    }
    s.press(&format!("{row} .entry"));
    s.run(600.0);
    assert!(open(&s) && s.says(&format!("{row} .does-next")).ends_with(" at 9:00"), "{}", s.says(&row));
    s.press(&format!("{row} .entry"));
    s.run(600.0);
    assert!(!open(&s));
    // Escape does the same, from the line and from a field in which nothing was written.
    for from in [".entry", "#routine-when"] {
        s.press(&format!("{row} .entry"));
        s.run(600.0);
        if from != ".entry" {
            s.press(from);
            s.run(100.0);
        }
        assert!(open(&s), "{from}");
        s.key(Key::Escape, Modifiers::default());
        s.run(600.0);
        assert!(!open(&s), "{from}");
        assert_eq!(s.window.ui.focused(), Some(s.one(&format!("{row} .entry"))), "the keys are at its line: {from}");
    }
    assert_eq!(only(&s), line);
}

/// Only that something went wrong the last time stands there too, in two words. The rest of it is in the opened one.
#[test]
fn a_routine_that_went_wrong_says_so_in_two_words_until_it_goes_well() {
    let mut s = screen();
    place(&mut s);
    let id = makes(&mut s, "Every day at 9 fail The shop does not answer");
    let row = format!("#itself-{id}");
    let about = format!("{row} .entry-about");
    let runs = |s: &mut Screen, many: usize| {
        s.window.nova.act(|d| d.do_routine(DoRoutine::Now { id }));
        s.until("it ran", |s| {
            let it = s.window.nova.desk.routine(id).unwrap();
            it.runs.len() == many && it.runs.iter().all(|it| it.came != Came::Runs)
        });
        s.run(300.0);
    };
    runs(&mut s, 1);
    assert_eq!((s.says(&about), s.all(&format!("{row} button")).len()), ("Failed".into(), 2));
    s.press(&format!("{row} .entry"));
    s.run(300.0);
    assert!(s.says(&row).contains("Failed: The shop does not answer"), "{}", s.says(&row));
    s.window.nova.act(|d| assert!(d.change_routine(id, ["Shop", "every day at 9", "say It is there"])));
    s.until("other words", |s| s.window.nova.desk.routine(id).unwrap().what == "Say It is there");
    runs(&mut s, 2);
    assert_eq!(s.says(&about), "Every day at 9:00");
}

/// What it needs and is not connected stands in its row at once, and one press leads there.
#[test]
fn a_routine_whose_service_is_not_connected_says_so_with_one_press() {
    let mut s = screen();
    place(&mut s);
    assert!(s.window.nova.act(|d| d.add_routine("every day at 9: check my gmail for what is new")));
    s.until("it stands there", |s| s.window.nova.desk.routines().iter().any(|it| it.rev > 0));
    s.run(300.0);
    let row = format!("#itself-{}", s.window.nova.desk.routines()[0].id);
    assert!(s.says(&row).ends_with("Needs Gmail"), "{}", s.says(&row));
    s.press(&format!("{row} .entry"));
    s.run(300.0);
    whole(&mut s, &format!("{row} .entry-title"));
    assert!(s.says(&format!("{row} .does-lacks")).ends_with("NeedsGmailConnect"), "{}", s.says(&row));
    s.press(&format!("{row} [data-does=\"connect\"]"));
    s.run(200.0);
    crate::pages::tests::has_page(&mut s, nova_desk::adds::GOOGLE);
}

/// Whoever gets there otherwise says so once.
#[test]
fn a_routine_that_works_without_its_service_says_when_it_comes_again() {
    let mut s = screen();
    place(&mut s);
    let id = makes(&mut s, "Every day at 9: check my gmail for what is new");
    let row = format!("#itself-{id}");
    s.run(300.0);
    s.press(&format!("{row} .entry"));
    s.run(300.0);
    s.press(&format!("{row} [data-does=more]"));
    s.run(200.0);
    s.shot("routines-lacks");
    let all = s.each(".pop:not(.closing) .mi");
    assert_eq!((&*all[0], &*all[all.len() - 1], all.len()), ("Doesn't need Gmail", "Remove", 3));
    s.choose("Doesn't need Gmail");
    s.run(300.0);
    assert!(s.all(&format!("{row} [data-does=connect]")).is_empty() && s.says(&row).contains(" at 9:00"));
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_nova_at_work() {
    let both = |s: &mut Screen, name: &str| {
        for wide in [900.0, 1440.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(400.0);
            s.still(&format!("{name}-{wide}"));
        }
    };
    let mut s = screen();
    place(&mut s);
    both(&mut s, "novas-empty");
    s.window.nova.act(|d| {
        d.write_own(nova_model::ROLE, "Keeps the shop running");
        d.write_own(nova_model::WANTS, "Answer short. Never book before 10.\nPrices in kroner, with tax. When two things cost the same, take the one nearer to home.\n\nWrite to customers as we do: first name, no exclamation marks.");
    });
    for text in ["You want prices in kroner.", "Your dentist is Dr Lund.", "No meetings before 10."] {
        s.window.nova.act(|d| _ = d.remember(0, text, None));
    }
    let wish = |s: &mut Screen, asks: &str, name: &str, does: &str| {
        s.say(&format!(
            "> {asks}\ntool start {{\"words\": \"{does}\", \"name\": \"{name}\"}}\nsay I have put somebody on it."
        ));
        s.until("it is on its list", |s| s.window.nova.desk.errands().iter().any(|it| it.what == name));
        s.until("Nova rests", |s| !s.window.nova.desk.paper(s.window.nova.here().unwrap()).works);
    };
    wish(&mut s, "Find a hotel in Oslo for three nights, with a pool", "Hotel in Oslo", "wait");
    wish(&mut s, "What do I owe the tax office, and when?", "Taxes", "sleep 2500\\nsay 4 200 kroner, due on 15 April.");
    wish(&mut s, "Get somebody to tune the piano", "Piano tuner", "ask call the tuner");
    s.until("one is done", |s| s.says(".talk").contains("due on 15 April"));
    s.run(600.0);
    both(&mut s, "novas-hands");
    s.press_with(s.all(".to-start .pill")[0], PointerButton::Primary);
    s.until("it stands there", |s| s.window.nova.desk.routines().iter().any(|it| it.rev > 0));
    let id = s.window.nova.desk.routines()[0].id;
    s.press(&format!("#itself-{id} .entry"));
    s.run(400.0);
    let now = s.one(&format!("#itself-{id} [data-does=\"now\"]"));
    s.window.ui.scroll_into_view(now, stencil_ui::ScrollBlock::Center);
    s.run(100.0);
    s.press_with(now, PointerButton::Primary);
    // Opened, the line of that run says it.
    s.until("what came of it", |s| !s.all(".centre-run").is_empty());
    both(&mut s, "novas-routine-open");
    s.press(&format!("#itself-{id} .entry"));
    both(&mut s, "novas-routine");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.press("#new-routine");
    s.types("fridays at 16 sum up what was done this week");
    both(&mut s, "novas-plate");
    s.key(Key::Enter, Modifiers::default());
    s.until("the piece", |s| s.says(".nova-piece").starts_with("Sum up what was done"));
    s.until("Nova rests", |s| !s.window.nova.desk.paper(nova(s)).works);
    both(&mut s, "novas-piece");
    wish(
        &mut s,
        "Write the letter to the tax office",
        "Tax letter",
        "quiet letter.md # To the tax office\\n\\nquiet front.svg <svg xmlns='http://www.w3.org/2000/svg' width='80' height='80'><rect width='80' height='80' fill='#38506e'/></svg>\\n\\nsay See [it](letter.md) and [the front](front.svg).",
    );
    s.say(r#"tool show {"as": "table", "title": "Hotels in Oslo", "columns": ["Hotel", "Price"], "rows": [["Nord", 900], ["Fjord", 1200]]}"#);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.press("#nova-library");
    s.until("the library", |s| s.all(".piece").len() == 3);
    s.run(600.0);
    both(&mut s, "novas-side");
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.press("#nova-activity");
    let hotel =
        s.window.nova.desk.errands().iter().find(|it| it.what == "Hotel in Oslo").and_then(|it| it.thing).unwrap();
    let page = std::fs::read(crate::talk::tests::page_png(&s, "hotel.png", [236, 238, 242, 255])).unwrap();
    crate::talk::sees::does(&mut s.window.nova, hotel, "Compares prices on three pages".into());
    crate::talk::sees::came(&mut s.window.nova, hotel, Some([1280.0, 800.0]), move || page);
    s.until("its picture", |s| s.window.nova.see::<crate::talk::sees::Sees>().shows(hotel).is_some());
    both(&mut s, "novas-now");
    s.window.ui.set_viewport(900.0, 900.0, 2.0);
    s.run(300.0);
    for tab in ["activity", "library"] {
        s.press("#itself");
        s.run(300.0);
        s.press(&format!("#nova-{tab}"));
        s.run(400.0);
        s.still(&format!("novas-over-{tab}"));
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
    }
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.press("#nova-activity");
    s.run(300.0);
    s.run(300.0);
    s.press("#nova-wants");
    both(&mut s, "novas-writes");
    s.key(Key::Escape, Modifiers::default());
    s.window.nova.act(|d| d.add_rule(0, "\"newsletter\" means \"put it away\""));
    crate::control::itself::knows(&mut s.window.nova);
    s.until("what it knows", |s| !s.all(".nova-about").is_empty());
    both(&mut s, "novas-about");
    place(&mut s);
    wish(&mut s, "When does the library close today?", "Library", "sleep 1500\\nsay At 19:00.");
    s.window.nova.act(|d| d.focus(false));
    s.until("it is done meanwhile", |s| {
        s.window.nova.desk.errands().iter().any(|it| it.what == "Library" && it.state.over())
    });
    s.window.nova.act(|d| {
        d.time(crate::nova::now() + 3_600_000);
        d.focus(true);
    });
    s.window.nova.act(|_| ());
    both(&mut s, "novas-back");
}

/// With an errand open its tile said "1 thing under way" while its own next message waited for its plan, and nowhere until when.
#[test]
fn at_the_limit_of_its_plan_its_tile_says_so_also_with_an_errand_open() {
    let mut s = screen();
    place(&mut s);
    // One about which Nova asked something: it stays open, and nobody works on it.
    let what = "Taxes".to_owned();
    let (id, state) = (nova_model::ErrandId::new(), nova_model::Stands::AtIt);
    let it = nova_model::Errand { id, rev: 1, what, thing: None, state, made: 1, touched: 1 };
    s.window.nova.act(|d| {
        let rows = vec![nova_model::Row::Errand(it)];
        d.hear(nova_desk::HERE, nova_model::Down::Rows { rev: 0, rows, anew: false });
    });
    s.run(300.0);
    assert_eq!(s.says(".nova-says"), "1 task in progress");
    s.say("limit 95");
    s.until("it waits", |s| s.window.nova.desk.waits_for_plan(nova(s)).is_some());
    s.run(300.0);
    assert_eq!(s.says(".nova-says"), "Waiting for the plan limit to reset");
    assert!(s.says(".nova-time").starts_with("Until "), "the hour, as in the list: {}", s.says(".nova-time"));
}
