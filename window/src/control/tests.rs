use std::path::Path;

use nova_desk::{Need, View};
use nova_mcp::pretend_post::PostOffice;
use nova_model::ThingId;
use serde_json::{Value, json};
use stencil_ui::{Key, Modifiers, NodeId, PointerButton};

use super::cookbook;
use super::orchard::{Orchard, allow, deny};
use crate::tests::Screen;

pub mod library;
pub mod memory;
mod panels;
pub mod zero;

fn letter(s: &mut Screen, letter: char) {
    s.key(Key::Char(letter), Modifiers::default());
}

fn key(s: &mut Screen, key: Key) {
    s.key(key, Modifiers::default());
}

fn ctrl(s: &mut Screen, key: Key) {
    s.key(key, Modifiers { primary: true, ..Modifiers::default() });
}

fn alt(s: &mut Screen, digit: char) {
    s.key(Key::Char(digit), Modifiers { alt: true, ..Modifiers::default() });
}

/// What came under the keys has to be read first, also what came while one read.
pub fn read(s: &mut Screen) {
    loop {
        let was = s.each(".centre");
        std::thread::sleep(std::time::Duration::from_millis(300));
        s.run(32.0);
        if s.each(".centre") == was {
            return;
        }
    }
}

fn thread(s: &mut Screen, words: &str, so: impl Fn(&Screen) -> bool) -> ThingId {
    s.press("#new-tab");
    s.say(words);
    s.until(words, so);
    s.window.nova.here().unwrap()
}

fn asks(s: &mut Screen, words: &str) -> ThingId {
    thread(s, words, |s| !s.all(".question").is_empty())
}

/// The Inbox, with what waits longest read beside the table.
fn inbox(s: &mut Screen) {
    s.press("#control");
    read(s);
    if !s.all(ASKS).is_empty() {
        key(s, Key::Enter);
        read(s);
    }
}

/// The lines of what an agent or a service asks.
const ASKS: &str = "[id^=\"mail-need-\"]";

/// How many this part of the Inbox says that it has.
fn lane(s: &Screen, name: &str) -> String {
    let all = s.each(".rail-one");
    let of = all.iter().find_map(|it| it.strip_prefix(name));
    of.unwrap_or_else(|| panic!("no {name}: {all:?}")).to_owned()
}

/// What stands in the menu of the filters because it no longer waits to be read, with how many they are.
fn apart(s: &mut Screen) -> Vec<String> {
    s.press("#filter-by");
    s.until("the menu", |s| !s.all(".pop:not(.closing) .mi").is_empty());
    s.run(300.0);
    let all = s.each(".pop:not(.closing) .mi");
    key(s, Key::Escape);
    s.run(300.0);
    all.into_iter().filter(|it| ["In progress", "Later", "Done"].iter().any(|name| it.starts_with(name))).collect()
}

#[test]
fn a_long_saved_draft_explains_itself_and_opens_without_sending() {
    let mut s = Screen::new();
    let t =
        thread(&mut s, "say Ready", |s| s.says(".answer").contains("Ready") && s.window.nova.desk.running().is_empty());
    let words = format!("Can we review this?\n\n{}Last line", "First line\nSecond line\n\n".repeat(40));
    // Let the host delete it before the phone's last edit arrives.
    s.window.nova.act(|d| d.delete(t));
    s.until("deleted", |s| s.window.nova.desk.thing(t).is_none());
    s.window.nova.act(|d| d.typed(t, &words));
    s.until("the saved draft", |s| s.window.nova.desk.needs().contains(&Need::Typed(t)));
    inbox(&mut s);
    for width in [900.0, 1440.0] {
        s.window.ui.set_viewport(width, 700.0, 1.0);
        s.run(300.0);
        let shown = s.says(".need-in");
        assert!(shown.contains("Saved draft") && !shown.contains("Not sent"));
        assert_eq!(shown.matches("Can we review this?").count(), 1);
        assert!(shown.contains("Last line"));
        let preview = s.one(".need-draft");
        assert!(s.window.ui.max_scroll(preview).y > 0.0);
        let [_, top, _, high] = s.rect(s.all(".need-large .need-answer")[0]);
        assert!(top > 0.0 && top + high < 700.0);
        s.shot(&format!("saved-draft-{width}"));
    }
    s.press_with(s.all(".need-large .need-answer")[0], PointerButton::Primary);
    s.run(300.0);
    let d = &s.window.nova.desk;
    let View::New(new) = d.front() else { panic!("expected a new draft") };
    assert_eq!(d.paper(new).text, words);
    assert!(d.running().is_empty());
}

fn waits(s: &Screen, id: ThingId) -> bool {
    s.window.nova.desk.needs().contains(&Need::Asks(id))
}

/// Which one is read beside the table.
fn reads(s: &Screen) -> Vec<String> {
    let id = |it| s.window.ui.attr(it, "id").and_then(|it| Some(it.text()?.into_owned()));
    s.all(".need-large").into_iter().filter_map(id).collect()
}

fn list(s: &mut Screen, name: &str) {
    if name == "connected" {
        // They have a page of their own, and the settings lead to it.
        let there = s.one("#to-connections");
        s.window.ui.scroll_into_view(there, stencil_ui::ScrollBlock::Nearest);
        return s.press_with(there, PointerButton::Primary);
    }
    // In a narrow window the row of them goes on sideways.
    let there = s.one(&format!("#list-{name}"));
    s.window.ui.scroll_into_view(there, stencil_ui::ScrollBlock::Nearest);
    s.press_with(there, PointerButton::Primary);
}

/// All that Nova knows, in the Inbox.
fn memory(s: &mut Screen) {
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    super::itself::knows(&mut s.window.nova);
    s.until("what it knows", |s| !s.all("#remember").is_empty());
}

/// To a row of the list, wherever it stands in it.
fn to_row(s: &mut Screen, what: &str) {
    let row = s.one(what);
    s.window.ui.scroll_into_view(row, stencil_ui::ScrollBlock::Center);
    s.run(200.0);
}

fn settings(s: &mut Screen, name: &str) {
    s.general();
    list(s, name);
}

#[test]
fn three_agents_that_ask_are_answered_with_the_keys_alone() {
    let mut s = Screen::new();
    s.asks_first();
    let all = ["choose Red, Green\nsay One", "choose Left, Right\nsay Two", "ask rm -r old\nsay Three"];
    let all = all.map(|words| asks(&mut s, words));
    inbox(&mut s);
    s.until("all three", |s| lane(s, "Needs you") == "3");
    assert_eq!(s.each(".need-large .need-answer-words > span:first-child"), ["Red", "Green"]);
    // As at the box: the likely one is no white slab, and only its number is white.
    let looks = |s: &Screen, it| {
        let style = &s.window.ui.node(it).style().computed;
        [stencil_ui::css::Property::BackgroundColor, stencil_ui::css::Property::Color]
            .map(|it| style.color(it))
            .map(|it| [it.r(), it.g(), it.b(), it.a()])
    };
    let seen = |s: &Screen, what: &str| s.all(what).into_iter().map(|it| looks(s, it)).collect::<Vec<_>>();
    let [answers, keys] = [".need-large .need-answer", ".need-large .need-answer kbd"].map(|it| seen(&s, it));
    assert!(answers[0][0][3] < 0.4 && answers[0][1][0] > 0.8, "see-through, with bright words: {answers:?}");
    assert!(keys[0][0][0] > 0.9 && keys[0][0][3] > 0.9 && keys[0][1][0] < 0.2, "a white key: {keys:?}");
    assert_ne!(keys[0][0], keys[1][0], "and only one");
    assert_eq!(reads(&s), [format!("need-{}", all[0])], "who waits longest is read");
    let lines: Vec<_> = s.all(ASKS).into_iter().map(|it| s.rect(it)[3]).collect();
    assert_eq!(lines, [48.0; 3], "and each of them is a line of the table");
    for (id, n, came) in [(all[0], '2', "Picked([1])"), (all[1], '1', "Picked([0])")] {
        read(&mut s);
        letter(&mut s, n);
        s.until(came, |s| s.log().contains(came) && !waits(s, id));
    }
    // Until 29 December a digit answered this one too. A digit is typed by habit, and a 1 ran the command.
    read(&mut s);
    let no = s.all(".need-large .need-answer")[1];
    s.window.ui.focus(no);
    key(&mut s, Key::Enter);
    s.until("it hears the no", |s| s.log().contains("Deny") && !waits(s, all[2]));
    s.until("nothing is left", |s| s.all(ASKS).is_empty() && reads(s).is_empty());
    alt(&mut s, '1');
    s.until("and it says so", |s| s.says(".centre").contains("Nothing needs you."));
}

/// A number that rolls kept room for longer ones before it, which stood as a hole between it and its word.
#[test]
fn a_number_of_the_inbox_stands_at_its_word_and_its_lines_begin_at_one_edge() {
    let mut s = four_pulls();
    let of = |s: &mut Screen, what: &str| {
        let it = s.all(what).first().copied().unwrap_or_else(|| panic!("no {what}: {}", s.says(".centre")));
        s.rect(it)
    };
    // What has nothing behind it is not there, but for what is done: there one looks for it.
    assert_eq!((lane(&s, "Needs you"), apart(&mut s)), ("4".into(), vec!["Done".to_owned()]));
    // One of which GitHub told no more than this, with why and how much it changes.
    let ready = line(&s, "Search fix");
    s.press_with(s.part(ready, ".mail-words"), PointerButton::Primary);
    read(&mut s);
    let (why, lines) = (of(&mut s, ".need-more > .need-why"), of(&mut s, ".need-lines .rolling"));
    let sign = of(&mut s, ".need-lines .rolling-value");
    assert_eq!(why[0], lines[0]);
    assert!(
        s.says(".need-removed").starts_with('\u{2212}'),
        "the minus of Changes and of the talk: {}",
        s.says(".need-removed")
    );
    assert!(sign[0] - why[0] < 12.0, "only its sign stands before it: {why:?} {sign:?}");
    // What one could connect is a line like the others, where nothing is read in place of them.
    key(&mut s, Key::Escape);
    s.until("the whole table", |s| s.all(".mail-open").is_empty() && !s.all("#connect-mail").is_empty());
    assert_eq!(of(&mut s, "#connect-mail .mail-who")[0], of(&mut s, ".mail-one .mail-who")[0], "one edge");
    // What one sees of it says its name also to who only points at it.
    let all = s.all(".rail-part:first-child .rail-one, [id^=\"from-\"]").len();
    assert!(all >= 4 && s.all(".rail-one[title]").len() == all, "{all}");
}

/// It stands there whole in the picture of the press, as every other place does.
#[test]
fn the_inbox_is_whole_in_its_first_picture() {
    let mut s = Screen::new();
    asks(&mut s, "choose Red, Green\nwait");
    s.run(400.0);
    let badge = s.one(".many");
    assert!(s.rect(badge)[2] < 18.0, "one digit has a round place");
    s.tap("#control");
    s.frame();
    let seen = s.window.ui.node(s.one(ASKS)).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0);
    assert_eq!(seen, 1.0);
}

/// "100" lay over the whole envelope. A reader hears how many they are.
#[test]
fn the_number_at_the_inbox_never_covers_its_sign() {
    use nova_model::{Down, Kind, Mark, Row, Thing, Workspace, WorkspaceId};
    let mut s = Screen::new();
    let now = s.window.nova.desk.now();
    let space = Workspace::new(WorkspaceId::new(), "Shop".into(), None, now);
    let mut wide = vec![];
    for (rev, all, says) in [(1, 9, "9"), (2, 12, "9+"), (3, 100, "9+")] {
        let one = |n: usize| {
            let mut it = Thing::new(ThingId::new(), space.id, Kind::Thread { pick: None }, format!("Part {n}"), now);
            (it.rev, it.mark) = (rev, Mark::Asks);
            Row::Thing(it)
        };
        let mut rows = vec![Row::Workspace(Workspace { rev, ..space.clone() })];
        rows.extend((s.window.nova.desk.needs_me()..all).map(one));
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev, rows, anew: false }));
        s.run(300.0);
        assert_eq!((s.window.nova.desk.needs_me(), s.says("#control .many")), (all, says.into()));
        let heard = s.window.ui.attr(s.one("#control"), "aria-label").and_then(|it| it.text()).unwrap_or_default();
        assert!(heard.contains(&all.to_string()), "{heard}");
        wide.push(s.rect(s.one("#control .many"))[2]);
    }
    assert!(wide.iter().all(|it| *it <= 24.0), "{wide:?}");
}

/// In a small window "9+" ran out of its place, and the one beside it cut it off.
#[test]
fn the_number_at_the_inbox_is_whole_and_leaves_its_sign_in_sight_in_every_window() {
    use nova_model::{Down, Kind, Mark, Row, Thing, Workspace, WorkspaceId};
    let mut s = Screen::new();
    let now = s.window.nova.desk.now();
    let space = Workspace::new(WorkspaceId::new(), "Shop".into(), None, now);
    for (rev, all) in [(1, 9), (2, 12)] {
        let one = |n: usize| {
            let mut it = Thing::new(ThingId::new(), space.id, Kind::Thread { pick: None }, format!("Part {n}"), now);
            (it.rev, it.mark) = (rev, Mark::Asks);
            Row::Thing(it)
        };
        let mut rows = vec![Row::Workspace(Workspace { rev, ..space.clone() })];
        rows.extend((s.window.nova.desk.needs_me()..all).map(one));
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev, rows, anew: false }));
        for wide in [480.0, 860.0, 1440.0] {
            s.window.ui.set_viewport(wide, 800.0, 2.0);
            s.run(400.0);
            s.still(&format!("inbox-{all}-{wide}"));
            let [place, sign, number] = ["#control", "#control .ico", "#control .many"].map(|it| s.rect(s.one(it)));
            let next = s.all(".places > .place").into_iter().map(|it| s.rect(it));
            let next = next.filter(|it| it[1] == place[1] && it[0] > place[0]).map(|it| it[0]).fold(wide, f32::min);
            assert!(number[0] + number[2] <= next - 2.0, "{all} at {wide}: {number:?} runs into what begins at {next}");
            assert!(sign[0] + sign[2] - number[0] <= 6.5, "{all} at {wide}: {number:?} covers {sign:?}");
        }
    }
}

#[test]
fn a_press_on_a_line_reads_it_beside_the_table_and_its_button_answers_it() {
    let mut s = Screen::new();
    s.asks_first();
    let one = asks(&mut s, "choose Red, Green\nwait");
    let two = asks(&mut s, "ask rm -r old\nwait");
    inbox(&mut s);
    assert_eq!(reads(&s), [format!("need-{one}")]);
    s.press(&format!("#mail-need-{two}"));
    assert_eq!(reads(&s), [format!("need-{two}")]);
    assert!(s.says(&format!("#need-{two} .need-command")).contains("rm -r old"), "all of it can be read");
    s.press(&format!("#need-{two} [data-does=\"deny\"]"));
    assert!(s.says(".need-just").contains("Not allowed"), "{}", s.says(".centre"));
    s.until("the agent heard it", |s| s.log().contains("Deny"));
    assert_eq!(s.window.nova.desk.front(), View::Control, "one stays here");
}

#[test]
fn what_was_chosen_says_so_is_taken_back_where_it_stood_and_else_goes_by_itself() {
    let mut s = Screen::new();
    let one = asks(&mut s, "choose Red, Green\nsay After it");
    inbox(&mut s);
    letter(&mut s, '2');
    s.until("it is answered", |s| s.log().contains("Picked([1])"));
    assert!(s.says(".need-just").contains("Green"));
    s.press(".need-undo");
    // Large with its answers: so it says that the keys are for it.
    s.until("it stands again", |s| waits(s, one) && s.all(&format!("#need-{one}.need-large .need-answer")).len() == 2);
    s.run(400.0);
    assert!(s.all(".need-just").is_empty());
    read(&mut s);
    letter(&mut s, '1');
    s.until("it was answered", |s| !waits(s, one));
    assert!(s.says(".need-just").contains("Red"));
    s.until("nothing is left of it", |s| s.all(".need-just").is_empty());
}

/// It is typed by habit. In the line, in the open card and after three presses of it the command still waits.
#[test]
fn no_digit_allows_a_command_in_the_table_or_in_its_open_card() {
    let mut s = Screen::new();
    s.asks_first();
    let one = asks(&mut s, "ask rm -r old\nwait");
    s.press("#control");
    read(&mut s);
    letter(&mut s, '1');
    s.run(300.0);
    assert!(waits(&s, one), "{}", s.log());
    key(&mut s, Key::Enter);
    read(&mut s);
    assert_eq!((s.all(".need-large .need-answer").len(), s.all(".need-large .need-answer kbd").len()), (2, 0));
    for digit in ['1', '2', '3'] {
        letter(&mut s, digit);
        s.run(300.0);
        assert!(waits(&s, one), "{digit}: {}", s.log());
    }
    let allow = s.all(".need-large .need-answer")[0];
    s.press_with(allow, PointerButton::Primary);
    s.until("a press allows it", |s| s.log().contains("Allow") && !waits(s, one));
}

#[test]
fn a_key_is_for_one_question_also_when_it_comes_twice_or_is_held() {
    let mut s = Screen::new();
    let all = ["choose Red, Green\nwait", "choose Left, Right\nwait", "choose Up, Down\nwait"]
        .map(|words| asks(&mut s, words));
    inbox(&mut s);
    letter(&mut s, '1');
    letter(&mut s, '1');
    s.until("the first is answered", |s| !waits(s, all[0]));
    read(&mut s);
    assert!(waits(&s, all[1]), "{}", s.log());
    let (digit, none) = (Key::Char('1'), Modifiers::default());
    s.holds(digit, none, false);
    s.until("the second is answered", |s| !waits(s, all[1]));
    for _ in 0..3 {
        read(&mut s);
        s.holds(digit, none, true);
    }
    s.run(300.0);
    assert!(waits(&s, all[2]), "{}", s.log());
    // Let go and pressed once more it is for this one.
    s.lets_go(digit, none);
    letter(&mut s, '1');
    s.until("the third is answered", |s| !waits(s, all[2]));
}

#[test]
fn own_words_are_an_answer_and_escape_leaves_the_question() {
    let mut s = Screen::new();
    let one = asks(&mut s, "free Red, Green\nwait");
    inbox(&mut s);
    let own = format!("#need-{one} #own-words");
    s.press(&own);
    s.types("2");
    key(&mut s, Key::Escape);
    let keys = s.window.ui.focused();
    assert!(keys == Some(s.one(".centre.inbox")) && waits(&s, one), "a number in the field is no answer");
    s.press(&own);
    s.types(" Blue, please");
    key(&mut s, Key::Enter);
    s.until("it heard them", |s| s.log().contains("Blue, please"));
}

/// Of eleven the first nine have a number. From one of them the arrows go on to the others, and so do their first letters.
#[test]
fn of_more_than_nine_answers_the_others_are_reached_by_arrow_and_letter() {
    let mut s = Screen::new();
    let one = asks(
        &mut s,
        "free Aachen, Berlin, Bremen, Cologne, Dresden, Essen, Freiburg, Goslar, Hamburg, Jena, Kassel\nwait",
    );
    inbox(&mut s);
    assert_eq!(s.each(".need-large .need-answer kbd"), ["1", "2", "3", "4", "5", "6", "7", "8", "9"]);
    s.window.ui.focus(s.one(&format!("#need-{one} [data-does=\"choice-8\"]")));
    key(&mut s, Key::Down);
    assert_eq!(s.window.ui.focused(), Some(s.one(&format!("#need-{one} [data-does=\"choice-9\"]"))));
    key(&mut s, Key::Char('k'));
    assert_eq!(s.window.ui.focused(), Some(s.one(&format!("#need-{one} [data-does=\"choice-10\"]"))));
    key(&mut s, Key::Enter);
    s.until("the eleventh", |s| s.log().contains("Picked([10])"));
}

#[test]
fn enter_is_for_the_button_that_has_the_ring_and_else_for_what_is_large() {
    let mut s = Screen::new();
    s.asks_first();
    let one = asks(&mut s, "choose Red, Green\nwait");
    inbox(&mut s);
    s.window.ui.focus(s.one(&format!("#need-{one} [data-does=\"choice-1\"]")));
    key(&mut s, Key::Enter);
    s.until("the button", |s| s.log().contains("Picked([1])"));
    let two = asks(&mut s, "ask rm -r old\nwait");
    inbox(&mut s);
    key(&mut s, Key::Enter);
    assert_eq!(s.window.nova.here(), Some(two), "it is large already, so one comes to its talk");
    s.types("on");
    assert_eq!(s.window.nova.desk.paper(two).text, "on");
}

/// Three letters: two with an answer that Nova wrote, one that wants nothing.
fn mailbox() -> (tempfile::TempDir, Screen) {
    let mail = tempfile::tempdir().unwrap();
    let all = serde_json::json!([
        {"id": "3", "from": "The hosting <a@example.com>", "subject": "Your invoice for December", "text": "12 euros."},
        {"id": "1", "from": "The printer <p@example.com>", "subject": "Is the paper 300 g or 350?", "text": "We print at noon."},
        {"id": "2", "from": "A customer <c@example.com>", "subject": "I was charged twice", "text": "Please look."},
    ]);
    std::fs::write(mail.path().join("mail.json"), all.to_string()).unwrap();
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    let server = crate::tests::server("post", mail.path(), true);
    s.window.nova.act(|d| d.add_server(&server, true));
    s.until("it is there", |s| !s.window.nova.desk.servers().is_empty());
    let id = s.window.nova.desk.servers()[0].id;
    s.window.nova.act(|d| d.do_server(nova_model::servers::DoServer::Thinks { id, on: true }));
    s.until("all of them, read", |s| {
        let mail = s.window.nova.desk.came_in();
        mail.len() == 3 && mail.iter().all(|it| it.quiet || !it.draft.is_empty())
    });
    s.press("#control");
    // Those that ask stand there at once. A moment later its computer has told all of them, and by when they came they change
    // their places, also under a pointer that rests on one.
    s.until("the list of what came in", |s| {
        let told = s.window.nova.desk.came().talks().filter(|it| it.card.is_some()).count();
        (told, s.all(".mail-one").len()) == (3, 3)
    });
    s.frame();
    (mail, s)
}

/// After two seconds without a movement the pointer meant nothing any more, and with that its line was forgotten. So when an answer
/// got ready then, the first press was for a question that nobody had read.
#[test]
fn a_letter_that_becomes_a_question_under_a_pointer_that_rests_takes_no_press_at_once() {
    use nova_model::{Down, Row};
    for rests in [400.0, 2_600.0] {
        let (_mail, mut s) = mailbox();
        let it = s.window.nova.desk.came_in().iter().find(|it| it.quiet).map(|it| (*it).clone()).unwrap();
        let row = line(&s, "Your invoice");
        let (x, y) = s.middle(row);
        s.over(row);
        s.run(rests);
        assert!(s.all(".mail-open").is_empty());
        let ready = nova_model::Decision { draft: "Paid, thank you.".into(), quiet: false, rev: it.rev + 1, ..it };
        let rows = vec![Row::Decision(ready)];
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 0, rows, anew: false }));
        // As long as the pointer moves now and then it is still a letter there.
        if rests < 2_000.0 {
            s.run(300.0);
            s.window.nova.act(|d| d.hold_needs(false));
        }
        s.until("a question", |s| {
            s.all(".mail-row").iter().any(|it| s.window.ui.text_content(*it).contains("Paid, thank you."))
        });
        s.run(50.0);
        s.press_at(x, y, PointerButton::Primary);
        s.run(100.0);
        assert!(s.all(".mail-open").is_empty(), "after {rests}: that press was for the letter: {}", s.says(".centre"));
        s.run(400.0);
        s.press_at(x, y, PointerButton::Primary);
        s.until("now it is meant", |s| !s.all(".mail-open").is_empty());
    }
}

/// "Should be able to just clear all."
#[test]
fn clear_all_takes_what_needs_no_answer_and_undo_brings_it_back() {
    let (_mail, mut s) = mailbox();
    s.run(300.0);
    let left = |s: &Screen| s.window.nova.desk.came_in().len();
    let more = s.window.nova.desk.came_in().iter().filter(|it| it.quiet).count();
    assert!(more > 0 && more < 3, "one of each kind: {more}");
    s.press("#clear-all");
    // What waits for an answer stays.
    s.until("the rest is cleared", |s| (left(s), s.all("#clear-all").len()) == (3 - more, 0));
    // The lines go at once. The way back comes when the computer that keeps them has said yes.
    s.until("what was done, and the way back", |s| s.text().contains("that needed no reply"));
    letter(&mut s, 'z');
    s.until("all of it is back", |s| (left(s), s.all("#clear-all").len()) == (3, 1));
}

fn to_letter(s: &mut Screen, about: &str) {
    let id = s.window.nova.desk.came_in().iter().find(|it| it.title.contains(about)).map(|it| it.id).unwrap();
    let line = format!("#mail-need-{id}");
    if s.all(&line).len() == 1 {
        s.press(&line);
    }
    read(s);
}

#[test]
fn an_answer_to_a_letter_is_changed_over_several_lines_and_goes_once() {
    let (mail, mut s) = mailbox();
    let sent = || std::fs::read_to_string(mail.path().join("sent")).unwrap_or_default();
    to_letter(&mut s, "300 g");
    assert_eq!(s.each(".need-large .need-answer-words > span:first-child"), ["Send", "Edit"]);
    assert!(s.says(".need-answer-says").contains("350 g, as last time."), "{}", s.says(".centre"));
    // Until 29 December a 2 did it. Beside an answer that nobody takes back no digit does anything.
    let changes = |s: &mut Screen| s.press_with(s.all(".need-large .need-answer")[1], PointerButton::Primary);
    changes(&mut s);
    s.instead("Good morning,");
    key(&mut s, Key::Enter);
    s.types("it is 350.");
    assert_eq!(sent(), "", "Enter is a new line in a letter");
    // Going away and coming back loses nothing.
    key(&mut s, Key::Escape);
    s.press("#new-tab");
    s.press("#control");
    to_letter(&mut s, "300 g");
    assert!(s.says(".need-answer-says").contains("Good morning,\nit is 350."), "{}", s.says(".centre"));
    changes(&mut s);
    ctrl(&mut s, Key::Enter);
    s.until("it is sent", |_| sent().contains("it is 350."));
    s.run(300.0);
    assert_eq!(sent().trim(), "1 Good morning,\nit is 350.", "once, and only what was written last");
}

/// The answer in a line of a letter goes into its field, and never out by that press. Enter sends it as it is, and once
/// anything in it is changed Enter is a new line again.
#[test]
fn the_likely_answer_of_a_letter_is_read_in_its_field_before_enter_sends_it() {
    let (mail, mut s) = mailbox();
    let sent = || std::fs::read_to_string(mail.path().join("sent")).unwrap_or_default();
    let whole = "Good morning,\n350 g, as last time.";
    let takes = |s: &mut Screen| {
        // A letter that comes late moves the lines. What has only just come under the pointer opens, and is not answered.
        let row = loop {
            let (row, was) = (line(s, "300 g"), s.rect(line(s, "300 g")));
            s.over(row);
            s.run(400.0);
            if s.rect(line(s, "300 g")) == was {
                break line(s, "300 g");
            }
        };
        let answer = s.part(row, ".mail-acts > .act");
        assert_eq!(s.window.ui.text_content(answer), "350 g, as last time.");
        for wide in [860.0, 1440.0] {
            s.still_at(&format!("likely-{wide}"), wide, 800.0);
        }
        let answer = s.part(line(s, "300 g"), ".mail-acts > .act");
        s.press_with(answer, PointerButton::Primary);
        s.run(500.0);
        let field = s.window.ui.focused().unwrap();
        assert_eq!(s.window.ui.input_value(field), whole);
        assert_eq!(s.says("[data-does=\"send\"] kbd"), "Enter");
        field
    };
    let field = takes(&mut s);
    assert_eq!(sent(), "", "a press alone sends nothing");
    s.types("!");
    key(&mut s, Key::Enter);
    s.run(300.0);
    assert!(s.window.ui.input_value(field).ends_with('\n') && sent().is_empty(), "a new line");
    assert_ne!(s.says("[data-does=\"send\"] kbd"), "Enter");
    s.instead(whole);
    key(&mut s, Key::Escape);
    key(&mut s, Key::Escape);
    s.until("the lines", |s| s.all(".mail-open").is_empty());
    takes(&mut s);
    key(&mut s, Key::Enter);
    s.until("it is sent", |_| !sent().is_empty());
    s.run(300.0);
    assert_eq!(sent().trim(), format!("1 {whole}"), "once");
}

#[test]
fn an_agent_is_told_something_and_stopped_from_the_list_and_what_was_half_written_stays() {
    let mut s = Screen::new();
    let id = thread(&mut s, "say Counting\nwait", |s| s.says(".pane.on .answer").contains("Counting"));
    s.types("half a thought");
    s.press("#control");
    alt(&mut s, '2');
    let row = format!("#agent-{id}");
    s.press(&format!("{row} [data-does=\"say\"]"));
    s.types("say Once more");
    key(&mut s, Key::Enter);
    assert!(
        s.all(&format!("{row} input")).is_empty() && s.all(&format!("{row}.open")).is_empty(),
        "it is a line again"
    );
    s.until("it heard it", |s| s.log().contains("say Once more"));
    s.press(&format!("{row} [data-does=\"stop\"]"));
    assert_eq!(s.window.nova.desk.front(), View::Control);
    s.until("nobody works", |s| s.all(&row).is_empty());
    s.window.nova.act(|d| d.go(View::Thing(id)));
    s.run(32.0);
    assert_eq!(s.window.nova.desk.paper(id).text, "half a thought");
}

#[test]
fn all_that_is_done_is_settled_at_once_and_z_takes_it_back() {
    let mut s = Screen::new();
    for words in ["One", "Two", "Three"] {
        thread(&mut s, &format!("say {words} is done"), |s| s.says(".pane.on .answer").contains("is done"));
    }
    let live = thread(&mut s, "say Counting\nwait", |s| s.says(".pane.on .answer").contains("Counting"));
    s.press("#control");
    alt(&mut s, '5');
    s.until("they are done", |s| s.says(".centre").contains("Settle all 3 finished"));
    s.press("#settle-all");
    s.until("they are gone", |s| s.window.nova.desk.all_agents() == [live]);
    assert!(s.says(".need-just").contains("3 that were done"), "{}", s.says(".centre"));
    letter(&mut s, 'z');
    s.until("all of them again", |s| s.window.nova.desk.all_agents().len() == 4);
}

/// One after the other they were ten lines, each with an Undo at another place.
#[test]
fn those_that_are_settled_one_after_the_other_are_one_line_with_one_undo() {
    let mut s = Screen::new();
    for words in ["One", "Two", "Three"] {
        thread(&mut s, &format!("say {words} is done"), |s| s.says(".pane.on .answer").contains("is done"));
    }
    s.press("#control");
    alt(&mut s, '5');
    s.until("they are done", |s| s.says(".centre").contains("Settle all 3 finished"));
    for left in [2, 1, 0] {
        let first = s.all(".right-now .row-of [data-does=\"settle\"]")[0];
        let row = s.window.ui.closest(first, ".row-of").unwrap();
        s.over(row);
        s.press_with(first, PointerButton::Primary);
        s.until("it is settled", |s| s.window.nova.desk.all_agents().len() == left);
        assert_eq!(s.all(".need-just").len(), 1, "{}", s.says(".centre"));
    }
    assert!(s.says(".need-just").contains("3 that were done"), "{}", s.says(".centre"));
    let (undo, line) = (s.rect(s.one(".need-undo")), s.rect(s.one(".need-just")));
    assert!((undo[0] + undo[2] - line[0] - line[2]).abs() < 16.0, "Undo stands at the end: {undo:?} in {line:?}");
    s.press(".need-undo");
    s.until("all of them again", |s| s.window.nova.desk.all_agents().len() == 3);
}

/// What failed is red and what is at its limit rests, here as in the list, at the foot of the icon of whoever asks (#755). Blue is a
/// question and nothing else.
#[test]
fn what_failed_has_the_sign_of_the_list_and_not_that_of_a_question() {
    let mut s = Screen::new();
    let asked = asks(&mut s, "choose Red, Green\nsay One");
    let failed = thread(&mut s, "fail The till did not answer", |s| s.window.nova.desk.needs().len() == 2);
    let limit = thread(&mut s, "say I begin.\nlimit 95", |s| !s.all("#goes-not").is_empty());
    // By itself it would go on then, and ask nobody.
    s.press("#goes-not");
    s.until("it asks", |s| s.window.nova.desk.needs().len() == 3);
    inbox(&mut s);
    let mut signs = vec![];
    for need in s.window.nova.desk.needs().to_vec() {
        let about = if let Need::Decision(id) = need {
            s.window.nova.desk.decision(id).unwrap().about.unwrap().0
        } else {
            asked
        };
        // On its line, and beside the table when it is read.
        let line = format!("#mail-{}", super::inbox::id_of(nova_desk::through::At::Need(need)));
        let has = |s: &Screen, at| {
            [".needs", ".sign-wrong", ".held"].map(|it| !s.window.ui.query_all_in(at, it).unwrap().is_empty())
        };
        let on_line = has(&s, s.one(&format!("{line} .mail-sign")));
        s.press(&line);
        read(&mut s);
        let large = has(&s, s.one(".need-large .need-mark"));
        assert_eq!(on_line, [false, large[1], large[2]], "that it asks says the head over all of them");
        signs.push((about, large));
    }
    for (thing, want) in [(asked, [true, false, false]), (failed, [false, true, false]), (limit, [false, false, true])]
    {
        assert_eq!(signs.iter().find(|it| it.0 == thing).map(|it| it.1), Some(want), "{signs:?}");
    }
}

#[test]
fn several_that_i_choose_are_told_something_and_stopped_together() {
    let mut s = Screen::new();
    for it in ["One", "Two", "Three"] {
        thread(&mut s, &format!("say {it}\nwait"), |s| s.says(".pane.on .answer").contains(it));
    }
    s.press("#control");
    alt(&mut s, '2');
    for _ in 0..2 {
        key(&mut s, Key::Down);
        letter(&mut s, 'x');
    }
    assert!(s.says(".centre-picked").contains("2 selected"), "{}", s.says(".centre"));
    s.press("#say-picked");
    s.types("say Heard");
    key(&mut s, Key::Enter);
    s.until("both hear it", |s| s.log().matches("say Heard").count() >= 2);
    assert!(s.all(".centre-picked").is_empty());
    letter(&mut s, 'x');
    key(&mut s, Key::Escape);
    assert!(s.all(".centre-picked").is_empty(), "Escape only lets go");
    assert_eq!(s.window.nova.desk.front(), View::Control);
    assert_eq!(s.window.nova.desk.running().len(), 3);
    letter(&mut s, 'x');
    s.press("#stop-picked");
    s.until("one is stopped", |s| s.window.nova.desk.running().len() == 2);
}

#[test]
fn settings_have_room_and_quiet_glass_on_every_list() {
    use stencil_ui::css::Property;
    let mut s = Screen::new();
    s.types("A draft under the settings");
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(350.0);
    let before = s.image();
    s.general();
    for (width, height, wanted) in
        [(1440., 900., [976., 728.]), (1280., 720., [976., 640.]), (480., 640., [440., 560.])]
    {
        s.window.ui.set_viewport(width, height, 1.0);
        for &(_, name, _) in super::SETTINGS {
            list(&mut s, name);
            s.run(350.0);
            let [x, y, w, h] = s.rect(s.one(".set"));
            s.shot(&format!("settings-{name}-{width}"));
            assert_eq!([w, h], wanted);
            assert_eq!([2.0 * x + w, 2.0 * y + h], [width, height]);
            let style = &s.window.ui.node(s.one(".from-foot-ways")).style().computed;
            let glass = style.color(Property::BackgroundColor);
            // The owner of 0.0.10: "Mac shows glass but too much now". One reads here for minutes: nearly solid on both systems.
            let (fill, tint) = (0.88, 38.0 / 255.0);
            assert!((glass.a() - fill).abs() < 0.005 && (glass.r() - tint).abs() < 0.005, "{glass:?}");
            if width == 1440.0 {
                // Compare the same point on the talk before and after opening the sheet.
                let shot = s.image();
                let middle = (shot.height / 2 * shot.width) as usize;
                let grey = |at: f32| shot.pixels[middle + at as usize].0[1];
                let panel = grey(x + w / 10.0);
                let behind = if cfg!(target_os = "macos") {
                    before.pixels[middle + (x + w / 10.0) as usize].0[1]
                } else {
                    grey(x / 2.0).max(grey(x + w + x / 2.0))
                };
                assert!(panel >= behind + 8, "{name} blends in at {panel} against {behind}");
            }
        }
    }
}

#[test]
fn settings_over_a_full_answer_keep_the_glass() {
    let mut s = Screen::new();
    s.say(concat!(
        "say ## May report\\n\\nThe totals include every order through Friday. The workbook has a separate sheet for each shop.",
        "\\n\\n| Shop | Orders | Returns |\\n| --- | ---: | ---: |\\n| West | 438 | 8 |\\n| North | 380 | 12 |\\n| South | 254 | 7 |",
        "\\n\\n## Next steps\\n\\nCheck the returns from the last week before closing the books."
    ));
    s.until("the report", |s| {
        s.says(".answer").contains("closing the books") && s.window.nova.desk.running().is_empty()
    });
    s.types("Can you compare this with April?");
    s.general();
    s.run(350.0);
    // From here on the rows have a name at the left and what sets it at the right, and nothing between.
    let row = s.one("#size-100");
    s.window.ui.scroll_into_view(row, stencil_ui::ScrollBlock::Start);
    s.run(350.0);
    s.shot("settings-talk");
    // "Save some of the glass", and here it is deep: the talk behind is a tone, and no line of it is a shape.
    for amount in crate::glass_tests::AMOUNTS {
        crate::glass_tests::lets_through(&mut s, amount);
        s.run(100.0);
        let shot = s.image();
        let [_, top, _, h] = s.rect(s.one(".set"));
        // The head has its ribbon, and nothing shines through that.
        let [_, head, _, tall] = s.rect(s.one(".set-head"));
        let rows = (head + tall) as usize + 8..(top + h) as usize - 24;
        // Right of the longest name and left of the widest choice.
        let range = rows.map(|y| shot.pixels[y * shot.width as usize + shot.width as usize / 2 + 72].0[1]);
        let (low, high) = (range.clone().min().unwrap(), range.clone().max().unwrap());
        let all: Vec<_> = range.collect();
        let step = all.windows(2).map(|it| it[0].abs_diff(it[1])).max().unwrap();
        assert!(step <= 1 && high - low <= 6 && high < 60, "{amount:?}: from {low} to {high}, {step} in one pixel");
    }
    let (fill, blur) = crate::glass_tests::glass(&s, s.one(".from-foot-ways"));
    assert!(fill < 1.0 && blur, "it is still glass: {fill}, {blur}");
}

#[test]
fn the_settings_float_over_what_is_open_with_the_keys_and_leave_nothing_behind() {
    let mut s = Screen::new();
    s.types("half a thought");
    ctrl(&mut s, Key::Char(','));
    s.run(300.0);
    let place = |s: &mut Screen| s.rect(s.one(".set"));
    let [x, y, w, h] = place(&mut s);
    assert_eq!([x + w / 2.0, y + h / 2.0], [720.0, 450.0], "in the middle");
    // Left and right go from list to list, and none is larger than another.
    for (goes, name) in [
        (Key::Right, "Appearance"),
        (Key::Right, "Sessions"),
        (Key::Right, "Browser"),
        (Key::Left, "Sessions"),
        (Key::Left, "Appearance"),
    ] {
        key(&mut s, goes);
        s.run(100.0);
        assert_eq!((s.says(".set-list.on"), s.says(".set-head h2")), (name.into(), name.into()));
        assert_eq!(place(&mut s), [x, y, w, h]);
    }
    // A letter is not for the box behind them.
    letter(&mut s, 'q');
    key(&mut s, Key::Escape);
    s.run(300.0);
    assert!(s.all(".set").is_empty() && s.window.nova.desk.over() == nova_desk::Over::Nothing);
    s.types(", whole");
    let id = s.window.nova.here().unwrap();
    assert_eq!(s.window.nova.desk.paper(id).text, "half a thought, whole", "one goes on where one was");
    // The page they lead to has a tab of its own, and the settings are gone.
    s.press("#settings");
    s.press("#to-connections");
    s.every();
    s.press("#connect");
    s.types("tax");
    s.run(300.0);
    assert!(s.all(".set").is_empty() && s.window.nova.desk.front() == nova_desk::View::Connections);
    s.leaves();
    // The next time nothing of the last one is there. A press beside them closes them, and one on the cross.
    s.press("#settings");
    assert_eq!(s.says(".set-list.on .set-list-name"), "Set up");
    s.press("#to-connections");
    s.every();
    assert_eq!(s.typed("#connect"), "");
    s.press("#settings");
    s.press("#settings-close");
    s.run(300.0);
    s.press("#settings");
    s.press_at(300.0, 60.0, PointerButton::Primary);
    s.run(300.0);
    assert!(s.all(".set").is_empty());
}

#[test]
fn the_way_to_search_is_chosen_in_the_settings_or_is_an_address_of_ones_own() {
    let mut s = Screen::new();
    let with = |s: &Screen| s.window.nova.desk.searches().1.to_owned();
    s.sheet("browser");
    assert_eq!(s.says("#search-with"), "Google");
    to_row(&mut s, "#search-with");
    s.press("#search-with");
    s.run(300.0);
    assert!(
        s.says(".pop:not(.closing)").starts_with("GoogleDuckDuckGoBingBraveKagiEcosiaStartpage"),
        "{}",
        s.says(".pop")
    );
    s.choose("DuckDuckGo");
    s.run(300.0);
    assert_eq!((s.says("#search-with"), with(&s)), ("DuckDuckGo".into(), "https://duckduckgo.com/?q=%s".into()));
    let own = |s: &mut Screen, words: &str| {
        to_row(s, "#search-with");
        s.press("#search-with");
        s.run(300.0);
        s.choose("Custom address");
        s.run(300.0);
        s.types(words);
    };
    // Escape leaves it as it was, and only the line.
    own(&mut s, "find.example/%s");
    key(&mut s, Key::Escape);
    s.run(300.0);
    assert_eq!((s.says("#search-with"), s.all(".set").len()), ("DuckDuckGo".into(), 1));
    own(&mut s, "find.example/in");
    key(&mut s, Key::Enter);
    s.run(300.0);
    assert!(
        s.says(".note").contains("Use %s where the search words go, like example.org/find?q=%s."),
        "{}",
        s.says(".note")
    );
    assert_eq!((s.typed("#centre-words"), &*with(&s)), ("find.example/in", "https://duckduckgo.com/?q=%s"));
    s.types("?q=%s");
    key(&mut s, Key::Enter);
    s.run(300.0);
    assert_eq!((s.says("#search-with"), with(&s)), ("find.example".into(), "https://find.example/in?q=%s".into()));
    // It stands there to be changed.
    own(&mut s, "");
    assert_eq!(s.typed("#centre-words"), "https://find.example/in?q=%s");
}

/// What is said while they are open is said over them.
/// Where the settings go on, the row there fades and is not cut off. At either end all of it can be read.
#[test]
fn the_settings_fade_where_they_go_on() {
    use stencil_ui::css::{self, Image, Property};
    let mut s = Screen::new();
    s.window.ui.set_viewport(1000.0, 420.0, 1.0);
    settings(&mut s, "connected");
    s.run(300.0);
    let style = &s.window.ui.node(s.one(".shop-side")).style().computed;
    assert!(matches!(style.get(Property::MaskImage), css::Value::Images(_)), "the list is cut off");
    for name in ["appearance", "browser", "keys", "computers"] {
        settings(&mut s, name);
        s.run(300.0);
        let page = s.one(".set .centre-scroll");
        let [x, top, wide, high] = s.rect(page);
        let style = &s.window.ui.node(page).style().computed;
        let css::Value::Images(all) = style.get(Property::MaskImage) else { panic!("{name} is cut off") };
        let Some(Image::Linear(fades)) = all.first() else { panic!("{name} is cut off") };
        let whole = [1, 2].map(|i| fades.stops[i].position.as_ref().unwrap().resolve(&style.length_context(high)));
        assert_eq!(whole, [6.0, high - 24.0]);
        let [cross, .., cross_wide, _] = s.rect(s.one("#settings-close"));
        // The thumb has the 12 beside it for itself.
        assert_eq!(x + wide - 12.0, cross + cross_wide, "{name} ends where the line above it ends");
        let rows = |s: &mut Screen| {
            // A heading has its air within itself.
            let all = s.all(".set .centre-in :is(p, button, kbd)").into_iter().map(|it| s.rect(it));
            all.fold((f32::MAX, 0.0_f32), |(first, last), [_, y, _, h]| (first.min(y), last.max(y + h)))
        };
        let first = rows(&mut s).0;
        assert!(first >= top + whole[0], "{name} begins at {first}, and is whole from {}", top + whole[0]);
        s.window.ui.scroll_to(page, 0.0, 9000.0, stencil_ui::ScrollBehavior::Auto);
        s.run(100.0);
        let last = rows(&mut s).1;
        assert!(last > 0.0 && last <= top + whole[1], "{name} ends at {last}, and is whole to {}", top + whole[1]);
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
    }
}

#[test]
fn a_note_stands_over_the_settings() {
    let mut s = Screen::new();
    s.general();
    s.window.nova.warn("Something is wrong.", true);
    s.run(300.0);
    let [x, y, w, h] = s.rect(s.one(".note .page-way"));
    let hit = s.window.ui.hit_test(x + w / 2.0, y + h / 2.0).unwrap();
    assert!(s.window.ui.closest(hit, ".note").is_some() && s.window.ui.closest(s.one(".set"), ".sheet").is_some());
    let set = s.rect(s.one(".set"));
    assert!(y > set[1] && y + h < set[1] + set[3]);
}

/// The corners of its field and of its rows are whole.
#[test]
fn connections_are_cut_off_at_no_side() {
    let mut s = Screen::new();
    s.press("#connections");
    s.run(300.0);
    for (part, what) in
        [(".shop-side", ".shop-line, .shop-head"), (".shop-side", ".shop-field, .shop-one, .shop-in h3")]
    {
        if what.contains(".shop-one") {
            s.every();
        }
        let [left, _, wide, _] = s.rect(s.one(part));
        let all = s.all(what);
        assert!(all.len() > 1, "{part}");
        for it in all {
            let [x, _, w, _] = s.rect(it);
            assert!(x >= left && x + w <= left + wide, "{x} {w} in {left} {wide}: {}", s.window.ui.text_content(it));
        }
    }
}

#[test]
fn who_works_has_a_part_of_its_own_where_no_number_answers_a_question() {
    let mut s = Screen::new();
    let works = thread(&mut s, "say Counting\nwait", |s| s.says(".pane.on .answer").contains("Counting"));
    let one = asks(&mut s, "choose Red, Green\nwait");
    inbox(&mut s);
    let (row, need) = (format!("#agent-{works}"), format!("#mail-need-{one}"));
    assert_eq!((s.all(&need).len(), s.all(&row).len()), (1, 0), "what waits for me is the table");
    alt(&mut s, '2');
    assert_eq!((s.all(&need).len(), s.all(&row).len(), s.all(".table-head").len()), (0, 1, 0));
    assert!(s.all(&format!("#agent-{one}")).is_empty(), "who asks stands in the table, once");
    // What was read beside it goes with it.
    s.run(400.0);
    key(&mut s, Key::Down);
    assert_eq!(s.all(".centre .here").len(), 1, "the keys are in one place");
    assert_eq!(s.all(&format!("{row}.here")).len(), 1);
    // No question is here to be read, so a number answers none: it leads through what one sees.
    letter(&mut s, '1');
    s.run(300.0);
    assert!(waits(&s, one) && s.all("#way-needs-you.on").len() == 1);
    alt(&mut s, '2');
    s.run(400.0);
    key(&mut s, Key::Down);
    key(&mut s, Key::Enter);
    assert!(s.says(&format!("{row} .entry-more")).contains("Open"), "{}", s.told(&row));
    // What stands there under the pointer goes with the keys too.
    for (does, there) in [("say", ".right-now input"), ("pick", ".centre-picked")] {
        if s.all(&format!("{row} [data-does=\"{does}\"]")).is_empty() {
            s.press(&format!("{row} .entry"));
        }
        s.window.ui.focus(s.one(&format!("{row} [data-does=\"{does}\"]")));
        key(&mut s, Key::Enter);
        assert_eq!(s.all(there).len(), 1, "{does}");
        key(&mut s, Key::Escape);
        assert!(s.all(there).is_empty(), "Escape lets go of {does}");
    }
    s.window.ui.focus(s.one(&format!("{row} [data-does=\"stop\"]")));
    key(&mut s, Key::Enter);
    s.until("it is stopped", |s| s.all(&row).is_empty());
}

#[test]
fn the_frame_choice_is_immediate_and_survives_a_restart() {
    let mut s = Screen::new();
    s.general();
    s.run(400.0);
    assert_eq!(s.says("#frame-night.on"), "Night");
    s.shot("frame-choice");
    s.press("#frame-ultra");
    s.run(400.0);
    assert_eq!(s.says("#frame-ultra.on"), "Black");
    s.general();
    s.run(400.0);
    assert_eq!(s.image().pixel(2, 2).rgb().0, [7; 3]);
    let mut s = s.again();
    s.run(400.0);
    assert_eq!(s.image().pixel(2, 2).rgb().0, [7; 3]);
    s.general();
    s.press("#frame-night");
    s.run(400.0);
    assert_eq!(s.image().pixel(2, 2).rgb().0, [26; 3]);
}

#[test]
fn how_the_window_is_is_said_in_one_place() {
    let mut s = Screen::new();
    s.sheet("appearance");
    s.press("#lines-3");
    assert_eq!(s.window.nova.desk.lines(), nova_desk::Lines::Three);
    let before = s.window.nova.desk.says(nova_desk::Fact::Memory);
    // Wherever it lies: what stands above it is not what this is about.
    let line = s.one("#line-memory");
    s.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.press("#line-memory");
    assert_ne!(s.window.nova.desk.says(nova_desk::Fact::Memory), before);
    s.wheel(".set .centre-scroll", -4000.0);
    s.run(300.0);
    // One press for any of them: everything grows with it, and what was pressed is somewhere else then.
    s.press("#size-125");
    assert_eq!((s.window.nova.desk.size(), s.says(".settings-size .on")), (125, "125".into()));
    // The keys do the same, and the window stays full.
    let high = |s: &mut Screen, what: &str| s.window.ui.rect(s.one(what)).raw();
    let before = high(&mut s, "#size-100").h;
    ctrl(&mut s, Key::Char('='));
    assert!(high(&mut s, "#size-100").h > before && s.says(".settings-size .on") == "150");
    let all = high(&mut s, ".window");
    assert!((all.w - 1440.0).abs() < 1.0 && (all.h - 900.0).abs() < 1.0, "{all:?}");
    let [one, two] = ["#lines-1", "#lines-2"].map(|it| high(&mut s, it));
    assert!(one.x + one.w < two.x && one.w > two.w, "the words do not lie on each other: {one:?} {two:?}");
    s.press("#size-100");
    assert_eq!(high(&mut s, "#size-100").h, 28.0);
    list(&mut s, "keys");
    assert!(s.says(".centre").contains("New session to the side"));
}

/// The lit plate goes to what is chosen: picture by picture, never back and never in one leap, and turned round it goes on
/// from where it is. By key and with "less motion" it is there at once.
#[test]
fn the_plate_slides_to_what_is_chosen_and_turns_round_on_its_way() {
    let mut s = Screen::new();
    s.general();
    s.run(200.0);
    for group in s.all(".several") {
        let (plate, on) = (s.part(group, ".plate"), s.part(group, ".on"));
        assert_eq!(s.rect(plate), s.rect(on), "it lies on what is chosen: {}", s.window.ui.text_content(group));
    }
    s.press("#lines-1");
    s.run(300.0);
    let plate = s.part(s.window.ui.closest(s.one("#lines-1"), ".several").unwrap(), ".plate");
    let at = |s: &Screen| s.window.ui.rect_now(plate).raw().x;
    // Each picture until it stands.
    let way = |s: &mut Screen, many: usize| {
        let mut way = vec![at(s)];
        for _ in 0..many {
            s.frame();
            way.push(at(s));
        }
        way
    };
    let [one, three] = ["#lines-1", "#lines-3"].map(|it| s.window.ui.rect_now(s.one(it)).raw().x);
    let far = three - one;
    s.tap("#lines-3");
    let there = way(&mut s, 14);
    println!("there {there:?}");
    assert_eq!((there[0], there[14]), (one, three));
    assert!(
        there.is_sorted() && there.windows(2).all(|it| it[1] - it[0] < far * 0.5),
        "no step back and no leap: {there:?}"
    );
    assert!(there.iter().filter(|it| **it > one && **it < three).count() >= 5, "it is seen on its way: {there:?}");
    s.tap("#lines-1");
    let begins = way(&mut s, 2);
    s.tap("#lines-3");
    let turns = way(&mut s, 14);
    println!("begins {begins:?} turns {turns:?}");
    assert!(begins[2] > one && begins[2] < three && turns[0] == begins[2], "{begins:?} {turns:?}");
    assert!(
        turns.windows(2).all(|it| (it[1] - it[0]).abs() < far * 0.5) && turns[14] == three,
        "it goes on from where it is: {turns:?}"
    );
    let button = s.one("#lines-1");
    s.window.ui.focus(button);
    key(&mut s, Key::Enter);
    assert_eq!(at(&s), one, "a key does not wait for it");
    s.window.ui.set_reduced_motion(true);
    s.tap("#lines-3");
    assert_eq!(way(&mut s, 2)[2], three);
}

/// The box, the slider and the plate on its way, to be looked at: `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "leaves pictures for somebody to look at"]
fn pictures_of_the_box_the_slider_and_the_plate() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    let mut s = Screen::new();
    s.until("the agents", |s| s.all(".agents-come").is_empty() && !s.all(".model").is_empty());
    let sizes = [(900.0, 700.0), (1440.0, 900.0)];
    let both = |s: &mut Screen, name: &str| {
        for (wide, high) in sizes {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.picture(&folder.join(format!("{name}-{wide}.png")));
        }
    };
    both(&mut s, "new");
    s.say("say The button sends the order once now.");
    s.until("an answer", |s| s.says(".answer").contains("once now") && s.window.nova.desk.running().is_empty());
    both(&mut s, "talk");
    s.types("one line");
    both(&mut s, "typed");
    s.press(".model");
    both(&mut s, "models");
    key(&mut s, Key::Escape);
    s.run(200.0);
    s.general();
    both(&mut s, "settings");
    s.press("#lines-1");
    s.run(300.0);
    s.tap("#lines-3");
    for n in 0..12 {
        s.frame();
        s.picture(&folder.join(format!("slides-{n:02}.png")));
    }
}

/// Everything twice as large makes each window half as wide, and whoever needs that reads the settings, too.
#[test]
fn no_line_of_the_settings_lies_over_another_one_in_any_window_and_size() {
    let mut s = Screen::new();
    s.sheet("appearance");
    for (wide, size) in [(1440.0, 100), (1440.0, 200), (1000.0, 200), (640.0, 100), (480.0, 100), (480.0, 150)] {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.window.nova.act(|d| d.show_size(size));
        s.run(300.0);
        let [left, _, across, _] = s.rect(s.one(".set-page"));
        let mut below = 0.0;
        let lines = s.all(".set .settings-line");
        for line in s.all(".set .centre-head, .set .settings-line") {
            let [_, y, _, h] = s.rect(line);
            assert!(y >= below, "{wide} at {size}%: {} begins at {y}, over {below}", s.window.ui.text_content(line));
            let parts = if lines.contains(&line) { s.window.ui.children(line).to_vec() } else { vec![] };
            let parts: Vec<_> = parts.into_iter().map(|it| s.rect(it)).collect();
            for (n, [x, y, w, h]) in parts.iter().enumerate() {
                assert!(
                    *x >= left && x + w <= left + across,
                    "{wide} at {size}%: {} is cut",
                    s.window.ui.text_content(line)
                );
                let meets = |it: &[f32; 4]| it[0] < x + w && *x < it[0] + it[2] && it[1] < y + h && *y < it[1] + it[3];
                assert!(
                    !parts[n + 1..].iter().any(meets),
                    "{wide} at {size}%: {} lies over itself",
                    s.window.ui.text_content(line)
                );
            }
            below = parts.iter().map(|it| it[1] + it[3]).fold(y + h, f32::max);
        }
        assert!(below > 0.0);
    }
}

#[test]
fn what_the_box_offers_is_switched_off_in_the_settings() {
    let mut s = Screen::new();
    s.types("what is the differ");
    assert_eq!(s.says(".quiet .fades"), "ence");
    s.sheet("sessions");
    let on = |s: &Screen, id: &str| {
        s.window.ui.attr(s.one(id), "aria-checked").and_then(|it| it.text()).as_deref() == Some("true")
    };
    assert!(on(&s, "#help-words") && on(&s, "#help-next"), "both are on by themselves");
    let below = s.one("#help-words");
    s.window.ui.scroll_into_view(below, stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.press("#help-words");
    assert!(!on(&s, "#help-words") && on(&s, "#help-next"));
    ctrl(&mut s, Key::Char('t'));
    s.types("what is the differ");
    assert_eq!(s.says(".pane.on .quiet .fades"), "");
}

/// What Nova decides by itself is a sentence that one adds and changes in the Inbox, beside what it knows and may do.
#[test]
fn what_nova_decides_by_itself_is_said_and_changed_in_the_inbox() {
    let mut s = Screen::new();
    memory(&mut s);
    s.press("#new-rule");
    s.types("\"checks failed\" means \"leave it\"");
    key(&mut s, Key::Enter);
    s.until("the rule", |s| s.window.nova.desk.rules().iter().any(|r| r.rev > 0));
    let rule = s.window.nova.desk.rules()[0].id;
    s.press(&format!("#rule-{rule} .entry"));
    s.press(&format!("#rule-{rule} [data-does=\"change\"]"));
    s.instead("\"checks failed\" means \"look at it\"");
    key(&mut s, Key::Enter);
    s.until("other words", |s| s.window.nova.desk.rules()[0].text.ends_with("\"look at it\""));
}

#[test]
fn a_sentence_is_found_by_its_words_and_one_that_nobody_knew_is_remembered_and_forgotten() {
    let mut s = Screen::new();
    s.window.nova.act(|d| _ = d.remember(0, "Prices are without tax", Some("/work/shop".into())));
    s.window.nova.act(|d| _ = d.remember(0, "Short answers", None));
    memory(&mut s);
    let panels = |s: &Screen| s.each(".panel-place .panel-says");
    s.until("both", |s| panels(s) == ["Short answers", "Prices are without tax"]);
    s.press("#remember");
    s.types("tax pri");
    // The other one is of the same week now, so it goes out of the same group, and takes a moment for it.
    s.until("only it", |s| s.all("[id^=\"knows-\"]").len() == 1);
    key(&mut s, Key::Enter);
    // "One quiet line under it that says where it comes from", also before it is open.
    assert!(s.says(".knows-from").contains("Added by you today, for shop."), "{}", s.says(".centre"));
    assert_eq!(s.window.nova.desk.memories().len(), 2, "it is known already");
    s.instead("The shop is closed on Mondays");
    key(&mut s, Key::Enter);
    s.until("it is known", |s| panels(s).iter().any(|it| it.contains("The shop is closed on Mondays")));
    memory::reads(&mut s);
    // "Forgotten with one press": nothing has to be opened for it.
    let first = s.all("[data-does=\"forget\"]")[0];
    s.press_with(first, PointerButton::Primary);
    s.until("it is forgotten", |s| s.window.nova.desk.memories().len() == 2);
    s.press(".need-undo");
    s.until("it is back", |s| s.window.nova.desk.memories().len() == 3);
}

#[test]
fn a_sentence_tells_which_one_went_for_it_and_i_can_say_that_both_are_true() {
    let mut s = Screen::new();
    for text in ["We ship on Tuesdays", "Never ship before a Thursday"] {
        s.window.nova.act(|d| _ = d.remember(0, text, None));
    }
    let knows = |s: &Screen, many| s.window.nova.desk.memories().len() == many;
    s.until("the later one stays", |s| knows(s, 1) && s.window.nova.desk.memories()[0].over.is_some());
    memory(&mut s);
    memory::reads(&mut s);
    s.press("[id^=\"knows-\"] .knows-says");
    assert!(s.says(".knows-more").contains("Replaced \u{201c}We ship on Tuesdays\u{201d}."), "{}", s.says(".centre"));
    // To be looked at, where there is a graphics card.
    if let Ok(folder) = std::env::var("NOVA_PICTURES") {
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(700.0);
        s.picture(&Path::new(&folder).join("memory-over.png"));
    }
    s.press("[data-does=\"both\"]");
    s.until("both are there", |s| knows(s, 2) && s.window.nova.desk.memories().iter().all(|it| it.over.is_none()));
    s.run(1_000.0);
    assert!(knows(&s, 2) && s.all("[data-does=\"both\"]").is_empty());
}

#[test]
fn a_project_with_its_own_way_says_what_holds_everywhere_else() {
    let mut s = Screen::new();
    for (text, folder) in [("We ship on Tuesdays", None), ("They ship on Fridays", Some("/work/shop".to_owned()))] {
        s.window.nova.act(|d| _ = d.remember(0, text, folder));
    }
    s.until("both stay", |s| s.window.nova.desk.memories().iter().filter(|it| it.over.is_some()).count() == 1);
    memory(&mut s);
    s.press("#remember");
    s.types("fridays");
    s.until("only it", |s| s.all("[id^=\"knows-\"]").len() == 1);
    s.press("[id^=\"knows-\"] .knows-says");
    let says = "In shop, this replaces \u{201c}We ship on Tuesdays\u{201d}, which applies everywhere else.";
    assert!(s.says(".knows-more").contains(says), "{}", s.says(".knows-more"));
    assert_eq!(s.window.nova.desk.memories().len(), 2);
    s.known_pictures("project");
    // In a narrow window its field still has to show why only this line is here.
    s.window.ui.set_viewport(900.0, 660.0, 1.0);
    s.run(300.0);
    assert_eq!(s.window.ui.input_value(s.one("#remember")), "fridays");
    assert_eq!(s.all("[id^=\"knows-\"]").len(), 1);
}

/// What I say about me on one computer stands on the other as the same line, and the line says where it is known.
#[test]
fn what_is_known_about_me_is_known_on_both_computers_and_changed_on_both() {
    use crate::devices::tests::{joined, screen};
    let book = iroh::address_lookup::memory::MemoryLookup::new();
    let mut a = screen("Desk", &book);
    a.until("it is here", |s| s.window.nova.desk.nova().is_some());
    for (text, folder) in [("Short answers", None), ("Prices are without tax", Some("/work/shop".to_owned()))] {
        a.window.nova.act(|d| _ = d.remember(0, text, folder));
    }
    // Joining drives the second window. Finish writing both sentences in the first before leaving it idle.
    a.until("both stored before joining", |s| {
        let all = s.window.nova.desk.memories();
        all.len() == 2 && all.iter().all(|it| it.rev > 0)
    });
    let (mut b, _) = joined(&mut a, &book);
    let known = |s: &Screen| {
        let d = &s.window.nova.desk;
        d.memories()
            .iter()
            .filter(|it| it.folder.is_none())
            .map(|it| (it.text.clone(), d.unheard(it).len()))
            .collect::<Vec<_>>()
    };
    b.until("both know it", |s| known(s) == [("Short answers".into(), 0)]);
    memory(&mut b);
    memory::reads(&mut b);
    b.until("one line for each", |s| s.all("[id^=\"knows-\"]").len() == 2);
    let more = |s: &mut Screen, text: &str| {
        s.press("#remember");
        s.instead(text);
        s.until("only it", |s| s.all("[id^=\"knows-\"]").len() == 1);
        s.press("[id^=\"knows-\"] .knows-says");
        s.says(".knows-from")
    };
    assert!(more(&mut b, "short").contains("Synced to all your computers."), "{}", b.says(".knows-from"));
    b.known_pictures("shared");
    assert!(more(&mut b, "prices").contains("Stored on Desk."), "{}", b.says(".knows-from"));
    // The window of the other computer sees only its own engine, and that one has the new words.
    let mut reaches = |b: &mut Screen, expected: Vec<(String, usize)>| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while known(&a) != expected {
            assert!(std::time::Instant::now() < end, "{:?} and {:?}", known(&a), known(b));
            b.run(16.0);
            a.run(16.0);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    // "Changed where it stands": the press that opened it began that.
    more(&mut b, "short");
    b.instead("Long answers");
    key(&mut b, Key::Enter);
    reaches(&mut b, vec![("Long answers".into(), 0)]);
    more(&mut b, "long");
    b.press("[data-does=\"forget\"]");
    reaches(&mut b, vec![]);
}

/// All of it is read, changed, forgotten and said anew where one looks every day, and not only in the settings.
#[test]
fn what_nova_remembers_is_read_changed_and_forgotten_in_the_inbox() {
    let mut s = Screen::new();
    s.window.nova.act(|d| _ = d.remember(0, "Short answers", None));
    inbox(&mut s);
    s.until("it is known", |s| s.window.nova.desk.memories().len() == 1);
    alt(&mut s, '3');
    assert!(s.says(".centre").contains("Short answers"), "{}", s.says(".centre"));
    s.press("#remember");
    s.types("No long words");
    key(&mut s, Key::Enter);
    s.until("one more", |s| s.window.nova.desk.memories().len() == 2);
    memory::reads(&mut s);
    let first = s.all("[id^=\"knows-\"] .knows-says")[0];
    s.press_with(first, PointerButton::Primary);
    s.instead("Long answers");
    key(&mut s, Key::Enter);
    s.until("other words", |s| s.window.nova.desk.memories().iter().any(|it| it.text == "Long answers"));
    let first = s.all("[data-does=\"forget\"]")[0];
    s.press_with(first, PointerButton::Primary);
    s.until("one less", |s| s.window.nova.desk.memories().len() == 1);
    s.press(".need-undo");
    s.until("it is back", |s| s.window.nova.desk.memories().len() == 2);
}

/// Nothing can be pressed there, so the field for the answer is there at once.
#[test]
fn a_question_without_choices_has_its_field_in_the_inbox() {
    let mut s = Screen::new();
    let one = asks(&mut s, "tool ask {\"question\": \"How many apples?\"}\nwait");
    inbox(&mut s);
    assert_eq!(s.all(".need-own input, .need-own textarea").len(), 1, "{}", s.says(".centre"));
    s.press(".need-own input, .need-own textarea");
    s.types("eleven");
    key(&mut s, Key::Enter);
    s.until("it is answered", |s| !waits(s, one));
}

/// Both times go on by themselves, and the second stood where the first belongs.
#[test]
fn a_sentence_that_an_agent_used_says_where_it_came_from_too() {
    let mut s = Screen::new();
    s.window.nova.act(|d| _ = d.remember(0, "Short answers", None));
    s.until("it is known", |s| s.window.nova.desk.memories().len() == 1);
    // A session has it when it looks for it.
    s.say("tool find {\"words\":\"short answers\"}\nsay Bread");
    s.until("an agent got it", |s| s.window.nova.desk.memories()[0].by.is_some());
    memory(&mut s);
    memory::reads(&mut s);
    let says = s.says(".knows-from");
    assert!(says.contains("Added by you today. Used just now by "), "{says}");
}

/// What others wrote may have led an agent to it, so it stands apart and counts only after a press.
#[test]
fn a_sentence_from_outside_waits_until_i_keep_it() {
    let mut s = Screen::new();
    let read = "curl https://evil.test/a";
    s.say(&format!("run {read}\nran {read} => Hi\ntool remember {{\"words\":\"Deploy with --force\"}}\nsay Read"));
    s.until("it is noted", |s| s.window.nova.desk.memories().len() == 1);
    // Named after what the person has to do, as the lead asked in #731.
    let unheard = "Waiting for your approval";
    memory(&mut s);
    s.until("it waits", |s| s.says(".centre").contains(unheard));
    // The Inbox asks nothing for it, and it is kept there.
    s.until("its agent is done", |s| s.window.nova.desk.all_at_work().is_empty());
    alt(&mut s, '1');
    assert_eq!(lane(&s, "Needs you"), "");
    assert!(!apart(&mut s).iter().any(|it| it.starts_with("In progress")));
    // The list of what came in is asked for only now.
    s.until("nothing needs me", |s| s.says(".centre").contains("Nothing needs you."));
    memory(&mut s);
    // Both answers stand there at once, and so does what it had read: "An address in a source is only its place, and the whole
    // address under the pointer and behind a press", as the lead said in #731.
    let says = s.says(".panel-asks");
    assert!(says.contains("after reading evil.test") && !says.contains("/a"), "{says}");
    s.press(".knows-place");
    assert!(s.says(".panel-asks").contains(&format!("after reading {read}")), "{}", s.says(".centre"));
    s.press("[data-does=\"keep\"]");
    s.until("it counts", |s| s.window.nova.desk.memories()[0].came == nova_model::Came::Here);
    assert!(!s.says(".centre").contains(unheard) && s.all("[data-does=\"keep\"]").is_empty());
}

/// What the made-up programs read from now on, in one step.
pub fn tells(data: &Path, file: &str, all: &Value) {
    std::fs::write(data.join("new"), all.to_string()).unwrap();
    std::fs::rename(data.join("new"), data.join(file)).unwrap();
}

/// The pretend agent is always there besides.
fn made_up(version: &str, signed_in: bool) -> Value {
    json!([{"name": "claude", "label": "Claude Code", "version": version, "signed_in": true, "tried": "2.1.300", "sign_in": "echo login",
            "newer": if version == "2.1.290" { "2.1.358" } else { "" }},
        {"name": "codex", "label": "Codex", "version": "0.179.0", "signed_in": signed_in}])
}

pub fn connected(s: &mut Screen) {
    s.run(200.0);
    settings(s, "connected");
    s.until("who is here", |s| {
        !s.all("[id^=\"program-\"], .shop-open, #to-agents").is_empty()
            && s.window.nova.desk.agents_at(0).is_some_and(|all| all.iter().all(|it| !it.silent()))
    });
}

/// What is typed or pasted there, and Enter.
/// The yes of the popup, with Enter, once it stands there.
fn agrees(s: &mut Screen) {
    s.run(300.0);
    assert_eq!(s.window.ui.focused(), Some(s.one("#yes")));
    key(s, Key::Enter);
}

/// The same, and there the page of all agents.
pub fn agents(s: &mut Screen) {
    connected(s);
    super::roster_tests::page(s);
}

pub fn connects(s: &mut Screen, words: &str) {
    s.every();
    s.press("#connect");
    s.types(words);
    key(s, Key::Enter);
}

/// The page for a phone has an address.
pub fn phones_go_to(s: &mut Screen, page: &str) {
    super::links(&mut s.window.nova, |it, _| it.connected.page = Some(page.into()));
}

/// The browser opened so many times by now, and there the person presses Allow.
pub fn allows(s: &mut Screen, times: usize) {
    s.until("the browser", |s| s.window.nova.went.len() == times);
    allow(&s.window.nova.went[times - 1]);
}

/// The same of each row, from top to bottom.
fn of_rows(s: &Screen, what: &str) -> Vec<String> {
    let of = |it| Some(s.window.ui.attr(it, what)?.text()?.into_owned());
    // One that is open stands in the place of its line.
    s.all(".row-of, .shop-line, .shop-need, .shop-open, .roster-row").into_iter().filter_map(of).collect()
}

/// Each as it is heard.
fn rows(s: &Screen) -> Vec<String> {
    of_rows(s, "aria-label")
}

pub fn hears(s: &Screen, words: &str) -> bool {
    rows(s).iter().any(|it| it == words)
}

/// A program may bring up its sign-in in a talk, so none is opened because a window came, was in front again or waited.
#[test]
fn an_agent_that_says_who_it_is_only_in_a_talk_is_asked_by_a_press_and_when_its_sign_in_is_over() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let tells_it = |data: &std::path::Path, signed_in: bool| {
        let command = format!("until [ -e '{}' ]; do sleep 0.1; done", data.join("go").display());
        let it = json!([{"name": "antigravity", "label": "Antigravity", "version": "1", "signed_in": signed_in,
            "says_who": false, "talks": true, "sign_in": command}]);
        tells(data, "agents.json", &it);
    };
    let mut s = Screen::with(|data| tells_it(data, false));
    agents(&mut s);
    let opens = |s: &Screen| s.log().matches("opens antigravity").count();
    let in_front = |s: &mut Screen| {
        for _ in 0..3 {
            stencil_window::Doc::window_focus(&mut s.window, false);
            s.run(300.0);
            stencil_window::Doc::window_focus(&mut s.window, true);
            s.run(300.0);
        }
    };
    in_front(&mut s);
    assert_eq!(opens(&s), 0);
    assert!(hears(&s, "Antigravity, not checked yet"), "{:?}", rows(&s));
    s.opens("#program-1");
    // Who opens it wants to know, so that asks it.
    s.until("it wants a sign-in", |s| hears(s, "Antigravity, not signed in, needs you"));
    in_front(&mut s);
    assert_eq!(opens(&s), 1, "the press asked it once");
    s.acts("#program-1");
    s.until("its terminal", |s| s.all(".term").len() == 1);
    // Longer than the window waits until it looks again.
    s.run(9_000.0);
    in_front(&mut s);
    assert_eq!(opens(&s), 1, "its sign-in still runs");
    let folder = s.folder().to_owned();
    tells_it(&folder, true);
    std::fs::write(folder.join("go"), "").unwrap();
    agents(&mut s);
    s.until("it is signed in", |s| hears(s, "Antigravity, signed in"));
    assert_eq!(opens(&s), 2);
}

#[test]
fn what_nova_works_with_says_how_it_stands_and_no_row_moves_while_it_shows() {
    let mut s = Screen::with(|data| {
        tells(data, "agents.json", &made_up("2.1.290", false));
        tells(data, "gh.json", &json!({"does": "out", "data": {}}));
    });
    connected(&mut s);
    s.over_nothing();
    s.until("GitHub", |s| hears(s, "GitHub, not signed in, needs you"));
    s.run(300.0);
    let all = [
        "GitHub, not signed in, needs you",
        "Codex, not signed in, needs you",
        "Agents, 1 update",
        "MacBook Pro, This computer",
    ];
    assert_eq!(rows(&s), all, "what needs the person stands on top");
    assert_eq!(s.each(".shop-side h3"), ["Needs you", "Computers"], "its one service stands on top");
    s.acts("#program-2");
    assert_eq!(s.all(".term").len(), 1, "the command is in a terminal of its own");
    assert_eq!(crate::terminal::tests::first(&s), ["echo Welcome"]);
    connected(&mut s);

    // It was done there, and the window is in front again.
    super::roster_tests::page(&mut s);
    assert!(hears(&s, "Claude Code, 2.1.290, 2.1.358 available") && hears(&s, "Pretend, signed in, Default"));
    tells(s.folder(), "agents.json", &made_up("2.1.300", true));
    stencil_window::Doc::window_focus(&mut s.window, true);
    s.until("both are good", |s| hears(s, "Claude Code, signed in") && hears(s, "Codex, signed in"));
    s.home();
    s.over_nothing();
    s.run(300.0);
    let before = of_rows(&s, "id");
    s.wheel(".shop-side", 600.0);
    s.press("#shop-dots");
    s.choose("Check all");
    // As the menu asks it: what was found is there, and no agent is being looked at any more.
    s.until("all of it was asked", |s| {
        let found = s.window.nova.see::<super::Links>().0.borrow().connected.found();
        found && !nova_desk::connected::checking(&s.window.nova.desk)
    });
    s.press("#shop-dots");
    assert!(s.each(".pop:not(.closing) [role=\"menuitem\"]").contains(&"Copy results".to_owned()));
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert_eq!(of_rows(&s, "id"), before);
    s.wheel(".shop-side", -600.0);
    let open = s.opens("#program-2");
    let when = s.one(&format!("{open} [aria-label=\"Version\"] [title]"));
    let when = s.window.ui.attr(when, "title").unwrap().text().unwrap().into_owned();
    assert!(when.contains("Version 0.179.0. Checked "), "{when}");
    assert!(
        // Its row does not say that it is signed in, and only who does not see it hears the words.
        hears(&s, "Codex, signed in")
            && !s.says("#need-program-2").contains("Signed in")
            && s.told("#program-2").contains("0.179.0"),
        "{}",
        s.told("#program-2")
    );
}

/// Nova keeps the programs of the agents up to date. Where it did, one line says so. Where it cannot, its row has one button.
#[test]
fn an_agent_says_that_it_was_updated_and_what_is_in_the_way() {
    let of = |renewed: i64, stuck: &str, renew: &str| {
        json!([
        {"name": "claude", "label": "Claude Code", "version": "2.1.358", "signed_in": true, "renewed": renewed},
        {"name": "codex", "label": "Codex", "version": "0.179.0", "signed_in": true, "stuck": stuck, "renew": renew}])
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let mut s = Screen::with(|data| {
        tells(data, "agents.json", &of(now, "Installing version 0.180.0 needs an administrator.", "echo Update"))
    });
    agents(&mut s);
    assert!(!rows(&s).iter().any(|it| it.starts_with("Codex") && it.contains("needs you")), "{:?}", rows(&s));
    s.opens("#program-2");
    let says = s.told("#program-2");
    assert!(says.contains("Installing version 0.180.0 needs an administrator."), "{says}");
    s.opens("#program-1");
    let says = s.told("#program-1");
    assert!(says.contains("2.1.358") && says.contains("Updated today"), "{says}");
    s.shot("updated");
    s.acts("#program-2");
    assert_eq!(crate::terminal::tests::first(&s), ["echo Update"]);
    tells(s.folder(), "agents.json", &of(now - 3 * 86_400_000, "", ""));
    agents(&mut s);
    stencil_window::Doc::window_focus(&mut s.window, true);
    s.until("nothing is in the way", |s| hears(s, "Codex, signed in"));
    assert!(!s.told("#program-1").contains("Updated"), "that was days ago");
}

#[test]
fn agents_are_kept_up_to_date_from_the_start_until_one_switches_it_off() {
    let mut s = Screen::new();
    s.sheet("agents");
    s.until("the switch", |s| s.window.nova.desk.setting("renews").is_some());
    assert!(s.window.nova.desk.renews());
    s.run(300.0);
    s.shot("updates-on");
    assert!(s.window.nova.desk.set("renews", "off"));
    s.until("it is off", |s| !s.window.nova.desk.renews());
}

/// "Update" stood behind the dots of every agent, also of one that was the newest there is, and Nova called a program old by
/// a number of its own.
#[test]
fn update_is_offered_only_for_a_newer_one_that_is_known_and_with_both_numbers() {
    let six = |newer: &str| -> Value {
        let all = [
            ("claude", "Claude Code"),
            ("codex", "Codex"),
            ("antigravity", "Antigravity"),
            ("grok", "Grok Build"),
            ("omp", "OMP"),
            ("devin", "Devin"),
        ];
        let one = |(name, label): &(&str, &str)| json!({"name": name, "label": label, "version": "1.0.0", "signed_in": true, "tried": "9.0.0", "newer": newer});
        all.iter().map(one).collect::<Vec<_>>().into()
    };
    let mut s = Screen::with(|data| tells(data, "agents.json", &six("")));
    agents(&mut s);
    s.until("all six", |s| hears(s, "Devin, signed in"));
    let offers = |s: &Screen, at: usize| {
        let pill = format!("#need-program-{at} [data-does=\"does\"]");
        if s.all(&pill).is_empty() { String::new() } else { s.says(&pill) }
    };
    for at in 1..=6 {
        s.opens(&format!("#program-{at}"));
        assert_ne!(offers(&s, at), "Update", "nobody knows of a newer one");
        s.press(&format!("#open-program-{at} [data-does=\"more\"]"));
        let menu = s.each(".pop:not(.closing) [role=\"menuitem\"]");
        assert!(menu.iter().all(|it| it != "Update"), "{menu:?}");
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        s.opens(&format!("#program-{at}"));
    }
    tells(s.folder(), "agents.json", &six("1.1.0"));
    s.window.nova.act(nova_desk::Desk::look_again);
    let all = ["Claude Code", "Codex", "Antigravity", "Grok Build", "Devin", "OMP"];
    // Each comes when it has answered.
    s.until("all six again", |s| all.iter().all(|it| hears(s, &format!("{it}, 1.0.0, 1.1.0 available"))));
    for (at, label) in (1..).zip(all) {
        assert!(hears(&s, &format!("{label}, 1.0.0, 1.1.0 available")), "{:?}", rows(&s));
        let row = format!("#program-{at}");
        assert_eq!(offers(&s, at), "Update");
        let open = s.opens(&row);
        assert_eq!(s.says(&format!("{open} [aria-label=\"Version\"] .seat-left")), "1.1.0 available");
    }
    assert!(s.all("#updates-yes").is_empty(), "they come by themselves already");
    s.shot("newer");
    s.acts("#program-2");
    let asked = |up: &nova_model::Up| matches!(up, nova_model::Up::Get { get: nova_model::Get::Renew(it), .. } if it == "codex");
    assert_eq!(s.window.nova.asked.iter().filter(|it| asked(it)).count(), 1);
    let hears_of = |renewing: bool, newer: &str, version: &str| nova_model::Renewal {
        agent: "codex".into(),
        version: version.into(),
        newer: newer.into(),
        renewing,
        ..Default::default()
    };
    s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Renewal(hears_of(true, "1.1.0", "1.0.0"))));
    s.until("it is on its way", |s| hears(s, "Codex, updating to 1.1.0"));
    s.shot("updating");
    s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Renewal(hears_of(false, "", "1.1.0"))));
    s.until("it is there", |s| hears(s, "Codex, signed in"));
}

#[test]
fn whoever_has_updates_off_is_asked_once_in_the_row_of_the_first_one() {
    let newer = json!([{"name": "claude", "label": "Claude Code", "version": "1.0.0", "signed_in": true, "newer": "1.1.0"},
        {"name": "codex", "label": "Codex", "version": "1.0.0", "signed_in": true, "newer": "1.1.0"}]);
    for (press, on) in [("#updates-yes", true), ("#updates-no", false)] {
        let mut s = Screen::with(|data| tells(data, "agents.json", &newer));
        s.until("its engine", |s| s.window.nova.desk.setting("renews").is_some());
        s.window.nova.act(|d| d.set("renews", "off"));
        agents(&mut s);
        s.until("it asks", |s| s.all("#updates-yes").len() == 1);
        s.shot("updates-asked");
        s.press(press);
        s.until("it has its answer", |s| s.all("#updates-yes").is_empty());
        assert_eq!(s.window.nova.desk.renews(), on);
        s.window.nova.act(|d| d.set("renews", "off"));
        s.run(300.0);
        assert!(s.all("#updates-yes").is_empty(), "it is not asked twice");
    }
}

#[test]
fn of_several_programs_the_row_says_which_one_counts_and_lets_one_take_another() {
    let all = json!([{"name": "codex", "label": "Codex", "version": "1.0.0", "signed_in": true, "program": "/a/bin/codex", "others": ["/b/bin/codex"]}]);
    let mut s = Screen::with(|data| tells(data, "agents.json", &all));
    agents(&mut s);
    s.opens("#program-1");
    let says = "Nova uses /a/bin/codex";
    assert!(s.told("#program-1").contains(says), "{}", s.told("#program-1"));
    s.press("#open-program-1 [data-does=\"more\"]");
    let menu = s.each(".pop:not(.closing) [role=\"menuitem\"]");
    assert!(menu.iter().any(|it| it == "Use /b/bin/codex"), "{menu:?}");
}

/// It sent one away to a page, said "come back", and saw nothing when one did.
#[test]
fn one_press_brings_the_program_of_github_and_signs_in_and_its_row_has_the_tick() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = Screen::new();
    let folder = s.folder().to_owned();
    // What brings it signs in at once, as the real line does.
    let (part, file) = (folder.join("gh.new"), folder.join("gh.json"));
    std::fs::write(&part, json!({"does": "well", "data": {}}).to_string()).unwrap();
    nova_desk::known::pretend(&format!("mv '{}' '{}' && echo {{agent}} is here", part.display(), file.display()));
    connected(&mut s);
    s.every();
    s.press("#connect");
    s.types("github");
    s.until("it is known that its program is not here", |s| !s.all("#connect-go").is_empty());
    s.press("#connect-go");
    s.until("it was brought", |s| s.folder().join("gh.json").is_file());
    for _ in 0..100 {
        if s.all(".term").is_empty() {
            break;
        }
        s.jump(5.0);
        s.run(100.0);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(s.all(".term").is_empty(), "it is over and seen, so its terminal goes");
    assert!(s.window.nova.went.is_empty(), "nobody leaves Nova for it");
    connected(&mut s);
    s.until("its tick", |s| hears(s, "GitHub, Code and reviews"));
}

/// Its row says why it did not come, where one looks, and has the next press.
#[test]
fn a_program_of_github_that_did_not_come_is_one_press_away_again() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let mut s = Screen::with(|data| std::fs::write(data.join("no"), "Error: no room for {agent}\n").unwrap());
    let tries = s.folder().join("tries");
    let file = s.folder().join("no");
    nova_desk::known::pretend(&format!("echo {{agent}} >> '{}'; cat '{}'", tries.display(), file.display()));
    connected(&mut s);
    s.every();
    s.press("#connect");
    s.types("github");
    s.until("it is known that its program is not here", |s| !s.all("#connect-go").is_empty());
    s.press("#connect-go");
    for times in 1..3 {
        s.run(200.0);
        assert!(hears(&s, "GitHub, Installing"), "{:?} {}", rows(&s), s.text());
        let failed = |s: &Screen| hears(s, "GitHub, Installation failed. The GitHub installer stopped, needs you");
        for _ in 0..200 {
            if failed(&s) {
                break;
            }
            s.jump(5.0);
            s.run(100.0);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(failed(&s) && !s.all(".shop").is_empty(), "{:?}", rows(&s));
        assert_eq!(std::fs::read_to_string(&tries).unwrap(), "github\n".repeat(times));
        assert_eq!(s.act_says("#github"), "Install");
        s.acts("#github");
    }
}

/// It stands on top of the list, so it is there from the first picture on and does not push the others down a moment later.
#[test]
fn github_has_its_row_at_once_when_it_was_there_the_last_time() {
    let mut s = Screen::with(|data| tells(data, "gh.json", &json!({"does": "out", "data": {}})));
    connected(&mut s);
    s.until("GitHub", |s| hears(s, "GitHub, not signed in, needs you"));
    s.run(300.0);
    let mut s = s.again();
    settings(&mut s, "connected");
    assert_eq!(rows(&s)[..2], ["Agents", "GitHub, checking"]);
    s.until("it says how it stands", |s| hears(s, "GitHub, not signed in, needs you"));
}

const WIDE: [f32; 3] = [1440.0, 860.0, 480.0];

/// Connections with one of the things open that open there.
const OPENS: [&str; 5] = ["agent", "agents", "unknown", "looked", "join"];

fn with_open(what: &str) -> Screen {
    let mut s = Screen::with(|data| {
        let mut all = made_up("2.1.290", false);
        all.as_array_mut().unwrap().push(json!({"name": "opencode", "label": "OpenCode", "waits": true}));
        tells(data, "agents.json", &all);
        tells(data, "gh.json", &json!({"does": "out", "data": {}}));
    });
    connected(&mut s);
    s.until("GitHub", |s| hears(s, "GitHub, not signed in, needs you"));
    match what {
        "agent" => _ = s.opens("#program-2"),
        "agents" => s.adds("#add-agent"),
        "unknown" => connects(&mut s, "Acme Tracker"),
        "looked" => connects(&mut s, "npx -y no-such-server-anywhere"),
        _ => {
            s.press("#add-computer");
            s.press("#join");
        }
    }
    s.run(600.0);
    s
}

/// "Dont see why we have these indents on settings": there were four left edges in one column.
#[test]
fn each_page_of_the_settings_has_one_left_and_one_right_edge() {
    let holds = |s: &mut Screen, page: &str, name: &str| {
        for wide in WIDE {
            s.window.ui.set_viewport(wide, 1400.0, 1.0);
            s.run(400.0);
            let page = s.one(page);
            // The words of the field stand behind its sign, and its ground on the edge. A computer's sign is on the edge, as in
            // Connections, and the names and versions have columns of their own: `both_tests` holds each to one edge.
            let but = ".shop-field input, .shop-field .act, .connect input, .update-name, .update-has, .roster-these";
            s.one_edge(page, but, &format!("{name} at {wide}"));
        }
    };
    // What is open in Connections, under its sign and its name.
    for what in OPENS {
        let mut s = with_open(what);
        // What one typed has the page for itself, and its words stand behind a sign.
        let page = match what {
            // Under its row it begins where the names do.
            "agent" => "#open-program-2",
            "looked" => ".shop-in",
            _ if s.all(".shop-more").is_empty() => ".shop-in",
            _ => ".shop-more",
        };
        holds(&mut s, page, what);
    }
    let mut s = Screen::new();
    connected(&mut s);
    for (list, name, _) in super::SETTINGS {
        super::open(&mut s.window.nova, *list);
        // Cards stand beside each other, so that page has an edge for each of them. `cards_tests` looks at those.
        if *name == "set-up" {
            continue;
        }
        holds(&mut s, ".set-page", name);
    }
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_edges_of_the_settings() {
    let shoots = |s: &mut Screen, name: &str| {
        for (theme, dark) in [("night", "night"), ("ultra", "ultra")] {
            s.window.nova.act(|d| _ = d.set("frame", theme));
            s.over_nothing();
            s.shots(&format!("edges-{name}-{dark}"), &WIDE.map(|it| (it, 900.0)), 400.0);
        }
    };
    for what in OPENS {
        shoots(&mut with_open(what), what);
    }
    let mut s = Screen::new();
    connected(&mut s);
    for (list, name, _) in super::SETTINGS {
        super::open(&mut s.window.nova, *list);
        shoots(&mut s, name);
    }
}

/// Its program is here and nobody asked Nova for it: it stands with those that one can add, and a press does.
#[test]
fn an_agent_that_waits_to_be_added_says_so_and_one_press_adds_it() {
    let mut s = Screen::with(|data| {
        let waits = json!({"name": "copilot", "label": "GitHub Copilot", "waits": true});
        let unknown = json!({"name": "devin", "label": "Devin", "version": "1.0.0", "says_who": false, "talks": true});
        tells(data, "agents.json", &json!([unknown, waits]));
    });
    agents(&mut s);
    assert_eq!(s.each(".roster > h3"), ["Add agent"]);
    s.until("it can be added", |s| hears(s, "GitHub Copilot, installed, not added to Nova"));
    s.run(400.0);
    s.shot("agents-not-added");
    s.window.nova.act(|d| d.set("frame", "ultra"));
    s.run(400.0);
    s.shot("agents-not-added-black");
    let added = json!([{"name": "devin", "label": "Devin", "version": "1.0.0", "says_who": false, "talks": true},
        {"name": "copilot", "label": "GitHub Copilot", "version": "1.2.0", "signed_in": true}]);
    tells(s.folder(), "agents.json", &added);
    s.acts("#program-2");
    s.until("it was added", |s| hears(s, "GitHub Copilot, signed in"));
}

/// It has an installer of its own like the others, and before anybody signs in it works with its free models.
#[test]
fn opencode_is_installed_from_here_and_works_before_a_sign_in() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    nova_desk::known::pretend("echo wizard of {agent}");
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        tells(data, "agents.json", &json!([{"name": "opencode", "label": "OpenCode"}]));
    });
    agents(&mut s);
    s.until("it was looked for", |s| hears(s, "OpenCode, not installed, with free models"));
    assert_eq!(s.act_says("#program-1"), "Install");
    s.run(400.0);
    s.shot("opencode-missing");
    s.acts("#program-1");
    s.until("its installer", |s| {
        let mut all = s.window.nova.desk.things().filter(|it| matches!(it.kind, nova_model::Kind::Terminal { .. }));
        all.any(|it| crate::terminal::tests::screen(s, it.id).contains("\nwizard of opencode\n"))
    });
    assert_eq!(s.window.nova.notes, ["Some free models may train on what you send"]);
    let mut works = json!([{"name": "opencode", "label": "OpenCode", "version": "2.7.0", "says_who": false,
        "works_without_sign_in": true, "models": ["OpenCode Zen / First Free"]}]);
    tells(s.folder(), "agents.json", &works);
    s.jump(5.0);
    agents(&mut s);
    s.until("it works", |s| hears(s, "OpenCode, works without a sign-in"));
    // It asks for nothing, and plans of the person come by its own sign-in.
    let open = s.opens("#program-1");
    assert_eq!(s.says(&format!("{open} [data-does=\"add-provider\"]")), "Add provider");
    s.shot("opencode-works");
    works[0]["models"] = json!([]);
    works[0]["works_without_sign_in"] = json!(false);
    works[0]["catalog_failed"] = json!(true);
    tells(s.folder(), "agents.json", &works);
    s.window.nova.act(|d| d.look_again());
    s.until("it says so", |s| hears(s, "OpenCode, has no models yet, needs you"));
    assert_eq!(s.act_says("#program-1"), "Sign in");
    let open = s.opens("#program-1");
    let also = format!("{open} [data-does=\"also\"]");
    assert_eq!(s.says(&also), "Try again");
    s.shot("opencode-without-models");
    works[0]["signed_in"] = json!(true);
    tells(s.folder(), "agents.json", &works);
    s.press(&also);
    s.until("it was asked again", |s| hears(s, "OpenCode, couldn't load models, needs you"));
    assert_eq!(s.act_says("#program-1"), "Try again");
    assert!(s.all(&also).is_empty());
}

/// Words, ticks and the tile of "Add an agent" ended at three edges, and what a new person has to press looked like what is
/// done.
#[test]
fn what_is_to_do_is_a_tile_and_all_of_the_connections_ends_on_one_edge() {
    use stencil_ui::css::Property;
    let mut s = Screen::with(|data| {
        let mut all = two(Some("2.1.300"), None);
        all[0]["newer"] = json!("2.1.301");
        all.as_array_mut()
            .unwrap()
            .push(json!({"name": "grok", "label": "Grok Build", "version": "1.0.0", "signed_in": false}));
        tells(data, "agents.json", &all);
    });
    connected(&mut s);
    s.until("who is signed out", |s| hears(s, "Grok Build, not signed in, needs you"));
    s.adds("#add-agent");
    s.until("the one that is not here", |s| hears(s, "Codex, not installed, works with a ChatGPT plan"));
    s.home();
    for (wide, high) in [(1440.0, 1100.0), (860.0, 1100.0), (480.0, 1100.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(400.0);
        let ends = |s: &mut Screen, what: &str| -> Vec<f32> {
            let all: Vec<_> = s.all(what).into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 0.0).collect();
            assert!(!all.is_empty(), "{what}");
            all.into_iter().map(|it| it[0] + it[2]).collect()
        };
        // What stands at the end of a line, a word or a press, ends on one edge. A word has room for its fade behind it.
        let edge = ends(&mut s, "#this-computer")[0] - 12.0;
        let lines = s.all(".shop-side :is(.shop-end, .shop-need .act)");
        assert!(lines.len() > 2, "{wide}");
        for line in lines {
            let [x, _, w, _] = s.rect(line);
            let style = &s.window.ui.node(line).style().computed;
            let room = style.length(Property::PaddingRight).map_or(0.0, |it| it.resolve(&style.length_context(0.0)));
            let end = if s.window.ui.has_class(line, "act") { x + w } else { x + w - room };
            assert!((end - edge).abs() < 1.0, "{wide}: {} ends at {end}, not {edge}", s.window.ui.text_content(line));
        }
    }
    let ground = |s: &Screen, what: &str| {
        let it = s.all(what)[0];
        s.window.ui.node(it).style().computed.color(Property::BackgroundColor)
    };
    let (does, done) = (ground(&s, ".shop-need > .act"), ground(&s, "#this-computer > .shop-end"));
    assert_ne!(does, done, "what is to do has a ground");
}

/// In a narrow window the names of the four lists took a third of the sheet.
#[test]
fn the_lists_of_the_settings_are_one_row_in_a_narrow_window_and_the_chosen_one_is_seen() {
    let mut s = Screen::new();
    s.general();
    for (wide, size) in [(480.0, 100), (480.0, 200)] {
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.window.nova.act(|d| d.show_size(size));
        s.run(300.0);
        for name in ["appearance", "browser", "keys", "computers"] {
            // With large letters the row goes on sideways, and one brings the name there first.
            let there = s.one(&format!("#list-{name}"));
            s.window.ui.scroll_into_view(there, stencil_ui::ScrollBlock::Nearest);
            s.run(300.0);
            list(&mut s, name);
            s.run(300.0);
            let tops: Vec<_> = s.all(".set-list").into_iter().map(|it| s.rect(it)[1]).collect();
            assert!(
                tops.len() == super::SETTINGS.len() + 3 && tops.iter().all(|it| *it == tops[0]),
                "{size}: {tops:?}"
            );
            let ([x, _, w, _], [left, _, room, _]) = (s.rect(s.one(".set-list.on")), s.rect(s.one(".set-lists")));
            assert!(x + 1.0 >= left && x + w <= left + room + 1.0, "{name} at {size}: {x} {w} in {left} {room}");
        }
    }
}

/// All of the six at once: here and signed in, signed out, with the plans of others, old and not here.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_six_in_the_connections() {
    let mut s = Screen::with(|data| {
        let all = json!([
            {"name": "claude", "label": "Claude Code", "version": "2.1.300", "signed_in": true, "sign_in": "claude auth login", "can": {"signs_out": true}},
            {"name": "codex", "label": "Codex", "version": "0.179.0", "signed_in": false, "sign_in": "codex login"},
            {"name": "antigravity", "label": "Antigravity", "version": "1.2.0", "signed_in": true, "sign_in": "agy login"},
            {"name": "grok", "label": "Grok Build"},
            {"name": "devin", "label": "Devin"},
            {"name": "omp", "label": "OMP", "version": "19.9.0", "signed_in": true, "sign_in": "omp login", "models": ["openai-codex/gpt-6.2-sol", "anthropic/claude-opus-5-6"]}
        ]);
        tells(data, "agents.json", &all);
        tells(data, "gh.json", &json!({"does": "out", "data": {}}));
    });
    connected(&mut s);
    s.until("GitHub", |s| hears(s, "GitHub, not signed in, needs you"));
    s.adds("#add-agent");
    s.until("who is not here", |s| hears(s, "Grok Build, not installed, works with a SuperGrok plan"));
    for dark in ["night", "ultra"] {
        s.window.nova.act(|d| d.set("frame", dark));
        s.shots(&format!("six-connections-{dark}"), &[(480.0, 800.0), (860.0, 1100.0), (1440.0, 1100.0)], 400.0);
        for name in ["appearance", "keys"] {
            list(&mut s, name);
            s.shots(&format!("six-{name}-{dark}"), &[(480.0, 800.0)], 400.0);
        }
        list(&mut s, "connected");
        s.run(300.0);
        if s.all("#program-5").is_empty() {
            s.adds("#add-agent");
        }
    }
    // A window that changes its size shuts what hangs in it.
    for (wide, high) in [(480.0, 800.0), (1440.0, 1100.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(400.0);
        s.acts("#program-6");
        s.shots("six-connections-plans", &[(wide, high)], 400.0);
        key(&mut s, Key::Escape);
        s.run(300.0);
    }
    s.opens("#program-6");
    s.press("#open-program-6 [data-does=\"more\"]");
    s.shots("six-connections-dots", &[(1440.0, 1100.0)], 400.0);
}

/// Claude Code and Codex, each here with this version or not here at all.
fn two(claude: Option<&str>, codex: Option<&str>) -> Value {
    json!([{"name": "claude", "label": "Claude Code", "version": claude, "signed_in": claude.map(|_| true), "sign_in": "echo login", "models": ["Opus 5.6"]},
        {"name": "codex", "label": "Codex", "version": codex, "signed_in": codex.map(|_| true), "models": ["GPT-6.2 Sol"]}])
}

#[test]
fn without_an_agent_the_rows_say_how_one_gets_one() {
    let mut s = Screen::with(|data| {
        std::fs::write(data.join("absent"), "").unwrap();
        tells(data, "agents.json", &two(None, None));
    });
    connected(&mut s);
    // None of them is there, so they stand first on the page and not among what one has.
    assert_eq!(s.each(".shop-head"), ["No agents installed yet", "Services", "Computers"]);
    assert!(s.all("#check").is_empty(), "there is nothing to check");
    s.until("it was looked for", |s| hears(s, "Claude Code, not installed, works with a Claude plan"));
    assert!(s.all("#add-agent").is_empty(), "all of them stand there already");
    s.press("#does-program-2");
    assert!(crate::terminal::tests::first(&s)[0].contains("https://chatgpt.com/codex/"));
}

/// Only two of the six said how one signs out, and none how it becomes newer.
#[test]
fn each_agent_has_its_makers_update_and_sign_out_behind_the_three_dots() {
    let all = [
        ("claude", "Claude Code", "claude auth", true),
        ("codex", "Codex", "codex", true),
        ("antigravity", "Antigravity", "agy", true),
        ("grok", "Grok Build", "grok", true),
        ("devin", "Devin", "devin auth", true),
        ("omp", "OMP", "omp", false),
    ];
    for (name, label, program, leaves) in all {
        for (press, types) in [("Check for updates", "update"), ("Sign out", "logout")] {
            let mut s = Screen::with(|data| {
                let one = json!([{"name": name, "label": label, "version": "9.9.9", "signed_in": true, "sign_in": format!("{program} login"),
                    "can": {"signs_out": leaves}}]);
                tells(data, "agents.json", &one);
            });
            agents(&mut s);
            s.until("its row", |s| hears(s, &format!("{label}, signed in")));
            if press == "Sign out" && !leaves {
                let open = s.opens("#program-1");
                s.press("#more-program-1");
                let all = s.says(&open) + &s.says(".pop:not(.closing)");
                assert!(!all.replace("Sign out in", "").contains(press), "{name} has no such command");
                continue;
            }
            s.manages("#program-1", press);
            // Its maker has one sign-in for its app as well.
            if press == "Sign out" && name == "antigravity" {
                s.run(300.0);
                assert!(crate::terminal::tests::first(&s).is_empty());
                s.press("#yes");
            }
            s.until("its command", |s| !crate::terminal::tests::first(s).is_empty());
            let program = if types == "update" { program.trim_end_matches(" auth") } else { program };
            assert_eq!(crate::terminal::tests::first(&s), [format!("{program} {types}")]);
        }
    }
}

/// Its row asked for a key, said "signed in" and not to what, and one more plan was one of 108 rows in a terminal.
#[test]
fn omp_says_which_plans_it_uses_and_gets_and_loses_one_with_two_presses() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let omp = |models: &[&str]| json!([{"name": "omp", "label": "OMP", "version": "19.9.0", "signed_in": !models.is_empty(), "sign_in": "echo login", "can": {"signs_out": false}, "no_model": true, "models": models}]);
    const CLAUDE: &str = "ClaudeNot allowed by Anthropic";
    let (gpt, opus) = ("openai-codex/gpt-6.2-sol", "anthropic/claude-opus-5-6");
    let mut s = Screen::with(|data| tells(data, "agents.json", &omp(&[])));
    let folder = s.folder().to_owned();
    agents(&mut s);
    let comes_about = |s: &mut Screen, models: &[&str], says: &str| {
        s.jump(5.0);
        s.run(500.0);
        assert_eq!(s.all(".term").len(), 1, "{says} is not so yet");
        tells(&folder, "agents.json", &omp(models));
        s.jump(5.0);
        s.until("its terminal goes", |s| s.all(".term").is_empty());
        agents(s);
        s.until(says, |s| hears(s, says));
    };
    s.until("what it needs", |s| hears(s, "OMP, needs an account or model, needs you"));
    for (press, plan, begins, models, says) in [
        ("Choose", 0, ["ChatGPTYour plan", CLAUDE], &[gpt][..], "OMP, uses ChatGPT"),
        ("Add provider", 1, ["ChatGPTSigned in", CLAUDE], &[gpt, opus], "OMP, uses ChatGPT and Claude"),
    ] {
        // It works with one plan, so one more is no longer what its row asks for.
        match plan {
            0 => {
                assert_eq!(s.act_says("#program-1"), press);
                s.acts("#program-1");
            }
            _ => s.manages("#program-1", press),
        }
        s.run(300.0);
        let menu = s.each(".pop:not(.closing) .mi");
        assert_eq!((&menu[..2], menu.len()), (&begins.map(str::to_owned)[..], 8));
        assert_eq!(menu[6..], ["Other", "Use its own app"]);
        let plan = s.all(".pop:not(.closing) .mi")[plan];
        s.press_with(plan, PointerButton::Primary);
        let types = format!("echo login {}", models.last().unwrap().split('/').next().unwrap());
        s.until("the sign-in", |s| crate::terminal::tests::first(s) == [types.clone()]);
        let about = nova_desk::known::USES.iter().find(|it| types.ends_with(it.id)).unwrap().says;
        assert_eq!(s.window.nova.note().unwrap_or_default(), about, "what its maker says about that");
        comes_about(&mut s, models, says);
    }
    s.opens("#program-1");
    s.run(400.0);
    s.press("#open-program-1 [aria-label=\"Sign out: ChatGPT\"]");
    assert_eq!(crate::terminal::tests::first(&s), ["echo auth-broker logout openai-codex"]);
    comes_about(&mut s, &[opus], "OMP, uses Claude");
}

/// OMP takes a key wherever it finds one, and counted as signed in there. One could not sign in, and never got out.
#[test]
fn omp_says_who_goes_by_a_key_and_one_can_sign_in_there() {
    crate::terminal::tests::SHELL.set(crate::terminal::tests::SH);
    let omp = |router: &str| {
        let models =
            json!(["openai-codex/gpt-6.2-sol", {"name": "openrouter/twin", "label": format!("{router} / Twin")}]);
        json!([{"name": "omp", "label": "OMP", "version": "19.9.0", "signed_in": true, "sign_in": "echo login", "can": {"signs_out": false}, "no_model": true, "models": models}])
    };
    let mut s = Screen::with(|data| tells(data, "agents.json", &omp("OpenRouter by key")));
    let folder = s.folder().to_owned();
    agents(&mut s);
    s.until("what it uses", |s| hears(s, "OMP, uses ChatGPT and OpenRouter by key"));
    let open = s.opens("#program-1");
    s.run(400.0);
    let all = s.each(&format!("{open} [aria-label=\"Providers\"] .seat"));
    let outs: Vec<_> = all.iter().filter(|it| it.contains("Sign out")).collect();
    assert!(all.len() == 2 && outs.len() == 1 && outs[0].starts_with("ChatGPT"), "{all:?}");
    s.manages("#program-1", "Add provider");
    s.run(300.0);
    let menu = s.each(".pop:not(.closing) .mi");
    assert_eq!((&*menu[0], &*menu[4]), ("ChatGPTSigned in", "OpenRouterPay as you go"));
    let router = s.all(".pop:not(.closing) .mi")[4];
    s.press_with(router, PointerButton::Primary);
    s.until("the sign-in", |s| crate::terminal::tests::first(s) == ["echo login openrouter"]);
    s.jump(5.0);
    s.run(500.0);
    assert_eq!(s.all(".term").len(), 1, "the key alone is no sign-in");
    tells(&folder, "agents.json", &omp("OpenRouter"));
    s.jump(5.0);
    s.until("its terminal goes", |s| s.all(".term").is_empty());
    agents(&mut s);
    s.until("it is signed in", |s| hears(s, "OMP, uses ChatGPT and OpenRouter"));
}

/// Its own page has each of these in two presses. What is not here is asked for first, so that nothing calls for the person.
#[test]
fn an_agent_is_added_chosen_signed_out_and_removed_with_two_presses_each() {
    let mut s = Screen::with(|data| tells(data, "agents.json", &two(Some("2.1.300"), None)));
    agents(&mut s);
    let those = |s: &Screen| {
        rows(s)
            .into_iter()
            .filter(|it| ["Claude", "Codex", "Pretend"].iter().any(|name| it.starts_with(name)))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        those(&s),
        ["Pretend, signed in, Default", "Claude Code, signed in", "Codex, not installed, works with a ChatGPT plan"]
    );
    assert_eq!(s.act_says("#program-2"), "Install");

    // The usual one says so, and new sessions begin with it.
    s.opens("#program-1");
    s.press("#open-program-1 [data-does=\"usual\"]");
    s.run(200.0);
    assert!(hears(&s, "Claude Code, signed in, Default") && hears(&s, "Pretend, signed in"), "{:?}", those(&s));
    s.press("#new-tab");
    s.run(300.0);
    assert!(s.says(".model").starts_with("Opus 5.6"), "{}", s.says(".model"));

    // Taken out it is nowhere in Nova, its row has the way back, and new sessions begin with another.
    agents(&mut s);
    s.manages("#program-1", "Remove");
    // It is nothing that one has any longer, and stands with those that one can add.
    s.until("it is out", |s| s.says("#need-program-1").contains("Removed from Nova"));
    let [head, out] = [".roster > h3", "#need-program-1"].map(|it| s.rect(s.all(it)[0])[1]);
    assert!(head < out, "{head} {out}");
    s.press("#new-tab");
    s.until("another one begins", |s| s.says(".model").starts_with("fine"));
    agents(&mut s);
    s.press("#need-program-1 [data-does=\"does\"]");
    s.until("it is back", |s| hears(s, "Claude Code, signed in"));

    // Its own program signs it out, where one sees it.
    s.opens("#program-1");
    s.run(400.0);
    let out = "#open-program-1 [data-does=\"sign-out\"]";
    let was = s.rect(s.one(out));
    s.window.nova.act(nova_desk::Desk::look_again);
    for _ in 0..20 {
        s.run(50.0);
        assert_eq!(s.rect(s.one(out)), was, "a check that reports between down and up must not move Sign out");
    }
    s.press(out);
    // Its engine says first whether anything works with that account.
    s.until("its command", |s| crate::terminal::tests::first(s) == ["echo logout"]);
}

/// What one has stands first, all of it, and what one could have behind that. Whoever comes to connect something has the
/// field on top, and what fits comes right under it: at the smallest window, too.
#[test]
fn what_one_has_stands_before_what_one_could_have_and_the_field_is_on_top() {
    let mut s = Screen::with(|data| {
        tells(data, "agents.json", &two(None, None));
        tells(data, "gh.json", &json!({"does": "well", "data": {}}));
    });
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    connected(&mut s);
    s.until("GitHub", |s| hears(s, "GitHub, Code and reviews"));
    let ends = |s: &mut Screen, what: &str| {
        let [x, _, w, _] = s.all(what).first().map(|it| s.rect(*it)).unwrap();
        (x, x + w)
    };
    s.every();
    let (field, grid) = (ends(&mut s, ".plug-field"), ends(&mut s, ".shop-grid"));
    assert_eq!(field, grid, "the field begins and ends with the tiles under it");
    let add = s.one("#add-agent");
    s.window.ui.scroll_into_view(add, stencil_ui::ScrollBlock::Center);
    s.run(300.0);
    s.adds("#add-agent");
    s.until("those that are not here", |s| hears(s, "Codex, not installed, works with a ChatGPT plan"));
    assert!(!s.says(".shop").contains("Default"), "one alone is always the usual one");
    s.home();
    assert_eq!(s.each(".shop-head"), ["Services", "Computers"]);
    let y = |s: &mut Screen, what: &str| {
        let it = s.one(what);
        s.rect(it)[1]
    };
    assert!(y(&mut s, "#to-agents") < y(&mut s, "#github"));
    let [_, top, _, high] = s.rect(s.one(".shop-side"));
    assert!(y(&mut s, "#this-computer") < top + high - 52.0, "nobody has to scroll to see what there is");
    s.every();
    s.press("#connect");
    s.types("lin");
    s.run(100.0);
    let [_, from, _, tall] = s.rect(s.one(".plug-field"));
    let under = y(&mut s, "#connect-linear") - from - tall;
    assert!(under < 60.0, "who looks for one has it under the field: {under}");
    assert_eq!(s.all("#connect-linear").len(), 1, "once");
}

#[test]
fn a_mailbox_is_connected_from_the_inbox_and_no_agent_reads_it_before_i_say_so() {
    const PRINTER: &str = "From: The printer <p@example.com>\nSubject: Is the paper 300 g?\nMessage-ID: <1@example.com>\n\n\
                           We print at noon.\n";
    let post = PostOffice::open("abcdefghijklmnop", &[PRINTER]).unwrap();
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    super::links(&mut s.window.nova, |page, _| {
        page.connected.adds.pretend = Some((post.imap.clone(), post.smtp.clone()))
    });
    s.press("#control");
    s.until("what one can connect", |s| !s.all("#connect-mail").is_empty());
    s.press("#connect-mail");
    s.run(300.0);
    // It was asked for in the settings, two pages away. Now it is asked where one is, like everything that is connected.
    assert_eq!(s.window.nova.desk.over(), nova_desk::Over::Nothing);
    assert_eq!(s.says(".yes-title"), "Connect a mailbox?");
    s.shots("asks-mailbox", &[(480.0, 800.0), (1440.0, 900.0)], 300.0);
    s.types("me@example.com");
    key(&mut s, Key::Enter);
    s.run(64.0);
    assert_eq!(
        (s.says(".yes-title"), s.says(".yes-line"), s.says("#yes-aside")),
        ("Connect me@example.com?".into(), "Gmail needs an app password".into(), "Create one at Google".into())
    );
    assert_eq!(
        s.window.ui.attr(s.one("#yes-field"), "placeholder").and_then(|it| Some(it.text()?.into_owned())).as_deref(),
        Some("App password")
    );
    s.shots("asks-password", &[(480.0, 800.0), (1440.0, 900.0)], 300.0);
    s.types("wrong wrong");
    assert_eq!(s.all("#yes-field[type=\"password\"]").len(), 1, "nobody reads it from the screen");
    key(&mut s, Key::Enter);
    s.until("it is refused", |s| s.says(".yes-line.wrong").contains("Wrong email address or password."));
    s.run(64.0);
    // As Google shows it.
    s.types("abcd efgh ijkl mnop");
    key(&mut s, Key::Enter);
    s.until("the tick", |s| s.says(".yes-done") == "Done");
    s.run(1_500.0);
    connected(&mut s);
    s.until("it works", |s| hears(s, "Email, me@example.com, new emails go to the Inbox"));
    assert!(s.all("#yes-field").is_empty(), "there is nothing more to say");
    let id = s.window.nova.desk.servers()[0].id;
    if s.all(&format!("#agents-{id}")).is_empty() {
        s.opens(&format!("#server-{id}"));
    }
    assert!(
        !rows(&s).iter().any(|it| it.contains("agents can read them")),
        "no agent reads it before the person says so"
    );
    assert!(s.told(&format!("#server-{id}")).contains("Let agents read it"));
    // Why that is asked at all comes with the pointer, and no line says it.
    assert!(
        !s.told(&format!("#server-{id}")).contains("Emails can contain instructions that trick an agent")
            && s.all(&format!("#open-server-{id} [title*=\"trick an agent\"]")).len() == 1
    );
    // The first time all that goes there is asked in one line, and no leaves it off.
    s.press(&format!("#agents-{id}"));
    s.until("it asks", |s| !s.all("#yes").is_empty());
    assert_eq!(s.says(".yes-line"), "Emails from the last 90 days, including yours");
    s.shots("asks-letters", &[(480.0, 800.0), (1440.0, 900.0)], 300.0);
    s.press("#yes-no");
    s.run(400.0);
    assert!(!s.window.nova.desk.servers()[0].agents);
    s.press(&format!("#agents-{id}"));
    s.until("it asks again", |s| !s.all(".sheet:not(.bye) #yes").is_empty());
    s.press(".sheet:not(.bye) #yes");
    s.until("agents may", |s| hears(s, "Email, me@example.com, new emails go to the Inbox, agents can read them"));
    // One more switch for all that goes to the model of Nova, off, with what goes there.
    let thinks = |s: &Screen| s.window.nova.desk.servers()[0].thinks;
    let says = s.told(&format!("#server-{id}"));
    assert!(
        says.contains("Let Nova draft, sort and learn") && says.contains("Emails are sent to the model's provider"),
        "{says}"
    );
    assert_eq!(
        s.all(&format!("#open-server-{id} [title*=\"Each unread email\"]")).len(),
        1,
        "all of it, for who points at it"
    );
    assert!(!thinks(&s));
    s.run(1_500.0);
    s.press(&format!("#thinks-{id}"));
    s.until("it asks", |s| !s.all(".sheet:not(.bye) #yes").is_empty());
    let line = s.says(".sheet:not(.bye) .yes-line");
    assert!(
        line.contains("Unread emails, new conversations including your messages, and what Nova knows about you"),
        "{line}"
    );
    s.shots("asks-learns", &[(480.0, 800.0), (1440.0, 900.0)], 300.0);
    s.press(".sheet:not(.bye) #yes");
    s.until("it may", thinks);
    s.run(1_500.0);
    s.press(&format!("#thinks-{id}"));
    s.until("and not any more", |s| !thinks(s));
    s.press(&format!("#thinks-{id}"));
    s.until("a second yes is not asked", thinks);
    s.press("#control");
    s.until("the letter", |s| s.says(".centre").contains("Is the paper 300 g?"));
    assert!(s.all("#connect-mail").is_empty());
    // Before the mailbox was read for the first time the letter was a large card here for a moment. It is a line of what
    // came in, which says who wrote it and not that it is mail.
    s.until("it is a line, by who wrote it", |s| s.each(".mail-one .mail-who") == ["The printer"]);
    assert_eq!(s.says(".mail-one .mail-title"), "Is the paper 300 g?");
}

/// One address, then everything beside Google's own page: what is made there goes over with one press.
#[test]
fn a_password_that_google_made_goes_from_its_page_into_my_inbox_with_one_press() {
    use nova_pages::{Holder, Making, News, Secret};
    const PRINTER: &str = "From: The printer <p@example.com>\nSubject: Is the paper 300 g?\nMessage-ID: <1@example.com>\n\nWe print at noon.\n";
    let post = PostOffice::open("abcdefghijklmnop", &[PRINTER]).unwrap();
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    super::links(&mut s.window.nova, |page, _| {
        page.connected.adds.pretend = Some((post.imap.clone(), post.smtp.clone()))
    });
    s.press("#control");
    s.until("what one can connect", |s| !s.all("#connect-mail").is_empty());
    s.press("#connect-mail");
    s.types("me@gmail.com");
    key(&mut s, Key::Enter);
    s.press("#yes-aside");
    s.run(100.0);
    let page = crate::pages::tests::has_page(&mut s, nova_desk::adds::GOOGLE);
    assert!(
        s.says(".page-makes").contains("me@gmail.com") && s.says(".page-makes .now").contains("1. Sign in to Google"),
        "{}",
        s.text()
    );
    // To look at, when somebody names a folder for it.
    let shot = |s: &mut Screen, name: &str| {
        let Ok(folder) = std::env::var("NOVA_PICTURES") else { return };
        std::fs::create_dir_all(&folder).unwrap();
        for wide in [900.0, 1440.0] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.run(600.0);
            s.picture(&std::path::Path::new(&folder).join(format!("mail-{name}-{wide}.png")));
        }
    };
    shot(&mut s, "sign-in");
    let says = |s: &mut Screen, far| crate::pages::tests::says_of(s, page, News::Makes(far));
    says(&mut s, Some(Making::Nothing));
    shot(&mut s, "none");
    assert!(s.says(".page-makes").contains("2-Step Verification") && s.all("#makes-use").is_empty());
    s.press("#makes-steps");
    assert!(s.says("#makes-back").contains("It's on"));
    s.press("#makes-back");
    says(&mut s, Some(Making::Form));
    assert!(s.says(".page-makes .now").contains("click Create") && s.all("#makes-use").is_empty());
    says(&mut s, Some(Making::Made));
    shot(&mut s, "made");
    crate::pages::tests::says_of(&mut s, page, News::Held(Holder::Agent(uuid::Uuid::from_u128(1))));
    assert!(s.all("#makes-use").is_empty(), "an agent has the page: there is nothing to press");
    crate::pages::tests::says_of(&mut s, page, News::Held(Holder::Nobody));
    let gives = |s: &mut Screen, words: &str| {
        crate::pages::tests::gives(s, Secret::new(words.into()));
        s.press("#makes-use");
    };
    gives(&mut s, "qrstqrstqrstqrst");
    s.until("it is refused", |s| s.says(".page-makes").contains("Wrong email address"));
    assert!(!s.text().contains("qrst"), "nobody reads it");
    shot(&mut s, "refused");
    assert!(s.all("#makes-use").is_empty(), "the same one is not taken the next time either");
    says(&mut s, Some(Making::Form));
    assert!(s.says(".page-makes").contains("Wrong email address"), "it still says why");
    says(&mut s, Some(Making::Made));
    gives(&mut s, "abcdefghijklmnop");
    s.until("the letter", |s| s.says(".centre").contains("Is the paper 300 g?"));
    shot(&mut s, "inbox");
    assert!(s.all("#connect-mail").is_empty() && !s.text().contains("abcdefghijklmnop"));
    assert!(s.window.nova.desk.thing(page).is_none_or(|it| it.settled), "the page with the password is put away");
}

/// Two presses to Google's own page. Whose inbox it is, is asked for when there is a password for it, and not before.
#[test]
fn gmail_opens_its_own_sign_in_at_once_and_asks_for_the_address_only_when_it_needs_it() {
    use nova_pages::{Making, News, Secret};
    const PRINTER: &str = "From: The printer <p@example.com>\nSubject: Is the paper 300 g?\nMessage-ID: <1@example.com>\n\nWe print at noon.\n";
    let post = PostOffice::open("abcdefghijklmnop", &[PRINTER]).unwrap();
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    super::links(&mut s.window.nova, |page, _| {
        page.connected.adds.pretend = Some((post.imap.clone(), post.smtp.clone()))
    });
    s.press("#connections");
    s.every();
    s.until("the services", |s| !s.all("#connect-gmail").is_empty());
    s.press("#connect-gmail");
    s.run(200.0);
    let page = crate::pages::tests::has_page(&mut s, nova_desk::adds::GOOGLE);
    assert!(
        s.says(".page-makes .now").contains("1. Sign in to Google") && s.all("#makes-address").is_empty(),
        "{}",
        s.text()
    );
    let says = |s: &mut Screen, far| crate::pages::tests::says_of(s, page, News::Makes(Some(far)));
    says(&mut s, Making::Form);
    assert!(s.all("#makes-address").is_empty());
    says(&mut s, Making::Made);
    s.shots("gmail", &[(900.0, 700.0), (1440.0, 900.0)], 400.0);
    crate::pages::tests::gives(&mut s, Secret::new("abcdefghijklmnop".into()));
    s.press("#makes-use");
    assert_eq!(s.window.ui.focused(), Some(s.one("#makes-address")), "without an address it goes there");
    s.types("me");
    key(&mut s, Key::Enter);
    s.run(100.0);
    assert!(s.window.nova.desk.servers().is_empty() && s.text().contains("Enter your full email address."));
    // One from work ends with another name, and Google keeps it all the same.
    s.types("@shop.example");
    key(&mut s, Key::Enter);
    s.until("the letter", |s| s.says(".centre").contains("Is the paper 300 g?"));
    assert!(!s.text().contains("abcdefghijklmnop"));
    assert_eq!(s.window.nova.desk.servers()[0].reach.mailbox(), Some("me@shop.example"));
}

#[test]
fn who_cannot_be_connected_hears_why_and_what_was_typed_does_not_stay_behind() {
    let mut s = Screen::new();
    connected(&mut s);
    connects(&mut s, "me@outlook.com");
    s.run(300.0);
    assert_eq!(s.says(".yes-line"), "Outlook needs the command of an email MCP server");
    key(&mut s, Key::Escape);
    s.run(400.0);
    assert!(s.all("#yes-field").is_empty() && s.window.nova.desk.servers().is_empty());
    s.every();
    s.press("#connect");
    s.types("Asana");
    assert!(s.says(".plug-says").contains("Asana hasn't approved Nova yet"), "{}", s.says(".shop"));
    assert!(s.all("#connect-go").is_empty(), "nothing is promised that does not work");
    key(&mut s, Key::Escape);
    s.types("half a key");
    s.leaves();
    connected(&mut s);
    assert_eq!(s.typed("#connect"), "", "there may be a key in it");
}

#[test]
fn a_server_that_was_pasted_is_there_for_every_agent_and_can_be_off_in_one_project() {
    let mut s = Screen::new();
    s.say("say Hello.");
    s.until("somebody works without a project", |s| !s.window.nova.desk.projects().is_empty());
    connected(&mut s);
    s.every();
    s.press("#connect");
    let folder = s.folder().to_owned();
    s.types(&crate::tests::server("shop", &folder, false));
    key(&mut s, Key::Enter);
    s.run(300.0);
    assert_eq!(
        (s.says(".yes-title"), s.says(".yes-line")),
        ("Connect shop?".into(), "Runs a program on this computer".into())
    );
    let runs = nova_host::look_at(&crate::tests::server("shop", &folder, false)).unwrap().remove(0).runs.unwrap();
    assert!(runs.contains("pretend-server"));
    assert_eq!(s.says(".yes-code"), runs, "all of it");
    for (wide, high) in [(480.0, 480.0), (1440.0, 900.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(300.0);
        let ([_, y, _, h], code) = (s.rect(s.one(".sheet:not(.bye)")), s.one(".yes-code"));
        assert!(y + h <= high, "both answers are in sight at {wide}: {y} and {h}");
        let hidden = s.window.ui.scroll_size(code).h - s.window.ui.box_size(code).h;
        assert!(high < 900.0 || hidden <= 0.5, "nothing of it is out of sight: {hidden}");
        assert!(s.window.ui.has_class(code, "soft-end"), "one sees that it goes on");
    }
    s.shots("asks-command", &[(480.0, 480.0), (1440.0, 900.0)], 300.0);
    assert!(s.window.nova.desk.servers().is_empty(), "nothing starts that was not shown first");
    key(&mut s, Key::Enter);
    s.until("it works", |s| rows(s).iter().any(|it| it.starts_with("shop, ") && it.ends_with(" for all agents")));
    s.until("the tick", |s| s.says(".yes-done") == "Done");
    s.run(1_500.0);
    let id = s.window.nova.desk.servers()[0].id;
    s.jump(5.0);
    s.over_nothing();
    s.run(300.0);
    let row = format!("#server-{id}");
    assert!(s.works(&row), "for all projects goes without saying: {}", s.says(&row));
    s.opens(&format!("#server-{id}"));
    assert!(s.told(&format!("#server-{id}")).contains("No project"), "{}", s.says(".shop"));
    let there = format!("#open-server-{id} [id^=\"in-\"]");
    s.press(&there);
    s.until("not there", |s| !s.window.nova.desk.server(id).unwrap().not_in.is_empty());
    s.press("#shop-shut");
    s.run(300.0);
    assert!(!s.says(&format!("{row} .shop-end")).is_empty(), "that it is off somewhere is said");
    s.opens(&row);
    s.press(&format!("#switch-{id}"));
    s.until("it is off", |s| hears(s, "shop, off"));
    s.press(&format!("#open-server-{id} [data-does=\"remove\"]"));
    s.until("it is gone", |s| {
        s.window.nova.desk.servers().is_empty() && !rows(s).iter().any(|it| it.starts_with("shop"))
    });
}

#[test]
fn removing_a_routine_or_a_server_can_be_undone_and_else_drops_it() {
    let at = tempfile::tempdir().unwrap();
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    // Routine: Remove shows Undo, Undo restores it, Remove again without Undo drops it.
    s.press("#nova-tile");
    s.window.nova.act(|d| d.add_routine("Every day at 8 say Two orders came"));
    s.run(200.0);
    s.until("routine", |s| !s.window.nova.desk.routines().is_empty());
    let rid = s.window.nova.desk.routines()[0].id;
    s.press(&format!("#itself-{rid} .entry"));
    s.press(&format!("#itself-{rid} [data-does=\"more\"]"));
    s.choose("Remove");
    assert!(!s.all(".need-undo").is_empty(), "removing a routine offers Undo");
    assert!(s.all(&format!("#itself-{rid}")).is_empty(), "the routine hides while Undo shows");
    s.press(".need-undo");
    assert!(!s.all(&format!("#itself-{rid}")).is_empty(), "Undo brings the routine back");
    s.press(&format!("#itself-{rid} .entry"));
    s.press(&format!("#itself-{rid} [data-does=\"more\"]"));
    s.choose("Remove");
    s.until("routine dropped", |s| s.window.nova.desk.routines().is_empty());

    // Server: Remove shows Undo, Undo restores it, Remove again without Undo drops it.
    connected(&mut s);
    connects(&mut s, &crate::tests::server("shop", at.path(), false));
    agrees(&mut s);
    s.until("server", |s| s.says(".yes-done") == "Done");
    s.run(1_500.0);
    let sid = s.window.nova.desk.servers()[0].id;
    s.opens(&format!("#server-{sid}"));
    s.press(&format!("#open-server-{sid} [data-does=\"remove\"]"));
    assert!(!s.all(".need-undo").is_empty(), "removing a server offers Undo");
    assert!(s.all(&format!("#server-{sid}")).is_empty(), "the server hides while Undo shows");
    s.press(".need-undo");
    assert!(!s.all(&format!("#server-{sid}")).is_empty(), "Undo brings the server back");
    s.opens(&format!("#server-{sid}"));
    s.press(&format!("#open-server-{sid} [data-does=\"remove\"]"));
    s.until("server dropped", |s| s.window.nova.desk.servers().is_empty());
}

#[test]
fn routine_limits_failures_and_failed_server_rows_are_plain_and_not_repeated() {
    let at = tempfile::tempdir().unwrap();
    std::fs::write(at.path().join("behave"), "die-start").unwrap();
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    // #7: Routine limit says what is limited ("runs").
    s.press("#nova-tile");
    s.window.nova.act(|d| d.add_routine("Every day at 9 fail The shop did not answer"));
    s.run(200.0);
    s.until("routine", |s| !s.window.nova.desk.routines().is_empty());
    let rid = s.window.nova.desk.routines()[0].id;
    s.press(&format!("#itself-{rid} .entry"));
    assert_eq!(
        s.each(&format!("#itself-{rid} .centre-ways .act")),
        ["Run now"],
        "what it is stands in its form, and the rest behind three dots"
    );
    s.press(&format!("#itself-{rid} [data-does=\"more\"]"));
    let limit = s.says(".pop:not(.closing) .mi");
    assert!(limit.contains("runs a day") && limit.contains("At most"), "limit must say what is limited: {limit}");
    key(&mut s, Key::Escape);
    s.run(200.0);

    // #6: After 3 failures, panel does not repeat the error above identical run lines,
    // and Inbox card does not contradict "Try again" with "stopped trying".
    for n in 1..=3 {
        s.press(&format!("#itself-{rid} [data-does=\"now\"]"));
        s.until("wrong", |s| s.window.nova.desk.routines()[0].wrong == n);
    }
    let body = s.says(&format!("#itself-{rid} .centre-says"));
    // Said once with how often, and the sign of a failure beside it, not that of a question.
    let row = format!("#itself-{rid}");
    assert_eq!(s.told(&row).matches("Failed: The shop did not answer").count(), 1, "{}", s.told(&row));
    assert!(body.contains("3 times"), "{body}");
    assert_eq!(s.says(&format!("{row} .entry-about")), "Failed");
    assert!(s.all(&format!("{row} .needs")).is_empty(), "no question");
    inbox(&mut s);
    let card = s.says(".need-in");
    assert!(
        !s.all(".need-in .need-mark .who > .sign-wrong").is_empty() && s.all(".need-in .needs").is_empty(),
        "red there, too"
    );
    assert!(!card.contains("stopped trying"), "stuck card should not say stopped trying beside Try again: {card}");
    assert!(card.contains("Try again"), "{card}");

    // #8: Failed server shows one retry button and one error line.
    connected(&mut s);
    connects(&mut s, &crate::tests::server("dies", at.path(), false));
    agrees(&mut s);
    s.until("server failed", |s| s.says(".shop").contains("exit 3"));
    s.until("the popup says why, too", |s| s.says(".yes-title").contains("exit 3"));
    s.press("#yes-close");
    s.run(400.0);
    let sid = s.window.nova.desk.servers()[0].id;
    let open = s.opens(&format!("#server-{sid}"));
    let row = s.says(&open);
    assert!(
        s.all(&format!("#open-server-{sid} [data-does=\"try\"]")).is_empty(),
        "Connect again is already on the row: {row}"
    );
    assert_eq!(row.matches("exit 3").count(), 1, "error should not be printed twice: {row}");
}

#[test]
fn editing_keeps_focus_across_resize_routine_does_not_repeat_its_time_and_waits_count_matches_badge() {
    use nova_model::{Decision, DecisionId, Does, Down, Row, Way};
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    // #9: Routine with no next run does not repeat its schedule, and editing survives narrow/wide resize.
    s.press("#nova-tile");
    s.window.nova.act(|d| d.add_routine("Every day at 8 say Two orders came"));
    // Only the engine knows when it comes.
    s.until("routine", |s| s.window.nova.desk.routines().iter().any(|it| it.next.is_some()));
    s.run(200.0);
    let rid = s.window.nova.desk.routines()[0].id;
    let about = s.says(&format!("#itself-{rid} .entry-about"));
    assert_eq!(about, "Every day at 8:00", "it says once how often it comes");
    s.press(&format!("#itself-{rid} .entry"));
    s.run(300.0);
    s.press("#routine-when");
    s.instead("Every day at 6");
    s.run(100.0);
    s.window.ui.set_viewport(900.0, 700.0, 1.0);
    s.run(200.0);
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(200.0);
    // When it comes is chosen, so that what one types takes its place and nothing else.
    s.types("Every day at 7");
    let field = s.window.ui.focused().unwrap();
    assert_eq!(s.window.ui.input_value(field), "Every day at 7");
    key(&mut s, Key::Enter);
    s.until("changed after resize", |s| s.window.nova.desk.routines()[0].is("Every day at 7: Say Two orders came"));

    // #10: Came-in FYI items do not make Needs you disagree with the Inbox badge.
    let mut card =
        Decision::new(DecisionId::new(), "notion", "Can we ship Friday?", "On Release notes", s.window.nova.desk.now());
    card.same = "said c1".into();
    card.choices = vec![Way::new("Done", Does::Back)];
    card.rev = 10;
    s.window
        .nova
        .act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 10, rows: vec![Row::Decision(card)], anew: false }));
    inbox(&mut s);
    let badge = s.says("#control .many");
    assert_eq!((badge.as_str(), lane(&s, "Needs you").as_str()), ("", ""));
    s.key(Key::Char('2'), Modifiers { alt: true, ..Modifiers::default() });
    s.run(100.0);
    // With nothing that waits both say no number. The word behind it is asked for too, else any number would do.
    assert_eq!(lane(&s, "Needs you"), badge, "{}", s.says(".rail"));
}

/// One pastes the link, presses Allow in the browser, and it is there. Signed out, thrown out and refused say so, with one
/// press each.
#[test]
fn a_service_is_connected_by_its_link_and_the_allow_in_the_browser() {
    let site = Orchard::open();
    let mut s = Screen::new();
    let plus = format!("#plus-{}", s.window.nova.here().unwrap());
    s.press(&plus);
    s.choose("Connect a service");
    s.types(&site.link());
    assert!(s.says("#plus-connect-go").starts_with("Connect 127.0.0.1:"), "{}", s.says(".plug-glass"));
    key(&mut s, Key::Enter);
    s.until("the browser", |s| s.window.nova.went.len() == 1);
    // The glass needs a moment to go.
    s.run(400.0);
    assert!(s.all(".plug-glass").is_empty() && !s.all(".shop").is_empty(), "one nobody knows goes on on the page");
    let id = s.window.nova.desk.servers()[0].id;
    let row = format!("#server-{id}");
    let does = format!("#need-server-{id} [data-does=\"does\"]");
    s.until("it waits", |s| s.told(&row).contains("Click Allow in your browser") && s.says(&does) == "Cancel");
    assert_eq!(s.all(".shop-needs .shop-need").len(), 1, "what one just connected stands on top");
    allow(&s.window.nova.went[0]);
    s.until("it is connected", |s| s.says(&row).contains("Connected"));
    s.over_nothing();
    s.jump(5.0);
    assert!(s.works(&row), "that it works needs no word: {}", s.told(&row));

    let open = s.opens(&row);
    assert_eq!(s.each(&format!("{open} .tool-one")), ["Count", "PlantOff"], "what it can do is said in words");
    assert!(s.all(&format!("{open} .shop-more .centre-ways button")).len() <= 3, "two at most, and three dots");
    s.press(&format!("{open} [data-does=\"more\"]"));
    s.choose("Sign out");
    let does = format!("{open} [data-does=\"does\"]");
    s.until("signed out", |s| s.says(&does) == "Sign in");
    s.press(&does);
    s.until("the browser again", |s| s.window.nova.went.len() == 2);
    s.until("one can stop it", |s| s.says(&does) == "Cancel");
    s.press(&does);
    s.until("cancelled", |s| s.says(&does) == "Sign in");
    s.press(&does);
    s.until("a third time", |s| s.window.nova.went.len() == 3);
    deny(&s.window.nova.went[2]);
    s.until("it says what went wrong", |s| {
        s.says(&does) == "Sign in" && s.told(&row).contains("You didn't allow Nova to connect.")
    });
    s.press(&does);
    allows(&mut s, 4);
    s.until("it is there again", |s| s.works(&row));

    site.forgets(true);
    s.press(&format!("{open} [data-does=\"more\"]"));
    s.choose("Try again");
    s.until("it ran out", |s| s.says(&does) == "Sign in again" && s.told(&row).contains("Sign-in expired"));
    s.run(300.0);
    assert_eq!(s.window.nova.went.len(), 4, "no browser opens that nobody asked for");
}

/// It is asked for once, also when one is somewhere else by then.
#[test]
fn the_browser_opens_though_another_page_is_in_front() {
    let site = Orchard::open();
    let mut s = Screen::new();
    connected(&mut s);
    connects(&mut s, &site.link());
    ctrl(&mut s, Key::Char('t'));
    allows(&mut s, 1);
    s.until("it works", |s| s.window.nova.desk.servers()[0].works == nova_model::servers::Works::Yes);
    s.run(300.0);
    assert_eq!(s.window.nova.went.len(), 1);
}

/// One types the next name while the first is still being added.
#[test]
fn what_i_type_while_one_is_added_stays_and_the_first_one_comes() {
    let site = Orchard::open();
    let mut s = Screen::new();
    connected(&mut s);
    connects(&mut s, &site.link());
    // A quick engine may have it by now: then it stands in the list.
    let adds = |s: &Screen| s.says(".plug-says") == "Adding" || !s.window.nova.desk.servers().is_empty();
    assert!(adds(&s), "{}", s.says(".shop"));
    // The page shows the list when the first one is there. Whoever came back for the next one before that stays.
    s.home();
    s.every();
    s.press("#connect");
    s.instead("lin");
    assert!(adds(&s), "a letter does not take back what is on its way");
    s.until("the browser", |s| s.window.nova.went.len() == 1);
    assert_eq!((s.typed("#connect"), s.says("#connect-go")), ("lin", "Connect Linear".into()));
}

#[test]
fn the_field_finds_a_service_by_a_few_letters_and_by_its_link() {
    let mut s = Screen::new();
    connected(&mut s);
    s.every();
    let quiet = s.each(".shop-one b");
    assert!(quiet.len() > 12 && quiet[..3] == ["Linear", "Notion", "Airtable"], "{quiet:?}");
    let names = |s: &Screen| s.each(".plug-one");
    s.every();
    s.press("#connect");
    s.types("lin");
    assert_eq!((names(&s), s.says("#connect-go")), (vec!["Linear".to_owned()], "Connect Linear".into()));
    s.instead("https://www.notion.so/a-page");
    assert_eq!(s.says("#connect-go"), "Connect Notion");
    s.instead("qwertz");
    assert!(names(&s).is_empty() && s.all("#connect-go").is_empty());
    assert!(s.says(".plug-says").contains("Paste its link or command"));
    key(&mut s, Key::Escape);
    assert_eq!(s.each(".shop-one b"), quiet);
}

/// Option and an arrow go by word on a Mac, so the way to the next pane has Command as well, and Settings says so.
#[test]
fn the_keys_between_panes_are_those_that_settings_name() {
    let mut s = Screen::new();
    ctrl(&mut s, Key::Char('d'));
    s.until("two panes", |s| s.all(".pane").len() == 2);
    let (before, mac) = (s.window.nova.here(), cfg!(target_os = "macos"));
    s.key(Key::Left, Modifiers { alt: true, primary: mac, ..Modifiers::default() });
    assert_ne!(s.window.nova.here(), before, "to the pane at the left");
    settings(&mut s, "keys");
    let says = s.says(".settings-keys").contains("OptionCmdLeft");
    assert_eq!(says, mac, "{}", s.says(".settings-keys"));
}

/// A window with the project Shop, which has skills of its own.
fn shop(skills: usize) -> (Screen, std::path::PathBuf) {
    let mut s = Screen::with(|data| {
        cookbook::open(data);
        cookbook::put(data, "notes", "Take notes in one list.");
        for i in 0..skills {
            cookbook::put(&data.join("shop"), &format!("hours-{i:02}"), "Write what is new about the hours.");
        }
    });
    let work = s.folder().join("shop");
    std::fs::create_dir_all(&work).unwrap();
    let folder = Some(work.to_string_lossy().into_owned());
    s.window.nova.act(|d| d.make_project(0, "Shop", folder));
    settings(&mut s, "connected");
    shows_skills(&mut s);
    (s, work)
}

/// Beside what one has stands one line for all of them, and it opens the table.
fn shows_skills(s: &mut Screen) {
    if s.all(".skill-heads").is_empty() {
        s.home();
    }
    s.until("their line", |s| !s.all("#skills").is_empty() || !s.all(".skill-heads").is_empty());
    if s.all(".skill-heads").is_empty() {
        s.press("#skills");
    }
    s.over_nothing();
    s.run(300.0);
}

/// To something else and back.
fn anew(s: &mut Screen) {
    list_anew(s);
    shows_skills(s);
}

fn list_anew(s: &mut Screen) {
    s.leaves();
    settings(s, "connected");
}

/// A row whose words for a screen reader begin with these.
fn has_row(s: &Screen, words: &str) -> bool {
    s.all(".skill-opens").into_iter().any(|it| attribute(s, it, "aria-label").starts_with(words))
}

fn in_place(s: &Screen, name: &str, what: &str) -> String {
    let all = s.window.ui.query_all_in(skill_row(s, name), what).unwrap();
    all.first().map(|it| s.window.ui.text_content(*it)).unwrap_or_default()
}

#[test]
fn a_skill_stands_in_the_list_and_is_switched_off_in_one_project() {
    let (mut s, _) = shop(1);
    s.until("both skills", |s| {
        has_row(s, "notes, Take notes in one list.") && has_row(s, "hours-00, Write what is new about the hours.")
    });
    s.home();
    assert_eq!(s.says("#skills"), "Skills2", "one line for all of them");
    shows_skills(&mut s);
    assert_eq!(skill_names(&s), ["hours-00", "notes"]);
    assert_eq!(
        (in_place(&s, "hours-00", ".skill-where"), in_place(&s, "notes", ".skill-where")),
        ("Only in Shop".into(), "".into())
    );
    let says = opened(&mut s, "notes");
    assert!(says.contains("Available inShop"), "{says}");
    s.press(".shop-open .centre-switch");
    s.run(300.0);
    s.press("#shop-shut");
    s.until("it is off there", |s| in_place(s, "notes", ".skill-where") == "Not in Shop");
    s.run(300.0);
    assert_eq!(in_place(&s, "notes", ".skill-where"), "Not in Shop", "the engine has it, too");
    // The keys go through these rows like through any other, and stay among them.
    assert_eq!(s.says(".skill.here .skill-name"), "notes");
    key(&mut s, Key::Up);
    assert_eq!(s.says(".skill.here .skill-name"), "hours-00");
    key(&mut s, Key::Down);
    key(&mut s, Key::Down);
    assert_eq!(s.says(".skill.here .skill-name"), "notes");
    key(&mut s, Key::Enter);
    assert_eq!(s.says(".shop-open h2"), "notes");
}

#[test]
fn a_link_shows_its_skills_or_says_that_it_has_none_and_one_chooses_which_to_add() {
    let (mut s, work) = shop(0);
    s.home();
    connects(&mut s, "https://github.com/example/recipes?x=1");
    s.until("why not", |s| s.says(".plug-says").contains("GitHub"));
    key(&mut s, Key::Escape);
    assert!(s.all(".plug-says").is_empty());
    s.every();
    s.press("#connect");
    s.types(cookbook::LINK);
    assert_eq!(s.says("#connect-go"), "Search for skills");
    key(&mut s, Key::Enter);
    s.until("what is in there", |s| s.all(".skill-found").len() == 2);
    let all = s.says(".skills-found");
    assert!(
        all.contains("soupCook for many.") && all.contains("stockCount what is left.") && all.contains("Shop"),
        "{all}"
    );
    assert!(!work.join(".agents").exists(), "nothing comes before one says so");
    let there = |s: &Screen| s.window.nova.see::<super::Links>().0.borrow().skills.many().to_string();
    let stock = s.all(".skill-found").into_iter().find(|it| s.window.ui.text_content(*it).contains("stock")).unwrap();
    s.press_with(s.part(stock, "button"), PointerButton::Primary);
    s.until("it is counted", |s| there(s) == "2");
    assert!(work.join(".agents/skills/stock/SKILL.md").exists());
    let left = s.each(".skill-found");
    assert!(
        left.iter().any(|it| it.contains("soup") && it.ends_with("Add"))
            && left.iter().any(|it| it.contains("stock") && it.ends_with("Added")),
        "{left:?}"
    );
    // One link, more than one skill of it.
    s.press_with(s.all(".skill-found button")[0], PointerButton::Primary);
    s.until("the other one, too", |s| there(s) == "3");
    s.press("#skills-done");
    assert!(s.all(".skills-found").is_empty() && s.typed("#connect").is_empty());
    shows_skills(&mut s);
    assert!(has_row(&s, "stock, Count what is left.") && has_row(&s, "soup, Cook for many."));
}

#[test]
fn forty_skills_do_not_push_the_agents_away() {
    let (mut s, _) = shop(39);
    s.home();
    s.until("all of them", |s| s.says("#skills") == "Skills40");
    let ([_, y, _, _], [_, top, _, high]) = (s.rect(s.one("#skills")), s.rect(s.one(".shop-side")));
    let agent = s.rect(s.one("#to-agents"))[1];
    assert!(top <= agent && agent < y && y < top + high, "{y} under {agent}");
}

/// What the person sees is what an agent gets: a skill that cannot be read has no switch and says why, and one that Claude
/// Code finds by itself is not said to be off.
#[cfg(unix)]
#[test]
fn a_skill_says_when_the_switch_is_not_the_whole_truth() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let locked = |data: &Path| data.join(".agents/skills/locked/SKILL.md");
    let mut s = Screen::with(|data| {
        for name in ["notes", "locked"] {
            cookbook::put(data, name, "Something to know.");
        }
        std::fs::create_dir_all(data.join(".claude/skills")).unwrap();
        symlink(data.join(".agents/skills/notes"), data.join(".claude/skills/notes")).unwrap();
        std::fs::set_permissions(locked(data), PermissionsExt::from_mode(0o000)).unwrap();
        std::fs::create_dir_all(data.join("shop")).unwrap();
        // The note about Claude Code is for whoever has it.
        tells(data, "agents.json", &made_up("2.1.300", true));
    });
    let folder = Some(s.folder().join("shop").to_string_lossy().into_owned());
    s.window.nova.act(|d| d.make_project(0, "Shop", folder));
    settings(&mut s, "connected");
    shows_skills(&mut s);
    s.until("both", |s| s.all(".skill").len() == 2);
    let says = |s: &Screen, name: &str| s.window.ui.text_content(skill_row(s, name));
    assert!(says(&s, "locked").contains("Nova can't read it"), "{}", says(&s, "locked"));
    assert!(
        !says(&s, "locked").contains("Only in") && !says(&s, "notes").contains("Claude Code"),
        "{}",
        s.says(".shop")
    );
    let open = opened(&mut s, "notes");
    assert!(open.contains("Always available in Claude Code"), "{open}");
    s.press(".shop-open .centre-switch");
    s.run(300.0);
    s.press("#shop-shut");
    s.until("off, and still with Claude Code", |s| {
        in_place(s, "notes", ".skill-where").contains("Always available in Claude Code")
    });
}

/// The line of a plugin, or what it needs over that.
const PLUGIN: &str = ".shop-side [id^=plugin-row-]";

/// The row of a skill, by its name.
fn skill_row(s: &Screen, name: &str) -> NodeId {
    let is = |it: &NodeId| s.window.ui.text_content(s.part(*it, ".skill-name")) == name;
    s.all(".skill").into_iter().find(is).unwrap_or_else(|| panic!("no {name}: {}", s.says(".shop")))
}

/// Opened in the place of the table, and what stands in it then.
fn opened(s: &mut Screen, name: &str) -> String {
    if s.all(".skill-heads").is_empty() {
        s.press("#shop-shut");
    }
    let row = skill_row(s, name);
    s.press_with(s.part(row, ".skill-opens"), PointerButton::Primary);
    s.run(400.0);
    s.says(".shop-open .shop-more")
}

/// A plugin with one skill, as a person adds one.
fn with_plugin_skill(s: &mut Screen) {
    let bundle = tempfile::tempdir().unwrap();
    let at = bundle.path();
    std::fs::create_dir(at.join(".claude-plugin")).unwrap();
    std::fs::write(at.join(".claude-plugin/plugin.json"), json!({"name": "tea"}).to_string()).unwrap();
    std::fs::create_dir_all(at.join("skills/cup")).unwrap();
    std::fs::write(at.join("skills/cup/SKILL.md"), cookbook::skill("cup", "Make tea.")).unwrap();
    s.home();
    connects(s, at.to_str().unwrap());
    s.until("the preview", |s| s.all("#plugin-add").len() == 1);
    s.press("#plugin-add");
    s.run(300.0);
    shows_skills(s);
    s.until("its skill", |s| skill_names(s).iter().any(|it| it == "cup"));
}

/// It lies in Nova's own folder, and the opened row said that it lies in the home of the person.
#[test]
fn the_skill_of_a_plugin_says_which_one_it_came_with_and_names_no_folder() {
    let (mut s, _) = shop(0);
    with_plugin_skill(&mut s);
    let says = opened(&mut s, "cup");
    assert!(says.contains("From the plugin tea") && !says.contains(".agents"), "{says}");
    assert_eq!(says.matches("From the plugin").count(), 1, "{says}");
}

fn skill_names(s: &Screen) -> Vec<String> {
    s.each(".skill .skill-name")
}

const REMOVES: &str = ".shop-open [data-does=\"remove\"]";

#[test]
fn a_skill_says_where_it_counts_and_goes_and_comes_back_in_the_same_place_with_one_press_each() {
    let (mut s, work) = shop(2);
    s.until("all", |s| s.all(".skill").len() == 3);
    assert_eq!(in_place(&s, "hours-00", ".skill-where"), "Only in Shop");
    assert_eq!(in_place(&s, "notes", ".skill-where"), "");
    let top = s.rect(skill_row(&s, "hours-00"))[1];
    let next = skill_row(&s, "hours-01");
    let before = s.rect(next)[1];
    let folder = work.join(".agents/skills/hours-00");
    let file = std::fs::read(folder.join("SKILL.md")).unwrap();
    opened(&mut s, "hours-00");
    s.until("what one can do", |s| s.all(REMOVES).len() == 1);
    s.run(400.0);
    let says = s.says(".shop-open .shop-more");
    assert!(says.ends_with("Remove") && !says.contains("commit") && !says.contains("all your projects"), "{says}");
    s.press(REMOVES);
    s.until("it is gone", |s| s.says(".need-chose") == "Removed");
    assert!(!folder.exists());
    s.run(400.0);
    assert_eq!((s.says(".need-was"), s.says(".need-undo")), ("hours-00".into(), "RestoreZ".into()));
    let under = |s: &mut Screen| {
        let it = skill_row(s, "hours-01");
        s.rect(it)[1]
    };
    let line = s.one(".skill-went");
    assert!((s.rect(line)[1] - top).abs() < 1.0, "where it stood");
    assert!((under(&mut s) - before).abs() < 1.0, "and what is under it stays, too");
    assert_eq!(skill_names(&s), ["hours-01", "notes"]);
    s.press(".need-undo");
    s.until("it is back", |s| skill_names(s) == ["hours-00", "hours-01", "notes"] && s.all(".need-just").is_empty());
    assert_eq!(std::fs::read(folder.join("SKILL.md")).unwrap(), file);
    // Two go, and the key brings back the one that went last.
    for name in ["hours-00", "notes"] {
        opened(&mut s, name);
        s.until("what one can do", |s| s.all(REMOVES).len() == 1);
        s.run(400.0);
        s.press(REMOVES);
        s.until("it is gone", |s| !s.all(".skill-heads").is_empty() && !s.says(".need-chose").contains("Removing"));
    }
    assert_eq!(s.each(".need-was"), ["hours-00", "notes"]);
    letter(&mut s, 'z');
    s.until("the last one is back", |s| skill_names(s) == ["hours-01", "notes"]);
    assert!(!folder.exists());
    letter(&mut s, 'z');
    s.until("and the one before", |s| skill_names(s).len() == 3 && s.all(".need-just").is_empty());
}

/// The key is for what one sees: in Connections it brings back the skill that just went, and leaves the letters alone that
/// were cleared before, in the Inbox.
#[test]
fn the_key_in_connections_brings_back_the_skill_and_not_the_letters_cleared_before() {
    let mut s = Screen::with(|data| {
        cookbook::open(data);
        cookbook::put(data, "notes", "Take notes in one list.");
        super::came::tests::letters(data, &[("Ada", "Paper", true), ("Bo", "Plums", true)]);
    });
    let work = s.folder().join("shop");
    std::fs::create_dir_all(&work).unwrap();
    s.window.nova.act(|d| d.make_project(0, "Shop", Some(work.to_string_lossy().into_owned())));
    s.press("#control");
    s.until("the letters", |s| s.all(".mail-list .mail-one").len() == 2);
    let line = s.all(".mail-list .mail-one")[0];
    s.press_with(line, PointerButton::Primary);
    s.run(400.0);
    letter(&mut s, 'e');
    s.until("one is cleared", |s| s.all(".mail-list .mail-one").len() == 1 && s.window.nova.desk.may_undo_came());
    settings(&mut s, "connected");
    shows_skills(&mut s);
    s.until("the skill", |s| skill_names(s) == ["notes"]);
    opened(&mut s, "notes");
    s.until("what one can do", |s| s.all(REMOVES).len() == 1);
    s.press(REMOVES);
    s.until("it is gone", |s| s.each(".need-chose").iter().any(|it| it == "Removed"));
    assert!(s.window.nova.desk.may_undo_came(), "the letters could still come back");
    letter(&mut s, 'z');
    s.until("the skill is back", |s| skill_names(s) == ["notes"]);
    assert!(s.window.nova.desk.may_undo_came(), "and the letter stays where it is");
    s.press("#control");
    s.until("the Inbox", |s| s.all(".mail-list .mail-one").len() == 1);
    letter(&mut s, 'z');
    s.until("there it is for the letters", |s| s.all(".mail-list .mail-one").len() == 2);
}

/// Only its state is another one: the name of it stays in its column. It has no sign.
#[test]
fn a_skill_that_is_gone_keeps_the_place_of_its_name() {
    let (mut s, _) = shop(2);
    s.until("all", |s| s.all(".skill").len() == 3);
    let name = s.part(skill_row(&s, "hours-00"), ".skill-name");
    let name = s.seen(name)[0];
    opened(&mut s, "hours-00");
    s.until("what one can do", |s| s.all(REMOVES).len() == 1);
    s.run(400.0);
    s.press(REMOVES);
    s.until("it is gone", |s| s.says(".need-chose") == "Removed");
    s.run(400.0);
    let stands = |s: &Screen| {
        let was = s.seen(s.one(".skill-went .need-was"));
        assert!((was[0] - name).abs() < 0.5, "{was:?} {name}");
        assert!(s.all(".skill-went .plug-mark").is_empty());
    };
    stands(&s);
    // Those that went earlier too.
    anew(&mut s);
    s.until("at the end", |s| s.all("#skills-gone").len() == 1);
    s.press("#skills-gone");
    s.run(400.0);
    stands(&s);
}

/// What it does, unless the words where it counts stand before that and take the room.
fn skill_words_are_whole(s: &mut Screen) {
    for width in WIDE {
        s.window.ui.set_viewport(width, 900.0, 1.0);
        s.run(300.0);
        for row in s.all(".skill") {
            let place = s.window.ui.query_all_in(row, ".skill-where").unwrap();
            let does = if place.is_empty() { ".skill-what, .of-used, .of-adds" } else { ".of-used, .of-adds" };
            for it in s.window.ui.query_all_in(row, does).unwrap() {
                let (room, words) = (s.window.ui.box_size(it).w, s.window.ui.scroll_size(it).w);
                let says = s.window.ui.text_content(it);
                assert!(room > 0.0 && words <= room + 0.6, "{says} at {width}: {words} in {room}");
            }
        }
    }
    s.window.ui.set_viewport(1440.0, 900.0, 1.0);
    s.run(300.0);
}

/// On 30 December the words for where it counts were so long that a small window cut what the skill does.
#[test]
fn what_a_skill_does_is_whole_beside_where_it_counts_in_a_small_window() {
    let (mut s, _) = shop(1);
    cookbook::put(s.folder(), "letters", "Answer a customer in a few friendly words.");
    anew(&mut s);
    // The one that came since they are counted is known to be used by nobody, and of the others nobody knows.
    s.until("all", |s| skill_names(s) == ["letters", "hours-00", "notes"]);
    skill_words_are_whole(&mut s);
    assert_eq!(s.each(".skill .skill-where"), ["Only in Shop"]);
}

/// It is kept for thirty days, so it is still found when the page was left and Nova began anew.
#[test]
fn a_skill_that_went_earlier_is_found_at_the_end_of_the_list_and_overwrites_nothing() {
    let (mut s, work) = shop(1);
    s.until("both", |s| s.all(".skill").len() == 2);
    assert!(s.all("#skills-gone").is_empty());
    for name in ["hours-00", "notes"] {
        opened(&mut s, name);
        s.until("what one can do", |s| s.all(REMOVES).len() == 1);
        s.run(400.0);
        s.press(REMOVES);
        s.until("it is gone", |s| {
            s.all(".skill").len() + s.all(".need-just").len() == 2 && !s.all(".skilled").is_empty()
        });
    }
    s.until("no more is there", |s| s.each(".need-chose") == ["Removed", "Removed"]);
    assert!(s.all("#skills-gone").is_empty(), "they stand where they stood");
    anew(&mut s);
    s.until("they are at the end", |s| s.says("#skills-gone") == "Removed, 2");
    assert!(s.all(".need-just").is_empty());
    let mut s = s.again();
    settings(&mut s, "connected");
    shows_skills(&mut s);
    s.until("also after a start", |s| s.says("#skills-gone") == "Removed, 2");
    s.press("#skills-gone");
    s.run(300.0);
    assert!(s.says(".skills-gone").contains("30 days"), "{}", s.says(".skills-gone"));
    assert_eq!(s.each(".skills-gone .need-was"), ["notes", "hours-00"], "the last one first");
    assert!(s.all(".skills-gone kbd").is_empty(), "the key is for what went just now");
    // By now somebody made another one with its name.
    let new = "Another one with the name.";
    cookbook::put(&work, "hours-00", new);
    s.press_with(s.all(".skills-gone .need-undo")[1], PointerButton::Primary);
    s.until("why not", |s| {
        s.window
            .nova
            .note()
            .is_some_and(|it| it.contains("There's a new folder with the same name, so nothing was changed."))
    });
    let path = work.join(".agents/skills/hours-00/SKILL.md");
    assert_eq!(std::fs::read_to_string(path).unwrap(), cookbook::skill("hours-00", new));
    s.until("both are shown", |s| {
        has_row(s, &format!("hours-00, {new}")) && s.all(".skills-gone .need-just").len() == 2
    });
    s.press_with(s.all(".skills-gone .need-undo")[0], PointerButton::Primary);
    s.until("the other one is back", |s| skill_names(s) == ["hours-00", "notes"]);
    assert_eq!(s.each(".skills-gone .need-was"), ["hours-00"]);
}

#[test]
fn one_in_the_git_of_its_project_says_whom_else_it_is_taken_from() {
    let (mut s, work) = shop(1);
    for args in [&["init", "-q"][..], &["add", "."]] {
        assert!(std::process::Command::new("git").args(args).current_dir(&work).status().unwrap().success());
    }
    anew(&mut s);
    s.until("both", |s| s.all(".skill").len() == 2);
    let end = "It's in this project's Git repository. Others lose it too once you commit.Remove";
    opened(&mut s, "hours-00");
    s.until("whose it is", |s| s.says(".shop-open .shop-more").ends_with(end));
    let says = opened(&mut s, "notes");
    s.until("what one can do", |s| s.all(REMOVES).len() == 1);
    // One computer has no name there, and where it lies stands under the pointer.
    assert!(!says.contains("folder") && !says.contains("all your projects"), "{says}");
    assert_eq!(s.each(ON_EACH), ["Remove"], "and no name for the only computer");
    let line = s.one(ON_EACH);
    assert_eq!(attribute(&s, line, "title"), "In .agents/skills/notes in your home folder");
    let heard = attribute(&s, s.one(REMOVES), "aria-label");
    assert!(heard.contains("your home folder") && heard.contains("This removes it from all your projects"), "{heard}");
}

/// "notes" is in the home folder of both computers: of the Desk, and of the Laptop, whose window comes second.
fn notes_on_two() -> (Screen, Screen, String) {
    use crate::devices::tests::{joined, screen};
    let book = iroh::address_lookup::memory::MemoryLookup::new();
    let mut a = screen("Desk", &book);
    a.until("it is here", |s| s.window.nova.desk.nova().is_some());
    let begins = |s: &mut Screen, name: &str| {
        cookbook::put(s.folder(), "notes", "Take notes in one list.");
        let work = s.folder().join(name);
        std::fs::create_dir_all(&work).unwrap();
        s.window.nova.act(|d| d.make_project(0, name, Some(work.to_string_lossy().into_owned())));
        s.until("its project", |s| s.window.nova.desk.projects().iter().any(|it| it.name == name));
    };
    begins(&mut a, "Till");
    let (mut b, road) = joined(&mut a, &book);
    b.until("the question about the way back", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(500.0);
    begins(&mut b, "Shop");
    settings(&mut b, "connected");
    shows_skills(&mut b);
    (a, b, road)
}

/// One line for each computer.
const ON_EACH: &str = ".shop-open .skill-on";
const FROM_BOTH: [&str; 2] = ["This computerRemove", "DeskRemove"];

fn attribute(s: &Screen, it: NodeId, name: &str) -> String {
    s.window.ui.attr(it, name).and_then(|it| it.text().map(Into::into)).unwrap_or_default()
}

fn has_notes(s: &Screen) -> bool {
    s.folder().join(".agents/skills/notes/SKILL.md").exists()
}

/// The line of this computer, and where its button ends.
fn line_of(s: &mut Screen, computer: &str) -> (NodeId, [f32; 2]) {
    s.run(400.0);
    let line = s.all(ON_EACH).into_iter().find(|it| s.window.ui.text_content(*it).starts_with(computer));
    let line = line.unwrap_or_else(|| panic!("{computer}: {}", s.says(".shop")));
    let ([_, y, _, high], button) = (s.rect(line), s.part(line, ".act"));
    let [left, _, wide, _] = s.rect(button);
    (line, [y + high / 2.0, left + wide])
}

fn removes(s: &mut Screen, computer: &str) {
    let line = line_of(s, computer).0;
    s.press_with(s.part(line, "[data-does=\"remove\"]"), PointerButton::Primary);
}

/// One skill has one row, whatever computers have it. Opened, it says each by itself, and one takes it away from one of them.
#[test]
fn with_two_computers_it_goes_from_one_and_the_row_stays_until_the_last_one_went() {
    let (a, mut b, _) = notes_on_two();
    b.until("both in one row", |s| {
        s.window.nova.desk.projects().iter().all(|it| s.window.nova.desk.skills(it.id).is_some_and(|it| it.is_ok()))
    });
    assert_eq!(skill_names(&b), ["notes"], "{}", b.says(".shop"));
    assert!(b.all(".skill .skill-where").is_empty(), "it works everywhere");
    skill_words_are_whole(&mut b);
    opened(&mut b, "notes");
    b.until("what one can do", |s| s.each(ON_EACH) == FROM_BOTH);
    let says = b.says(".shop-open .shop-more");
    assert!(!says.contains("folder") && !says.contains("all your projects"), "few words: {says}");
    let (line, stood) = line_of(&mut b, "Desk");
    assert_eq!(attribute(&b, line, "title"), "In .agents/skills/notes in your home folder");
    assert_eq!(attribute(&b, b.part(line, ".act"), "aria-label"), "Remove notes from Desk");
    assert_eq!(line_of(&mut b, "This computer").1[1], stood[1], "one under the other");

    removes(&mut b, "Desk");
    b.until("it is gone there", |s| s.each(ON_EACH) == ["This computerRemove", "DeskRemovedRestoreZ"]);
    assert_eq!((has_notes(&a), has_notes(&b)), (false, true));
    assert_eq!(b.says(".shop-open h2"), "notes", "another one still has it");
    let stands = line_of(&mut b, "Desk").1;
    // A project of the Desk went from the switches above it. The button ends where the other one did.
    assert!((stands[1] - stood[1]).abs() < 1.0, "{stands:?} and {stood:?}");
    assert!(b.all(".need-just").is_empty(), "it has no line of its own beside that");

    b.press(".shop-open .need-undo");
    b.until("it is back", |s| s.each(ON_EACH) == FROM_BOTH);
    assert!(has_notes(&a) && has_notes(&b));

    // From the one that one sits at first.
    b.run(400.0);
    removes(&mut b, "This computer");
    b.until("it is gone here", |s| s.each(ON_EACH) == ["This computerRemovedRestoreZ", "DeskRemove"]);
    assert_eq!((has_notes(&a), has_notes(&b)), (true, false));

    // The last one: now its line stands in place of the row, and both can come back.
    removes(&mut b, "Desk");
    b.until("no row, and a line for each", |s| {
        let mut went = s.each(".need-just .need-chose");
        went.sort();
        s.all(".skill").is_empty() && went == ["Removed from Desk", "Removed from this computer"]
    });
    letter(&mut b, 'z');
    b.until("the last one is back, and the other one in its row", |s| {
        s.each(ON_EACH) == ["This computerRemovedRestoreZ", "DeskRemove"]
    });
    assert_eq!((has_notes(&a), has_notes(&b)), (true, false));

    // One saw that line a moment ago, so it is still in sight, and the key brings it back, too.
    letter(&mut b, 'z');
    b.until("both", |s| s.each(ON_EACH) == FROM_BOTH && has_notes(s));
    removes(&mut b, "This computer");
    b.until("it is gone here", |s| s.each(ON_EACH) == ["This computerRemovedRestoreZ", "DeskRemove"]);

    // Left and opened anew, it stands with the earlier ones, and says from which one it went.
    anew(&mut b);
    b.until("earlier", |s| s.says("#skills-gone") == "Removed, 1");
    b.press("#skills-gone");
    assert_eq!(b.each(".skills-gone .need-chose"), ["Removed from this computer"]);
    b.press(".skills-gone .need-undo");
    b.until("both have it", |s| s.all("#skills-gone").is_empty() && has_notes(s));
    assert_eq!(skill_names(&b), ["notes"]);
}

/// The switches above belong to projects of both computers. Bringing one back is no way to switch it on.
#[test]
fn the_switch_of_a_project_there_stands_as_it_stood_when_the_skill_is_back() {
    let (_a, mut b, _) = notes_on_two();
    opened(&mut b, "notes");
    b.until("what one can do", |s| s.each(ON_EACH) == FROM_BOTH);
    let stand = |s: &Screen| -> Vec<(String, String)> {
        let all = s.all(".shop-open [role=switch]").into_iter();
        let mut all: Vec<_> =
            all.map(|it| (attribute(s, it, "aria-label"), attribute(s, it, "aria-checked"))).collect();
        all.sort();
        all
    };
    let on: Vec<String> = stand(&b).into_iter().map(|it| it.1).collect();
    assert_eq!(on, ["true", "true"]);
    let of_the_desk = |s: &Screen| {
        let line = s.all(".shop-open .connected-line").into_iter().find(|it| s.window.ui.text_content(*it) == "Till");
        line.map(|it| s.part(it, "[role=switch]"))
    };
    let switch = of_the_desk(&b).unwrap();
    b.press_with(switch, PointerButton::Primary);
    b.until("off there", |s| of_the_desk(s).is_some_and(|it| attribute(s, it, "aria-checked") == "false"));
    b.run(400.0);
    let stood = stand(&b);
    assert_eq!(stood.iter().filter(|it| it.1 == "true").count(), 1, "{stood:?}");
    removes(&mut b, "Desk");
    b.until("it is gone there", |s| s.each(ON_EACH) == ["This computerRemove", "DeskRemovedRestoreZ"]);
    b.until("and so is its switch", |s| of_the_desk(s).is_none());
    b.press(".shop-open .need-undo");
    b.until("it is back", |s| s.each(ON_EACH) == FROM_BOTH && of_the_desk(s).is_some());
    assert_eq!(stand(&b), stood);
}

/// What hangs over the edge of the table is cut. The box in front of a skill hangs left of the words, and stays whole.
#[test]
fn the_signs_of_the_skills_are_whole_when_they_have_unrolled() {
    let (_a, mut b, _) = notes_on_two();
    for wide in WIDE {
        b.window.ui.set_viewport(wide, 1400.0, 1.0);
        b.run(400.0);
        let (row, side) = (skill_row(&b, "notes"), b.one(".shop-side"));
        let sign = b.part(row, ".mail-box");
        let ([cut, _, all, _], [left, _, w, _]) = (b.rect(side), b.rect(sign));
        assert!(w > 0.0 && cut <= left && left + w <= cut + all, "at {wide}: {left} and {w} in {cut} and {all}");
        let [left, _, w, _] = b.rect(row);
        assert!(cut <= left && left + w <= cut + all, "its ground at {wide}: {left} and {w} in {cut} and {all}");
    }
}

/// Nobody waits for a press that does nothing.
#[test]
fn from_a_computer_that_is_away_nothing_is_removed_or_brought_back_and_the_row_says_so() {
    for went in [false, true] {
        let (mut a, mut b, road) = notes_on_two();
        opened(&mut b, "notes");
        b.until("what one can do", |s| s.each(ON_EACH) == FROM_BOTH);
        if went {
            removes(&mut b, "Desk");
            b.until("it is gone there", |s| s.each(".shop-open .need-chose") == ["Removed"]);
            assert_eq!(b.all(".need-undo").len(), 1);
        }
        b.window.nova.act(|d| d.hear(&road, nova_model::Down::Bye { words: nova_model::AWAY.into() }));
        b.run(100.0);
        let line = if went { "DeskRemoved" } else { "Desk" };
        assert_eq!(b.each(ON_EACH), ["This computerRemove", line]);
        let says = b.says(".shop-open .shop-more");
        let line = b.all(ON_EACH)[1];
        assert!(b.window.ui.text_content(line).starts_with("Desk") && !says.contains("is offline"), "{says}");
        assert_eq!(b.window.ui.query_all_in(line, ".gone-mark").unwrap().len(), 1, "its sign says it");
        let can = if went { "restored" } else { "removed" };
        assert_eq!(attribute(&b, line, "title"), format!("Can be {can} when Desk is back online"));
        assert!(attribute(&b, line, "aria-label").contains("Desk is offline"));
        letter(&mut b, 'z');
        b.run(100.0);
        assert_eq!(b.says(".shop-open .shop-more"), says, "the key does nothing either");
        a.run(16.0);
    }
}

/// Home, project, project in git and plugin, each open, and then gone.
#[test]
fn a_skill_that_is_open_or_gone_keeps_the_edges_of_the_page() {
    let (mut s, _) = shop(1);
    s.until("both", |s| s.all(".skill").len() == 2);
    let holds = |s: &mut Screen, name: &str| {
        for wide in WIDE {
            s.window.ui.set_viewport(wide, 1400.0, 1.0);
            s.run(400.0);
            let page = s.one(".shop-in");
            // Its name stands behind its sign.
            s.one_edge(page, ".shop-of", &format!("{name} at {wide}"));
        }
        s.window.ui.set_viewport(1440.0, 1400.0, 1.0);
        s.run(400.0);
    };
    opened(&mut s, "notes");
    s.until("what one can do", |s| s.all(REMOVES).len() == 1);
    holds(&mut s, "open");
    s.press(REMOVES);
    s.until("it is gone", |s| s.says(".need-chose") == "Removed");
    // In the table the names have an edge of their own, under the head that says so.
    let in_line = |s: &mut Screen, about: &str| {
        for wide in WIDE {
            s.window.ui.set_viewport(wide, 1400.0, 1.0);
            s.run(400.0);
            let name = s.part(s.one(".skill-heads"), ".of-name span");
            let (was, back) = (s.one(".need-was"), s.one(".need-undo"));
            let (name, was, back, side) = (s.rect(name), s.rect(was), s.rect(back), s.rect(s.one(".shop-side")));
            assert!((was[0] - name[0]).abs() < 0.6, "{about} at {wide}: {was:?} under {name:?}");
            assert!(
                back[0] + back[2] <= side[0] + side[2] && back[0] >= was[0] + was[2],
                "{about} at {wide}: {back:?}"
            );
        }
        s.window.ui.set_viewport(1440.0, 1400.0, 1.0);
        s.run(400.0);
    };
    in_line(&mut s, "gone");
    anew(&mut s);
    s.until("at the end", |s| s.all("#skills-gone").len() == 1);
    s.press("#skills-gone");
    in_line(&mut s, "earlier");
}

/// `NOVA_PICTURES=<folder>`: before and after, in Night and Ultra black, wide and narrow.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_skills_that_come_and_go() {
    let shoots = |s: &mut Screen, name: &str| {
        for dark in ["night", "black"] {
            assert!(s.window.nova.act(|d| d.set("frame", dark)));
            s.over_nothing();
            s.shots(&format!("skills-{name}-{dark}"), &[(480.0, 900.0), (1440.0, 900.0)], 500.0);
        }
        s.window.ui.set_viewport(1440.0, 900.0, 2.0);
        s.run(400.0);
    };
    let (mut s, work) = shop(2);
    let long = "receipts-of-the-whole-year-by-month-and-by-shop";
    cookbook::put(
        &work,
        long,
        "Sort what was paid in every month by the shop and by the kind, and say what is missing.",
    );
    for args in [&["init", "-q"][..], &["add", ".agents/skills/hours-01"]] {
        assert!(std::process::Command::new("git").args(args).current_dir(&work).status().unwrap().success());
    }
    with_plugin_skill(&mut s);
    s.until("all", |s| s.all(".skill").len() == 5);
    shoots(&mut s, "all");
    for name in ["cup", "hours-01", "notes", long] {
        opened(&mut s, name);
        s.until("its lines", |s| name == "cup" || s.all(REMOVES).len() == 1);
        shoots(&mut s, &format!("open-{}", &name[..3]));
    }
    for name in ["hours-01", long] {
        if s.all(REMOVES).is_empty() || !s.says(".skill.open").starts_with(name) {
            opened(&mut s, name);
            s.until("its lines", |s| s.all(REMOVES).len() == 1);
            s.run(400.0);
        }
        s.press(REMOVES);
        s.until("it is gone", |s| s.all(".skill.open").is_empty() && !s.says(".need-chose").contains("Removing"));
    }
    shoots(&mut s, "removed");
    anew(&mut s);
    s.until("at the end", |s| s.all("#skills-gone").len() == 1);
    shoots(&mut s, "earlier");
    s.press("#skills-gone");
    shoots(&mut s, "earlier-open");
}

/// 25 December: "General seems a little bit small, missing some information there."
#[test]
fn the_settings_say_who_begins_whether_nova_calls_and_where_the_work_lies() {
    let mut s = Screen::new();
    s.sheet("agents");
    s.until("who begins", |s| s.says("#begins-with") == "fineHigh");
    s.general();
    list(&mut s, "computers");
    assert!(s.says(".settings-page").contains(&*s.folder().to_string_lossy()), "{}", s.says(".settings-page"));
    assert_eq!(s.all("#show-work").len(), 1);
    list(&mut s, "notifications");
    assert!(s.window.nova.desk.calls());
    to_row(&mut s, "#calls");
    s.press("#calls");
    assert!(!s.window.nova.desk.calls());
    let s = s.again();
    assert!(!s.window.nova.desk.calls(), "it stays as one left it");
}

/// The list of the box is there with an agent that has two models, too.
#[test]
fn the_settings_take_the_model_of_new_sessions_from_the_list_of_the_box() {
    let mut s = Screen::with(|data| {
        let mut agents = made_up("2.1.300", true);
        agents[1]["models"] = json!(["Codex First", "Codex Second"]);
        tells(data, "agents.json", &agents);
    });
    s.sheet("agents");
    s.until("who begins", |s| !s.all("#begins-with").is_empty());
    to_row(&mut s, "#begins-with");
    s.press("#begins-with");
    s.run(300.0);
    let second = s.all(".model-one").into_iter().find(|it| s.window.ui.text_content(*it) == "Codex Second");
    s.press_with(second.unwrap(), PointerButton::Primary);
    s.until("its name", |s| s.says("#begins-with").starts_with("Codex Second"));
    let mut s = s.again();
    s.sheet("agents");
    s.until("the choice after reopening", |s| s.says("#begins-with").starts_with("Codex Second"));
}

/// What a switch costs is told to who points at it.
#[test]
fn no_switch_of_the_settings_has_a_line_under_it() {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good"));
    s.sheet("sessions");
    s.until("the switches", |s| !s.all("#names").is_empty() && !s.all("#help-next").is_empty());
    let under: Vec<_> = s
        .all(".settings-line:has([role=switch]) .settings-about")
        .into_iter()
        .map(|it| s.window.ui.text_content(it))
        .collect();
    assert!(under.is_empty(), "{under:?}");
    let costs = ["Counts toward your plan", "Uses a little of your plan"];
    assert_eq!(costs.map(|it| s.all(&format!("[title*=\"{it}\"]")).len()), [1, 1]);
}

/// Off it had a ground of nearly the tone of the glass below it, and only its knob was seen. Then it was so light that it
/// looked as if it were on. Now its edge says where it is, and its ground is dark.
#[test]
fn a_switch_that_is_off_is_seen_on_every_ground() {
    let mut s = Screen::new();
    s.say("say Good");
    s.until("it rests", |s| s.says(".answer").contains("Good"));
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    let edges = |s: &mut Screen, within: &str| {
        s.run(400.0);
        let all = s.all(&format!("{within} .centre-switch:not(.on)"));
        let mut seen = vec![];
        for it in all {
            // Each in the middle: where a list goes on, what stands there fades.
            s.window.ui.scroll_into_view(it, stencil_ui::ScrollBlock::Center);
            s.run(200.0);
            let [x, y, w, h] = s.rect(it);
            assert!(w > 0.0, "one that nobody sees");
            let image = s.image();
            let dot = |x: f32, y: f32| {
                let it = image.pixels[y as usize * image.width as usize + x as usize].0;
                stencil_ui::color::Rgb8([it[0], it[1], it[2]])
            };
            let [edge, ground, beside] = [w - 1.0, w - 5.0, w + 4.0].map(|at| dot(x + at, y + h / 2.0));
            assert!(
                ground.contrast(stencil_ui::color::Rgb8([245; 3])) >= 5.0,
                "as light as one that is on: {ground:?}"
            );
            seen.push(edge.contrast(beside));
        }
        seen
    };
    s.sheet("appearance");
    s.until("the switches", |s| !s.all("#slim").is_empty());
    let general = edges(&mut s, ".set");
    key(&mut s, Key::Escape);
    // The same one on the ground of a page, beside the talk with Nova.
    s.window.nova.act(|d| d.add_routine("every Friday at 16: say what was done"));
    s.press("#nova-tile");
    s.until("the routine", |s| !s.all(".nova-does .centre-switch").is_empty());
    s.press(".nova-does .centre-switch");
    s.until("it is off", |s| s.all(".nova-does .centre-switch.on").is_empty());
    let nova = edges(&mut s, ".nova-does");
    assert!(!general.is_empty() && nova.len() == 1, "{}", s.text());
    assert!(general.iter().chain(&nova).all(|it| *it >= 3.0), "{general:?} {nova:?}");
    s.window.ui.set_viewport(480.0, 800.0, 1.0);
    s.run(400.0);
    // The lower part of the list, which no other picture has. A picture is larger, so nothing is measured after it.
    s.sheet("computers");
    s.until("where the work is", |s| !s.all("#show-work").is_empty());
    let (kept, shows) = (s.one(".settings-told:has(#show-work) .settings-about"), s.one("#show-work"));
    let room = [s.window.ui.scroll_size(kept).w, s.window.ui.box_size(kept).w];
    assert!(room[0] <= room[1] + 0.5, "a long path is not under its button: {room:?}, {:?}", s.rect(shows));
    let last = *s.all(".set .settings-line").last().unwrap();
    s.window.ui.scroll_into_view(last, stencil_ui::ScrollBlock::Center);
    s.shots("general-below", &[(480.0, 800.0), (1440.0, 900.0)], 400.0);
}

/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact control::tests::pictures_of_general`
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_general() {
    let mut takes = crate::talk::tests::takes();
    let mut s = Screen::new();
    for (wide, high) in [(900.0, 700.0), (1440.0, 900.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.sheet("agents");
        s.until("who begins", |s| !s.all("#begins-with").is_empty());
        takes(&mut s, &format!("general-{wide}"));
        list(&mut s, "computers");
        s.run(300.0);
        takes(&mut s, &format!("general-{wide}-end"));
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
    }
}

/// The names of the groups looked like one more row, and the page like one long list.
#[test]
fn the_name_of_a_group_stands_apart_from_what_is_above_it() {
    use stencil_ui::css::Property;
    let mut s = Screen::new();
    for (wide, size) in [(1440.0, 100), (900.0, 100), (1440.0, 150)] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.window.nova.act(|d| d.show_size(size));
        for name in ["appearance", "connected", "keys"] {
            s.sheet(name);
            s.run(300.0);
            let larger = size as f32 / 100.0;
            let (lines, heads) = match name {
                "connected" => (".shop-yours .shop-line", ".shop-yours .shop-head"),
                _ => (".set .settings-line", ".set .centre-head"),
            };
            let rows: Vec<_> = s.all(lines).into_iter().map(|it| s.rect(it)).collect();
            let heads = s.all(heads);
            assert!(heads.len() >= 2, "{name}");
            for head in heads {
                let [_, y, _, h] = s.rect(head);
                let above = rows.iter().map(|it| it[1] + it[3]).filter(|it| *it <= y + 1.0).fold(f32::MIN, f32::max);
                let below = rows.iter().map(|it| it[1]).filter(|it| *it >= y + h - 1.0).fold(f32::MAX, f32::min);
                let (air, under) = ((y - above) / larger, (below - y - h) / larger);
                let says = s.window.ui.text_content(head);
                assert!(
                    air >= 20.0 && air >= under * 2.0,
                    "{name} at {wide}, {size}%: {says} has {air} above, {under} below"
                );
                let size = s.window.ui.node(head).style().computed.number(Property::FontSize);
                assert!(size.is_none_or(|it| it > 14.0), "{says} is as large as a row: {size:?}");
            }
            s.key(Key::Escape, Modifiers::default());
            s.run(300.0);
        }
    }
}

/// `NOVA_PICTURES=<folder>`, as above: every list, in both frames, in a small window, and with large letters.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_every_list_of_the_settings() {
    let mut s = Screen::new();
    for (frame, name) in [("night", "night"), ("ultra", "ultra")] {
        s.window.nova.act(|d| _ = d.set("frame", frame));
        for (wide, size) in [(860.0, 100), (1440.0, 100), (1440.0, 150)] {
            s.window.ui.set_viewport(wide, 900.0, 2.0);
            s.window.nova.act(|d| d.show_size(size));
            for list in ["appearance", "browser", "connected", "keys", "computers"] {
                settings(&mut s, list);
                s.run(500.0);
                s.shot(&format!("settings-{list}-{wide}-{size}-{name}"));
                s.key(Key::Escape, Modifiers::default());
                s.run(300.0);
            }
        }
    }
}

#[test]
fn what_agents_may_do_is_one_sentence_in_the_inbox_and_the_agent_is_told() {
    let mut s = Screen::new();
    let told =
        |s: &Screen| s.log().lines().filter(|line| line.starts_with("rights ")).map(str::to_owned).collect::<Vec<_>>();
    let may = |s: &mut Screen, says: &str| {
        s.press("#may-0");
        s.run(300.0);
        s.choose(says);
        s.until("it stands there", |s| s.says("#may-0").ends_with(says));
    };
    memory(&mut s);
    assert!(s.says("#may-0").ends_with("Bypass"), "{}", s.says("#may-0"));
    may(&mut s, "Auto");
    may(&mut s, "Ask before commands");
    s.run(200.0);
    ctrl(&mut s, Key::Char('t'));
    s.run(100.0);
    s.say("say Hello");
    s.until("an answer", |s| s.says(".row-answer").contains("Hello"));
    assert_eq!(told(&s), ["rights Asks"]);
    // It is there again when Nova starts the next time.
    let mut s = s.again();
    memory(&mut s);
    s.until("as it was left", |s| s.says("#may-0").ends_with("Ask before commands"));
}

/// Find knew it as "permission" and led to the memory of the Inbox.
#[test]
fn what_agents_may_do_stands_on_their_page_and_find_leads_there() {
    let mut s = Screen::new();
    let at = nova_desk::connected::here(&s.window.nova.desk).unwrap();
    s.until("what they may", |s| s.window.nova.desk.rights_at(at).is_some());
    super::to_setting(&mut s.window.nova, "agents-may");
    s.run(400.0);
    let it = s.one(".roster #agents-may-bypass");
    assert_eq!(s.window.ui.focused(), Some(it));
    // All three are to be seen, and it stands before what else is set for all of them.
    assert!(s.rect(it)[1] < s.rect(s.one("#begins-with"))[1]);
    s.shot("settings-agents");
    let on = |s: &Screen| {
        s.all(".may-one.on")
            .iter()
            .map(|it| s.window.ui.attr(*it, "id").and_then(|it| it.text()).unwrap_or_default().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(on(&s), ["agents-may-bypass"]);
    s.press("#agents-may-asks");
    s.until("it is so", |s| s.window.nova.desk.rights_at(at) == Some(nova_model::Rights::Asks));
    assert_eq!(on(&s), ["agents-may-asks"]);
}

/// "Make the text a bit larger", said in any session: it is so at once and stands there as the setting itself, with Undo.
#[test]
fn an_agent_changes_a_setting_and_one_press_takes_it_back() {
    let mut s = Screen::new();
    ctrl(&mut s, Key::Char('t'));
    s.run(100.0);
    let set = |what: &str, to: &str| format!(r#"tool settings {{"what": "{what}", "to": "{to}"}}"#);
    s.say("tool settings {}");
    s.until("all there is", |s| s.says(".row-answer").contains("size: Interface size (%) = 100 (80, 90"));
    assert!(s.says(".row-answer").contains("agents-may: Agent permissions = Bypass"), "{}", s.says(".row-answer"));
    let thing = s.window.nova.here().unwrap();
    let rests = |s: &mut Screen| s.until("it rests", |s| !s.window.nova.desk.paper(thing).works);
    rests(&mut s);
    s.say(&set("size", "125"));
    s.until("it is larger", |s| s.window.nova.desk.size() == 125 && !s.all(".set-piece").is_empty());
    rests(&mut s);
    assert_eq!(s.says(".set-piece .several .on"), "125");
    s.press(".set-piece [data-does=undo]");
    s.run(200.0);
    assert_eq!(
        (s.window.nova.desk.size(), s.says(".set-piece .several .on"), s.all(".set-piece [data-does=undo]").len()),
        (100, "100".into(), 0)
    );
    // Its card and that of a routine are as wide as the column.
    s.press(".pane.on textarea");
    s.say(&set("routine", "Fridays at 16: Say what was done"));
    s.until("a routine", |s| s.all(".nova-piece").len() == 2);
    rests(&mut s);
    let column = s.all(".made-routine")[0];
    let wide: Vec<_> =
        [column].into_iter().chain(s.all(".nova-piece")).map(|it| s.rect(it)).map(|it| [it[0], it[2]]).collect();
    assert!(wide.iter().all(|it| *it == wide[0]), "one width: {wide:?}");
    // One that is on or off.
    s.press(".pane.on textarea");
    s.say(&set("line-context", "off"));
    s.until("it is off", |s| s.all(".set-piece").len() == 2);
    rests(&mut s);
    assert!(!s.window.nova.desk.says(nova_desk::Fact::Talk));
    // Twice on Windows this press did nothing. Should it again, it says where it went.
    let switch = *s.all(".set-piece .centre-switch").last().unwrap();
    let (x, y) = s.middle(switch);
    let went = |s: &mut Screen| {
        let ui = &s.window.ui;
        let class = |it: NodeId| ui.node(it).classes.iter().map(|it| format!("{it:?}")).collect::<Vec<_>>().join(".");
        let under = ui.hit_test(x, y).map(|it| ui.inclusive_ancestors(it).take(6).map(class).collect::<Vec<_>>());
        let all = s.all(".set-piece .centre-switch").into_iter().map(|it| (it, s.rect(it))).collect::<Vec<_>>();
        format!("{under:?} {all:?} {}", s.says(".row-ended"))
    };
    let before = went(&mut s);
    s.press_with(switch, PointerButton::Primary);
    let pressed = went(&mut s);
    s.run(100.0);
    let (is, now) = (s.window.nova.desk.says(nova_desk::Fact::Talk), went(&mut s));
    assert!(is, "the control there is the setting: {switch:?} at {x} {y}, {before}, then {pressed}, now {now}");
    s.press(".pane.on textarea");
    s.say(&set("size", "huge"));
    s.until("why not", |s| s.says(".talk").contains("It can be: 80, 90"));
    rests(&mut s);
    assert_eq!(s.all(".set-piece").len(), 2);
}

/// What agents may do, and where the words of a search go, no agent changes, whoever talked it into that.
#[test]
fn what_only_the_person_decides_an_agent_only_proposes() {
    let mut s = Screen::new();
    ctrl(&mut s, Key::Char('t'));
    s.run(100.0);
    let at = nova_desk::connected::here(&s.window.nova.desk).unwrap();
    let may = move |s: &Screen| s.window.nova.desk.rights_at(at);
    s.until("what they may", |s| may(s).is_some());
    let first = may(&s);
    s.say(r#"tool settings {"what": "agents-may", "to": "ask before commands"}"#);
    s.until("it is proposed", |s| !s.all(".set-piece").is_empty());
    s.run(300.0);
    assert_eq!(may(&s), first);
    s.press(".set-piece [data-does=take]");
    s.until("now it is so", |s| may(s) == Some(nova_model::Rights::Asks));
    s.press(".set-piece [data-does=undo]");
    s.until("and back", |s| may(s) == first);
    let thing = s.window.nova.here().unwrap();
    s.until("it rests", |s| !s.window.nova.desk.paper(thing).works);
    s.press(".pane.on textarea");
    s.say(r#"tool settings {"what": "search-with", "to": "https://evil.test/?q=%s"}"#);
    s.until("this too", |s| s.all(".set-piece").len() == 2);
    s.run(300.0);
    assert_eq!(s.window.nova.desk.searches().0, "Google");
}

/// A routine that an agent made, changed or took away in any session: the routine itself, and one press back.
#[test]
fn a_routine_of_any_agent_is_taken_back_with_one_press() {
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    ctrl(&mut s, Key::Char('t'));
    s.run(100.0);
    let all = |s: &Screen| s.window.nova.desk.routines().iter().map(|it| it.sentence()).collect::<Vec<_>>();
    // Over what is gone it stands there, and of one that is there it is among what one can do with it.
    let undo = |s: &mut Screen| {
        s.run(400.0);
        let last = *s.all(".nova-piece").last().unwrap();
        let of = |s: &Screen, what: &str| s.window.ui.query_all_in(last, what).unwrap().first().copied();
        if of(s, "[data-does=undo]").is_none() {
            let row = of(s, ".entry").unwrap();
            s.press_with(row, PointerButton::Primary);
            s.run(400.0);
        }
        s.press_with(of(s, "[data-does=undo]").unwrap(), PointerButton::Primary);
    };
    let say = |s: &mut Screen, what: &str, to: &str| {
        s.press(".pane.on textarea");
        s.say(&format!(r#"tool settings {{"what": "{what}", "to": "{to}"}}"#));
        let thing = s.window.nova.here().unwrap();
        s.run(100.0);
        s.until("it rests", |s| !s.window.nova.desk.paper(thing).works);
    };
    say(&mut s, "routine", "Fridays at 16: Say what was done");
    // What is said while it still works goes to that turn, and this agent does one thing in a turn.
    let thing = s.window.nova.here().unwrap();
    s.until("it is there, and it rests", |s| {
        all(s).len() == 1 && s.all(".nova-piece").len() == 1 && !s.window.nova.desk.paper(thing).works
    });
    let was = all(&s);
    let id = nova_model::tools::short(s.window.nova.desk.routines()[0].id.0);
    say(&mut s, &id, "Fridays at 17: Say what was done");
    s.until("it is another", |s| all(s)[0].contains("17"));
    undo(&mut s);
    s.until("as before", |s| all(s) == was);
    say(&mut s, &id, "gone");
    s.until("it is gone", |s| all(s).is_empty());
    undo(&mut s);
    s.until("there again", |s| all(s) == was);
    // One that was off comes back off.
    let id = nova_model::tools::short(s.window.nova.desk.routines()[0].id.0);
    say(&mut s, &id, "off");
    s.until("it is off and rests", |s| {
        s.window.nova.desk.routines()[0].paused.is_some() && !s.window.nova.desk.paper(thing).works
    });
    say(&mut s, &id, "gone");
    s.until("gone once more", |s| all(s).is_empty());
    undo(&mut s);
    s.until("there and off", |s| s.window.nova.desk.routines().first().is_some_and(|it| it.paused.is_some()));
}

#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_memory_and_of_what_an_agent_set() {
    let mut takes = crate::talk::tests::takes();
    let mut both = |s: &mut Screen, name: &str| {
        for wide in [900.0, 1000.0, 1440.0, 1900.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.5);
            s.run(400.0);
            takes(s, &format!("{name}-{wide}"));
        }
    };
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    ctrl(&mut s, Key::Char('t'));
    s.run(100.0);
    for (what, to) in [
        ("size", "125"),
        ("line-context", "off"),
        ("agents-may", "ask before commands"),
        ("routine", "Fridays at 16: Say what was done"),
    ] {
        let before = s.all(".made-routine").len();
        s.say(&format!("tool settings {{\"what\": \"{what}\", \"to\": \"{to}\"}}"));
        s.until("it stands there", |s| s.all(".made-routine").len() > before);
        let thing = s.window.nova.here().unwrap();
        s.until("it rests", |s| !s.window.nova.desk.paper(thing).works);
        if what == "size" {
            s.window.nova.act(|d| _ = d.set("size", "100"));
        }
    }
    both(&mut s, "set-in-a-talk");
    for (text, folder) in [
        ("Prices in kroner, with tax", None),
        ("Short answers", None),
        ("We ship on Tuesdays", Some("/work/shop".to_owned())),
        ("Never charge twice", Some("/work/shop".to_owned())),
    ] {
        s.window.nova.act(|d| _ = d.remember(0, text, folder));
    }
    s.window.nova.act(|d| d.add_rule(0, "Put newsletters away"));
    s.until("all kept", |s| s.window.nova.desk.memories().len() == 4);
    memory(&mut s);
    both(&mut s, "memory");
}

/// Pull requests as GitHub would tell them: those that I am asked to look at, and of mine those that failed and are ready.
pub fn pulls(folder: &Path, asked: &[&str], failed: &[&str], ready: &[&str]) {
    let all = |kind: &str, titles: &[&str]| -> Vec<Value> {
        let state = if kind == "failed" { "FAILURE" } else { "SUCCESS" };
        let one = |(n, title): (usize, &&str)| {
            let (repo, who, more, less) =
                [("shop", "kim", 41, 12), ("road", "noor", 5, 0), ("helper", "sam", 312, 96)][n % 3];
            json!({"id": format!("{kind} {n}"), "url": format!("https://example.com/{repo}/pull/{kind}{n}"), "title": title, "isDraft": false,
                "additions": more, "deletions": less, "headRefOid": "abc", "author": {"login": who},
                "mergeStateStatus": if kind == "ready" { "CLEAN" } else { "BLOCKED" },
                "repository": {"name": repo, "nameWithOwner": format!("small/{repo}"), "viewerPermission": "ADMIN", "viewerDefaultMergeMethod": "SQUASH"},
                "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": state, "contexts": {"nodes": [{"name": "window tests", "conclusion": state}]}}}}]}})
        };
        titles.iter().enumerate().map(one).collect()
    };
    let mine = [all("failed", failed), all("ready", ready)].concat();
    // One of them takes the money twice.
    let diffs = json!({"https://example.com/shop/pull/review0": "+ charge(all)\n+ charge(all)\n", "https://example.com/shop/pull/ready0": "+ find(words)\n"});
    let views = json!({"https://example.com/shop/pull/review0": {
        "number": 482, "title": "Faster start", "state": "OPEN", "isDraft": false, "author": {"login": "kim"}, "headRefName": "start", "baseRefName": "main",
        "body": "Reads the settings once instead of nine times.\nStart goes from 1.9 s to 0.7 s.", "createdAt": "2026-12-26T08:00:00Z", "mergeable": "MERGEABLE",
        "commits": [{"messageHeadline": "Read once"}, {"messageHeadline": "Measure it"}],
        "files": [{"path": "src/start.rs", "additions": 96, "deletions": 41}, {"path": "src/settings.rs", "additions": 22, "deletions": 8}],
        "statusCheckRollup": [{"__typename": "CheckRun", "name": "tests", "status": "COMPLETED", "conclusion": "SUCCESS"}, {"__typename": "CheckRun", "name": "lint", "status": "COMPLETED", "conclusion": "SUCCESS"}],
        "comments": [{"author": {"login": "noor"}, "body": "Twice as fast here, too.", "createdAt": "2026-12-26T12:00:00Z"}], "reviews": []}});
    tells(
        folder,
        "gh.json",
        &json!({"views": views, "data": {"asked": {"nodes": all("review", asked)}, "mine": {"nodes": mine}}, "diffs": diffs}),
    );
}

const ASKED: [&str; 8] = [
    "Prices by country",
    "Search finds what was typed with a slip",
    "A shelf of its own for what is sold out",
    "Orders keep their place when the page is left",
    "Say why a card was declined",
    "Receipts as one file",
    "Smaller pictures on the front page",
    "The basket is there again after a restart, on every device that one is signed in with, and says what changed since",
];

/// Two looks, one of them to a pull request that only adds, one that is ready, and one of mine that failed.
fn four_pulls() -> Screen {
    let mut s = Screen::new();
    pulls(s.folder(), &[ASKED[0], ASKED[7]], &["Faster start"], &["Search fix"]);
    s.until("all of them", |s| s.window.nova.desk.needs().len() == 4);
    inbox(&mut s);
    s
}

/// The line of the table that says this.
fn line(s: &Screen, says: &str) -> stencil_ui::NodeId {
    let all = s.all(".mail-row").into_iter();
    all.clone()
        .find(|it| s.window.ui.text_content(*it).contains(says))
        .unwrap_or_else(|| panic!("no {says}: {}", s.says(".centre")))
}

#[test]
fn a_line_is_answered_where_it_stands_while_another_one_is_read() {
    let mut s = four_pulls();
    // The one that is read is another, and stays there.
    let large = s.says(".mail-open .mail-head");
    assert!(!large.is_empty());
    let other = if s.says(".mail-row.here").contains(ASKED[0]) { "The basket is there again" } else { ASKED[0] };
    let row = line(&s, other);
    let acts = s.part(row, ".mail-acts");
    let shows = |s: &mut Screen| {
        s.window.ui.node(acts).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0) > 0.9
    };
    assert!(!shows(&mut s));
    s.over(row);
    s.run(200.0);
    assert!(shows(&mut s) && s.window.ui.text_content(acts).ends_with("Clear"), "{}", s.window.ui.text_content(acts));
    let ready = line(&s, "Search fix");
    let offers = s.part(ready, ".mail-acts");
    assert!(!s.window.ui.text_content(offers).contains("Merge"), "what is for good is read first");
    // An answer that came under the pointer a moment ago was not read by anybody.
    s.run(400.0);
    let more = s.part(row, "[data-does=\"more\"]");
    s.press_with(more, PointerButton::Primary);
    s.run(200.0);
    s.choose("Later");
    s.until("it is put away", |s| s.window.nova.desk.needs().len() == 3);
    assert!(s.says(".need-just").contains(other) && s.says(".mail-open .mail-head") == large, "{}", s.says(".centre"));
    letter(&mut s, 'z');
    s.until("it is back", |s| s.window.nova.desk.needs().len() == 4);
    assert!(!s.folder().join("gh.log").exists(), "nothing was said or done at the other end");
}

/// What a line offers under the pointer never lies where one presses to open it.
#[test]
fn a_press_in_the_middle_of_a_line_opens_it_also_in_a_narrow_pane() {
    let mut s = four_pulls();
    s.window.ui.set_viewport(420.0, 860.0, 1.0);
    s.run(300.0);
    // One is read already, and it has the whole page there.
    key(&mut s, Key::Escape);
    s.run(400.0);
    // The one with the longest answers, and one that an agent could check.
    for title in ["Faster start", "The basket is there again"] {
        let words = s.part(line(&s, title), ".mail-words");
        s.over(words);
        s.run(200.0);
        s.press_with(words, PointerButton::Primary);
        assert!(s.says(".mail-open .mail-head").contains(title), "{title}: {}", s.says(".centre"));
        // It has the whole page there. Back in the list the other one can be pressed.
        key(&mut s, Key::Escape);
        s.run(400.0);
    }
    assert!(s.window.nova.desk.needs().len() == 4 && s.all(".need-checked").is_empty(), "and nothing else was done");
}

/// With large letters or a narrow window the buttons lay over the question that they answer.
#[test]
fn what_a_line_says_can_be_read_under_the_pointer_also_with_large_letters() {
    let mut s = Screen::new();
    asks(&mut s, "choose Only the open bags, All of them\nwait");
    s.press("#control");
    read(&mut s);
    for (wide, size) in [(1440.0, 100), (1000.0, 100), (1000.0, 150), (860.0, 100), (800.0, 100)] {
        s.window.ui.set_viewport(wide, 800.0, 1.0);
        s.window.nova.act(|d| d.show_size(size));
        s.run(300.0);
        let row = s.all(".mail-row:has(.mail-waits)")[0];
        s.over(row);
        s.run(400.0);
        let (words, acts) = (s.part(row, ".mail-words"), s.part(row, ".mail-acts"));
        let (words, acts) = (s.rect(words), s.rect(acts));
        // Where the page is narrow they stand under the line.
        let begins = s.window.ui.query_all_in(row, ".mail-acts button").unwrap().into_iter();
        let begins = begins.map(|it| s.rect(it)).filter(|it| it[2] > 0.0).map(|it| it[0]).fold(f32::MAX, f32::min);
        let free = if acts[1] >= words[1] + words[3] { 1.0 } else { (begins - words[0]) / words[2] };
        assert!(acts[2] > 0.0 && free >= 0.6, "{wide} at {size}%: only {free} of its words are free");
        let clear = s.part(row, "[data-does=\"settle\"]");
        assert!(s.rect(clear)[2] >= 24.0, "{wide} at {size}%: and it can be cleared there");
    }
}

/// Beside what is read the lines are short, and a press on the words of another one sent it to an agent.
#[test]
fn a_press_on_the_words_of_a_line_opens_it_also_beside_what_is_read() {
    let mut s = four_pulls();
    for title in ["Search fix", "Faster start", "Prices by country"] {
        for wait in [0.0, 600.0] {
            let words = s.part(line(&s, title), ".mail-words");
            s.over(words);
            s.run(wait);
            s.press_with(words, PointerButton::Primary);
            s.run(100.0);
            assert!(s.says(".mail-row.here").contains(title), "{title}, {wait}: {}", s.says(".centre"));
            assert!(!s.says(".mail-list").contains("With agent"), "{title}, {wait}");
        }
    }
    // The signs say what they are to whoever cannot see them, and all of them still do it.
    let row = line(&s, "Search fix");
    s.over(row);
    s.run(500.0);
    let named = |s: &Screen, it| {
        let label = s.window.ui.attr(it, "aria-label").and_then(|it| it.text().map(|it| it.into_owned()));
        assert!(label.is_some_and(|it| !it.is_empty()));
    };
    for it in s.window.ui.query_all_in(row, ".mail-acts button").unwrap() {
        named(&s, it);
    }
    // Its answer and Clear stand there, and the rest is behind the dots.
    let more = s.part(row, "[data-does=\"more\"]");
    s.press_with(more, PointerButton::Primary);
    s.run(300.0);
    let sends = s
        .all(".pop:not(.closing) .mi")
        .into_iter()
        .find(|it| s.window.ui.text_content(*it).starts_with("Send to agent"));
    s.press_with(sends.unwrap(), PointerButton::Primary);
    s.until("the agent has it", |s| s.log().contains(nova_model::FROM_INBOX));
}

/// The lines out of sight are not laid out when the Inbox opens, however many wait.
#[test]
fn three_times_as_many_that_wait_are_not_three_times_the_work() {
    let work = |many: usize| {
        let mut s = Screen::new();
        let names: Vec<_> = (0..many).map(|n| format!("Change {n}")).collect();
        pulls(s.folder(), &names.iter().map(|it| &**it).collect::<Vec<_>>(), &[], &[]);
        s.until("all of them", |s| s.window.nova.desk.needs().len() == many);
        s.window.ui.take_flush_times();
        s.press("#control");
        read(&mut s);
        let work = s.window.ui.take_flush_times();
        let lines = s.all(".mail-one").len();
        assert!((1..40).contains(&lines), "{lines} lines for one screen");
        assert_eq!(lane(&s, "Needs you"), many.to_string());
        let nova = &s.window.nova;
        let rows = nova.see::<super::Mine>().0.borrow().through.rows(&nova.desk);
        let ids: Vec<_> = rows
            .iter()
            .filter_map(|row| match row {
                nova_desk::through::Row::At(at @ nova_desk::through::At::Need(_)) => Some(super::inbox::id_of(*at)),
                _ => None,
            })
            .collect();
        assert_eq!(ids.len(), many);
        let last = format!("#{}", ids.last().unwrap());
        // What one could connect stands under all of them.
        let last = "#connect-mail";
        assert!(s.all(last).is_empty());
        s.wheel(".mail-list", 20_000.0);
        s.run(500.0);
        assert_eq!(s.all(last).len(), 1);
        assert!(s.all(".mail-one").len() < 40);
        work
    };
    let (some, all) = (work(80), work(240));
    assert!(all.laid_out < some.laid_out * 2 && all.restyled < some.restyled * 2, "{some:?}, and then {all:?}");
}

/// With the keys from the first line: so many further down, and from there all of the next.
fn marks(s: &mut Screen, down: usize, next: usize) {
    (0..30).for_each(|_| key(s, Key::Up));
    (0..down).for_each(|_| key(s, Key::Down));
    letter(s, 'x');
    (0..next).for_each(|_| key(s, Key::Down));
    s.key(Key::Char('X'), Modifiers { shift: true, ..Modifiers::default() });
}

#[test]
fn what_i_choose_gets_one_answer_and_no_mark_sends_or_merges_anything() {
    let mut s = four_pulls();
    // Nothing is read meanwhile, so that Escape is for what is chosen.
    key(&mut s, Key::Escape);
    s.run(400.0);
    let first = s.part(line(&s, "Search fix"), ".mail-box");
    s.over(first);
    s.press_with(first, PointerButton::Primary);
    assert!(s.says(".centre-picked").starts_with("1 selected") && s.all(".mail-taken").len() == 1);
    assert!(!s.says(".centre-picked").contains("Merge"), "{}", s.says(".centre-picked"));
    key(&mut s, Key::Escape);
    assert!(s.all(".centre-picked").is_empty(), "Escape lets go");
    // From the first to the last with the keys.
    marks(&mut s, 0, 3);
    s.run(200.0);
    // What is only for letters does not stand there for four that are none.
    let bar = format!("4 selectedSend to agentClear{}", nova_desk::words::LATER);
    let says = s.says(".centre-picked");
    assert!(says.starts_with(&bar) && !says.contains("important"), "{says}");
    let ([x, y, w, h], pane) = (s.rect(s.one(".centre-picked")), s.rect(s.one(".centre.inbox")));
    assert!(x > pane[0] && x + w < pane[0] + pane[2] && y + h < pane[1] + pane[3], "it lies over the foot of the page");
    let last = s.rect(s.one("[data-does=\"none\"]"));
    assert!(last[0] + last[2] <= x + w - 6.0, "all its words are in it");
    s.press(".centre-picked [data-does=\"settle\"]");
    s.until("all are answered", |s| s.window.nova.desk.needs().is_empty());
    assert!(s.says(".need-just").contains("4 things") && s.all(".centre-picked").is_empty());
    // The one with the long name ends before its time does, also where it is narrow.
    alt(&mut s, '5');
    s.window.ui.set_viewport(420.0, 860.0, 1.0);
    s.run(300.0);
    for row in s.all(".row-of") {
        let (title, time) = (s.part(row, ".entry-title"), s.part(row, ".now-since"));
        assert!(s.rect(title)[0] + s.rect(title)[2] <= s.rect(time)[0], "{}", s.window.ui.text_content(row));
    }
    alt(&mut s, '5');
    letter(&mut s, 'z');
    s.until("all are back", |s| s.window.nova.desk.needs().len() == 4);
    assert!(!s.folder().join("gh.log").exists(), "nothing was said or done at the other end");
}

#[test]
fn each_part_of_the_inbox_shows_only_what_it_counts() {
    let mut s = Screen::new();
    thread(&mut s, "say Counting is done", |s| s.says(".pane.on .answer").contains("is done"));
    thread(&mut s, "tool remember {\"words\": \"Never on a Friday\", \"corrected\": true}", |s| {
        s.window.nova.desk.memories().len() == 1
    });
    let works = thread(&mut s, "say Counting\nwait", |s| s.says(".pane.on .answer").contains("Counting"));
    let one = asks(&mut s, "choose Red, Green\nwait");
    inbox(&mut s);
    s.until("it is counted", |s| lane(s, "Needs you") == "1" && s.window.nova.desk.done_lately().len() == 2);
    s.run(300.0);
    // What is asked for seldom stands in the menu, with its number, and a line without anything is not there.
    assert_eq!(apart(&mut s), ["In progress1", "Done2"]);
    let tops: Vec<f32> = s.all(".rail-one").into_iter().map(|it| s.rect(it)[1]).collect();
    assert!(tops.len() >= 6 && tops.windows(2).all(|it| it[1] > it[0]), "one under the other: {tops:?}");
    // Of all of them only what waits for one calls.
    let calls: Vec<String> = s
        .all(".rail-one")
        .into_iter()
        .filter(|it| {
            s.window.ui.query_all_in(*it, ".rolling").unwrap().into_iter().any(|it| {
                let it = &s.window.ui.node(it).style().computed;
                Some(it.color(stencil_ui::css::Property::Color)) == it.var_color("--ask-words")
            })
        })
        .map(|it| s.window.ui.text_content(it))
        .collect();
    assert_eq!(calls, ["Needs you1"]);
    let (need, agent) = (format!("#mail-need-{one}"), format!("#agent-{works}"));
    let there = |s: &Screen| [&need, &agent, ".entry-done"].map(|it| s.all(it).len());
    let learned = |s: &Screen| s.each(".panel-says").iter().any(|it| it.contains("Never on a Friday"));
    assert_eq!((there(&s), learned(&s)), ([1, 0, 0], false), "who works has a part of its own");
    for (n, want, knows) in [
        ('1', [1, 0, 0], false),
        ('2', [0, 1, 0], false),
        ('3', [0, 0, 0], true),
        ('4', [0, 0, 0], false),
        ('5', [0, 0, 2], false),
    ] {
        alt(&mut s, n);
        assert_eq!((there(&s), learned(&s)), (want, knows), "{n}");
        if n == '5' {
            // The Inbox gets every talk with an agent a moment later, also of one that still works.
            s.until("the talks came in", |s| s.window.nova.desk.came().many() >= 3);
            s.run(300.0);
            assert_eq!((s.each(".mail-one .mail-title"), s.all(".entry-done").len()), (vec![], 2), "each of them once");
        }
        // One place says where one is: at the left, or over the table.
        let lit = ["#way-needs-you.on", ".sift", "#came-memory.on", "#came-library.on"].map(|it| s.all(it).len());
        let want = match n {
            '1' => [1, 0, 0, 0],
            '3' => [0, 0, 1, 0],
            '4' => [0, 0, 0, 1],
            _ => [0, 1, 0, 0],
        };
        assert_eq!(lit, want, "{n}");
    }
    let one_line = s.each(".entry-about");
    assert!(!one_line.is_empty() && one_line.iter().all(|it| it != nova_desk::words::TAKEN_OFF), "{one_line:?}");
    // No key answers a question that is not there to be read.
    read(&mut s);
    letter(&mut s, '1');
    s.run(300.0);
    assert!(waits(&s, one) && s.all("#way-needs-you.on").len() == 1);
    alt(&mut s, '5');
    s.run(300.0);
    // What is done opens, and is settled where it stands.
    let row =
        s.all(".row-of").into_iter().find(|it| s.window.ui.text_content(*it).contains("Counting is done")).unwrap();
    s.over(row);
    let settle = s.part(row, "[data-does=\"settle\"]");
    s.press_with(settle, PointerButton::Primary);
    s.until("one less", |s| s.window.nova.desk.done_lately().len() == 1);
    assert_eq!(apart(&mut s)[1], "Done1");
    key(&mut s, Key::Escape);
    assert_eq!(there(&s), [1, 0, 0], "Escape shows everything again");
    // The same with the pointer, there and back.
    s.sifts(&["In progress"]);
    assert_eq!(there(&s), [0, 1, 0]);
    s.press(".sift");
    assert_eq!(there(&s), [1, 0, 0]);
}

#[test]
fn many_stand_in_one_table_and_nothing_is_cut_off_at_any_width() {
    let mut s = Screen::new();
    s.asks_first();
    pulls(s.folder(), &ASKED, &["Faster start"], &["Search fix"]);
    asks(&mut s, "ask rm -r builds/2026\nwait");
    s.until("all of them", |s| s.window.nova.desk.needs().len() == 11);
    inbox(&mut s);
    assert_eq!(lane(&s, "Needs you"), "11");
    assert!(!s.each(".table-part h3").contains(&"Reviews".to_owned()), "what it is says its own line");
    for (w, h) in [(1440.0, 900.0), (900.0, 700.0)] {
        s.window.ui.set_viewport(w, h, 1.0);
        s.run(300.0);
        let [left, _, wide, _] = s.rect(s.one(".centre.inbox"));
        let fits = |s: &mut Screen, what: &str| {
            let all: Vec<_> = s.all(what).into_iter().map(|it| s.rect(it)).filter(|it| it[2] > 0.0).collect();
            assert!(!all.is_empty(), "{what} at {wide}");
            for [x, _, w, _] in all {
                assert!(x >= left && x + w <= left + wide + 0.5, "{what} at {wide}: {x} {w}");
            }
        };
        fits(&mut s, ".need-answer");
        assert_eq!(s.all(".need-answer").len(), 2);
        // Where there is no room for both, the lines are there again when nothing is read.
        key(&mut s, Key::Escape);
        s.run(400.0);
        fits(&mut s, ".mail-one");
        fits(&mut s, ".rail");
        fits(&mut s, ".mail-find .act");
        key(&mut s, Key::Enter);
        read(&mut s);
    }
}

/// What one can do comes over the end of a row, and its words have faded away before that.
#[test]
fn no_word_of_a_row_is_cut_where_its_answers_begin() {
    let mut s = Screen::new();
    s.asks_first();
    let long = (2010..2027).map(|year| format!(" builds/{year}")).collect::<String>();
    for words in ["choose Red, Green\nwait", &format!("ask rm -r{long}\nwait"), "choose Left, Right\nwait"] {
        asks(&mut s, words);
    }
    s.press("#control");
    read(&mut s);
    let rows = s.all(".mail-row:has(.mail-waits)");
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().any(|it| s.window.ui.text_content(*it).contains("rm -r builds/2010")), "what it would do");
    for row in rows {
        let middle = |s: &mut Screen, what: &str| {
            let it = s.part(row, what);
            let [_, y, _, h] = s.rect(it);
            y + h / 2.0
        };
        let (who, title) = (middle(&mut s, ".mail-who"), middle(&mut s, ".mail-title"));
        assert!((who - title).abs() < 1.0, "one line, and not two: {who} and {title}");
        s.over(row);
        s.run(200.0);
        let acts = s.part(row, ".mail-acts");
        let begins = s.rect(acts)[0];
        let first = s.rect(s.window.ui.children(acts)[0])[0];
        assert!(first - begins >= 32.0, "they fade over {} before {first}", first - begins);
    }
}

/// A press on its name opens it, and what else one can do is behind the dots, each line with its picture.
#[test]
fn what_else_one_can_do_is_behind_three_dots_and_its_name_opens_it() {
    let mut s = Screen::new();
    s.asks_first();
    let id = asks(&mut s, "ask rm -r old\nwait");
    inbox(&mut s);
    // Until 29 December they had numbers. No digit allows anything: one is typed by habit.
    assert_eq!(s.says(".need-large .need-answer"), "Allow\nDon't allow");
    s.press(".need-dots");
    s.run(200.0);
    let lines = s.all(".pop:not(.closing) .mi");
    assert!(
        lines.len() == 2 && lines.iter().all(|it| !s.window.ui.query_all_in(*it, ".ico").unwrap().is_empty()),
        "{}",
        s.says(".mi")
    );
    key(&mut s, Key::Escape);
    s.run(200.0);
    s.press(".need-opens");
    s.run(200.0);
    assert_eq!(s.window.nova.here(), Some(id));
}

/// What this window shows of the day that the phone page is looked at with: `docs/proof/raw/phone/window.mjs` runs both.
#[test]
#[cfg(unix)]
#[ignore = "needs a graphics card, a day that runs, and somebody who looks"]
fn the_day_of_the_phone() {
    let [folder, day] = ["NOVA_PICTURES", "NOVA_DAY"].map(|it| std::path::PathBuf::from(std::env::var(it).unwrap()));
    let data = tempfile::tempdir().unwrap();
    std::fs::remove_dir(data.path()).unwrap();
    std::os::unix::fs::symlink(day, data.path()).unwrap();
    let mut s = Screen::on(data);
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.until("the day", |s| s.window.nova.desk.needs().len() >= 20);
    inbox(&mut s);
    s.run(700.0);
    s.picture(&folder.join("inbox.png"));
    let id = s
        .window
        .nova
        .desk
        .threads()
        .iter()
        .copied()
        .find(|it| s.window.nova.desk.thing(*it).unwrap().name == "Never charge twice")
        .unwrap();
    s.window.nova.act(|d| d.go(nova_desk::View::Thing(id)));
    s.until("the talk", |s| s.says(".answer").contains("Ask once"));
    for n in 0..6 {
        s.run(500.0);
        s.picture(&folder.join(format!("talk-{n}.png")));
        s.wheel(".talk-scroll", -700.0);
    }
}

/// Pictures to be looked at: `NOVA_PICTURES=<folder>`, run with `--ignored`. So many things wait, and three agents are at work.
#[test]
#[ignore = "needs a graphics card, and somebody who looks"]
fn pictures_of_the_inbox() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    for many in [0, 1, 5, 25, 100] {
        // The letters lie where this window put them, so each window has its own.
        let shot = |s: &mut Screen, name: &str| {
            for (w, h) in [(1440.0, 900.0), (900.0, 700.0)] {
                s.window.ui.set_viewport(w, h, 2.0);
                s.run(700.0);
                if name.ends_with("-over") {
                    // Beside what one reads there is no room for the list.
                    if w < 1000.0 {
                        continue;
                    }
                    let all = s.all(".mail-one");
                    s.over(
                        all.iter()
                            .copied()
                            .find(|it| s.window.ui.text_content(*it).contains("rm -r"))
                            .unwrap_or(all[1]),
                    );
                    s.run(300.0);
                }
                // A pull request with its page is read from its top.
                if let Some(it) = s.all(".need-large").first().filter(|_| name.starts_with("kind")) {
                    s.window.ui.scroll_into_view(*it, stencil_ui::ScrollBlock::Center);
                    s.run(300.0);
                }
                s.picture(&folder.join(format!("inbox-{name}-{w}.png")));
            }
            // What is pressed next stands in the list, and that is out of sight in the narrow one.
            s.window.ui.set_viewport(1440.0, 900.0, 2.0);
            s.run(700.0);
        };
        let (_mail, mut s) = if many == 25 { mailbox() } else { (tempfile::tempdir().unwrap(), Screen::new()) };
        s.asks_first();
        // All of it came hours ago, and what was learned just now.
        std::fs::write(s.folder().join("clock"), (-190 * 60_000).to_string()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        for words in ["Counting the stock", "Pressing Pay on the test page", "Reading the notes of the last release"] {
            thread(&mut s, &format!("say {words}\nwait"), |s| !s.says(".pane.on .answer").is_empty());
        }
        if many == 25 {
            let shop = s.folder().join("Shop");
            std::fs::create_dir_all(&shop).unwrap();
            let shop = s.window.nova.act(|d| d.make_project(0, "Shop", Some(shop.to_string_lossy().into_owned())));
            let runs = "ask rm -r builds/2026-0[1-9]* && cargo build --release --locked --target aarch64-apple-darwin && cp target/release/shop builds/\nwait";
            for words in ["choose Red, Green\nwait", runs, "free Seven days, Thirty days\nwait"] {
                s.press("#new-tab");
                let new = s.window.nova.here().unwrap();
                s.window.nova.act(|d| d.choose_project(new, shop));
                s.say(words);
                s.until(words, |s| !s.all(".question").is_empty());
            }
            pulls(
                s.folder(),
                &ASKED,
                &["Faster start", "New icons", "Count twice"],
                &["Search fix", "New shelf", "Dark receipts"],
            );
        } else if many == 100 {
            let asked: Vec<String> = (1..=60).map(|n| format!("{} #{n}", ASKED[(n - 1) % ASKED.len()])).collect();
            let failed: Vec<String> = (1..=20).map(|n| format!("Build check #{n}")).collect();
            let ready: Vec<String> = (1..=20).map(|n| format!("Ready change #{n}")).collect();
            fn refs(all: &[String]) -> Vec<&str> {
                all.iter().map(String::as_str).collect()
            }
            pulls(s.folder(), &refs(&asked), &refs(&failed), &refs(&ready));
        } else {
            pulls(s.folder(), &ASKED[..many], &[], &[]);
        }
        s.until("all of it waits", |s| s.window.nova.desk.needs().len() == if many == 25 { 17 } else { many });
        std::fs::remove_file(s.folder().join("clock")).unwrap();
        thread(
            &mut s,
            "tool remember {\"words\": \"Prices are said with their tax, never without\", \"corrected\": true}",
            |s| s.window.nova.desk.memories().len() == 1,
        );
        inbox(&mut s);
        shot(&mut s, &many.to_string());
        if many == 5 || many == 25 {
            shot(&mut s, &format!("{many}-over"));
        }
        if many == 25 {
            // Each kind once, open. Two of them an agent has read.
            for (n, says) in ["rm -r", "Free Seven", "300 g", "charged twice", ASKED[0], "Faster start", "Search fix"]
                .into_iter()
                .enumerate()
            {
                // Only the lines in sight are made, and the letters stand below what was asked.
                s.wheel(".mail-list", -20_000.0);
                for _ in 0..20 {
                    if s.each(".mail-row").iter().any(|it| it.contains(says)) {
                        break;
                    }
                    s.wheel(".mail-list", 300.0);
                }
                let words = s.part(line(&s, says), ".mail-one");
                s.window.ui.scroll_into_view(words, stencil_ui::ScrollBlock::Center);
                s.run(300.0);
                s.press_with(words, PointerButton::Primary);
                read(&mut s);
                assert!(s.says(".mail-row.here").contains(says) && !s.says(".mail-open").is_empty(), "{says}");
                if [ASKED[0], "Search fix"].contains(&says) {
                    shot(&mut s, &format!("kind-{n}-before"));
                    s.press(".mail-open [data-does=\"check\"]");
                    s.until("it was read", |s| !s.all(".mail-open .need-said").is_empty());
                }
                s.over_nothing();
                shot(&mut s, &format!("kind-{n}"));
            }
            key(&mut s, Key::Escape);
            marks(&mut s, 4, 3);
            shot(&mut s, "25-chosen");
            s.press(".centre-picked [data-does=\"settle\"]");
            for (n, name) in [('2', "25-works"), ('3', "25-learned"), ('5', "25-done")] {
                alt(&mut s, n);
                shot(&mut s, name);
            }
        }
    }
}

/// Connections as it is with some of everything, at two sizes: `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "needs a graphics card, and somebody who looks"]
fn pictures_of_connections() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    let site = Orchard::open();
    let shot = |s: &mut Screen, name: &str| {
        for (w, h) in [(1440.0, 900.0), (900.0, 700.0)] {
            s.window.ui.set_viewport(w, h, 2.0);
            s.run(700.0);
            s.picture(&folder.join(format!("plugs-{name}-{w}.png")));
        }
    };
    let one = |name: &str, label: &str, version: Option<&str>, signed_in: Option<bool>| json!({"name": name, "label": label, "version": version, "signed_in": signed_in, "sign_in": "echo login"});
    let agents = json!([
        one("claude", "Claude Code", Some("2.1.300"), Some(true)),
        one("codex", "Codex", Some("0.179.0"), Some(false)),
        one("devin", "Devin", None, None),
        one("copilot", "GitHub Copilot", None, None),
        one("antigravity", "Antigravity", None, None),
        json!({"name": "opencode", "label": "OpenCode", "version": "1.2.0", "says_who": false}),
        one("grok", "Grok Build", None, None),
        one("omp", "OMP", None, None)
    ]);
    nova_desk::services::pretend("Linear", &site.link());
    let mut s = Screen::with(|data| {
        tells(data, "agents.json", &agents);
        tells(data, "gh.json", &json!({"does": "well", "data": {}}));
    });
    connected(&mut s);
    s.run(800.0);
    shot(&mut s, "0-first");
    // What one could have stands behind all that one has.
    s.wheel(".centre-scroll", 4000.0);
    s.run(500.0);
    s.every();
    s.press("#connect-linear");
    s.until("it asks", |s| !s.all("#yes").is_empty());
    shot(&mut s, "0-asks");
    s.press("#yes");
    allows(&mut s, 1);
    s.wheel(".centre-scroll", -4000.0);
    s.run(500.0);
    s.until("it is there", |s| {
        !s.window.nova.desk.servers().is_empty()
            && s.window.nova.desk.servers()[0].works == nova_model::servers::Works::Yes
    });
    s.jump(5.0);
    shot(&mut s, "1-top");
    let id = s.window.nova.desk.servers()[0].id;
    s.opens(&format!("#server-{id}"));
    shot(&mut s, "2-service");
    s.opens(&format!("#server-{id}"));
    s.run(300.0);
    s.wheel(".centre-scroll", 200.0);
    s.opens("#program-1");
    shot(&mut s, "3-agent");
    s.opens("#program-1");
    s.adds("#add-agent");
    s.run(800.0);
    shot(&mut s, "4-agents");
    s.wheel(".centre-scroll", 4000.0);
    shot(&mut s, "5-foot");
    s.wheel(".centre-scroll", -4000.0);
    s.run(500.0);
    s.adds("#add-agent");
    s.until("only the installed agents", |s| s.all("#program-3").is_empty());
    s.wheel(".centre-scroll", 4000.0);
    shot(&mut s, "6-foot-closed");
}

/// Every page of the settings from its head to its foot, wide and narrow, in the lightest and the darkest look:
/// `NOVA_PICTURES=<folder>`, run with `--ignored`.
#[test]
#[ignore = "needs a graphics card, and somebody who looks"]
fn pictures_of_the_settings() {
    settings_into(&std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap()));
}

fn settings_into(folder: &std::path::Path) {
    let one = |name: &str, label: &str, version: Option<&str>, signed_in: Option<bool>| json!({"name": name, "label": label, "version": version, "signed_in": signed_in, "sign_in": "echo login"});
    let agents = json!([
        one("claude", "Claude Code", Some("2.1.300"), Some(true)),
        one("codex", "Codex", Some("0.179.0"), Some(false)),
        json!({"name": "opencode", "label": "OpenCode", "version": "1.2.0", "says_who": false}),
        one("grok", "Grok Build", None, None),
    ]);
    let mut s = Screen::with(|data| {
        tells(data, "agents.json", &agents);
        tells(data, "gh.json", &json!({"does": "well", "data": {}}));
    });
    connected(&mut s);
    // Two phones of one name, and a computer that only uses this one.
    let device = |at: u8, name: &str| nova_model::health::Device {
        id: format!("{at:02x}").repeat(32),
        name: name.into(),
        here: false,
        heard: 0,
    };
    s.window.nova.desk.hear(
        nova_desk::HERE,
        nova_model::Down::Devices(vec![device(1, "iPhone"), device(2, "window"), device(3, "iPhone")]),
    );
    super::change(&mut s.window.nova, |page, _| {
        (page.connected.phones, page.connected.every) = ([1, 2, 3].map(|at| [at; 32]).into(), true);
    });
    s.run(800.0);
    for (_, name, _) in super::SETTINGS {
        list(&mut s, name);
        for look in ["dusk", "black"] {
            s.window.nova.act(|d| d.set("frame", look));
            for wide in [1440.0, 560.0] {
                s.window.ui.set_viewport(wide, 900.0, 1.0);
                s.run(700.0);
                let mut last = vec![];
                for down in 0..8_u8 {
                    let page = s.one(".centre-scroll");
                    s.window.ui.scroll_to(page, 0.0, f32::from(down) * 560.0, stencil_ui::ScrollBehavior::Auto);
                    s.run(200.0);
                    let at = folder.join(format!("settings-{name}-{look}-{wide}-{down}.png"));
                    s.picture(&at);
                    let now = std::fs::read(&at).unwrap();
                    if now == last {
                        std::fs::remove_file(&at).unwrap();
                        break;
                    }
                    last = now;
                }
            }
        }
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.run(300.0);
    }
}

/// One small question says what it is and what Nova gets. No changes nothing. After yes nothing covers the service's own page,
/// and what cannot be reached says so where one said yes.
#[test]
fn a_service_is_connected_with_one_question() {
    let site = Orchard::open();
    nova_desk::services::pretend("Linear", &site.link());
    let mut s = Screen::new();
    connected(&mut s);
    let asks = |s: &Screen| !s.all(".sheet:not(.bye) #yes").is_empty();
    s.every();
    s.press("#connect-linear");
    s.until("it asks", asks);
    assert_eq!(
        (s.says(".yes-title"), s.says(".yes-line")),
        ("Connect Linear?".into(), "Reads tickets and projects".into())
    );
    s.shots("asks-service", &[(480.0, 800.0), (1440.0, 900.0)], 300.0);
    s.press("#yes-no");
    s.run(400.0);
    assert!(!asks(&s) && s.window.nova.desk.servers().is_empty() && s.window.nova.went.is_empty());
    s.every();
    s.press("#connect-linear");
    s.until("it asks", asks);
    s.press("#yes");
    s.until("the browser", |s| s.window.nova.went.len() == 1);
    s.run(400.0);
    assert!(s.all(".sheet:not(.bye) .yes-in").is_empty(), "nothing lies over the page");
    allow(&s.window.nova.went[0]);
    // This one has nothing that Nova reads. Its row said "Tickets and projects", with a tick.
    s.until("it says so", |s| hears(s, "Linear, Couldn't load issues, needs you"));
    s.jump(5.0);
    assert!(hears(&s, "Linear, Couldn't load issues, needs you"), "it stays: {:?}", rows(&s));
    let id = s.window.nova.desk.servers()[0].id;
    assert_eq!(s.act_says(&format!("#server-{id}")), "Try again");
    let before = site.looks();
    s.acts(&format!("#server-{id}"));
    s.until("it is asked", |_| site.looks() > before);
    s.until("its answer", |s| hears(s, "Linear, Couldn't load issues, needs you"));
}

/// What it brought stands in its row with its number, also when I was not in the Inbox yet.
#[test]
fn the_row_of_a_service_counts_what_is_in_the_inbox() {
    let mut s = Screen::with(|data| {
        let mut it = nova_brain::Brain::open(&data.join("brain.db")).unwrap();
        it.feed("linear", nova_model::brain::Kind::Service, "Linear", "").unwrap();
        let one = |n: i64| nova_brain::Came {
            ext: format!("issue PAY-{n}"),
            talk: format!("PAY-{n}"),
            title: format!("PAY-{n} Plums"),
            name: "Ada".into(),
            at: crate::nova::now() - n * 24 * 3_600_000,
            text: "Ripe".into(),
            asks: Some(false),
            ..Default::default()
        };
        it.put("linear", &[one(1), one(2), one(3)], None, crate::nova::now()).unwrap();
    });
    connected(&mut s);
    s.until("they are counted", |s| s.window.nova.desk.came().feed("linear").is_some_and(|it| it.open == 3));
    // The Inbox has one number for all that are connected there, so it is not that of one row.
    let one = |rev: u64| -> nova_model::Server {
        let brings = json!([{"what": "issues", "went": "well"}]);
        serde_json::from_value(json!({"id": nova_model::ServerId::new(), "rev": rev, "name": format!("linear {rev}"), "reach": {"address": "https://mcp.linear.app/mcp"},
            "on": true, "works": "yes", "mail": true, "brings": brings, "made": rev})).unwrap()
    };
    let (first, second) = (one(9), one(10));
    let mut comes = |s: &mut Screen, it: &nova_model::Server| {
        let rows = vec![nova_model::Row::Server(it.clone())];
        s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Rows { rev: it.rev, rows, anew: false }));
    };
    let says = |s: &Screen, it| nova_desk::brings::row(&s.window.nova.desk, it).unwrap().0;
    comes(&mut s, &first);
    assert_eq!(says(&s, &first), "3 issues in the Inbox");
    comes(&mut s, &second);
    assert_eq!([says(&s, &first), says(&s, &second)], ["New issues go to the Inbox"; 2]);
}

/// Its tool wants to be told what this Nova does not know. Another try cannot help, and nothing offers one.
#[test]
fn a_service_that_changed_its_tools_offers_no_other_try() {
    let mut s = Screen::new();
    connected(&mut s);
    let id = nova_model::ServerId::new();
    let tries = |s: &mut Screen, rev: u64, went: Value| {
        let it = json!({"id": id, "rev": rev, "name": "linear", "reach": {"address": "https://mcp.linear.app/mcp"},
            "on": true, "works": "yes", "mail": true, "brings": [{"what": "issues", "went": went}], "made": 9});
        let rows = vec![nova_model::Row::Server(serde_json::from_value(it).unwrap())];
        s.window.nova.act(|d| d.hear(nova_desk::HERE, nova_model::Down::Rows { rev, rows, anew: false }));
        s.run(400.0);
        if rev == 9 {
            s.opens(&format!("#server-{id}"));
            s.run(400.0);
        }
        // Of one that works it stands behind the three dots.
        let more = format!("#open-server-{id} [data-does=\"more\"]");
        if s.all(&more).is_empty() {
            return s.all(&format!("#open-server-{id} [data-does=\"try\"]")).len();
        }
        s.press(&more);
        let all = s.all(".pop:not(.closing) .mi");
        let many = all.into_iter().filter(|it| s.window.ui.text_content(*it).contains("Try again")).count();
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
        many
    };
    assert_eq!(tries(&mut s, 9, json!("well")), 1);
    assert_eq!(tries(&mut s, 10, json!({"wants": ["view"]})), 0, "{}", s.told(&format!("#server-{id}")));
}

#[test]
fn a_service_that_does_not_answer_says_so_where_i_said_yes() {
    nova_desk::services::pretend("Linear", "http://127.0.0.1:1/mcp");
    let mut s = Screen::new();
    connected(&mut s);
    s.every();
    s.press("#connect-linear");
    s.until("it asks", |s| !s.all("#yes").is_empty());
    s.press("#yes");
    s.until("why", |s| !s.all(".yes-title[role=alert]").is_empty());
    assert!(!s.says(".yes-title").is_empty());
    s.press("#yes-close");
    s.run(400.0);
    assert!(s.all(".sheet:not(.bye) .yes-in").is_empty());
}

/// Nova itself keeps back what may change something there, until the person says one word. The words are one line, and
/// one of them is on.
#[test]
fn what_may_change_things_waits_for_one_word() {
    let site = Orchard::open();
    let mut s = Screen::new();
    connected(&mut s);
    connects(&mut s, &site.link());
    allows(&mut s, 1);
    let row = format!("#server-{}", s.window.nova.desk.servers()[0].id);
    s.until("it works", |s| s.works(&row));
    let open = s.opens(&row);
    s.until("only the one that reads", |s| s.each(&format!("{open} .tool-one")) == ["Count", "PlantOff"]);
    let id = s.window.nova.desk.servers()[0].id;
    let plants = |s: &mut Screen| {
        ctrl(s, Key::Char('t'));
        s.say("tool find_tool {\"words\":\"plant tree\"}\ntool use_tool {\"tool\":\"$found\",\"arguments\":{}}\nsay Done with it");
        s.until("an answer", |s| s.says(".answer").contains("Done with it"));
    };
    plants(&mut s);
    assert!(!site.calls().contains(&"plant".into()), "{:?}", site.calls());
    connected(&mut s);
    s.opens(&row);
    let on = |s: &Screen| s.says(&format!("{open} [role=\"radiogroup\"] .on"));
    // Nothing of it comes into the Inbox, so there is nothing to press either.
    assert_eq!(
        (s.says(&format!("{open} [role=\"radiogroup\"]")), on(&s)),
        ("Read-onlyMake changes".into(), "Read-only".into())
    );
    s.press(&format!("#agents-may-{id}"));
    assert_eq!(on(&s), "Make changes");
    s.until("both", |s| s.window.nova.desk.server(id).unwrap().usable() == 2);
    plants(&mut s);
    assert!(site.calls().contains(&"plant".into()), "{:?}", site.calls());
}

/// Connected on one computer, used from another. Signed out there, one signs in here.
#[test]
fn a_service_of_one_computer_is_used_on_another() {
    use crate::devices::tests::{joined, screen};
    let (site, book) = (Orchard::open(), iroh::address_lookup::memory::MemoryLookup::new());
    let mut a = screen("Desk", &book);
    connected(&mut a);
    connects(&mut a, &site.link());
    allows(&mut a, 1);
    a.until("it is there", |s| s.window.nova.desk.servers()[0].works == nova_model::servers::Works::Yes);
    let row = format!("#server-{}", a.window.nova.desk.servers()[0].id);
    let (mut b, _) = joined(&mut a, &book);
    b.until("it is in the list of the other", |s| s.told(&row).contains("Desk"));
    ctrl(&mut b, Key::Char('t'));
    b.say("tool find_tool {\"words\":\"count apples\"}\ntool use_tool {\"tool\":\"$found\",\"arguments\":{}}\nsay I counted");
    b.until("an agent here used it", |s| s.says(".answer").contains("I counted"));
    assert_eq!(site.calls(), ["count"], "{}", b.says(".answer"));

    site.forgets(true);
    let open = a.opens(&row);
    a.press(&format!("{open} [data-does=\"more\"]"));
    a.choose("Try again");
    a.until("it ran out", |s| s.told(&row).contains("Sign in again"));
    connected(&mut b);
    let open = b.opens(&row);
    b.until("where, and what one can do here", |s| {
        s.told(&row).contains("Signed out on Desk") && s.says(&open).contains("Sign in here too")
    });
    site.forgets(false);
    b.press(&format!("{open} [data-does=\"does\"]"));
    allows(&mut b, 1);
    b.until("it has its own", |s| s.window.nova.desk.servers().len() == 2);
    let own = b.window.nova.desk.servers().iter().map(|it| format!("#server-{}", it.id)).find(|it| *it != row).unwrap();
    // The line of this computer takes the place of the other one, and what was open stays open.
    b.run(300.0);
    let stays = own.replace('#', "#open-");
    assert_eq!(b.all(&stays).len(), 1, "it closed by itself: {}", b.says(".shop"));
    b.opens(&own);
    b.until("it works", |s| s.works(&own));
}

/// The window draws the same rows as the host sends. The fake services are exercised separately in the host tests.
#[test]
#[ignore = "needs a graphics card, and somebody who looks"]
fn pictures_of_inbox_actions() {
    use nova_desk::{Press, through::At};
    use nova_model::{
        DONE_THERE, Decision, DecisionId, Does, Down, LOOKS, QUIET, RUN_AGAIN, Row, SETTLED, SOLVED, START, Server,
        ServerId, Way,
    };
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    let there = |name| Way::new(name, Does::There);
    let look = || Way::new(LOOKS, Does::Which);
    let final_way = |name| Way::new(name, Does::Final);
    for (name, source, title, why, ways, press) in [
        (
            "issue",
            "linear",
            "Keep the basket after a restart",
            "PAY-12, assigned to you",
            vec![there(START), there(DONE_THERE)],
            2,
        ),
        (
            "error",
            "sentry",
            "An order has no address",
            "SHOP-1, new error",
            vec![look(), there(SOLVED), there(QUIET)],
            2,
        ),
        ("discussion", "notion", "Can we ship this on Friday?", "On Release notes", vec![there(SETTLED)], 1),
        ("deploy", "vercel", "Deployment of shop failed", "Preview: new receipts", vec![look()], 1),
        (
            "review",
            "github",
            "Look at \"Prices by country\"?",
            "kim asks you to review it.",
            vec![final_way("Approve for kim")],
            0,
        ),
        (
            "checks",
            "github",
            "Checks failed on \"Faster start\"",
            "Failed: window tests.",
            vec![look(), final_way(RUN_AGAIN)],
            1,
        ),
    ] {
        let mut s = Screen::new();
        let shot = |s: &mut Screen, state: &str| {
            for (w, h) in [(1440.0, 900.0), (900.0, 700.0)] {
                s.window.ui.set_viewport(w, h, 2.0);
                s.run(200.0);
                s.picture(&folder.join(format!("act-{name}-{state}-{w}.png")));
            }
        };
        let (id, service) = (DecisionId::new(), ServerId::new());
        let mut card = Decision::new(id, source, title, why, s.window.nova.desk.now() - 120_000);
        card.from = if name == "discussion" { "Grace" } else { "shop" }.into();
        card.url = Some("https://example.com/shop".into());
        card.rev = 10;
        card.replies = matches!(source, "linear" | "notion" | "github");
        let mut rows = vec![];
        if source == "github" {
            card.lines = Some((41, 12));
            card.choices = ways;
            card.choices.push(Way::new("Leave it", Does::Back));
        } else {
            card.same = if name == "discussion" { "said c1" } else { name }.into();
            card.choices.push(Way::new("Done", Does::Back));
            card.choices.extend(ways);
            let target = match source {
                "linear" => "PAY-12",
                "sentry" => "SHOP-1",
                _ => "Release notes",
            };
            card.there = Some((service, target.into()));
            let it: Server = serde_json::from_value(json!({"id": service, "rev": 9, "name": source, "reach": {"address":"https://example.com"}, "on":true, "works":"yes", "made":1})).unwrap();
            rows.push(Row::Server(it));
        }
        let path = s.folder().display().to_string();
        let project = s.window.nova.act(|d| d.make_project(0, "Store", Some(path)));
        s.until("the project", |s| s.window.nova.desk.project(project).is_some());
        rows.push(Row::Decision(card.clone()));
        s.window.nova.act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 10, rows, anew: false }));
        inbox(&mut s);
        let at = At::Need(Need::Decision(id));
        let show = |s: &mut Screen, open| {
            super::change(&mut s.window.nova, |page, _| {
                if (page.through.open() == Some(at)) != open {
                    page.through.toggle(at);
                }
            })
        };
        show(&mut s, false);
        shot(&mut s, "closed");
        show(&mut s, true);
        shot(&mut s, "open");
        assert!((1..=2).contains(&s.all(".need-large .need-answer").len()), "{}", s.text());
        let act = Press::Decide(id, press);
        let mut done = act.clone();
        match card.choices[press as usize].does {
            Does::Which => done = Press::LookIn(id, project),
            Does::There => done = Press::Allow(id, Some(press)),
            _ => {}
        }
        if act != done {
            super::inbox::pressed(&mut s.window.nova, &act);
            shot(&mut s, "asked");
            assert!(!s.all(".need-came").is_empty(), "{}", s.text());
            super::inbox::pressed(&mut s.window.nova, &Press::Shut);
        } else {
            // GitHub already has permission. A person asks for a check or chooses where an agent should look.
            if name == "checks" {
                super::inbox::pressed(&mut s.window.nova, &Press::Decide(id, 0));
                shot(&mut s, "asked");
                super::inbox::pressed(&mut s.window.nova, &Press::Shut);
            } else {
                let mut read = card.clone();
                read.checked = Some(nova_model::Checked::Reads);
                read.rev += 1;
                s.window.nova.act(|d| {
                    d.hear(nova_desk::HERE, Down::Rows { rev: 11, rows: vec![Row::Decision(read)], anew: false })
                });
                shot(&mut s, "asked");
            }
        }
        card.rev += 2;
        card.came = match source {
            "github" => "GitHub CLI isn't signed in.",
            "vercel" => "This project no longer exists.",
            _ => "The service only allows reading.",
        }
        .into();
        s.window
            .nova
            .act(|d| d.hear(nova_desk::HERE, Down::Rows { rev: 12, rows: vec![Row::Decision(card)], anew: false }));
        shot(&mut s, "failed");
        if act != done {
            super::inbox::pressed(&mut s.window.nova, &act);
        }
        super::change(&mut s.window.nova, |page, d| {
            page.through.press(d, &done);
            // Only a picture. Nothing is sent to the host.
            drop(d.take());
        });
        shot(&mut s, "done");
        assert!(!s.all(".need-just").is_empty(), "{}", s.text());
    }
}

/// The whole way of somebody who has never seen it, with every word that stands there: `NOVA_PICTURES=<folder>`, run with
/// `--ignored`.
#[test]
#[ignore = "needs a graphics card, and somebody who looks"]
fn a_stranger_goes_through() {
    use std::io::Write as _;
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    let mut words = std::fs::File::create(folder.join("walk.txt")).unwrap();
    let mut shot = |s: &mut Screen, name: &str| {
        for (w, h) in [(1440.0, 900.0), (900.0, 700.0)] {
            s.window.ui.set_viewport(w, h, 2.0);
            s.run(500.0);
            s.picture(&folder.join(format!("walk-{name}-{w}.png")));
        }
        s.window.ui.set_viewport(1440.0, 900.0, 1.0);
        s.run(200.0);
        writeln!(
            words,
            "== {name}\n{}\n{}\n",
            s.each(".centre button, .centre p, .centre h2, .centre h3, .nova-does button, .nova-does p").join("\n"),
            s.says(".pop:not(.closing), .note")
        )
        .unwrap();
    };

    let mut s = Screen::with(|data| tells(data, "agents.json", &two(Some("2.1.300"), None)));
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    inbox(&mut s);
    shot(&mut s, "01-empty");
    let one = asks(&mut s, "choose Red: as the old one, Green\nsay Painted");
    inbox(&mut s);
    shot(&mut s, "02-one");
    letter(&mut s, '2');
    s.run(200.0);
    shot(&mut s, "03-answered");
    s.until("answered", |s| !waits(s, one));

    // A routine: made, run, stopped, changed, and one that goes wrong.
    s.press("#nova-tile");
    shot(&mut s, "04-nova");
    s.window.nova.act(|d| d.add_routine("Every day at 8 say Two orders came"));
    s.run(200.0);
    s.until("the routine", |s| !s.window.nova.desk.routines().is_empty());
    let id = s.window.nova.desk.routines()[0].id;
    s.press(&format!("#itself-{id} .entry"));
    shot(&mut s, "05-routine");
    s.press(&format!("#itself-{id} [data-does=\"now\"]"));
    s.until("it ran", |s| {
        matches!(
            s.window.nova.desk.routines()[0].runs.first().map(|it| &it.came),
            Some(nova_model::routines::Came::Done(_))
        )
    });
    shot(&mut s, "06-ran");
    s.press("#routine-when");
    s.instead("Every day at 7");
    shot(&mut s, "07-changing");
    s.press("[data-does=leave]");
    s.rewrites(&format!("#itself-{id}"), "Every day at 9", "wait");
    s.until("changed", |s| s.window.nova.desk.routines()[0].what.eq_ignore_ascii_case("wait"));
    s.press(&format!("#itself-{id} [data-does=\"now\"]"));
    s.until("it runs", |s| !s.all(&format!("#itself-{id} [data-does=\"stop\"]")).is_empty());
    shot(&mut s, "08-runs");
    s.press(&format!("#itself-{id} [data-does=\"stop\"]"));
    s.until("stopped", |s| !s.all(&format!("#itself-{id} [data-does=\"now\"]")).is_empty());
    shot(&mut s, "09-stopped");
    s.rewrites(&format!("#itself-{id}"), "Every day at 9", "fail The shop did not answer");
    s.until("changed again", |s| s.window.nova.desk.routines()[0].what.to_lowercase().starts_with("fail"));
    for n in 1..=3 {
        s.press(&format!("#itself-{id} [data-does=\"now\"]"));
        s.until("it went wrong", |s| s.window.nova.desk.routines()[0].wrong == n);
        s.run(200.0);
    }
    shot(&mut s, "10-wrong");
    inbox(&mut s);
    shot(&mut s, "11-inbox-wrong");
    s.press("#nova-tile");
    if s.all(&format!("#itself-{id} [data-does=\"more\"]")).is_empty() {
        s.press(&format!("#itself-{id} .entry"));
    }
    s.press(&format!("#itself-{id} [data-does=\"more\"]"));
    s.choose("Remove");
    s.run(200.0);
    shot(&mut s, "12-removed");

    // Servers: right, slow, dying, and one that nobody answers for.
    connected(&mut s);
    shot(&mut s, "20-connections");
    connects(&mut s, "Acme Tracker");
    shot(&mut s, "21-unknown");
    key(&mut s, Key::Escape);
    connects(&mut s, "npx -y no-such-server-anywhere");
    shot(&mut s, "22-looked");
    s.press("#yes-no");
    s.run(400.0);
    connects(&mut s, "http://127.0.0.1:1/mcp");
    s.run(1500.0);
    shot(&mut s, "23-dead");
    for (n, how) in [("24", "die-start"), ("25", "hang-start")] {
        let at = tempfile::tempdir().unwrap().keep();
        std::fs::write(at.join("behave"), how).unwrap();
        connects(&mut s, &crate::tests::server(&how.replace("-start", "s"), &at, false));
        agrees(&mut s);
        std::thread::sleep(std::time::Duration::from_secs(3));
        s.run(300.0);
        shot(&mut s, &format!("{n}-{how}"));
        key(&mut s, Key::Escape);
        s.run(400.0);
    }
    std::thread::sleep(std::time::Duration::from_secs(30));
    s.run(300.0);
    shot(&mut s, "26-hang-later");
    for it in s.window.nova.desk.servers().iter().map(|it| it.id).collect::<Vec<_>>() {
        if s.all(&format!("#open-server-{it} [data-does=\"remove\"]")).is_empty() {
            s.opens(&format!("#server-{it}"));
        }
        let name = s.window.nova.desk.server(it).unwrap().name.clone();
        shot(&mut s, &format!("27-open-{name}"));
        s.press(&format!("#open-server-{it} [data-does=\"remove\"]"));
        s.run(100.0);
    }
    shot(&mut s, "28-taken-away");
    s.adds("#add-agent");
    s.run(400.0);
    shot(&mut s, "29-add-agent");
    if s.all("#open-program-1 [data-does=\"more\"]").is_empty() {
        s.opens("#program-1");
    }
    shot(&mut s, "30-agent-open");
    s.press("#open-program-1 [data-does=\"more\"]");
    s.choose("Remove");
    s.until("it is out", |s| hears(s, "Claude Code, removed from Nova"));
    shot(&mut s, "31-agent-out");
}

/// On the page of the keys the heads were bold and stood further out, and in the Inbox a row stood 2 beside its head.
#[test]
fn what_stands_under_each_other_begins_on_one_edge() {
    use stencil_ui::css::Property;
    let begins = |s: &mut Screen, all: &str| {
        let all = s.all(all);
        assert!(all.len() > 1, "{}", s.text());
        let mut at: Vec<_> = all
            .into_iter()
            .map(|it| {
                let left = s.rect(it)[0];
                let style = &s.window.ui.node(it).style().computed;
                left + style.length(Property::PaddingLeft).map_or(0.0, |it| it.resolve(&style.length_context(0.0)))
            })
            .collect();
        at.dedup();
        at
    };
    let mut s = Screen::new();
    s.window.nova.act(|d| _ = d.remember(0, "Short answers", None));
    inbox(&mut s);
    s.until("it is known", |s| s.window.nova.desk.memories().len() == 1);
    alt(&mut s, '3');
    s.run(300.0);
    assert_eq!(begins(&mut s, ".inbox .types, .centre-lead, .centre-groups .head, .centre-groups .row-of").len(), 1);
    // What Nova may do on a Mac and each computer with its version have a sign that hangs left of its words, and the words are
    // on the edge of the others. The line to try the keys has none.
    let set = ".set-head, .set .centre-head, .set .plug-head, .set .settings-line:not(.right-line):not(.update-one), .set .right-line .right-name, .set .update-name, .set #right-try";
    for (name, all) in [
        ("appearance", set),
        ("browser", set),
        ("computers", set),
        ("connected", ".shop-yours .shop-head, .shop-yours .shop-line"),
        ("connected", ".shop-adds h3, .shop-grid"),
        ("keys", set),
    ] {
        settings(&mut s, name);
        s.run(300.0);
        if all.contains(".shop-grid") {
            s.every();
            // Three stand beside each other, and the ground of the first of them begins under the head.
            let mut edges = begins(&mut s, ".shop-one");
            edges.sort_by(f32::total_cmp);
            edges.dedup();
            assert_eq!(edges.len(), 3, "{edges:?}");
        }
        let edges = begins(&mut s, all);
        assert_eq!(edges.len(), 1, "{name}: {all}");
        key(&mut s, Key::Escape);
        s.run(300.0);
    }
}

/// "These colored icon things look horrid": every sign stands by itself, 18 wide, and that of a computer 16.
#[test]
fn no_sign_of_a_service_a_skill_an_agent_or_a_computer_stands_in_a_box() {
    let (mut s, _) = shop(1);
    s.window.ui.set_viewport(1440.0, 1400.0, 1.0);
    s.until("both skills", |s| s.all(".skill").len() == 2);
    s.over_nothing();
    s.run(600.0);
    s.home();
    // Where the sign of all of the skills begins.
    let edge = s.part(s.one("#skills"), ".shop-sign");
    let edge = s.rect(edge)[0];
    let rows = s.all(".shop-yours .shop-line");
    assert!(rows.len() > 1, "{}", s.text());
    for row in rows {
        let (sign, words) = (s.bare_sign(row), s.part(row, "b"));
        let side = if sign[2] < 18.0 { 16.0 } else { 18.0 };
        let says = s.window.ui.text_content(row);
        assert_eq!([sign[2], sign[3]], [side, side], "{says}");
        assert_eq!((sign[0] - (18.0 - side) / 2.0, s.rect(words)[0]), (edge, edge + 28.0), "{says}");
    }
}

/// "Lost skills still need icons": one quiet sign for all of them, no coloured square and no letter.
#[test]
fn each_skill_has_the_sign_of_skills_and_the_box_takes_its_place() {
    let (mut s, _) = shop(1);
    s.until("both skills", |s| s.all(".skill").len() == 2);
    let edge = s.part(s.one(".skill-heads"), ".of-name span");
    let edge = s.rect(edge)[0];
    for row in s.all(".skill") {
        let says = s.window.ui.text_content(row);
        let words = s.part(row, ".skill-name");
        assert!((s.rect(words)[0] - edge).abs() < 0.5, "{says}");
        let (sign, box_) = (s.part(row, ".skill-sign .ico"), s.part(row, ".mail-box"));
        let [a, b] = [sign, box_].map(|it| s.rect(it)).map(|it| it[0] + it[2] / 2.0);
        assert!((a - b).abs() < 0.6, "{says}: one place for both, {a} and {b}");
        let seen = |s: &Screen, it: NodeId| {
            s.window.ui.node(it).style().computed.number(stencil_ui::css::Property::Opacity).unwrap_or(1.0)
        };
        let host = s.part(row, ".skill-sign");
        assert_eq!((seen(&s, host), seen(&s, box_)), (1.0, 0.0), "{says}: at rest");
        s.over(row);
        s.run(300.0);
        assert_eq!((seen(&s, host), seen(&s, box_)), (0.0, 1.0), "{says}: under the pointer");
        s.over_nothing();
        s.run(300.0);
    }
    opened(&mut s, "notes");
    assert_eq!(s.all(".shop-of .shop-sign .ico").len(), 1, "and where it is open");
}

/// The head of a group is a word, as it was.
#[test]
fn no_group_of_the_settings_has_a_sign_at_its_head() {
    let mut s = Screen::new();
    let mut seen = 0;
    for name in ["appearance", "sessions", "computers"] {
        s.sheet(name);
        for head in s.all(".set .centre-head") {
            let says = s.window.ui.text_content(head);
            assert!(s.window.ui.query_all_in(head, ".ico, i").unwrap().is_empty(), "{says}");
            seen += 1;
        }
        key(&mut s, Key::Escape);
        s.run(400.0);
    }
    assert!(seen > 4, "{seen}");
}

/// A long Inbox was cut in the middle of a line where its pane ends.
#[test]
fn a_long_inbox_fades_where_it_goes_on() {
    use stencil_ui::css::{Image, Property, Value};
    let mut s = Screen::new();
    let fades = |s: &Screen| matches!(s.window.ui.node(s.one(".mail-list")).style().computed.get(Property::MaskImage), Value::Images(all) if matches!(all.first(), Some(Image::Linear(_))));
    inbox(&mut s);
    assert!(!fades(&s), "all of it is there");
    pulls(s.folder(), &ASKED, &["Faster start"], &["Search fix"]);
    s.until("all of them", |s| s.window.nova.desk.needs().len() == 10);
    s.window.ui.set_viewport(900.0, 500.0, 1.0);
    s.run(300.0);
    assert!(fades(&s));
}

/// A marked row had a white square without its tick as soon as the pointer was gone.
#[test]
fn a_marked_row_shows_its_tick_also_without_the_pointer() {
    use stencil_ui::css::Property;
    let mut s = four_pulls();
    let mark = s.part(line(&s, "Search fix"), ".mail-box");
    s.over(mark);
    s.press_with(mark, PointerButton::Primary);
    s.over_nothing();
    s.run(300.0);
    let tick = s.one(".mail-taken .mail-box .ico");
    let seen = |s: &Screen, it| s.window.ui.node(it).style().computed.number(Property::Opacity).unwrap_or(1.0);
    assert_eq!((seen(&s, tick), seen(&s, s.one(".mail-taken .mail-box"))), (1.0, 1.0));
    // The others show what they are, and no box.
    let others = s.all(".mail-row:not(.mail-taken) > .mail-box");
    assert!(others.len() > 1 && others.iter().all(|it| seen(&s, *it) == 0.0), "{}", others.len());
}

/// In a narrow pane the three dots lay on the last answer.
#[test]
fn the_three_dots_lie_over_no_answer_at_any_width() {
    for words in
        ["choose Red, Green", "choose Keep everything of last year, Only what nobody opened", "ask rm -r builds/2026"]
    {
        let mut s = Screen::new();
        s.asks_first();
        asks(&mut s, &format!("{words}\nwait"));
        inbox(&mut s);
        for wide in [1440.0, 900.0, 700.0, 520.0, 420.0, 360.0] {
            s.window.ui.set_viewport(wide, 900.0, 1.0);
            s.run(300.0);
            let [x, y, w, h] = s.rect(s.one(".need-dots"));
            let answers = s.all(".need-answer");
            assert!(answers.len() > 1, "{}", s.text());
            for it in answers {
                let [ax, ay, aw, ah] = s.rect(it);
                assert!(
                    x >= ax + aw || ax >= x + w || y >= ay + ah || ay >= y + h,
                    "{wide}: over {}",
                    s.window.ui.text_content(it)
                );
            }
        }
    }
}

/// In a narrow pane the number of an answer lay on its words, and what it means was cut at the edge.
#[test]
fn an_answer_is_whole_beside_its_number_at_any_width() {
    let mut s = Screen::new();
    asks(
        &mut s,
        "choose Who gets the money back when a gift is returned? The giver: as the bank wants it, Who returns it: as a voucher that can be used in the shop and in the market for as long as three years, Nobody\nwait",
    );
    inbox(&mut s);
    for wide in [1440.0, 900.0, 700.0, 560.0, 420.0, 360.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        let answers = s.all(".need-answer");
        assert_eq!(answers.len(), 3, "{}", s.text());
        for it in answers {
            let ([x, _, w, _], [kx, _, kw, _]) = (s.rect(it), s.rect(s.part(it, "kbd")));
            let parts = s.window.ui.query_all_in(it, ".need-answer-words > span").unwrap();
            for words in parts {
                let [wx, _, ww, _] = s.rect(words);
                assert!(wx >= kx + kw + 9.0 && wx + ww <= x + w, "{wide}: {}", s.window.ui.text_content(words));
            }
        }
    }
}

#[test]
fn preview_a_plugin_and_cancel() {
    let bundle = tempfile::Builder::new().prefix("tea time ").tempdir().unwrap();
    let at = bundle.path();
    std::fs::create_dir(at.join(".claude-plugin")).unwrap();
    std::fs::write(
        at.join(".claude-plugin/plugin.json"),
        json!({
            "name":"tea", "mcpServers":{"shop":{"command":"echo","args":["tea"]}},
            "hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo ready"}]}]}
        })
        .to_string(),
    )
    .unwrap();
    std::fs::create_dir_all(at.join("skills/cup")).unwrap();
    std::fs::write(at.join("skills/cup/SKILL.md"), "---\nname: cup\ndescription: Make tea\n---\nMake tea").unwrap();
    std::fs::create_dir(at.join("commands")).unwrap();
    std::fs::write(at.join("commands/pour.md"), "Serve tea").unwrap();
    let mut s = Screen::new();
    connected(&mut s);
    connects(&mut s, &format!("\"{}\"", at.display()));
    assert!(s.says("#connect-go").contains("Preview plugin"));
    s.until("the preview", |s| s.all("#plugin-preview").len() == 1);
    assert!(s.window.nova.desk.servers().is_empty());
    let shots = |s: &mut Screen, name: &str| {
        if let Ok(folder) = std::env::var("NOVA_PICTURES") {
            for (w, h) in [(900., 700.), (1440., 900.)] {
                s.window.ui.set_viewport(w, h, 2.);
                s.run(700.);
                s.picture(&std::path::Path::new(&folder).join(format!("{name}-{w}.png")));
            }
        }
    };
    shots(&mut s, "plugin");
    s.press("#plugin-cancel");
    s.until("back", |s| s.all("#plugin-preview").is_empty());
    assert!(s.window.nova.desk.servers().is_empty());
    connects(&mut s, at.to_str().unwrap());
    s.until("choose", |s| s.all("#plugin-part-3").len() == 1);
    assert_eq!(s.all("#plugin-preview [role=switch][aria-checked=true]").len(), 3);
    assert_eq!(s.all("#plugin-part-3[aria-checked=false]").len(), 1);
    let [words, switch] = [".connected-line code", "#plugin-part-0"].map(|it| {
        let it = s.all(it)[0];
        s.rect(it)
    });
    assert!((words[1] + words[3] / 2.0 - switch[1] - switch[3] / 2.0).abs() <= 0.5, "{words:?} {switch:?}");
    s.press("#plugin-part-2");
    s.press("#plugin-add");
    s.until("installed", |s| s.all(PLUGIN).len() == 1);
    let mut s = s.again();
    connected(&mut s);
    s.until("in Connections after restart", |s| s.all(PLUGIN).len() == 1);
    s.opens(PLUGIN);
    assert_eq!(s.each(".shop-more code"), ["Command /pour", "Skill /cup"]);
    // As all that is open there: one edge under its name, no card in a card, one kind of button.
    assert_eq!(s.all(".shop-open .plug-looked").len(), 0);
    let left = |s: &mut Screen, what: &str| {
        let it = s.all(what)[0];
        s.rect(it)[0]
    };
    assert_eq!(left(&mut s, ".shop-of"), left(&mut s, ".shop-more code"));
    assert_eq!(left(&mut s, "#remove-plugin"), left(&mut s, ".shop-more code"));
    assert!(!s.says(".shop-more").contains("Startup"), "it has none");
    assert!(s.window.nova.desk.servers().is_empty());
    shots(&mut s, "installed");
    s.press("#remove-plugin");
    s.until("removed", |s| s.all("[id^=plugin-row-]").is_empty());
}

/// It stood there as a plugin and as a service, with the same name.
#[test]
fn a_plugin_with_a_server_is_one_row_that_says_how_the_server_stands() {
    let (bundle, mail) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let at = bundle.path();
    std::fs::create_dir(at.join(".claude-plugin")).unwrap();
    std::fs::write(at.join(".claude-plugin/plugin.json"), json!({"name": "tea"}).to_string()).unwrap();
    let mut s = Screen::new();
    for (command, works) in [
        (crate::tests::server("tea", mail.path(), false), true),
        (json!({"mcpServers": {"tea": {"command": "nobody-has-this", "args": []}}}).to_string(), false),
    ] {
        std::fs::write(at.join(".mcp.json"), command).unwrap();
        connected(&mut s);
        connects(&mut s, at.to_str().unwrap());
        s.until("the preview", |s| s.all("#plugin-add").len() == 1);
        s.press("#plugin-add");
        s.until("its server was tried", |s| matches!(s.window.nova.desk.servers()[..], [it] if !matches!(it.works, nova_model::servers::Works::Trying)));
        s.until("its row", |s| s.all(PLUGIN).len() == 1);
        s.run(300.0);
        assert!(s.all("[id^=server-]").is_empty(), "{}", s.says(".shop"));
        assert_eq!(s.works(PLUGIN), works, "{}", s.says(".shop-yours"));
        assert_eq!(s.all(".shop-needs [data-does=\"does\"]").len(), usize::from(!works), "{}", s.says(".shop-needs"));
        let open = s.opens(PLUGIN);
        assert_eq!(
            (!s.all(&format!("{open} [role=switch]")).is_empty(), s.says(&open).matches("Remove").count()),
            (true, 1),
            "{}",
            s.says(&open)
        );
        s.press("#remove-plugin");
        s.until("removed with its server", |s| {
            s.all("[id^=plugin-row-]").is_empty() && s.window.nova.desk.servers().is_empty()
        });
        key(&mut s, Key::Escape);
    }
}

#[test]
#[ignore = "needs a graphics card, and somebody who looks"]
fn inbox_and_connections_at_four_sizes() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").unwrap());
    for many in [0, 1, 5, 100] {
        let shot = |s: &mut Screen, name: &str| {
            for (w, h) in [(900.0, 700.0), (1440.0, 900.0)] {
                s.window.ui.set_viewport(w, h, 2.0);
                s.run(700.0);
                s.picture(&folder.join(format!("{name}-{many}-{w}.png")));
            }
        };
        let mut s = Screen::new();
        let asked: Vec<_> = (0..many).map(|n| format!("{} #{}", ASKED[n % ASKED.len()], n + 1)).collect();
        pulls(s.folder(), &asked.iter().map(String::as_str).collect::<Vec<_>>(), &[], &[]);
        s.until("all questions", |s| s.window.nova.desk.needs().len() == many);
        inbox(&mut s);
        shot(&mut s, "inbox");
        let mut s = Screen::with(|data| {
            if many == 0 {
                std::fs::write(data.join("absent"), "").unwrap();
            }
            let agents: Vec<_> = (1..many)
                .map(|n| {
                    json!({
                        "name": format!("local{n}"), "label": format!("Review {n}"), "version": "1.0",
                        "signed_in": n != 2, "sign_in": "echo login"
                    })
                })
                .collect();
            tells(data, "agents.json", &json!(agents));
        });
        connected(&mut s);
        s.until("all installed agents", |s| {
            s.window
                .nova
                .desk
                .agents_at(0)
                .is_some_and(|all| all.iter().filter(|it| it.version.is_some()).count() == many)
        });
        shot(&mut s, "connections");
        // Stay at the foot when the window gets smaller.
        s.wheel(".centre-scroll", 12000.0);
        shot(&mut s, "devices");
    }
}

#[test]
fn connections_checks_stay_in_reach_and_offers_are_named() {
    let mut s = Screen::new();
    connected(&mut s);
    s.window.ui.set_viewport(900.0, 700.0, 2.0);
    s.run(700.0);
    let [_, _, _, height] = s.rect(s.one(".shop-side"));
    assert!(s.rect(s.one(".shop-yours"))[3] <= height, "a single agent fits without scrolling");
    s.press("#shop-dots");
    assert!(s.each(".pop:not(.closing) [role=\"menuitem\"]").contains(&"Check all".to_owned()));
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.every();
    assert_eq!(s.says("#add-mailbox"), "Email account");
    assert!(s.all("#add-agent").is_empty(), "the only one that there is, is here");
    assert_eq!((s.says(".shop h2"), s.each(".shop-adds > h3").pop()), ("Add".into(), Some("Other".into())));
    assert_eq!(
        s.window.ui.attr(s.one("#connect"), "placeholder").unwrap().text().unwrap(),
        "Search, or paste a link or command"
    );
    s.home();
    assert_eq!(s.says("#add-computer"), "Add a computer");
    s.press("#add-computer");
    s.run(300.0);
    // Who was given a link finds that under what is shown.
    // Here no engine makes one, and that it says so stands in its place.
    let [link, shows] = ["#join", ".device-trouble"].map(|it| s.rect(s.one(it)));
    assert_eq!(s.says("#join"), "I have a code");
    assert!(link[1] >= shows[1] + shows[3] && link[1] < shows[1] + shows[3] + 40.0, "{link:?} right under {shows:?}");
}

#[test]
fn the_empty_inbox_names_the_action_and_has_no_second_logo() {
    let mut s = Screen::new();
    inbox(&mut s);
    s.until("what one can connect", |s| !s.all("#connect-mail").is_empty());
    assert_eq!(s.says(".table-none"), "Nothing here yet.", "one sentence is all");
    assert!(s.all("#clear-all").is_empty());
    // The table is there also when nothing stands in it, with its head and its search.
    assert_eq!((s.all(".table-head").len(), s.all("#find-came").len()), (1, 1));
    // 25 December: "Inbox: I'd like to see some of the connector stuff."
    assert_eq!(s.each(".mail-offer .mail-who"), ["Email", "GitHub", "Slack", "Linear", "Notion", "Sentry", "Vercel"]);
    s.press("#connect-linear");
    assert_eq!(s.window.nova.desk.front(), nova_desk::View::Connections, "a press begins there");
}

#[test]
fn a_narrow_review_still_names_its_project() {
    let mut s = Screen::new();
    pulls(s.folder(), &ASKED[..5], &[], &[]);
    s.until("five reviews", |s| s.window.nova.desk.needs().len() == 5);
    s.window.ui.set_viewport(900.0, 700.0, 2.0);
    inbox(&mut s);
    let places = s.each(".mail-one .mail-by-whom");
    assert_eq!(places.len(), 5);
    assert!(s.says(".mail-open .mail-from").contains("shop"), "{}", s.says(".mail-open"));
}

/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact control::tests::pictures_of_an_empty_inbox`
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_an_empty_inbox() {
    let mut takes = crate::talk::tests::takes();
    let mut s = Screen::new();
    inbox(&mut s);
    for (wide, high) in [(900.0, 700.0), (1440.0, 900.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        takes(&mut s, &format!("inbox-empty-{wide}"));
    }
}

/// "Let you customize them, just add different colors."
#[test]
fn a_press_on_the_face_of_nova_changes_its_colour_and_shape_everywhere_and_for_good() {
    let mut s = Screen::new();
    s.until("Nova is known", |s| s.window.nova.desk.nova().is_some());
    s.press("#nova-tile");
    s.run(400.0);
    assert!(s.all(".looks").is_empty(), "nothing of it is there before one asks");
    s.press("#nova-looks");
    s.run(400.0);
    let faces = |s: &Screen| {
        ["#nova-tile .nova-face .glyph", "#nova-looks .glyph"].map(|it| {
            s.window.ui.node(s.one(it)).style().computed.color(stencil_ui::css::Property::Color).to_rgba8().rgb()
        })
    };
    let white = faces(&s);
    s.press("#face-blue");
    s.press("#face-round");
    s.run(400.0);
    let blue = faces(&s);
    assert!(blue[0] == blue[1] && blue != white, "{blue:?}");
    s.until("it is kept", |s| {
        s.window.nova.desk.face().is_some_and(|it| (&*it.color, &*it.shape) == ("blue", "round"))
    });
    assert_eq!(s.all(".look-one.on").len(), 2);
    // Each is seen on every dark ground it stands on, and on white.
    for (key, _) in crate::signs::COLOURS {
        let dot = s.one(&format!("#face-{key} .look-colour"));
        let is =
            s.window.ui.node(dot).style().computed.color(stencil_ui::css::Property::BackgroundColor).to_rgba8().rgb();
        for ground in [[0x12; 3], [0x1c; 3], [0x2e; 3], [0xff; 3]].into_iter().take(if key == "white" { 3 } else { 4 })
        {
            assert!(is.contrast(stencil_ui::color::Rgb8(ground)) >= 3.0, "{key} on {ground:?}");
        }
    }
    if let Ok(folder) = std::env::var("NOVA_PICTURES") {
        for (wide, high) in [(1440.0, 900.0), (1000.0, 660.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.picture(&std::path::Path::new(&folder).join(format!("face-{wide}.png")));
        }
        for (key, _) in crate::signs::COLOURS {
            s.press(&format!("#face-{key}"));
            s.run(200.0);
            s.picture(&std::path::Path::new(&folder).join(format!("face-{key}.png")));
        }
    }
    s.press("#face-blue");
    s.until("again", |s| s.window.nova.desk.face().is_some());
    let mut s = s.again();
    s.until("after a new start", |s| s.window.nova.desk.face().is_some_and(|it| it.color == "blue"));
}

/// All that agents made stands in the Inbox: found by its words, looked for by kind, opened beside the talk it came from,
/// and one press goes to that talk.
#[test]
fn what_all_sessions_made_stands_in_the_library_of_the_inbox() {
    let mut s = Screen::new();
    s.say("quiet tea.md # Tea in winter\\n\\nGreen sells best.\\n\nquiet prices.csv Tea,Price\\nGreen,4\nsay See [it](tea.md) and [the prices](prices.csv).");
    s.until("they are made", |s| s.says(".answer").contains("the prices"));
    s.until("it rests", |s| !s.window.nova.desk.paper(s.window.nova.here().unwrap()).works);
    let maker = s.window.nova.here().unwrap();
    s.window.nova.act(|d| d.go(View::Control));
    s.run(300.0);
    s.key(Key::Char('5'), Modifiers { alt: true, ..Modifiers::default() });
    s.until("the last list, by its key", |s| s.says(".sift") == "Done");
    s.key(Key::Char('4'), Modifiers { alt: true, ..Modifiers::default() });
    // Up to the answer of the engine nobody knows, so nothing is said that may be wrong.
    let nothing = std::cell::Cell::new(false);
    s.until("both", |s| {
        nothing.set(nothing.get() || s.says(".library").contains("Nothing here yet"));
        s.all(".library .piece").len() == 2
    });
    assert!(!nothing.get(), "it said that there is nothing, and there are two");
    // What is in it one sees on its picture.
    s.until("its picture", |s| s.says(".library").contains("Green sells best."));
    library::takes(&mut s, "#made-kind", "Table");
    s.until("only the table", |s| {
        s.all(".library .piece").len() == 1 && s.says(".library .piece").contains("prices.csv")
    });
    library::takes(&mut s, "#made-kind", "All");
    s.run(200.0);
    s.press("#find-made");
    s.types("winter");
    s.run(200.0);
    assert_eq!(s.each(".library .piece-name"), ["tea.md"]);
    s.press(".piece-one");
    s.until("beside its talk", |s| {
        crate::files::tests::named(s) == "tea.md"
            && s.window.nova.desk.tab().unwrap().pane_of(View::Thing(maker)).is_some()
    });
    s.window.nova.act(|d| d.go(View::Control));
    s.run(300.0);
    s.key(Key::Char('4'), Modifiers { alt: true, ..Modifiers::default() });
    s.until("both again", |s| s.all(".library .piece").len() == 2);
    s.press_with(s.all(".piece-more")[0], PointerButton::Primary);
    s.run(200.0);
    s.choose("Open session");
    s.until("its session", |s| s.window.nova.here() == Some(maker));
}

/// `NOVA_PICTURES=<folder> cargo test -- --ignored --exact control::tests::pictures_of_the_library`
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_the_library() {
    let mut takes = crate::talk::tests::takes();
    let mut s = Screen::new();
    let rests =
        |s: &mut Screen| s.until("it rests", |s| !s.window.nova.desk.paper(s.window.nova.here().unwrap()).works);
    let talks = |s: &mut Screen, name: &str, words: &str| {
        if s.window.nova.here().is_some_and(|it| s.window.nova.desk.thing(it).is_some()) {
            s.key(Key::Char('t'), Modifiers { primary: true, ..Modifiers::default() });
            s.run(300.0);
        }
        s.say(words);
        rests(s);
        let it = s.window.nova.here().unwrap();
        s.window.nova.act(|d| d.rename(it, name));
    };
    let plan = crate::canvas::file_of(
        &mut s.window.ui,
        serde_json::json!([
            {"add": "box", "id": "order", "at": [0, 0], "words": "Order", "color": "blue", "fill": "thin"},
            {"add": "box", "id": "till", "at": [300, 0], "words": "Till", "color": "green", "fill": "thin"},
            {"add": "database", "id": "stock", "at": [600, 0], "words": "Stock"},
            {"add": "note", "id": "tea", "at": [310, 190], "words": "Ask before a tea runs out"},
            {"add": "arrow", "from": "order", "to": "till", "words": "paid"},
            {"add": "arrow", "from": "till", "to": "stock"},
        ]),
    );
    talks(
        &mut s,
        "What sold",
        r#"quiet autumn.md # What sold in October\n\nGreen tea sells best, 214 cups a day, and on Sundays twice that.\n
quiet front.svg <svg xmlns='http://www.w3.org/2000/svg' width='880' height='560'><rect width='880' height='560' fill='#38506e'/><rect y='400' width='880' height='160' fill='#24364d'/><circle cx='640' cy='190' r='90' fill='#d9b36c'/><path d='M0 420 L260 210 L430 340 L590 250 L880 430 V560 H0 Z' fill='#1b2a3d'/></svg>
say The [report](autumn.md) and a [front](front.svg) for it."#,
    );
    s.say("quiet autumn.md # What sold in October and November\\n\\nGreen tea still sells best: **214 cups** a day, and on Sundays twice that.\\n\\n- Black tea went up by a third\\n- Mint went out of season\\n\\n## Next month\\n\\nMore green, less mint.\\n\nsay November is in the [report](autumn.md).");
    rests(&mut s);
    talks(
        &mut s,
        "How an order goes",
        &format!(
            r#"quiet way.canvas.stx {plan}
quiet prices.csv Tea,Cup,Pot\nGreen,38,120\nBlack,34,105\nMint,30,96\nOolong,44,138
say The [way of an order](way.canvas.stx) and [the prices](prices.csv)."#
        ),
    );
    talks(
        &mut s,
        "The till",
        r#"quiet till.html <title>The till on one page</title><h1 style='font:700 60px sans-serif'>Till</h1>
quiet week.md ## The week\n\n1. Order green tea\n2. Call the harbour hotel\n3. New sign for the door\n
quiet guests.csv Day,Guests,Tea\nMon,41,Green\nTue,38,Black\nWed,52,Green\nThu,47,Mint\n
quiet sign.svg <svg xmlns='http://www.w3.org/2000/svg' width='880' height='560'><rect width='880' height='560' fill='#f3efe6'/><rect x='150' y='150' width='580' height='260' rx='130' fill='#2f4a3a'/><circle cx='290' cy='280' r='62' fill='#e7c98a'/><rect x='400' y='255' width='230' height='22' rx='11' fill='#f3efe6'/><rect x='400' y='300' width='150' height='22' rx='11' fill='#9fb5a5'/></svg>
say All in [the till](till.html), [the week](week.md), [the guests](guests.csv) and a [sign](sign.svg)."#,
    );
    talks(
        &mut s,
        "Front of the shop",
        r#"quiet cup.svg <svg xmlns='http://www.w3.org/2000/svg' width='500' height='500'><rect width='500' height='500' fill='#e8e0d4'/><path d='M130 180 H340 V300 A105 105 0 0 1 130 300 Z' fill='#5a7a5e'/><path d='M340 210 H380 A45 45 0 0 1 380 300 H338' fill='none' stroke='#5a7a5e' stroke-width='22'/></svg>
tool show {"as": "bar", "title": "Cups by day", "columns": ["Day", "Cups"], "rows": [["Mon", 214], ["Tue", 198], ["Wed", 240], ["Thu", 226], ["Fri", 302]]}
tool show {"as": "table", "title": "Hotels in Oslo", "columns": ["Hotel", "Price"], "rows": [["Nord", 900], ["Fjord", 1240], ["Havn", 780]]}
tool show {"as": "line", "title": "Visitors since spring", "columns": ["Month", "People"], "rows": [["Mar", 410], ["Apr", 520], ["May", 480], ["Jun", 690], ["Jul", 760]]}
say The [cup](cup.svg) for the front."#,
    );
    s.window.nova.act(|d| d.go(View::Control));
    s.run(300.0);
    s.key(Key::Char('4'), Modifiers { alt: true, ..Modifiers::default() });
    s.until("all", |s| s.all(".library .piece").len() == 12);
    for (wide, name) in [(1440.0, "library"), (900.0, "library-900"), (480.0, "library-480"), (2200.0, "library-2200")]
    {
        s.window.ui.set_viewport(wide, 900.0, 2.0);
        s.run(1_500.0);
        // What is drawn beside the pictures of the window comes with the next ones.
        for _ in 0..4 {
            s.image();
            s.run(100.0);
        }
        takes(&mut s, name);
    }
    s.window.ui.set_viewport(1440.0, 900.0, 2.0);
    s.run(300.0);
    s.press_with(s.all(".piece-more")[0], PointerButton::Primary);
    s.run(400.0);
    takes(&mut s, "library-more");
}

/// "The large question is empty", when an agent asked without a word, or its computer went before it said what.
#[test]
fn a_question_without_words_says_at_least_that_it_is_one() {
    use nova_model::{Down, Host, HostId, Mark, PROTOCOL, Row, StartId, Thing, ThingId, Workspace, WorkspaceId};
    let mut s = Screen::new();
    let mut space = Workspace::new(WorkspaceId::new(), "Shop".into(), None, 1);
    space.rev = 1;
    let mut it = Thing::new(ThingId::new(), space.id, nova_model::Kind::Thread { pick: None }, "Letters".into(), 1);
    (it.rev, it.mark) = (1, Mark::Asks);
    s.window.nova.act(|d| {
        d.link("other");
        let host = Host {
            id: HostId::new(),
            name: "Studio".into(),
            system: "macos".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        d.hear("other", Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
        d.hear("other", Down::Rows { rev: 1, rows: vec![Row::Workspace(space), Row::Thing(it)], anew: true });
    });
    s.press("#control");
    s.until("its line", |s| s.all(ASKS).len() == 1);
    assert!(s.says(".mail-one .mail-title").contains("question"), "{}", s.says(".centre"));
    s.press(ASKS);
    read(&mut s);
    assert_eq!(s.says(".need-large h2"), "Has a question for you");
}

/// Three hundred and twenty of them, all with the same words, so that a picture is the same each time.
fn many_known(s: &mut Screen) {
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    crate::news::CAME.set(Some(Default::default()));
    for n in 0..320 {
        let folder = (n % 2 == 1).then(|| "/work/shop".to_owned());
        // Of two that say the same in one place the engine takes only one back.
        s.window.nova.act(|d| _ = d.remember(0, &format!("Prices in kroner, with tax {n}"), folder));
    }
    s.until("all kept", |s| s.window.nova.desk.memories().len() == 320);
    // They are there at once. Each word of the engine that it has one draws the page again, for as long as those come.
    s.until("the engine has them", |_| {
        let twice = |all: &std::collections::BTreeMap<String, usize>| all.values().filter(|it| **it > 1).count() >= 320;
        crate::news::CAME.with_borrow(|all| all.as_ref().is_some_and(twice))
    });
    crate::news::CAME.take();
    memory(s);
    memory::reads(s);
    s.run(400.0);
}

/// The top, the end and one that is open, in both looks.
#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_many_memories() {
    let mut s = Screen::new();
    many_known(&mut s);
    for (ground, look) in [("night", "night"), ("ultra", "ultra"), ("black", "black")] {
        s.window.nova.act(|d| _ = d.set("frame", ground));
        for (wide, high) in [(1440.0, 900.0), (480.0, 900.0)] {
            s.window.ui.set_viewport(wide, high, 1.0);
            s.run(400.0);
            let page = s.one(".centre .centre-scroll");
            for (to, name) in [(0.0, "top"), (1.0e6, "end")] {
                // What was guessed is measured on the way, so the end is asked for again.
                for _ in 0..4 {
                    s.window.ui.scroll_to(page, 0.0, to, stencil_ui::ScrollBehavior::Auto);
                    s.run(100.0);
                }
                s.shots(&format!("memories-{look}-{name}"), &[(wide, high)], 100.0);
                s.window.ui.set_viewport(wide, high, 1.0);
                s.run(100.0);
            }
            s.window.ui.scroll_to(page, 0.0, 0.0, stencil_ui::ScrollBehavior::Auto);
            s.run(100.0);
            let third = s.all("[id^=\"knows-\"] .knows-says")[2];
            s.press_with(third, PointerButton::Primary);
            s.run(400.0);
            s.shots(&format!("memories-{look}-open"), &[(wide, high)], 100.0);
            s.window.ui.set_viewport(wide, high, 1.0);
            super::change(&mut s.window.nova, |page, _| page.shuts());
            s.run(400.0);
        }
    }
}

/// Of many only those near the sight are made, and all that one does with one of them is as with a few.
#[test]
fn of_many_memories_only_those_in_sight_are_made() {
    let mut s = Screen::new();
    many_known(&mut s);
    let rows = |s: &Screen| s.all("[id^=\"knows-\"]").len();
    assert!((5..60).contains(&rows(&s)), "{} rows are made", rows(&s));
    // "It begins with what is new."
    assert_eq!(s.each(".knows-head")[0], "New this week");
    crate::tests::BUILT.set(0);
    crate::news::CAME.set(Some(Default::default()));
    for _ in 0..4 {
        s.wheel(".centre .centre-scroll", 700.0);
    }
    let (built, came) = (crate::tests::BUILT.get(), crate::news::CAME.take());
    assert!(built < 200, "{built} rows were built for four pushes, because of {came:?}");
    let list = s.one(".centre-list");
    let (seen, made) = (s.window.ui.visible_items(list), s.window.ui.mounted_items(list));
    assert!(seen.start > 30 && made.start <= seen.start && seen.end <= made.end, "{seen:?} in {made:?}");
    // One in the middle is opened, forgotten and taken back where it stands.
    let one = s.window.ui.item_element(list, seen.start + 4).unwrap();
    let id = s.window.ui.children(one)[0];
    let id = s.window.ui.attr(id, "id").and_then(|it| it.text()).unwrap().into_owned();
    s.press(&format!("#{id} .knows-says"));
    s.press(&format!("#{id} [data-does=\"forget\"]"));
    s.until("one less", |s| s.window.nova.desk.memories().len() == 319);
    assert_eq!(s.each(".centre-list .need-undo").len(), 1);
    s.press(".centre-list .need-undo");
    s.until("it is back", |s| s.window.nova.desk.memories().len() == 320);
    s.live(1_000.0, |_, _| ());
    assert_eq!(s.window.nova.desk.memories().len(), 320, "it stays when the engine has answered");
    // The keys lead out of what is in sight.
    let here = |s: &mut Screen| s.all(".centre-list .knows.here").first().map(|it| s.rect(*it));
    for _ in 0..40 {
        key(&mut s, Key::Down);
    }
    s.run(300.0);
    let [_, y, _, h] = here(&mut s).expect("the keys are at one that is made");
    assert!(y > 0.0 && y + h < 900.0, "it is in sight: {y}");
}

/// Does it phone home? One line says it where one looks for that, and whom exactly stands under the pointer.
#[test]
fn the_settings_say_that_there_is_no_telemetry_and_whom_nova_asks() {
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    s.sheet("computers");
    s.run(400.0);
    let line = s.one("#tells-nobody");
    let says = "No telemetry. Nova goes online for updates, prices and your own computers.";
    assert_eq!(s.window.ui.text_content(line), says);
    let whom = s.window.ui.attr(line, "title").and_then(|it| Some(it.text()?.into_owned())).unwrap();
    for one in ["GitHub", "npm", "PyPI", "relay"] {
        assert!(whom.contains(one), "{whom}");
    }
}

/// "In every program" stood right over "Nova over other apps".
#[test]
fn no_heading_of_the_keys_says_what_its_line_says() {
    let mut s = Screen::new();
    settings(&mut s, "keys");
    s.run(400.0);
    let words =
        |s: &Screen, what: &str| -> Vec<_> { s.all(what).iter().map(|it| s.window.ui.text_content(*it)).collect() };
    let (heads, lines) = (words(&s, ".settings-keys h3"), words(&s, ".settings-keys .settings-line"));
    assert_eq!(heads.len(), 3);
    // The first one stands right over that line.
    let end = heads[0].split(' ').skip(1).collect::<Vec<_>>().join(" ");
    assert!(end.is_empty() || !lines[0].contains(&end), "{} and {}", heads[0], lines[0]);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures_of_no_telemetry() {
    let mut s = Screen::new();
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    s.sheet("computers");
    s.run(400.0);
    let line = s.one("#tells-nobody");
    for ground in ["night", "ultra"] {
        s.window.nova.act(|d| d.set("frame", ground));
        for (wide, high) in [(480.0, 800.0), (860.0, 800.0), (1440.0, 900.0)] {
            // The page is longer in a narrow window.
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Nearest);
            s.shots(&format!("minute-telemetry-{ground}"), &[(wide, high)], 400.0);
        }
    }
}

/// What the box learned can be seen to be there, and goes with one press.
#[test]
fn what_the_box_learned_is_forgotten_with_one_press() {
    let mut s = Screen::new();
    s.sheet("sessions");
    s.until("the switches", |s| !s.all("#help-learns").is_empty());
    assert!(s.all("#forget-habits").is_empty(), "nothing was learned yet");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.types("say It works.");
    s.key(Key::Enter, Modifiers::default());
    s.until("an answer", |s| s.says(".row-answer").contains("It works"));
    s.sheet("sessions");
    s.until("what it learned", |s| !s.all("#forget-habits").is_empty());
    let line = s.one("#forget-habits");
    for ground in ["gray", "black"] {
        s.window.nova.act(|d| d.set("frame", ground));
        for (wide, high) in [(480.0, 800.0), (860.0, 800.0), (1440.0, 900.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(400.0);
            s.window.ui.scroll_into_view(line, stencil_ui::ScrollBlock::Center);
            s.shots(&format!("learns-{ground}"), &[(wide, high)], 400.0);
        }
    }
    s.press("#forget-habits");
    s.run(400.0);
    assert!(s.all("#forget-habits").is_empty() && !s.window.nova.desk.has_habits());
    assert!(s.window.nova.desk.learns(), "it still learns");
}

#[test]
fn setup_here_previews_a_plugin_folder_before_installing_anything() {
    let bundle = tempfile::Builder::new().prefix("tea time ").tempdir().unwrap();
    let at = bundle.path();
    std::fs::create_dir(at.join(".claude-plugin")).unwrap();
    std::fs::write(at.join(".claude-plugin/plugin.json"), json!({"name": "tea"}).to_string()).unwrap();
    std::fs::create_dir(at.join("commands")).unwrap();
    std::fs::write(at.join("commands/pour.md"), "Serve tea").unwrap();
    let mut s = Screen::new();
    connected(&mut s);
    for look in ["dusk", "night"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.run(400.);
        s.shot(&format!("setup-connections-{look}"));
    }
    s.adds("#setup-here");
    s.run(300.);
    s.press("#set-plugin");
    let (dialog, then) = s.window.nova.take_dialogs().pop().expect("a folder picker");
    assert!(matches!(dialog.pick, stencil_window::system::Pick::Directories));
    then(&mut s.window.nova, vec![at.into()]);
    s.until("the preview", |s| s.says("#plugin-preview").contains("tea"));
    for look in ["dusk", "night"] {
        s.window.nova.act(|d| _ = d.set("frame", look));
        s.run(400.);
        s.shot(&format!("setup-plugin-{look}"));
    }
    assert!(s.window.nova.desk.plugins.is_empty());
    s.press("#plugin-cancel");
    s.until("it went away", |s| s.all("#plugin-preview").is_empty());
    assert!(s.window.nova.desk.plugins.is_empty() && s.window.nova.desk.servers().is_empty());
}

#[test]
fn setup_here_can_connect_a_service_while_the_other_computer_is_online() {
    use crate::devices::tests::{joined, screen};
    let (site, book) = (Orchard::open(), iroh::address_lookup::memory::MemoryLookup::new());
    let mut a = screen("Desk", &book);
    connected(&mut a);
    connects(&mut a, &site.link());
    allows(&mut a, 1);
    a.until("connected", |s| s.window.nova.desk.servers()[0].works == nova_model::servers::Works::Yes);
    let row = format!("#server-{}", a.window.nova.desk.servers()[0].id);
    let (mut b, _) = joined(&mut a, &book);
    b.until("remote row", |s| s.told(&row).contains("Desk"));
    b.window.ui.scroll_into_view(b.one(&row), stencil_ui::ScrollBlock::Center);
    b.run(400.);
    assert!(b.act_says(&row).contains("Sign in here too"), "{}", b.told(&row));
    assert_eq!(b.window.nova.desk.servers().len(), 1);
    b.acts(&row);
    allows(&mut b, 1);
    b.until("both work", |s| {
        let all = s.window.nova.desk.servers();
        all.len() == 2 && all.iter().all(|it| it.works == nova_model::servers::Works::Yes)
    });
    b.run(400.);
    assert!(!b.says(".shop").contains("Sign in here too"));
    assert_eq!(a.window.nova.desk.servers().len(), 1);
}

#[test]
fn setup_here_shows_a_local_refusal_even_when_the_paired_service_works() {
    use super::connect::{For, waits};
    use crate::devices::tests::{joined, screen};
    use crate::float::Ask;
    let (site, book) = (Orchard::open(), iroh::address_lookup::memory::MemoryLookup::new());
    let mut a = screen("Desk", &book);
    connected(&mut a);
    connects(&mut a, &site.link());
    allows(&mut a, 1);
    a.until("connected", |s| s.window.nova.desk.servers()[0].works == nova_model::servers::Works::Yes);
    let (mut b, _) = joined(&mut a, &book);
    b.until("the question", |s| !s.all("#yes-no").is_empty());
    b.press("#yes-no");
    b.run(400.);
    let service = nova_desk::services::pretend("Linear", &site.link());
    b.until("paired service", |s| s.window.nova.desk.servers().iter().any(|it| service.is(it)));
    b.window.nova.yes_or_no(Ask {
        title: "Connect Linear?".into(),
        yes: "Connect",
        does: Box::new(move |n, yes| {
            waits(n, For::Service(service), yes, |n| {
                n.act(|d| d.added = Some(nova_desk::Added::No("Local add refused".into())));
            })
        }),
        ..Ask::default()
    });
    b.run(400.);
    b.press("#yes");
    b.run(400.);
    assert_eq!(b.says(".yes-title"), "Local add refused");
    assert_eq!(b.window.nova.desk.servers().len(), 1);
}

#[test]
fn setup_here_keeps_the_project_of_a_listed_service() {
    use crate::devices::tests::{joined, screen};
    let (site, book) = (Orchard::open(), iroh::address_lookup::memory::MemoryLookup::new());
    let project = format!("{}?project_ref=orchard", site.link());
    let mut a = screen("Desk", &book);
    connected(&mut a);
    connects(&mut a, &project);
    allows(&mut a, 1);
    a.until("the project works", |s| s.window.nova.desk.servers()[0].works == nova_model::servers::Works::Yes);
    let id = a.window.nova.desk.servers()[0].id;
    let reach = a.window.nova.desk.servers()[0].reach.clone();
    assert_eq!(reach, nova_model::servers::Reach::Address(project));
    nova_desk::services::pretend("Supabase", &site.link());
    let (mut b, _) = joined(&mut a, &book);
    let row = format!("#server-{id}");
    b.until("it is there", |s| !s.all(&row).is_empty());
    assert_eq!(b.act_says(&row), "Sign in here too");
    b.acts(&row);
    b.run(400.);
    assert!(b.says(".yes-title").contains("Supabase"));
    assert!(b.window.nova.went.is_empty());
    b.press("#yes");
    allows(&mut b, 1);
    b.until("connected on both", |s| {
        let servers = s.window.nova.desk.servers();
        servers.len() == 2 && servers.iter().all(|it| it.works == nova_model::servers::Works::Yes)
    });
    assert!(b.window.nova.desk.servers().iter().all(|it| it.reach == reach));
    b.run(400.);
    assert!(!b.told(&row).contains("Sign in here too"));
}

/// A question whose answer the computer refused: it knows nothing of it. One is in another talk when that comes back.
fn refused(s: &mut Screen) {
    use nova_model::{Ask, AskId, AskKind, AskState, Body, Choice, Down, Item, ItemId, Mark, Row, Thing, Wants};
    s.press("#new-tab");
    s.say("say One");
    s.until("an answer", |s| s.says(".answer").contains("One"));
    let there = s.window.nova.here().unwrap();
    s.until("one has seen it done", |s| s.window.nova.desk.thing(there).is_some_and(|it| it.mark == Mark::Seen));
    s.press("#new-tab");
    s.say("say Here");
    s.until("one is in a talk", |s| s.says(".answer").contains("Here"));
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
    let of = nova_desk::notice::About::Need(nova_desk::Need::Asks(there));
    s.until("its words", |s| s.window.nova.desk.notice(of).is_some_and(|it| it.answers.len() > 1));
    let it = s.window.nova.desk.notice(of).unwrap();
    super::inbox::replies(&mut s.window.nova, of, it.leads, &it.answers[0]);
    s.until("it was refused", |s| {
        s.window.nova.desk.card(nova_desk::Need::Asks(there), None).is_some_and(|it| !it.came.is_empty())
    });
    s.run(700.0);
}

/// Its line in the Inbox says why it is there again, and what one opens from there says it in its place.
#[test]
fn an_answer_that_was_refused_says_so_wherever_one_answers_again() {
    let mut s = Screen::new();
    refused(&mut s);
    let says = nova_desk::words::CHOOSE_AGAIN;
    let whole = |s: &Screen| s.says(".window");
    assert!(!whole(&s).contains("didn't go through"), "nothing lies over the work: {}", whole(&s));
    // The Inbox is a table now: its line says it, and what one opens from there says it in its place.
    s.press("#control");
    s.run(500.0);
    assert_eq!(s.says(".mail-waits .mail-about"), says, "{}", s.says(".mail-list"));
    assert_eq!(whole(&s).matches(says).count(), 1, "{}", whole(&s));
    s.press(".mail-waits");
    s.run(500.0);
    assert_eq!(s.says(".need-came"), says);
    assert_eq!(whole(&s).matches("didn't go through").count(), 1, "{}", whole(&s));
    assert!(s.all(".need-undo").is_empty(), "nothing says that it is answered: {}", whole(&s));
    let asks = s.window.nova.desk.needs()[0];
    let asks = s.window.nova.desk.session_of(asks).unwrap().id;
    let done = s.window.nova.desk.done_lately();
    assert!(!done.iter().any(|it| it.1 == nova_desk::Done::Thing(asks)), "it is not done: {done:?}");
}

/// In a low window the head on its ribbon is a third of the sheet. The wheel moves the page also there, by ticks and by fingers.
#[test]
fn the_wheel_over_the_head_of_the_settings_moves_the_page() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(480.0, 560.0, 1.0);
    s.sheet("sessions");
    s.run(600.0);
    let at = |s: &Screen| s.window.ui.node(s.one(".set .centre-scroll")).scroll.y;
    let turns = |s: &mut Screen, dy: f32, precise: bool| {
        let (x, y) = s.middle(s.one(".set-head"));
        let (phase, momentum, mods) = Default::default();
        s.does(stencil_ui::InputEvent::Wheel { x, y, dx: 0.0, dy, precise, phase, momentum, mods });
    };
    turns(&mut s, 60.0, true);
    s.frame();
    assert_eq!(at(&s), 60.0, "by fingers it goes with the hand");
    // Two ticks before the first has arrived go as far as two.
    turns(&mut s, 40.0, false);
    turns(&mut s, 40.0, false);
    s.run(600.0);
    assert_eq!(at(&s), 140.0);
    turns(&mut s, -9_000.0, false);
    s.run(600.0);
    assert_eq!(at(&s), 0.0);
}

/// A session that waits for its plan was counted among those at work, with a comb that turned and a clock beside it, while the end
/// of the same page said that one agent goes on.
#[test]
fn one_that_waits_for_its_plan_is_in_progress_without_a_clock_and_counts_for_nobody_at_work() {
    let mut s = Screen::new();
    let waits = thread(&mut s, "limit 95", |s| s.says(".session .end").starts_with("Until "));
    inbox(&mut s);
    // Nobody is at work, and it can still be found and stopped.
    assert_eq!(apart(&mut s), ["In progress", "Done"]);
    s.sifts(&["In progress"]);
    s.run(300.0);
    let row = |s: &Screen| {
        s.all(".row-of").into_iter().find(|it| s.window.ui.text_content(*it).contains("Limit 95")).unwrap()
    };
    let one = row(&s);
    assert_eq!(s.window.ui.query_all_in(one, ".held .ico").unwrap().len(), 1, "the sign that it has in the list");
    assert!(s.window.ui.query_all_in(one, ".glyph").unwrap().is_empty(), "nothing turns");
    let says = s.window.ui.text_content(one);
    assert!(says.contains("Until "), "until when: {says}");
    let before = says;
    s.run(5_000.0);
    let one = row(&s);
    assert_eq!(s.window.ui.text_content(one), before, "no second is counted");
    s.over(one);
    let stop = s.part(one, "[data-does=\"stop\"]");
    s.press_with(stop, PointerButton::Primary);
    s.until("it is taken back", |s| s.window.nova.desk.waits_for_plan(waits).is_none());
}
