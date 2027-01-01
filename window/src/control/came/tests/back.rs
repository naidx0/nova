//! #748, the hour with the Inbox: whoever leaves it for a file, a session or a ticket is back where they were, whichever way
//! they come back.

use super::*;

/// So many letters that the list has to be moved, the one that waits among them. The last one came first.
fn many(data: &Path) {
    let mut it = Brain::open(&data.join("brain.db")).unwrap();
    let now = crate::nova::now();
    it.feed("ada", Kind::Mail, "ada@example.com", "").unwrap();
    it.looked("ada", now, "").unwrap();
    it.feed("linear", Kind::Service, "Linear", "").unwrap();
    it.looked("linear", now, "").unwrap();
    for n in 0..40 {
        let text = format!("Basket {n}. {}", "The ladder stands in the barn, and the gate is open. ".repeat(60));
        let one = Came {
            ext: format!("m{n}"),
            talk: format!("m{n}"),
            title: format!("Apples {n}"),
            handle: format!("p{n}@example.com"),
            name: format!("Person {n}"),
            at: now - 60_000 * (n + 1),
            text,
            url: (n == 30).then(|| "https://linear.app/orchard/issue/APP-30".into()),
            ..Came::default()
        };
        it.put(if n == 30 { "linear" } else { "ada" }, &[one], None, now).unwrap();
    }
}

fn orchard() -> (Screen, nova_model::ThingId) {
    let mut s = Screen::with(many);
    s.say("say The harbour is far");
    s.until("an answer", |s| s.says(".answer").contains("The harbour is far"));
    let talk = s.window.nova.desk.front().thing().unwrap();
    opens(&mut s);
    s.press("#way-everything");
    s.until("the letters", |s| s.all(".mail-one").len() > 5);
    s.run(600.0);
    (s, talk)
}

/// What one sees of it: the place, how far down the list and the letter are, the letter, and its line.
type Seen = (String, i32, i32, String, String);

fn seen(s: &Screen) -> Seen {
    let down = |what: &str| s.all(what).first().map_or(0, |it| s.window.ui.node(*it).scroll.y.round() as i32);
    (
        s.says(".rail-one.on"),
        down(".mail-list"),
        down(".mail-open"),
        s.says(".mail-open .mail-head"),
        s.says(".mail-row.here"),
    )
}

/// One goes down the list, opens the letter about these apples, and goes down in it.
fn reads(s: &mut Screen, title: &str) -> Seen {
    for _ in 0..40 {
        if s.each(".mail-one").iter().any(|it| it.contains(title)) {
            break;
        }
        s.wheel(".mail-list", 120.0);
    }
    s.wheel(".mail-list", 60.0);
    s.run(300.0);
    let line = s.all(".mail-one").into_iter().find(|it| s.window.ui.text_content(*it).contains(title)).unwrap();
    s.press_with(line, PointerButton::Primary);
    s.until("it is read", |s| s.says(".mail-open").contains(title));
    // Its head stands there at once, and its words come from the engine. Before that there is nothing to go down in.
    s.until("its words", |s| s.window.ui.max_scroll(s.one(".mail-open")).y > 90.0);
    s.run(600.0);
    s.wheel(".mail-open", 90.0);
    s.run(600.0);
    let seen = seen(s);
    assert!(seen.1 > 100 && seen.2 > 20 && seen.3.contains(title), "{seen:?}");
    seen
}

fn is_again(s: &mut Screen, was: &Seen, how: &str) {
    s.until("the Inbox", |s| s.window.nova.desk.front() == View::Control && !s.all(".mail-list").is_empty());
    // When another letter was read meanwhile, the words of this one come from the engine once more.
    let down = was.2 as f32;
    s.comes("its words", |s| was.2 == 0 || s.all(".mail-open").iter().any(|it| s.window.ui.max_scroll(*it).y >= down));
    s.run(1_000.0);
    assert_eq!(&seen(s), was, "{how}");
}

fn ctrl(s: &mut Screen, c: char) {
    s.key(Key::Char(c), Modifiers { primary: true, ..Modifiers::default() });
    s.run(400.0);
}

#[test]
fn back_from_a_session_the_letter_is_open_in_the_same_place_of_the_list() {
    let (mut s, talk) = orchard();
    let was = reads(&mut s, "Apples 20");
    for how in ["the button", "the key", "the first tab"] {
        s.window.nova.act(|d| d.go(View::Thing(talk)));
        s.run(600.0);
        assert!(s.all(".mail-list").is_empty());
        match how {
            "the button" => s.press("#control"),
            "the key" => ctrl(&mut s, '0'),
            _ => s.window.nova.act(|d| d.go(View::Control)),
        }
        is_again(&mut s, &was, how);
    }
}

/// The Inbox beside a session is the same page. What one does there is not what the whole one showed.
#[test]
fn what_one_reads_beside_a_session_is_not_what_the_whole_inbox_had() {
    let (mut s, talk) = orchard();
    let was = reads(&mut s, "Apples 20");
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    s.run(600.0);
    super::super::super::beside::come(&mut s.window.nova);
    s.until("its lines", |s| !s.all(".small .mail-one").is_empty());
    s.run(600.0);
    let one = s.all(".small .mail-one")[0];
    s.press_with(one, PointerButton::Primary);
    s.run(600.0);
    assert!(!s.says(".small .mail-open").contains("Apples 20"));
    s.press("#control");
    is_again(&mut s, &was, "from beside a session");
    // And over it stood the settings.
    ctrl(&mut s, ',');
    s.until("the settings", |s| s.window.nova.desk.over() == nova_desk::Over::Settings);
    s.run(600.0);
    plain(&mut s, Key::Escape);
    s.run(1_000.0);
    let now = seen(&s);
    assert_eq!((now.0, now.1, now.3), (was.0, was.1, was.3), "after the settings");
}

/// A ticket opens in a tab of its own, and so does a file. Whoever closes that tab wants to go on where they were.
#[test]
fn a_tab_that_the_inbox_opened_closes_back_to_the_letter() {
    let (mut s, talk) = orchard();
    reads(&mut s, "Apples 30");
    // What leads there stands over its words.
    s.wheel(".mail-open", -200.0);
    s.run(600.0);
    let was = seen(&s);
    for again in [false, true] {
        s.press(".mail-open [data-does=there]");
        s.until("its page", |s| s.window.nova.desk.front().thing().is_some());
        s.run(400.0);
        if again {
            // By the way one was somewhere else, and there one is then.
            let page = s.window.nova.desk.front();
            s.window.nova.act(|d| d.go(View::Thing(talk)));
            s.run(300.0);
            s.window.nova.act(|d| d.go(page));
            s.run(300.0);
            ctrl(&mut s, 'w');
            assert_eq!(s.window.nova.desk.front(), View::Thing(talk));
        } else {
            ctrl(&mut s, 'w');
            is_again(&mut s, &was, "the tab closed");
        }
    }
}

/// It was cleared on the phone meanwhile.
#[test]
fn a_letter_that_went_meanwhile_leaves_the_list_where_it_stood() {
    let (mut s, talk) = orchard();
    let was = reads(&mut s, "Apples 20");
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    s.run(600.0);
    let id = s.window.nova.desk.came().talks().find(|it| it.title == "Apples 20").unwrap().id;
    s.window.nova.act(|d| d.do_talks(vec![id], nova_model::brain::DoTalk::Done, ""));
    s.until("it went", |s| s.window.nova.desk.came().of(id).is_none());
    s.press("#control");
    s.until("the list", |s| !s.all(".mail-list").is_empty());
    s.run(1_000.0);
    let now = seen(&s);
    assert_eq!((&now.0, &*now.3), (&was.0, ""));
    assert!((now.1 - was.1).abs() <= 60, "{now:?} {was:?}");
    assert!(s.all(".mail-side").is_empty() && !s.each(".mail-one").iter().any(|it| it.contains("Apples 20 ")));
}

/// Where both have no room the letter lies over the list, and the way back says so, at the top left as beside a session.
#[test]
fn where_the_letter_covers_the_list_back_stands_at_the_top_left_with_its_word() {
    let (mut s, talk) = orchard();
    s.window.ui.set_viewport(860.0, 700.0, 1.0);
    s.run(600.0);
    let was = reads(&mut s, "Apples 20");
    let back = s.one(".mail-open .mail-back");
    let ([x, y, wide, _], [left, top, ..]) = (s.rect(back), {
        let it = s.one(".mail-open");
        s.rect(it)
    });
    s.shot("back-at-860");
    assert!(s.says(".mail-open .mail-back").contains("Back") && wide > 40.0, "{wide}");
    assert!(x - left < 24.0 && y - top < 24.0, "{x} {y}, in {left} {top}");
    s.press(".mail-open .mail-back");
    s.run(600.0);
    let now = seen(&s);
    assert_eq!((now.1, &*now.3), (was.1, ""), "the list stands where it stood");
    // Over the box of a session it stands in the head of the Inbox, and nowhere else.
    s.window.nova.act(|d| d.go(View::Thing(talk)));
    s.run(600.0);
    super::super::super::beside::come(&mut s.window.nova);
    s.until("its lines", |s| !s.all(".over-inbox .small .mail-one").is_empty());
    s.run(600.0);
    let one = s.all(".small .mail-one")[0];
    s.press_with(one, PointerButton::Primary);
    s.until("it is read", |s| !s.all(".small .mail-open").is_empty());
    s.run(600.0);
    assert!(s.says(".small-head #inbox-back").contains("Back") && s.all(".small .mail-back").is_empty());
    s.press("#inbox-back");
    s.until("the lines", |s| s.all(".small .mail-open").is_empty());
}

/// Somebody waits with another letter, and one pressed what said so: that one opens, and not the one of before.
#[test]
fn who_is_led_to_another_letter_reads_that_one() {
    let (mut s, talk) = orchard();
    reads(&mut s, "Apples 20");
    let id = s.window.nova.desk.came().talks().find(|it| it.title == "Apples 3").unwrap().id;
    for beside in [false, true] {
        s.window.nova.act(|d| d.go(View::Thing(talk)));
        s.run(600.0);
        if beside {
            super::super::super::beside::come(&mut s.window.nova);
            s.until("its lines", |s| !s.all(".small .mail-one").is_empty());
        }
        s.window.nova.act(|d| d.go(View::Control));
        super::super::super::came::comes_to(&mut s.window.nova, id);
        s.until("it is read", |s| s.says(".mail-open .mail-head") == "Apples 3");
        s.run(1_000.0);
        assert_eq!(s.says(".mail-open .mail-head"), "Apples 3", "{beside}");
    }
}
