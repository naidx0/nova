//! A working agent is steered from the box, without the pointer.

use stencil_ui::{Key, Modifiers};

use super::tests::thing;
use crate::nova::{WALL, now};
use crate::tests::Screen;

const NONE: Modifiers = Modifiers { alt: false, alt_right: false, shift: false, primary: false, secondary: false };
const CTRL: Modifiers = Modifiers { primary: true, ..NONE };

fn at_work() -> Screen {
    let mut s = Screen::new();
    s.say("between\nsay The till takes each order once now.\nhold");
    s.until("it works", |s| s.says(".answer").contains("The till"));
    s
}

fn key(s: &mut Screen, key: Key, mods: Modifiers) {
    s.key(key, mods);
    s.run(50.0);
}

#[test]
fn enter_is_now_and_with_ctrl_it_is_for_when_the_agent_is_done() {
    let mut s = at_work();
    s.types("say Now");
    key(&mut s, Key::Enter, NONE);
    s.until("it is in the turn", |s| {
        let all = s.window.nova.desk.said_waiting(thing(s));
        all.iter().any(|it| it.text == "say Now" && it.there)
    });
    s.types("say Later");
    key(&mut s, Key::Enter, CTRL);
    s.until("it waits, and can go now", |s| {
        let all = s.window.nova.desk.said_waiting(thing(s));
        all.iter().any(|it| it.text == "say Later" && !it.there && it.now)
    });
    assert_eq!(s.typed(".box .field"), "");
    s.run(500.0);
    assert!(!s.log().contains("say Later"), "{}", s.log());
    std::fs::write(s.folder().join("go"), "").unwrap();
    s.until("it is a turn of its own", |s| s.each(".answer").iter().any(|it| it == "Later"));
    assert!(s.log().contains("has say Now") && !s.log().contains("has say Later"), "{}", s.log());
}

#[test]
fn escape_asks_and_a_second_one_soon_after_it_stops() {
    let mut s = at_work();
    let line = |s: &Screen| s.says(".talk-now").contains("Press Press Esc again to stop");
    s.say("say Unread");
    s.until("it is in the turn", |s| s.says(".waits-note") == "Sent");
    // What is open goes first, and that asks nothing.
    s.press(".model");
    s.until("the models", |s| !s.all(".models").is_empty());
    key(&mut s, Key::Escape, NONE);
    s.until("they are closed", |s| s.all(".models").is_empty());
    assert!(!line(&s), "that one was for the list");
    s.window.nova.focus_box();
    s.run(100.0);
    key(&mut s, Key::Escape, NONE);
    s.until("it asks", line);
    assert!(s.window.nova.desk.paper(thing(&s)).works && !s.window.nova.desk.stopping(thing(&s)));
    // Later it is a first one again.
    WALL.set(Some(now() + 2_100));
    s.window.nova.act(|_| {});
    s.until("it is over", |s| !line(s));
    key(&mut s, Key::Escape, NONE);
    s.until("it asks again", line);
    assert!(!s.window.nova.desk.stopping(thing(&s)));
    // A letter says that one goes on.
    s.types("x");
    s.until("typed", |s| !line(s));
    // What stands in the box is no reason to go on, and it stays there.
    key(&mut s, Key::Escape, NONE);
    s.until("it asks once more", line);
    key(&mut s, Key::Escape, NONE);
    s.until("it stopped", |s| !s.window.nova.desk.paper(thing(s)).works);
    s.until("what it had not read is in the box", |s| s.typed(".box .field") == "say Unread\n\nx");
    WALL.set(None);
    key(&mut s, Key::Escape, NONE);
    assert!(!line(&s), "nothing works");
}

#[test]
fn the_arrows_go_through_what_i_said_and_lose_nothing() {
    let mut s = Screen::new();
    for text in ["say One", "say Two"] {
        s.say(text);
        s.until("answered", |s| {
            s.each(".answer").iter().any(|it| text.ends_with(it.as_str())) && s.window.nova.desk.running().is_empty()
        });
    }
    let typed = |s: &Screen| s.typed(".box .field").to_owned();
    for text in ["say Two", "say One", "say One"] {
        key(&mut s, Key::Up, NONE);
        assert_eq!(typed(&s), text);
    }
    for text in ["say Two", "", ""] {
        key(&mut s, Key::Down, NONE);
        assert_eq!(typed(&s), text);
    }
    // One that was typed into is the person's, and so is what they began themselves.
    key(&mut s, Key::Up, NONE);
    s.types(" and a half");
    for arrow in [Key::Up, Key::Down] {
        key(&mut s, arrow, NONE);
        assert_eq!(typed(&s), "say Two and a half");
    }
}

/// What nobody has read comes before that.
#[test]
fn the_arrow_changes_what_is_unread_first() {
    let mut s = at_work();
    s.types("say Later");
    key(&mut s, Key::Enter, CTRL);
    s.until("it waits", |s| !s.all(".waits-says").is_empty());
    key(&mut s, Key::Up, NONE);
    assert_eq!((s.typed(".waits-field"), s.typed(".box .field")), ("say Later", ""));
    // And before that is what was said last. The one that waits stays as it is.
    key(&mut s, Key::Up, NONE);
    let first = "between\nsay The till takes each order once now.\nhold";
    s.until("what was said last", |s| s.typed(".box .field") == first);
    assert_eq!((s.each(".waits-says"), s.all(".waits-field").len()), (vec!["say Later".into()], 0));
}

/// Nova looks what an archive holds before it goes along. The message goes a moment later, and still behind the work.
#[test]
fn with_ctrl_it_waits_for_the_end_also_when_its_file_comes_later() {
    let mut s = at_work();
    let (it, file) = (thing(&s), s.folder().join("prices.txt"));
    std::fs::write(&file, "Flour 2").unwrap();
    s.window.nova.focus_box();
    s.run(100.0);
    s.types("say Later");
    super::given::looks_into(&mut s.window.nova, it, 1);
    key(&mut s, Key::Enter, CTRL);
    assert!(s.window.nova.desk.said_waiting(it).is_empty() && s.typed(".box .field") == "say Later");
    super::given::looks_into(&mut s.window.nova, it, 0);
    super::put(&mut s.window.nova, it, vec![file]);
    s.until("it waits, and is not in the turn", |s| {
        s.window.nova.desk.said_waiting(it).iter().any(|it| it.text == "say Later" && it.files.len() == 1)
    });
    s.run(500.0);
    assert!(s.window.nova.desk.said_waiting(it).iter().all(|it| !it.there) && !s.log().contains("has say Later"));
}

/// The caret is counted in bytes, and an umlaut has two.
#[test]
fn the_arrow_goes_on_from_lines_with_an_umlaut() {
    let mut s = Screen::new();
    for text in ["say Grün\nsay zwei", "say Käse\nsay drei"] {
        s.say(text);
        let last = &text[text.len() - 4..];
        s.until("answered", |s| s.each(".answer").join(" ").contains(last) && s.window.nova.desk.running().is_empty());
    }
    for (arrow, text) in [(Key::Up, "say Käse\nsay drei"), (Key::Up, "say Grün\nsay zwei")] {
        key(&mut s, arrow, NONE);
        assert_eq!(s.typed(".box .field"), text);
    }
    // The caret stands at the top. From the end one goes on down.
    let end = s.typed(".box .field").chars().count();
    let field = s.one(".box .field");
    s.window.ui.select_input_range(field, end, end);
    for text in ["say Käse\nsay drei", ""] {
        key(&mut s, Key::Down, NONE);
        assert_eq!(s.typed(".box .field"), text);
    }
}

#[test]
fn the_page_of_the_keys_says_them() {
    let mut s = Screen::new();
    crate::control::to(&mut s.window.nova, nova_desk::Where::Keys);
    s.until("the keys", |s| !s.all(".settings-keys").is_empty());
    let all = s.each(".settings-keys .settings-line");
    let enter = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    for says in [
        format!("Send when the agent is done{enter}Enter"),
        "Stop the agentEscEsc".into(),
        "What you said beforeUp".into(),
    ] {
        assert!(all.contains(&says), "{says}: {all:?}");
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_keys() {
    for look in ["night", "ultra"] {
        let mut s = at_work();
        s.window.nova.act(|d| _ = d.set("frame", look));
        for (wide, high) in [(1440.0, 900.0), (860.0, 800.0), (480.0, 800.0)] {
            s.still_at(&format!("keys-{look}-{wide}-1-works"), wide, high);
            s.window.nova.focus_box();
            s.run(100.0);
            key(&mut s, Key::Escape, NONE);
            s.until("it asks", |s| s.says(".talk-now").contains("Press Press Esc again to stop"));
            s.still(&format!("keys-{look}-{wide}-2-asks"));
            s.types("x");
            s.backspace();
        }
        crate::control::to(&mut s.window.nova, nova_desk::Where::Keys);
        s.until("the keys", |s| !s.all(".settings-keys").is_empty());
        for (wide, high) in [(1440.0, 900.0), (480.0, 800.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(100.0);
            let last = *s.all(".settings-keys .settings-line").last().unwrap();
            s.window.ui.scroll_into_view(last, stencil_ui::ScrollBlock::Nearest);
            s.run(400.0);
            s.still(&format!("keys-{look}-{wide}-3-page"));
        }
        let mut s = Screen::new();
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.say("tool plan {\"title\": \"Open on Sundays\", \"steps\": [{\"words\": \"say Hours\"}, {\"words\": \"say Page\"}]}\nhold");
        s.until("the plan", |s| !s.all(".plan-comes").is_empty());
        for (wide, high) in [(860.0, 800.0), (480.0, 800.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.window.nova.focus_box();
            s.run(600.0);
            // A picture takes longer than the line stands.
            WALL.set(Some(now()));
            key(&mut s, Key::Escape, NONE);
            s.until("it asks over the plan", |s| s.says(".talk-now").contains("Press Press Esc again to stop"));
            s.run(400.0);
            s.still(&format!("keys-{look}-{wide}-4-plan"));
            WALL.set(None);
            s.types("x");
            s.backspace();
        }
    }
}

#[test]
fn the_newest_steer_is_visible_when_the_waiting_list_is_full() {
    let mut s = at_work();
    s.window.ui.set_viewport(860.0, 600.0, 1.0);
    for text in [
        "Check the receipts",
        "Include the bakery",
        "Check the returns",
        "Count the refunds separately",
        "Keep the original prices",
        "Show the totals",
        "Compare with last week",
        "Use the corrected figures",
    ] {
        s.say(text);
        s.until("sent into the turn", |s| {
            s.window.nova.desk.said_waiting(thing(s)).iter().any(|it| it.text == text && it.there)
        });
    }
    s.run(400.0);
    let list = s.rect(s.one(".talk-scroll"));
    let dock = s.rect(s.one(".dock"));
    let last = *s.all(".waits-says").last().unwrap();
    assert_eq!(s.window.ui.text_content(last), "Use the corrected figures");
    let line = s.rect(last);
    if std::env::var_os("NOVA_PICTURES").is_some() {
        for look in ["night", "ultra"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.still(&format!("steer-{look}"));
        }
    }
    assert!(line[1] >= list[1] && line[1] + line[3] <= list[1] + list[3] + 1.0, "{line:?} in {list:?}");
    assert!(line[1] + line[3] < dock[1], "{line:?} under {dock:?}");
    let pane = s.one(".talk-scroll");
    s.wheel(".talk-scroll", -2000.0);
    s.run(400.0);
    assert_eq!(s.window.ui.node(pane).scroll.y, 0.0, "reading earlier messages stays put");
}

#[test]
fn the_box_keeps_a_draft_and_steers_once_after_a_break() {
    let mut s = at_work();
    let here = thing(&s);
    s.types("say Keep");
    assert_eq!(s.typed(".box .field"), "say Keep");
    s.window.rate.covered = Some(|_| true);
    s.run(300.0);
    assert!(s.window.nova.unseen);
    s.jump(240.0);
    s.window.rate.covered = Some(|_| false);
    s.frame();
    assert!(!s.window.nova.unseen);
    assert_eq!(thing(&s), here);
    assert_eq!(s.typed(".box .field"), "say Keep");
    s.types(" both");
    key(&mut s, Key::Enter, NONE);
    s.until("the working agent has the edited draft", |s| {
        s.window.nova.desk.said_waiting(here).iter().any(|it| it.text == "say Keep both" && it.there)
    });
    assert_eq!(s.typed(".box .field"), "");
    s.goes_on("go");
    s.until("the agent took it", |s| s.log().contains("has say Keep both"));
    assert_eq!(s.log().matches("has say Keep both").count(), 1);
}

#[test]
fn pending_words_are_in_the_talk_once_and_leave_the_box_alone() {
    let mut s = at_work();
    s.window.ui.set_viewport(860.0, 600.0, 1.0);
    s.run(400.0);
    let dock = s.rect(s.one(".dock"));
    let text = "Check the totals again and show the bakery separately. Keep the original prices and include refunds from last week.";
    s.say(text);
    s.until("pending", |s| s.says(".waits-says").contains(text));
    s.run(400.0);
    if std::env::var_os("NOVA_PICTURES").is_some() {
        for look in ["dusk", "night", "black"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            s.still_at(&format!("pending-{look}"), 860.0, 600.0);
            s.still_at(&format!("narrow-{look}"), 400.0, 600.0);
        }
        s.window.ui.set_viewport(860.0, 600.0, 1.0);
        s.run(400.0);
    }
    assert_eq!(s.says(".talk-scroll").matches(text).count(), 1);
    assert!(s.all(".dock .waits-line, .waits-box.glass, .waits-all.scrolls").is_empty());
    let line = s.rect(s.one(".talk-scroll .waits-line"));
    assert!(line[0] > 100.0 && line[1] + line[3] < dock[1], "{line:?} above {dock:?}");
    assert_eq!(s.rect(s.one(".dock")), dock);
}

#[test]
fn a_steer_that_moves_ahead_of_a_long_queue_is_in_sight() {
    let mut s = at_work();
    s.window.ui.set_viewport(860.0, 600.0, 1.0);
    for n in 1..=8 {
        s.types(&format!("Check receipt {n}"));
        key(&mut s, Key::Enter, CTRL);
        s.until("queued", |s| s.all(".waits-says").len() == n);
    }
    s.say("Use the revised totals");
    s.until("in this turn", |s| {
        s.window.nova.desk.said_waiting(thing(s)).iter().any(|it| it.text == "Use the revised totals" && it.there)
    });
    s.run(500.0);
    let first = s.all(".waits-says")[0];
    assert_eq!(s.window.ui.text_content(first), "Use the revised totals");
    let line = s.rect(first);
    let top = s.rect(s.one(".talk-scroll"))[1];
    let bottom = s.rect(s.one(".dock"))[1];
    assert!(line[1] >= top && line[1] + line[3] <= bottom, "{line:?} outside {top}..{bottom}");
}

#[test]
#[ignore = "film to look at"]
fn film_of_a_pending_message() {
    let mut s = at_work();
    s.window.ui.set_viewport(860.0, 600.0, 1.0);
    s.window.nova.act(|d| _ = d.set("frame", "black"));
    s.types("Check the bakery totals and keep last week's prices.");
    s.run(500.0);
    for i in 0..90 {
        if i == 15 {
            s.key(Key::Enter, CTRL);
        }
        if i == 40 {
            let line = s.one(".waits-says");
            s.over(line);
        }
        if i == 60 {
            s.press(".waits-away");
        }
        s.run(1000.0 / 30.0);
        s.shot(&format!("frame-{i:03}"));
    }
}

fn waiting_above_the_box() -> Screen {
    let mut s = Screen::new();
    s.window.ui.set_viewport(860.0, 600.0, 1.0);
    let lines: Vec<_> = (0..40).map(|i| format!("Result {i}")).collect();
    s.say(&format!("say {}\nhold\nfree Left, Right", lines.join("\\n\\n")));
    s.until("the last result", |s| s.says(".answer").contains("Result 39"));
    s.types("Check the first one");
    key(&mut s, Key::Enter, CTRL);
    s.until("queued", |s| s.says(".waits-says").contains("Check the first one"));
    s.run(1200.0);
    s
}

#[test]
fn a_later_question_leaves_the_pending_bubble_in_sight() {
    let mut s = waiting_above_the_box();
    s.goes_on("go");
    s.until("asked", |s| !s.all(".question").is_empty());
    s.run(600.0);
    let line = s.rect(s.one(".waits-line"));
    let question = s.rect(s.one(".question"));
    assert!(line[1] + line[3] <= question[1], "{line:?} covered by {question:?}");
}

#[test]
fn up_from_earlier_words_shows_the_pending_edit_above_the_box() {
    let mut s = waiting_above_the_box();
    s.wheel(".talk-scroll", -900.0);
    s.run(500.0);
    let box_top = s.rect(s.one(".box"))[1];
    assert!(s.rect(s.one(".waits-says"))[1] > box_top);
    key(&mut s, Key::Up, NONE);
    s.until("editing", |s| s.typed(".waits-field") == "Check the first one");
    s.run(500.0);
    let edit = s.rect(s.one(".waits-edit"));
    assert!(edit[1] >= s.rect(s.one(".talk-scroll"))[1] && edit[1] + edit[3] <= box_top, "{edit:?} above {box_top}");
}
