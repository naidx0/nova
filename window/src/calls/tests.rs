use super::AFTER;
use crate::alerts;
use crate::tests::Screen;
use nova_desk::View;
use nova_desk::notice::Tells;
use nova_model::ThingId;
use stencil_ui::{InputEvent, Key, Modifiers, Pointer, PointerButton, ScrollPhase};

/// So long a card stands there that one can answer, in seconds.
const NEEDS: f64 = 20.0;

/// Another session says this as soon as `goes` lets it, while one is in a new tab.
fn asks(s: &mut Screen, words: &str) -> ThingId {
    s.press("#new-tab");
    s.say(&format!("hold\n{words}"));
    let id = s.window.nova.here().unwrap();
    s.press("#new-tab");
    s.run(100.0);
    id
}

/// A session that one has seen done, and that rests in a tab behind.
fn rests(s: &mut Screen) -> ThingId {
    s.press("#new-tab");
    s.say("say One");
    s.until("an answer", |s| s.says(".answer").contains("One"));
    let id = s.window.nova.here().unwrap();
    s.until("one has seen it done", |s| {
        s.window.nova.desk.thing(id).is_some_and(|it| it.mark == nova_model::Mark::Seen)
    });
    s.press("#new-tab");
    id
}

/// It goes on, and nobody touches the pointer for that.
fn asks_unseen(s: &mut Screen, id: ThingId, words: &str) {
    s.window.nova.act(|d| d.say(id, words));
}

fn away(s: &mut Screen) {
    let (pointer, mods) = (Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerMove { x: 500.0, y: 400.0, pointer, mods });
    s.frame();
}

/// One is in another talk by then: a new tab lists them itself.
fn goes(s: &mut Screen) {
    s.say("say Here");
    s.until("one is in a talk", |s| s.says(".answer").contains("Here"));
    s.run(100.0);
    lets(s);
}

fn lets(s: &Screen) {
    std::fs::write(s.folder().join("go"), "").unwrap();
}

/// Those that one sees, and the line under them.
fn seen(s: &Screen) -> (Vec<stencil_ui::NodeId>, String) {
    let line = s.all(".calls-more:not(.call-far)");
    (s.all(".call:not(.bye, .call-far)"), line.first().map_or(String::new(), |it| s.window.ui.text_content(*it)))
}

/// No hole between them, and air to every box with all that belongs to it.
fn stand_well(s: &mut Screen, wide: f32) {
    let mut all = seen(s).0;
    all.extend(s.all(".calls-more:not(.call-far)"));
    let rects: Vec<_> = all.iter().map(|it| s.rect(*it)).collect();
    assert!(rects.windows(2).all(|two| (two[0][1] + two[0][3] + 8.0 - two[1][1]).abs() < 1.0), "{wide}: {rects:?}");
    for it in s.all(".box") {
        let [x, y, w, h] = s.rect(it);
        for r in &rects {
            let over = r[0] < x + w + 12.0 && x < r[0] + r[2] + 12.0 && r[1] < y + h + 12.0 && y < r[1] + r[3] + 11.5;
            assert!(!over && r[0] >= 0.0 && r[0] + r[2] <= wide, "{wide}: {r:?} at the box {x} {y} {w} {h}");
        }
    }
}

fn titles(s: &Screen) -> Vec<String> {
    s.each(".call:not(.bye, .call-gone) :is(.call-title, .call-line)")
}

/// One reads it, answers it there, and goes on typing where one was.
#[test]
fn what_an_agent_asks_elsewhere_comes_as_a_card_and_is_answered_there() {
    let mut s = Screen::new();
    s.asks_first();
    let one = asks(&mut s, "ask rm -r old");
    goes(&mut s);
    let types = s.window.ui.focused();
    // That it asks comes before what it asks.
    s.until("its card", |s| s.all(".call").len() == 1 && s.says(".call-about").contains("rm -r old"));
    assert_eq!(s.window.ui.focused(), types, "the keyboard stays where it was");
    assert_eq!(s.each(".call-acts .act"), ["Allow", "Do not allow", "Later"]);
    s.run(700.0);
    s.press(".call-acts [data-does=\"deny\"]");
    s.until("it is answered", |s| s.log().contains("Deny") && s.all(".call:not(.bye)").is_empty());
    assert_ne!(s.window.nova.here(), Some(one), "and one is still where one was");
}

/// The list of those who help has the question of each in its line, so no card says it over that. For everybody else, and for
/// them as soon as the list is not in front, a card comes: one that does not come is the worse mistake.
#[test]
fn only_a_helper_whose_list_is_in_front_calls_without_a_card() {
    for listed in [true, false] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1600.0, 900.0, 1.0);
        let other = asks(&mut s, "choose Red, Green");
        s.say("tool start {\"words\": \"hold\\nchoose Count it, Burn it\", \"name\": \"Stock\"}\nsay It looks.");
        let of = s.window.nova.here().unwrap();
        s.until("it helps", |s| !s.window.nova.desk.helpers_of(of).is_empty());
        let helper = s.window.nova.desk.helpers_of(of)[0].thing.unwrap();
        s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
        s.run(300.0);
        assert_eq!(s.all(".helpers-line").len(), 1);
        if !listed {
            s.press("#new-tab");
            s.say("say Here");
            s.until("one is in a talk", |s| s.says(".pane.on .answer").contains("Here"));
        }
        lets(&s);
        let asks = |s: &Screen, it| s.window.nova.desk.thing(it).is_some_and(|it| it.mark == nova_model::Mark::Asks);
        s.until("both ask", |s| asks(s, other) && asks(s, helper));
        let who = |s: &Screen| s.each(".call:not(.bye, .call-gone) .call-who");
        s.until("the card of the other session", |s| who(s).iter().any(|it| it != "Stock"));
        s.run(500.0);
        let who = who(&s);
        assert_eq!(
            (who.len(), who.iter().any(|it| it == "Stock")),
            if listed { (1, false) } else { (2, true) },
            "{who:?}"
        );
    }
}

#[test]
fn a_card_goes_by_itself_but_not_under_the_pointer_and_what_it_said_stays_in_the_inbox() {
    let mut s = Screen::new();
    asks(&mut s, "choose Red, Green");
    goes(&mut s);
    s.until("its card", |s| s.all(".call").len() == 1);
    let card = s.one(".call");
    s.over(card);
    s.run(NEEDS * 1_000.0 + 2_000.0);
    assert_eq!(titles(&s).len(), 1, "the pointer is on it");
    s.over_nothing();
    s.run(AFTER * 1_000.0 + 1_000.0);
    assert!(titles(&s).is_empty());
    assert_eq!((s.window.nova.desk.needs().len(), &*s.says("#control .many")), (1, "1"));
}

/// Where one was about to press nothing else comes, and what is over there leaves its place empty.
#[test]
fn nothing_moves_under_the_pointer_and_what_came_meanwhile_comes_when_it_has_gone() {
    let mut s = Screen::new();
    s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
    let resting = rests(&mut s);
    asks(&mut s, "choose A, B");
    let last = asks(&mut s, "choose C, D");
    goes(&mut s);
    s.until("both", |s| titles(s).len() == 2);
    s.run(700.0);
    let cards = s.all(".call:not(.bye)");
    let stood: Vec<_> = cards.iter().map(|it| s.rect(*it)).collect();
    s.over(cards[1]);
    // One more comes, and the one on top is answered.
    asks_unseen(&mut s, resting, "choose E, F");
    s.until("three need one", |s| s.window.nova.desk.needs().len() == 3);
    let on_top = s
        .window
        .nova
        .desk
        .needs()
        .iter()
        .copied()
        .find(|it| s.window.nova.desk.session_of(*it).is_some_and(|it| it.id == last));
    let card = s.window.nova.desk.card(on_top.unwrap(), None).unwrap();
    crate::control::inbox::presses(&mut s.window.nova, &card.answers[0]);
    s.until("it is answered", |s| s.window.nova.desk.needs().len() == 2);
    s.run(1_000.0);
    let now = s.all(".call:not(.bye)");
    assert_eq!(now, cards, "the same cards");
    assert_eq!(now.iter().map(|it| s.rect(*it)).collect::<Vec<_>>(), stood, "where they stood");
    // The one that was answered goes on to its end, which is one more thing to tell. It was a race once whether that was so by now.
    s.until("its session is done", |s| {
        s.window.nova.desk.thing(last).is_some_and(|it| it.mark == nova_model::Mark::Fresh)
    });
    assert_eq!(s.all(".call:not(.bye)"), cards, "that waits, too");
    // The pointer goes: the empty place closes, and the new ones come.
    away(&mut s);
    s.run(1_000.0);
    assert_eq!((s.all(".call:not(.bye)").len(), s.all(".call-gone:not(.bye)").len()), (3, 0));
}

#[test]
fn a_press_counts_only_on_a_card_that_stood_still() {
    let mut s = Screen::new();
    let resting = rests(&mut s);
    asks(&mut s, "choose A, B");
    goes(&mut s);
    s.until("its card", |s| titles(s).len() == 1);
    s.run(700.0);
    // A new one comes on top and moves it down.
    asks_unseen(&mut s, resting, "choose C, D");
    s.until("both", |s| titles(s).len() == 2);
    s.run(100.0);
    let open = s.all(".call:not(.bye) .call-open")[1];
    let was = s.window.nova.here();
    s.press_with(open, PointerButton::Primary);
    assert_eq!(s.window.nova.here(), was, "it has only just come there");
    s.run(1_000.0);
    s.press_with(open, PointerButton::Primary);
    s.until("one is there", |s| s.window.nova.here() != was);
    assert_eq!(titles(&s).len(), 1);
}

/// Each is said when it comes, and never again. By key one comes to them with the key of the Inbox.
#[test]
fn each_is_heard_once_and_the_key_of_the_inbox_leads_to_them() {
    let mut s = Screen::new();
    let resting = rests(&mut s);
    asks(&mut s, "choose A, B");
    goes(&mut s);
    s.until("its card", |s| titles(s).len() == 1);
    let first = s.says(".calls-heard");
    assert!(first.contains(&titles(&s)[0]), "{first}");
    assert!(s.all(".calls[role=\"status\"]").is_empty(), "the buttons are not read with every change");
    asks_unseen(&mut s, resting, "choose C, D");
    s.until("both", |s| titles(s).len() == 2);
    let (second, new) = (s.says(".calls-heard"), titles(&s)[0].clone());
    assert!(second.contains(&new) && !second.contains(&first), "only the new one: {second}");
    let types = s.window.ui.focused();
    assert!(types.is_some_and(|it| s.window.ui.matches(it, "textarea")), "the keyboard stays in the box");
    let mods = Modifiers { primary: true, ..Modifiers::default() };
    s.key(Key::Char('0'), mods);
    s.until("the Inbox", |s| s.window.nova.desk.front() == View::Control && titles(s).is_empty());
    assert_eq!(s.window.nova.desk.needs().len(), 2);
}

/// A letter that somebody waits with has a card of its own in the Inbox. It calls once.
#[test]
fn a_letter_that_waits_and_has_a_card_calls_once() {
    let post = tempfile::tempdir().unwrap();
    let mut s = Screen::with(|data| {
        let mut it = nova_brain::Brain::open(&data.join("brain.db")).unwrap();
        it.feed("ada", nova_model::brain::Kind::Mail, "ada@example.com", "").unwrap();
        let wrote = nova_brain::Came {
            ext: "1".into(),
            talk: "1".into(),
            title: "The stand".into(),
            mine: true,
            to: vec!["p@example.com".into()],
            at: crate::nova::now() - 60_000,
            text: "Here is the list.".into(),
            ..Default::default()
        };
        it.put("ada", &[wrote], None, crate::nova::now()).unwrap();
    });
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
    s.press("#new-tab");
    let letter = serde_json::json!([{"id": "2", "from": "The printer <p@example.com>", "subject": "Paper", "text": "Is 300 g right?"}]);
    std::fs::write(post.path().join("mail.json"), letter.to_string()).unwrap();
    s.window.nova.act(|d| d.add_server(&crate::tests::server("post", post.path(), true), true));
    s.until("the letter", |s| s.window.nova.desk.came_in().len() == 1);
    s.window.nova.act(nova_desk::Desk::bring_all);
    s.until("it calls, and has its card", |s| {
        titles(s).len() == 1 && s.window.nova.desk.waiting().any(|it| it.card.is_some())
    });
    // It slides to its place, and stands there long enough to be read.
    s.run(1_000.0);
    assert_eq!((titles(&s), s.window.nova.desk.needs().len()), (vec!["Is 300 g right?".to_owned()], 0));
    assert_eq!(s.each(".call-acts .act"), ["Answer", "Done", "Later"]);
    // It is answered on its card, which waits for the words however long that takes.
    s.press(".call-acts [data-does=\"reply\"]");
    s.until("the field", |s| !s.all("#call-words").is_empty());
    s.run(100.0);
    s.instead("300 g is right.");
    over_and_away(&mut s);
    s.run(NEEDS * 1_000.0 + 2_000.0);
    assert_eq!(s.typed("#call-words"), "300 g is right.");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert!(s.all("#call-words").is_empty() && s.window.nova.desk.waiting().count() == 1, "nothing went out");
}

fn over_and_away(s: &mut Screen) {
    let card = s.one(".call");
    s.over(card);
    away(s);
}

fn pushes(s: &mut Screen, card: stencil_ui::NodeId, by: f32, phase: ScrollPhase) {
    let [x, y, w, h] = s.rect(card);
    s.does(InputEvent::Wheel {
        x: x + w / 2.0,
        y: y + h / 2.0,
        dx: -by,
        dy: 0.0,
        precise: true,
        phase,
        momentum: ScrollPhase::None,
        mods: Modifiers::default(),
    });
    s.frame();
}

/// It follows the fingers. Let go too early it comes back, and pushed far enough it goes. The question stays.
#[test]
fn a_card_is_pushed_away_to_the_right_with_two_fingers() {
    let mut s = Screen::new();
    asks(&mut s, "choose A, B");
    goes(&mut s);
    s.until("its card", |s| titles(s).len() == 1);
    s.run(700.0);
    let (card, x) = (s.one(".call"), s.rect(s.one(".call"))[0]);
    pushes(&mut s, card, 30.0, ScrollPhase::Began);
    assert!((s.rect(card)[0] - x - 30.0).abs() < 1.0, "it is where the fingers are");
    pushes(&mut s, card, 0.0, ScrollPhase::Ended);
    s.frame_at(s.now + 1000.0 / 120.0);
    let back = s.window.ui.rect_now(card).raw().x - x;
    assert!(back > 1.0 && back < 30.0, "it comes back and does not jump: {back}");
    s.run(400.0);
    assert!((s.rect(card)[0] - x).abs() < 1.0 && titles(&s).len() == 1);
    s.over(card);
    pushes(&mut s, card, 60.0, ScrollPhase::Began);
    pushes(&mut s, card, 60.0, ScrollPhase::Changed);
    pushes(&mut s, card, 0.0, ScrollPhase::Ended);
    // One had typed before, so it was gone at once, and with the pointer off it faded on its way back to the left.
    let mut way = vec![];
    while s.window.ui.is_attached(card) {
        way.push(s.window.ui.rect_now(card).raw().x - x);
        s.frame_at(s.now + 1000.0 / 120.0);
    }
    assert!(way.len() > 4 && way.is_sorted() && way[0] < way[3], "it goes on to the right: {way:?}");
    s.run(400.0);
    assert!(titles(&s).is_empty());
    assert_eq!(s.window.nova.desk.needs().len(), 1, "it waits in the Inbox");
}

#[test]
fn escape_closes_the_newest_only_while_the_keys_are_on_them() {
    let mut s = Screen::new();
    let resting = rests(&mut s);
    asks(&mut s, "choose A, B");
    goes(&mut s);
    s.until("its card", |s| titles(s).len() == 1);
    asks_unseen(&mut s, resting, "choose C, D");
    s.until("both", |s| titles(s).len() == 2);
    s.run(700.0);
    s.key(Key::Escape, Modifiers::default());
    s.run(200.0);
    assert_eq!(titles(&s).len(), 2, "the keys are in the box");
    let last = s.all(".call-open")[1];
    s.window.ui.focus(last);
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    assert_eq!(s.all(".call:not(.bye, .call-gone) .call-open"), [last], "the newest stood on top");
}

/// Nobody writes a word of their own beside it: what one reads on the card and in the message of the system is the notice.
#[test]
fn a_card_and_a_message_of_the_system_say_the_same_of_each_kind() {
    let kinds = [
        ("ask rm -r old", Tells::Asks, "May I run this?", "Allow, Do not allow, Later"),
        ("choose No refund, As a voucher", Tells::Question, "", "No refund, As a voucher, Later"),
        ("fail The disk is full.", Tells::Failed, "", ""),
        ("say The prices are rounded.", Tells::Done, "Done", ""),
    ];
    for (script, tells, what, answers) in kinds {
        let mut s = Screen::new();
        s.asks_first();
        s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
        asks(&mut s, script);
        goes(&mut s);
        // The words of a question can come after it, and until then it has only Open and Later.
        s.until("its card, whole", |s| {
            !titles(s).is_empty() && (answers.is_empty() || s.each(".call-acts .act").join(", ") == answers)
        });
        let it = s.window.nova.desk.tells().into_iter().find_map(|it| s.window.nova.desk.notice(it.0)).unwrap();
        let words: Vec<_> = it.answers.iter().map(|it| it.words.clone()).collect();
        assert_eq!(it.tells, tells, "{script}: {it:?}");
        assert!(what.is_empty() || it.what == what, "{it:?}");
        assert!(answers.is_empty() || words.join(", ") == answers, "{words:?}");
        assert!(words.is_empty() || words.last().unwrap() == "Later", "{words:?}");
        assert_eq!(s.says(".call .call-who"), it.who);
        assert_eq!(s.each(".call-acts .act"), words);
        if words.is_empty() {
            assert_eq!(s.says(".call .call-line"), it.line());
        } else {
            assert_eq!((s.says(".call .call-title"), s.says(".call .call-about")), (it.what.clone(), it.more.clone()));
        }
        // The same again, to somebody in another program.
        let mut s = Screen::new();
        s.asks_first();
        s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
        asks(&mut s, script);
        s.say("say Here");
        s.until("one is in a talk", |s| s.says(".answer").contains("Here"));
        let here = s.window.nova.here().unwrap();
        // Else that one is done while one is away, and is a message, too.
        s.until("it rests", |s| s.window.nova.desk.thing(here).is_some_and(|it| it.mark == nova_model::Mark::Seen));
        s.window.nova.act(|d| d.focus(false));
        s.run(32.0);
        lets(&s);
        // Its words can come after it, and the message then says them.
        s.until("its message, whole", |s| {
            s.window.nova.see::<alerts::Told>().posts.first().is_some_and(|post| post.body == it.body())
        });
        let post = s.window.nova.see::<alerts::Told>().posts[0].clone();
        assert_eq!(post.title, it.who);
        assert_eq!(post.answers.iter().map(|it| it.words.clone()).collect::<Vec<_>>(), words);
    }
}

#[test]
fn what_one_sees_already_and_what_was_there_before_calls_nobody() {
    let mut s = Screen::new();
    s.press("#new-tab");
    s.say("choose Red, Green");
    s.until("it asks", |s| !s.all(".question").is_empty());
    s.run(500.0);
    assert!(titles(&s).is_empty(), "it is in front");
    s.press("#new-tab");
    s.run(500.0);
    assert!(titles(&s).is_empty(), "and they know of it");
    let mut s = s.again();
    s.until("it is there again", |s| s.window.nova.desk.needs().len() == 1);
    s.run(500.0);
    assert!(titles(&s).is_empty());
}

#[test]
fn several_stand_under_each_other_and_lie_on_no_box() {
    let mut s = Screen::new();
    for words in ["choose A, B", "choose C, D", "choose E, F", "choose G, H"] {
        asks(&mut s, words);
    }
    goes(&mut s);
    s.until("all four", |s| s.window.nova.desk.needs().len() == 4 && !s.all(".call").is_empty());
    for (wide, high) in [(1440.0, 900.0), (1440.0, 420.0), (860.0, 700.0), (480.0, 700.0), (480.0, 420.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        let (cards, line) = seen(&s);
        assert!(cards.len() <= 3 && (high < 700.0 || !cards.is_empty()), "{wide} {high}");
        // Where there is room for one alone the line gives way to it.
        let says = format!("{} more in the Inbox", 4 - cards.len());
        assert!(line == says || cards.len() == 1 && line.is_empty(), "{wide} {high}: {line}");
        stand_well(&mut s, wide);
    }
}

/// The first card lay over the two buttons at the top of the talk, and they showed through it as a dark spot.
#[test]
fn a_card_covers_no_button_of_a_pane_and_stands_under_them() {
    let mut s = Screen::new();
    s.asks_first();
    s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
    for words in ["choose A, B", "ask rm -r old", "say Done"] {
        asks(&mut s, words);
    }
    goes(&mut s);
    s.until("all three", |s| s.all(".call:not(.bye)").len() == 3);
    let first = s.all(".call:not(.bye)")[0];
    s.over(first);
    let look = |s: &mut Screen, what: &str| {
        s.run(500.0);
        let mut cards = seen(s).0;
        assert!(!cards.is_empty(), "{what}");
        cards.extend(s.all(".calls-more:not(.call-far)"));
        let cards: Vec<_> = cards.into_iter().map(|it| s.rect(it)).collect();
        let buttons: Vec<_> = s.all(".pane-head button").into_iter().map(|it| s.rect(it)).collect();
        let over = |a: &[f32; 4], b: &[f32; 4]| {
            a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
        };
        for card in &cards {
            assert!(buttons.iter().all(|it| !over(card, it)), "{what}: {card:?} over one of {buttons:?}");
        }
        // 8 px under those at the top, and their right edge is its own.
        let top = buttons.iter().map(|it| it[1]).fold(f32::INFINITY, f32::min);
        let row: Vec<_> = buttons.iter().filter(|it| it[1] < top + 16.0).collect();
        let under = row.iter().map(|it| it[1] + it[3]).fold(0.0, f32::max);
        let edge = row.iter().map(|it| it[0] + it[2]).fold(0.0, f32::max);
        let [x, y, w, _] = cards[0];
        assert!((y - under - 8.0).abs() < 1.0 && (x + w - edge).abs() < 1.0, "{what}: {:?} {row:?}", cards[0]);
        cards[0]
    };
    for (wide, high) in [(1440.0, 900.0), (480.0, 900.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        look(&mut s, &format!("a talk, {wide}"));
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    let talk = s.window.nova.desk.tab().unwrap().at;
    s.window.nova.act(|d| d.open_tool(talk, nova_desk::Opens::Changes));
    s.run(400.0);
    assert_eq!(s.all(".pane").len(), 2);
    look(&mut s, "with a side pane");
}

/// Two of them lay over the tabs at the side of Nova, and the press on one hit a card.
#[test]
fn a_card_covers_no_tab_at_the_side_of_nova() {
    let mut s = Screen::new();
    s.asks_first();
    for words in ["choose A, B", "ask rm -r old"] {
        asks(&mut s, words);
    }
    s.press("#nova-tile");
    s.run(300.0);
    lets(&s);
    s.until("both", |s| s.all(".call:not(.bye)").len() == 2);
    let first = s.all(".call:not(.bye)")[0];
    s.over(first);
    for wide in [1440.0, 1200.0, 900.0, 480.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(500.0);
        let cards: Vec<_> = seen(&s).0.into_iter().map(|it| s.rect(it)).collect();
        assert!(!cards.is_empty(), "{wide}");
        let there = s.all(".side-tabs button, .pane-head button, #tabs [role=tab]");
        for it in there.into_iter().map(|it| s.rect(it)).collect::<Vec<_>>() {
            let over = |a: &[f32; 4]| {
                a[0] < it[0] + it[2] && it[0] < a[0] + a[2] && a[1] < it[1] + it[3] && it[1] < a[1] + a[3]
            };
            assert!(!cards.iter().any(over), "{wide}: {cards:?} over {it:?}");
        }
        if wide == 1440.0 {
            let tab = s.one("#nova-library");
            assert!(s.rect(tab)[1] < cards[0][1], "they begin under the tabs");
        }
    }
}

/// The words of a narrow card were cut in the air at its end.
#[test]
fn the_words_of_a_narrow_card_end_before_its_air() {
    let mut s = Screen::new();
    s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
    asks(&mut s, "called Round all prices\nsay All prices are rounded once now, in one place, and the tests pass.");
    goes(&mut s);
    s.until("its card", |s| s.all(".call.thin").len() == 1);
    s.run(500.0);
    let (card, line) = (s.one(".call.thin"), s.one(".call-line"));
    let ([x, _, w, _], [a, _, b, _]) = (s.rect(card), s.rect(line));
    assert!(a + b <= x + w - 13.5, "the words end at {}, the card at {}", a + b, x + w);
}

/// What the page in front lists by itself calls nobody there. While one types the list is gone, and a new one comes.
#[test]
fn a_new_tab_that_lists_it_needs_no_card_until_one_types_there() {
    let mut s = Screen::new();
    let resting = rests(&mut s);
    asks(&mut s, "choose A, B");
    lets(&s);
    s.until("the page lists its question", |s| s.says(".now-on").contains("Which one?"));
    s.run(700.0);
    assert!(titles(&s).is_empty());
    s.types("Some words that are for an agent");
    s.run(300.0);
    assert!(titles(&s).is_empty(), "one has seen that one");
    asks_unseen(&mut s, resting, "choose C, D");
    s.until("its card", |s| titles(s).len() == 1);
    s.run(400.0);
    stand_well(&mut s, 1440.0);
}

/// It came over the work for each session that was done. That stands in the list, and one can have it as before.
#[test]
fn only_what_cannot_go_on_without_me_comes_over_my_work() {
    let mut s = Screen::new();
    let done = asks(&mut s, "say The prices are rounded.");
    goes(&mut s);
    s.until("it is done", |s| s.window.nova.desk.thing(done).is_some_and(|it| it.mark == nova_model::Mark::Fresh));
    s.run(500.0);
    assert!(titles(&s).is_empty() && !s.all(".session.ready").is_empty());
    // Who switches it on is not told what was there before.
    s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
    s.run(500.0);
    assert!(titles(&s).is_empty());
    s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
    asks_unseen(&mut s, done, "choose A, B");
    s.until("what asks comes all the same", |s| titles(s).len() == 1);
}

/// As bright as somebody sees it, from 0 to 1.
fn light(rgb: [u8; 3]) -> f32 {
    let one = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * one(rgb[0]) + 0.7152 * one(rgb[1]) + 0.0722 * one(rgb[2])
}

const COLOURS: &str = "background: linear-gradient(120deg, #f0a35a, #e2587a 35%, #6b67e8 70%, #3cc0c9)";

/// A card shows the colours of a picture while its quiet words remain legible.
#[test]
#[cfg(target_os = "macos")]
fn a_card_is_clear_glass_and_can_be_read_over_anything() {
    use super::Property;
    let mut s = Screen::new();
    s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
    asks(&mut s, "choose A, B");
    asks(&mut s, "say The prices are rounded.");
    goes(&mut s);
    s.until("a question, and what is done", |s| s.all(".call:not(.bye)").len() == 2);
    away(&mut s);
    s.run(700.0);
    let cards = s.all(".call:not(.bye)");
    for it in &cards {
        assert!(s.window.ui.has_class(*it, "glass"), "of the family");
        assert!(
            s.window.ui.node(*it).style().computed.color(Property::BackgroundColor).a() < 0.05,
            "one sees through it"
        );
    }
    // The quietest words on glass.
    let quiet = s.window.ui.node(cards[0]).style().computed.var_color("--idle-on-glass").unwrap().to_rgba8().rgb();
    let words = light(quiet.0);
    let mut middle = vec![];
    for (over, behind) in [("white", "background: #fff"), ("a picture", COLOURS), ("black", "background: #000")] {
        let talk = s.one(".talk");
        s.window.ui.set_style(talk, behind);
        s.run(300.0);
        let image = s.image();
        let zoom = image.width as f32 / s.window.ui.viewport.w;
        for card in &cards {
            let [x, y, w, h] = s.rect(*card);
            // In the air beside its words: along its top, and down its left side.
            let along = (0..20).map(|n| (x + 20.0 + (w - 40.0) * n as f32 / 19.0, y + 4.0));
            let down = (0..10).map(|n| (x + 5.0, y + 18.0 + (h - 36.0) * n as f32 / 9.0));
            let ground: Vec<[u8; 3]> = along
                .chain(down)
                .map(|(x, y)| image.pixel((x * zoom) as u32, (y * zoom) as u32).0)
                .map(|it| [it[0], it[1], it[2]])
                .collect();
            let least = ground.iter().map(|it| (words + 0.05) / (light(*it) + 0.05)).fold(f32::MAX, f32::min);
            let all = || ground.iter().flatten().copied();
            let (dark, bright) = (all().min().unwrap(), all().max().unwrap());
            println!("over {over}: {least:.2} to 1, from {dark} to {bright}");
            assert!(least >= 4.5, "over {over} its quietest words have {least}: {ground:?}");
            // Text on the talk still shows even when its background is white. Measure colour within each pixel.
            let colour = ground.iter().map(|it| it.iter().max().unwrap() - it.iter().min().unwrap()).max().unwrap();
            assert_eq!(colour > 24, over == "a picture", "{over}: {colour}, {ground:?}");
            middle.push(bright);
        }
    }
    assert!(middle[0] > middle[4] + 20, "what is behind it still shows: {middle:?}");
}

/// What needs the person stands over what is only done, whichever came last.
#[test]
fn what_needs_one_stands_over_what_is_done() {
    let mut s = Screen::new();
    s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
    let resting = rests(&mut s);
    asks(&mut s, "choose A, B");
    goes(&mut s);
    s.until("its card", |s| titles(s).len() == 1);
    asks_unseen(&mut s, resting, "say Two");
    s.until("both", |s| titles(s).len() == 2);
    let thin: Vec<_> = s.all(".call:not(.bye)").iter().map(|it| s.window.ui.has_class(*it, "thin")).collect();
    assert_eq!(thin, [false, true]);
}

#[test]
fn a_session_that_is_done_says_so_once_and_a_press_leads_there() {
    let mut s = Screen::new();
    s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
    let one = asks(&mut s, "say The prices are rounded.");
    goes(&mut s);
    s.until("its card", |s| s.says(".call.thin .call-line").starts_with("Done. The prices"));
    assert!(s.all(".call .needs").is_empty(), "blue is only what needs one");
    s.run(700.0);
    let open = s.one(".call-open");
    s.press_with(open, PointerButton::Primary);
    s.until("one is there", |s| s.window.nova.here() == Some(one) && titles(s).is_empty());
}

/// `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_cards_that_come() {
    let mut s = Screen::new();
    s.asks_first();
    s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
    let two = [rests(&mut s), rests(&mut s)];
    asks(&mut s, "called Round all prices\nsay All prices are rounded once now, in one place, and the tests pass.");
    asks(&mut s, "called Clean the build folder\nask rm -r builds/2026");
    asks(&mut s, "called Refund rules\nchoose The giver, Who returns it");
    goes(&mut s);
    s.until("three", |s| s.all(".call").len() == 3);
    let shoots = |s: &mut Screen, where_: &str| {
        let first = s.all(".call:not(.bye)")[0];
        s.over(first);
        for (ground, name) in [("night", "night"), ("ultra", "ultra")] {
            s.window.nova.act(|d| _ = d.set("frame", ground));
            for (wide, high) in [(1440.0, 900.0), (860.0, 900.0), (480.0, 900.0)] {
                s.still_at(&format!("calls-{where_}-{name}-{wide}"), wide, high);
            }
        }
    };
    shoots(&mut s, "talk");
    // One sees through them.
    let talk = s.one(".talk");
    s.window.ui.set_style(talk, COLOURS);
    shoots(&mut s, "colours");
    s.window.ui.set_style(talk, "background: #fff");
    shoots(&mut s, "white");
    s.window.ui.set_style(talk, "");
    // And while one writes in a new tab.
    away(&mut s);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.press("#new-tab");
    s.types("Write to the printer that the paper is too thin");
    s.run(300.0);
    asks_unseen(&mut s, two[0], "ask rm -r builds/2025");
    asks_unseen(&mut s, two[1], "choose By post, By hand");
    s.until("both", |s| s.all(".call:not(.bye)").len() == 2);
    shoots(&mut s, "types");
    // Over a terminal full of words.
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.press("#new-tab");
    s.press("#new-terminal");
    s.until("its shell", |s| !s.all(".term").is_empty());
    s.run(500.0);
    s.types("seq -s ' ' 1 900");
    s.key(Key::Enter, Modifiers::default());
    s.run(800.0);
    shoots(&mut s, "terminal");
}

/// Also what is done calls nobody there: a card lay over the buttons of the page.
#[test]
fn in_the_inbox_nothing_calls() {
    let mut s = Screen::new();
    asks(&mut s, "say The prices are rounded.");
    s.press("#control");
    s.run(300.0);
    lets(&s);
    s.until("it is done", |s| s.window.nova.desk.awake().any(|it| it.mark == nova_model::Mark::Fresh));
    s.run(700.0);
    assert!(titles(&s).is_empty());
}

/// A question whose answer the computer refused: it knows nothing of it. One is in another talk when that comes back.
fn refused(s: &mut Screen) {
    use nova_model::{Ask, AskId, AskKind, AskState, Body, Choice, Down, Item, ItemId, Mark, Row, Thing, Wants};
    let there = rests(s);
    goes(s);
    let hears = |s: &mut Screen, it: Down| s.window.nova.act(|d| d.hear(nova_desk::HERE, it));
    let it = Thing { mark: Mark::Asks, ..s.window.nova.desk.thing(there).unwrap().clone() };
    hears(s, Down::Rows { rev: 0, rows: vec![Row::Thing(it)], anew: false });
    let id = AskId(uuid::Uuid::from_u128(7));
    let one = |it: &str| Choice { label: it.into(), note: String::new() };
    let kind = AskKind::Choice { options: vec![one("The giver"), one("Who returns it")], many: false, free: true };
    let text = "Who gets the money back when a gift is returned?".into();
    let (why, state) = (String::new(), AskState::Open);
    let ask =
        Ask { id, kind, text, why, window: None, needs: None, would: None, helper: None, wants: Wants::Word, state };
    let at = s.window.nova.desk.now();
    let body = Body::Ask(ask);
    let item = Item { id: ItemId(id.0), thing: there, n: 900, rev: 900, at, run: None, stands: None, body };
    hears(s, Down::Items { thing: there, rev: 900, items: vec![item], older: None, anew: false });
    s.until("its card", |s| s.all(".call:not(.bye) .call-acts").len() == 1);
    s.run(700.0);
    let first = s.all(".call:not(.bye) .call-acts .act")[0];
    s.press_with(first, PointerButton::Primary);
    s.until("it was refused", |s| {
        s.window.nova.desk.card(nova_desk::Need::Asks(there), None).is_some_and(|it| !it.came.is_empty())
    });
    s.run(700.0);
}

/// The question stands on its card as always, and why it is there again under it, once in the window.
#[test]
fn an_answer_that_was_refused_says_so_wherever_one_answers_again() {
    let mut s = Screen::new();
    refused(&mut s);
    s.until("its card again", |s| titles(s).len() == 1);
    let says = nova_desk::words::CHOOSE_AGAIN;
    assert_eq!(titles(&s), ["Who gets the money back when a gift is returned?"]);
    assert_eq!(s.says(".call:not(.bye) .call-note"), says);
    let whole = |s: &Screen| s.says(".window");
    assert_eq!(whole(&s).matches("did not arrive").count(), 1, "{}", whole(&s));
    assert!(!whole(&s).contains("no longer open"), "a question is open");
    // The Inbox is a table now: its line says it, and what one opens from there says it in its place.
    s.press("#control");
    s.run(500.0);
    assert_eq!(s.says(".mail-waits .mail-about"), says, "{}", s.says(".mail-list"));
    assert_eq!(whole(&s).matches(says).count(), 1, "{}", whole(&s));
    s.press(".mail-waits");
    s.run(500.0);
    assert_eq!(s.says(".need-came"), says);
    assert_eq!(whole(&s).matches("did not arrive").count(), 1, "{}", whole(&s));
    assert!(s.all(".need-undo").is_empty(), "nothing says that it is answered: {}", whole(&s));
    let asks = s.window.nova.desk.needs()[0];
    let asks = s.window.nova.desk.session_of(asks).unwrap().id;
    let done = s.window.nova.desk.done_lately();
    assert!(!done.iter().any(|it| it.1 == nova_desk::Done::Thing(asks)), "it is not done: {done:?}");
}

/// An answer that was refused, as a card and in the Inbox: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_an_answer_that_was_refused() {
    let mut s = Screen::new();
    refused(&mut s);
    s.until("its card again", |s| titles(s).len() == 1);
    let card = s.one(".call:not(.bye)");
    s.over(card);
    let shoots = |s: &mut Screen, where_: &str| {
        for (ground, name) in [("night", "night"), ("ultra", "ultra")] {
            s.window.nova.act(|d| _ = d.set("frame", ground));
            for wide in [1440.0, 480.0] {
                s.still_at(&format!("refused-{where_}-{name}-{wide}"), wide, 900.0);
            }
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    };
    shoots(&mut s, "card");
    s.press("#control");
    s.run(500.0);
    shoots(&mut s, "inbox");
}

/// `NOVA_PICTURES=<folder>`: each picture of a card that comes, is answered, is pushed away and goes, 120 a second.
#[test]
#[ignore = "pictures to look at"]
fn film_of_the_cards_that_come() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = Screen::new();
    s.asks_first();
    s.window.nova.act(nova_desk::Desk::call_for_all_or_not);
    let two = [rests(&mut s), rests(&mut s)];
    asks(&mut s, "called Refund rules\nchoose No refund, As a voucher");
    goes(&mut s);
    s.until("its card", |s| titles(s).len() == 1);
    s.window.ui.set_viewport(860.0, 560.0, 2.0);
    s.run(700.0);
    let (mut n, mut lines) = (0, String::new());
    let mut films = |s: &mut Screen, what: &str, many: usize| {
        for _ in 0..many {
            s.pictures.invalidate();
            s.frame_at(s.now + 1000.0 / 120.0);
            let at: Vec<_> = s
                .all(".call")
                .into_iter()
                .map(|it| {
                    let r = s.window.ui.rect_now(it).raw();
                    [r.x, r.y, r.w, r.h]
                })
                .collect();
            lines += &format!("{n} {what} {at:?}\n");
            std::fs::write(folder.join("parts.txt"), &lines).unwrap();
            s.picture(&folder.join(format!("{n:04}.png")));
            n += 1;
        }
    };
    asks_unseen(&mut s, two[0], "ask rm -r builds/2026");
    s.until("a second one", |s| s.all(".call:not(.bye)").len() == 2);
    films(&mut s, "comes", 40);
    s.run(500.0);
    s.press(".call-acts [data-does=\"allow\"]");
    films(&mut s, "answered", 60);
    away(&mut s);
    s.run(600.0);
    asks_unseen(&mut s, two[1], "choose By post, By hand");
    s.until("one more", |s| s.all(".call:not(.bye)").len() == 2);
    s.run(700.0);
    let card = s.all(".call:not(.bye)")[0];
    for phase in [ScrollPhase::Began].into_iter().chain([ScrollPhase::Changed; 11]) {
        pushes(&mut s, card, 9.0, phase);
        films(&mut s, "pushed", 1);
    }
    pushes(&mut s, card, 0.0, ScrollPhase::Ended);
    away(&mut s);
    films(&mut s, "goes", 60);
}

/// In a window that is too low for both a card waits until that is closed, and then it has all of its time.
#[test]
fn a_card_waits_while_it_would_lie_over_what_one_opened() {
    let mut s = Screen::new();
    asks(&mut s, "choose A, B");
    goes(&mut s);
    s.until("its card", |s| seen(s).0.len() == 1);
    // So low that it would lie over the foot, where one opens the plans.
    s.window.ui.set_viewport(480.0, 200.0, 1.0);
    s.run(NEEDS * 1_000.0 + 2_000.0);
    assert!(seen(&s).0.is_empty(), "it lies over the foot");
    s.window.ui.set_viewport(480.0, 300.0, 1.0);
    s.press("#find");
    s.run(400.0);
    assert!(seen(&s).0.is_empty() && seen(&s).1.is_empty(), "it lies over what is opened");
    s.run(NEEDS * 1_000.0 + 2_000.0);
    s.key(Key::Escape, Modifiers::default());
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(400.0);
    assert_eq!(seen(&s).0.len(), 1);
}

/// The card was there before, and the note comes meanwhile.
#[test]
fn what_is_in_the_hand_lies_over_a_card_and_a_note() {
    for what in [".call", ".note"] {
        let mut s = Screen::new();
        s.asks_first();
        asks(&mut s, "ask rm -r old");
        s.say("say Here");
        s.until("one is in a talk", |s| s.says(".answer").contains("Here"));
        s.run(100.0);
        if what == ".call" {
            lets(&s);
            s.until("its card", |s| s.all(".call").len() == 1);
            s.run(700.0);
        }
        let from = s.middle(s.one(".tab.on"));
        let mut words_at = |s: &mut Screen, to: (f32, f32)| {
            let (pointer, mods) = (Pointer::default(), Modifiers::default());
            s.does(InputEvent::PointerMove { x: to.0, y: to.1, pointer, mods });
            s.run(100.0);
            let node = s.one(".carried .grows");
            let [x, y, w, h] = s.rect(node);
            let image = s.image();
            let bright = |x: u32, y: u32| image.pixels[(y * image.width + x) as usize].0[0] > 170;
            let (x, y) = (x.round() as u32, y.round() as u32);
            (0..h as u32)
                .flat_map(|b| (0..w as u32).map(move |a| (a, b)))
                .map(|(a, b)| bright(x + a, y + b))
                .collect::<Vec<_>>()
        };
        s.carries(from, (600.0, 500.0));
        let page = words_at(&mut s, (601.0, 500.0));
        if what == ".note" {
            s.window.nova.tell("Something that is good to know while one holds a tab");
            s.run(700.0);
        }
        let [x, y, w, h] = s.rect(s.one(what));
        let card = words_at(&mut s, ((x + w / 2.0).round(), (y + h / 2.0).round()));
        let all = page.iter().filter(|it| **it).count();
        let seen = page.iter().zip(&card).filter(|(page, card)| **page && **card).count();
        assert!(all > 30 && seen * 10 >= all * 9, "{what}: {seen} of {all} points of its words are seen");
    }
}
