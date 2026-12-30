use nova_desk::{HERE, View};
use nova_model::{Down, Mark, Row, Thing, ThingId, Work};
use stencil_ui::css::Property;
use stencil_ui::{InputEvent, Key, Modifiers, Pointer, PointerButton};

use super::{FEW, NARROW};
use crate::nova::box_id;
use crate::talk::tests::{asks_for_a_sign_in, hears_in, job, thing};
use crate::tests::Screen;

/// So many in one session, called "Part 1" and so on, and the list of them beside it.
fn parts(s: &mut Screen, many: usize) -> (ThingId, Vec<ThingId>) {
    let (of, who) = job(s, many, 0);
    let named = who.iter().enumerate();
    named.for_each(|(n, it)| turns(s, &[*it], 650 + n as u64, |it| it.name = format!("Part {}", n + 1)));
    s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
    s.run(400.0);
    (of, who)
}

fn turns(s: &mut Screen, who: &[ThingId], rev: u64, does: impl Fn(&mut Thing)) {
    let rows = who.iter().map(|it| {
        let mut it = s.window.nova.desk.thing(*it).unwrap().clone();
        it.rev = rev;
        does(&mut it);
        Row::Thing(it)
    });
    let rows = rows.collect();
    s.window.nova.act(|d| d.hear(HERE, Down::Rows { rev, rows, anew: false }));
    s.frame();
}

fn done(it: &mut Thing) {
    (it.mark, it.line) = (Mark::Seen, "Two places are wrong, and both are mended.".into());
}

fn names(s: &Screen) -> Vec<String> {
    s.each(".helpers-line .helper-name .fades")
}

fn here(s: &Screen) -> String {
    s.each(".helpers-line.on .helper-name .fades").concat()
}

/// A key as the system gives it: its letter comes only when nothing took the key.
fn strikes(s: &mut Screen, letter: char) {
    if !s.takes_key(Key::Char(letter), Modifiers::default()) {
        s.does(InputEvent::Text(letter.to_string()));
    }
    s.run(32.0);
}

fn field(s: &Screen, of: ThingId) -> String {
    s.typed(&format!(".helpers textarea[id=\"{}\"]", box_id(of))).to_owned()
}

fn goes(s: &mut Screen, key: Key) {
    s.key(key, Modifiers::default());
    s.run(60.0);
}

/// The pointer goes off the list, to the left side of the window.
fn leaves(s: &mut Screen) {
    s.does(InputEvent::PointerMove { x: 120.0, y: 300.0, pointer: Pointer::default(), mods: Modifiers::default() });
}

fn away(s: &mut Screen) {
    leaves(s);
    s.frame();
}

/// A press on the line with this name, wherever it stands.
fn chooses(s: &mut Screen, name: &str) {
    let at = names(s).iter().position(|it| it == name).unwrap();
    s.press_with(s.all(".helpers-line .helper")[at], PointerButton::Primary);
}

fn start(name: &str, words: &str) -> String {
    format!("tool start {{\"words\": \"{words}\", \"name\": \"{name}\"}}\n")
}

fn mini(away: Option<i64>) -> Option<Box<nova_model::afar::On>> {
    let host = nova_model::Host {
        id: nova_model::HostId::new(),
        name: "Mac mini".into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: String::new(),
    };
    Some(Box::new(nova_model::afar::On { host, nick: None, away, lost: false }))
}

/// One that works on another computer has the sign of that before its time, in the list of the helpers and in the list of
/// the sessions. The names and the words of all of them stay in line.
#[test]
fn a_helper_on_another_computer_has_its_sign_in_both_lists() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 3);
    assert!(s.all(".helper-on").is_empty(), "beside this one nobody has a sign");
    turns(&mut s, &[who[1]], 700, |it| it.on = mini(None));
    s.run(300.0);
    let signs = s.all(".helpers-line .helper-on");
    assert_eq!(signs.len(), 1);
    let line = s.window.ui.closest(signs[0], ".helpers-line").unwrap();
    assert!(s.window.ui.text_content(line).contains("Part 2"));
    let title = |s: &Screen, it| s.window.ui.attr(it, "title").and_then(|it| it.text().map(|it| it.into_owned()));
    assert_eq!(title(&s, signs[0]).as_deref(), Some("Mac mini"));
    let drawn = s.rect(s.one(".helpers-line .helper-on .ico"));
    assert_eq!(drawn[2..], [16.0, 16.0], "the size that it is drawn for");
    let time = s.rect(s.all(".helpers-line .helper-time")[1]);
    assert!(drawn[0] + drawn[2] <= time[0], "{drawn:?} before {time:?}");
    for part in [".helpers-line .helper-name", ".helpers-line .helper-now"] {
        let all: Vec<_> = s.all(part).into_iter().map(|it| s.rect(it)[0]).collect();
        assert!(all.len() == 3 && all.iter().all(|it| *it == all[0]), "{part} in one column: {all:?}");
    }
    let entry = s.window.nova.desk.entry(who[1]).unwrap();
    assert_eq!((entry.on, entry.nick.as_str()), ("Mac mini", "Mini"));
    s.shot("a-helper-elsewhere");
    turns(&mut s, &[who[1]], 701, |it| it.on = mini(Some(5)));
    s.run(300.0);
    let line = s.window.ui.closest(s.one(".helpers-line .helper-on"), ".helpers-line").unwrap();
    let says = s.window.ui.text_content(line);
    assert!(says.contains("Mac mini is away"), "{says}");
}

/// Under the box of its talk stands the computer that it works on. This one has no numbers of that, and says so.
#[test]
fn under_the_box_of_a_helper_elsewhere_stands_its_computer() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 3);
    turns(&mut s, &[who[1]], 700, |it| it.on = mini(None));
    s.window.nova.act(|d| d.go(View::Thing(who[1])));
    s.run(400.0);
    let button = format!("[id=\"says-computers-{}\"]", who[1]);
    assert_eq!(s.says(&format!("{button} .fades")), "Mac mini");
    s.press(&button);
    s.run(200.0);
    assert_eq!(s.says(".note:not(.bye)"), "It works on Mac mini");
    assert!(s.all(".foot-more").is_empty(), "nothing opens that would be empty");
}

/// Up and down go from one to the next, and its talk stands below at once. What one began to write to one comes back with it.
#[test]
fn half_typed_words_come_back_with_their_helper() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 5);
    assert_eq!(names(&s), ["Part 1", "Part 2", "Part 3", "Part 4", "Part 5"]);
    assert_eq!((here(&s), s.says(".helpers-many")), ("Part 1".into(), "5 helpers5 at work".into()));
    goes(&mut s, Key::Down);
    assert_eq!(here(&s), "Part 2");
    s.types("The bl");
    goes(&mut s, Key::Down);
    assert_eq!(here(&s), "Part 2", "with words in the box the key is the caret's");
    s.press_with(s.all(".helpers-line .helper")[2], PointerButton::Primary);
    s.run(100.0);
    assert_eq!((here(&s), field(&s, who[2])), ("Part 3".into(), String::new()));
    s.types("Yes, and");
    s.press_with(s.all(".helpers-line .helper")[1], PointerButton::Primary);
    s.run(100.0);
    assert_eq!(field(&s, who[1]), "The bl");
    s.press_with(s.all(".helpers-line .helper")[2], PointerButton::Primary);
    s.run(100.0);
    assert_eq!(field(&s, who[2]), "Yes, and");
}

/// The one whose talk one reads stays, whoever begins, asks or ends meanwhile. Its line may stand elsewhere then.
#[test]
fn the_choice_stays_while_others_finish() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (of, who) = parts(&mut s, 5);
    goes(&mut s, Key::Down);
    away(&mut s);
    turns(&mut s, &who[..1], 700, done);
    turns(&mut s, &who[4..], 701, |it| it.mark = Mark::Asks);
    s.run(300.0);
    assert_eq!(names(&s), ["Part 5", "Part 2", "Part 3", "Part 4", "Part 1"]);
    assert_eq!((here(&s), s.window.nova.desk.looked_at(of)), ("Part 2".into(), Some(who[1])));
    assert_eq!(s.says(".helpers-many"), "5 helpers1 needs you, 3 at work, 1 done");
    assert_eq!(s.says(".helpers-line .calls-you .helper-now"), "Needs you", "what it asks is not known yet");
    let ground = s.rect(s.one(".helpers-ground"));
    assert_eq!(ground, s.rect(s.one(".helpers-line.on")), "the ground lies under its line");
}

/// The block in the talk and the list beside it stand over the same helpers, so they say the same of them, however they are.
#[test]
fn both_heads_say_the_same_of_those_who_help() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 5);
    let heads = |s: &Screen| {
        let list = (s.says(".helpers-many b"), s.says(".helpers-many .fades"));
        let says = [s.says(".job-asks"), s.says(".job-done")].map(|it| it.trim().to_owned());
        let says = crate::marks::listed(&says.each_ref().map(String::as_str));
        assert_eq!((s.says(".job-name"), says), list);
        list
    };
    let is = |name: &str, says: &str| (name.to_owned(), says.to_owned());
    assert_eq!(heads(&s), is("5 helpers", "5 at work"));
    turns(&mut s, &who[3..], 700, |it| it.waits = true);
    assert_eq!(heads(&s), is("5 helpers", "3 at work, 2 wait"), "who waits for a place is not at work");
    turns(&mut s, &who[..1], 701, |it| it.mark = Mark::Asks);
    assert_eq!(heads(&s), is("5 helpers", "1 needs you, 2 at work, 2 wait"));
    turns(&mut s, &who[1..2], 702, done);
    assert_eq!(heads(&s), is("5 helpers", "1 needs you, 1 at work, 2 wait, 1 done"));
    turns(&mut s, &who[2..3], 703, |it| it.mark = Mark::Stopped);
    assert_eq!(heads(&s), is("5 helpers", "1 needs you, 1 failed, 2 wait, 1 done"));
    turns(&mut s, &who[4..], 704, |it| (it.waits, it.mark, it.line) = (false, Mark::Seen, nova_model::STOPPED.into()));
    assert_eq!(heads(&s), is("5 helpers", "1 needs you, 1 failed, 1 waits, 1 done, 1 stopped"));
    for (n, it) in [who[0], who[3]].into_iter().enumerate() {
        turns(&mut s, &[it], 705 + n as u64, |it| {
            it.waits = false;
            done(it);
        });
    }
    let (name, says) = heads(&s);
    assert_eq!(name, "3 of 5 helpers done");
    assert!(says.starts_with("1 failed, 1 stopped, "), "and how long it took: {says}");
}

/// Nothing changes places under the pointer. When it left all of it goes to its place in one movement.
#[test]
fn the_order_holds_under_the_pointer() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.window.rate.screen = 120.0;
    let (_, who) = parts(&mut s, 5);
    s.over(s.all(".helpers-line .helper")[3]);
    turns(&mut s, &who[..2], 700, done);
    turns(&mut s, &who[4..], 701, |it| it.mark = Mark::Asks);
    s.run(1_000.0);
    assert_eq!(names(&s), ["Part 1", "Part 2", "Part 3", "Part 4", "Part 5"]);
    let last = s.all(".helpers-line")[4];
    let stood = s.rect(last)[1];
    leaves(&mut s);
    let (mut way, mut grounds) = (vec![], vec![]);
    for _ in 0..40 {
        s.frame_at(s.now + 1000.0 / 120.0);
        way.push(s.rect(last)[1]);
        grounds.push(s.window.ui.node(last).style().computed.color(Property::BackgroundColor).a());
    }
    assert!(grounds[2] > 0.9 && grounds[39] < 0.01, "it goes over the others, and no words mix: {grounds:?}");
    assert_eq!(names(&s), ["Part 5", "Part 3", "Part 4", "Part 1", "Part 2"]);
    assert!(way.windows(2).all(|it| it[1] <= it[0] + 0.1), "{way:?}");
    assert!((stood - way[39] - 4.0 * 32.0).abs() < 1.0, "{stood} {way:?}");
    let steps = way.windows(2).filter(|it| it[0] - it[1] > 0.5).count();
    assert!(steps > 6, "it is seen on its way: {way:?}");
}

/// Two ask, and each is answered at its own box. The first that needs the person stands there when the list opens.
#[test]
fn an_answer_goes_to_the_one_it_was_asked_by() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.say(&format!(
        "{}{}{}say They ask.",
        start("Till", "wait"),
        start("Letter", "choose Send it, Not yet, Never"),
        start("Stock", "choose Count it, Leave it, Burn it")
    ));
    let of = thing(&s);
    s.until("both ask", |s| {
        s.window.nova.desk.helpers_of(of).iter().filter(|it| it.asks).count() == 2 && !s.all(".question").is_empty()
    });
    s.until("a card calls", |s| !s.all(".call").is_empty());
    s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
    s.until("the first that asks", |s| !s.all(".helpers .question .pill").is_empty());
    assert_eq!(here(&s), "Letter");
    assert_eq!(s.each(".helpers .question kbd"), ["1", "2", "3"]);
    // The question stands in the line of who asks, and no card says it once more over the list.
    let says = s.each(".helpers-line .calls-you .helper-now");
    assert!(says.len() == 2 && says.iter().all(|it| !it.is_empty() && it != "Needs you"), "{says:?}");
    // Right after another one was chosen a digit does nothing: it was meant for what stood there before.
    s.run(700.0);
    assert!(s.all(".call").is_empty());
    goes(&mut s, Key::Down);
    s.until("the other", |s| here(s) == "Stock" && s.says(".helpers .question").contains("Burn it"));
    strikes(&mut s, '3');
    let asks = |s: &Screen| s.window.nova.desk.helpers_of(of).iter().filter(|it| it.asks).count();
    assert_eq!((asks(&s), s.typed(".helpers textarea.field")), (2, ""), "too soon, and it is no word either");
    s.run(600.0);
    // One wrote something there and took it back: the digit is the beginning of a sentence.
    s.types("H");
    s.backspace();
    strikes(&mut s, '1');
    assert_eq!((asks(&s), s.typed(".helpers textarea.field")), (2, "1"));
    s.backspace();
    s.press_with(s.all(".helpers .question .pill")[0], PointerButton::Primary);
    s.until("one is left", |s| asks(s) == 1);
    let name = |s: &Screen| {
        s.window.nova.desk.helpers_of(of).into_iter().find(|it| it.asks).map(|it| it.does).unwrap_or_default()
    };
    assert_eq!(name(&s), "Letter");
    // With an empty box in which nothing was written it answers.
    chooses(&mut s, "Letter");
    s.until("its question", |s| here(s) == "Letter" && s.says(".helpers .question").contains("Not yet"));
    s.run(700.0);
    strikes(&mut s, '2');
    s.until("nobody asks", |s| asks(s) == 0);
    s.until("it heard that", |s| s.each(".helpers .answered").iter().any(|it| it.contains("Not yet")));
}

/// A digit answers a question there at once. What wants to run a command or to use a sign-in is no such question.
#[test]
fn no_digit_allows_what_a_helper_wants_to_do() {
    for (signs, answers) in [(false, &["Allow", "Do not allow"][..]), (true, &nova_model::SITE_MAY[..])] {
        let mut s = Screen::new();
        s.asks_first();
        s.window.ui.set_viewport(1600.0, 900.0, 1.0);
        s.say(&format!("{}say It asks.", start("Cleaner", "ask rm -r old")));
        let of = thing(&s);
        s.until("it asks", |s| s.window.nova.desk.helpers_of(of).iter().any(|it| it.asks));
        let helper = s.window.nova.desk.helpers_of(of)[0].thing.unwrap();
        s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
        s.until("its question", |s| !s.all(".helpers .question .pill").is_empty());
        if signs {
            hears_in(&mut s, helper, [asks_for_a_sign_in()]);
            s.until("the other question", |s| s.all(".helpers .question:not(.question-goes) .pill").len() == 3);
        }
        s.run(700.0);
        assert_eq!(s.each(".helpers .question .pill"), answers);
        // Nothing was written there yet, so a digit that is an answer would be given now.
        strikes(&mut s, '1');
        s.run(300.0);
        assert_eq!((s.window.nova.desk.questions(helper).len(), s.typed(".helpers textarea.field")), (1, "1"));
    }
}

/// Seen is only one whose talk stands there, and in a pane that is too low none does.
#[test]
fn one_is_seen_when_its_talk_stands_there_and_not_in_a_pane_too_low() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.window.nova.act(|d| d.focus(true));
    let (_, who) = parts(&mut s, 3);
    goes(&mut s, Key::Down);
    // From a pane with room to one in which the box covers the talk, in small steps.
    let mut cases = [0; 3];
    for step in 0..30 {
        s.window.ui.set_viewport(1600.0, 560.0 - 10.0 * step as f32, 1.0);
        s.run(100.0);
        let [talk, box_] = [".helpers-below .talk-scroll", ".helpers-below .dock"].map(|it| s.rect(s.one(it))[3]);
        let sight = talk - box_;
        let drawn = s.window.nova.desk.helpers_read().collect::<Vec<_>>();
        assert_eq!(drawn, if sight >= 48.0 { vec![who[1]] } else { vec![] }, "one sees {sight} of it");
        cases[if sight >= 48.0 { 0 } else { usize::from(sight <= 0.0) + 1 }] += 1;
    }
    assert!(cases.iter().all(|it| *it > 0), "with room, with a strip of it, and with none: {cases:?}");
}

/// Where the talk is painted, picture by picture, for as long as it is there.
fn way(s: &mut Screen) -> Vec<f32> {
    let mut all = vec![];
    for _ in 0..40 {
        s.frame_at(s.now + 1000.0 / 120.0);
        let Some(it) = s.all(".helpers-below").first().copied() else { break };
        all.push(s.window.ui.rect_now(it).raw().x);
    }
    all
}

/// In a narrow pane the list stands alone. Going to one slides it over the list, and Escape goes back, step by step.
#[test]
fn in_a_narrow_pane_one_slides_over_the_list_and_back() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(400.0, 860.0, 1.0);
    let (of, _) = parts(&mut s, 5);
    let wide = s.rect(s.one(".helpers"))[2];
    assert!(wide <= NARROW, "{wide}");
    assert!(s.all(".helpers-below").is_empty() && s.all(".helpers-all").len() == 1);
    s.press_with(s.all(".helpers-line .helper")[1], PointerButton::Primary);
    let shows = |s: &Screen| {
        let list = s.window.ui.node(s.one(".helpers-list")).style();
        list.computed.number(Property::Opacity).unwrap_or(1.0)
    };
    assert_eq!(shows(&s), 1.0, "the list stands there until it is covered");
    let comes = way(&mut s);
    assert_eq!(shows(&s), 0.0, "and is not drawn under it");
    let [there, _, its, _] = s.rect(s.one(".helpers-below"));
    assert!(comes[0] > there + 20.0 && comes.windows(2).all(|it| it[0] >= it[1]), "from the right: {comes:?}");
    assert_eq!((comes.last(), its), (Some(&there), wide));
    assert!(s.says(".helpers-head").starts_with("Part 2") && !s.says(".helpers-head").contains("5 helpers"));
    s.press(".helpers-back");
    let goes_back = way(&mut s);
    assert!(goes_back[0] < there + wide - 20.0 && goes_back.windows(2).all(|it| it[0] <= it[1]), "{goes_back:?}");
    s.run(100.0);
    assert!(s.all(".helpers-below").is_empty() && s.says(".helpers-many").contains("5 helpers"));
    s.press_with(s.all(".helpers-line .helper")[1], PointerButton::Primary);
    s.run(300.0);
    goes(&mut s, Key::Escape);
    s.run(300.0);
    assert!(s.all(".helpers-below").is_empty() && s.all(".helpers").len() == 1);
    goes(&mut s, Key::Escape);
    s.run(300.0);
    assert!(s.all(".helpers").is_empty());
    assert_eq!(s.window.nova.desk.front(), View::Thing(of));
}

/// When all are done the list says of each what it was asked and what came of it. All of them go into the box of the session
/// with one press, and nothing is sent.
#[test]
fn when_all_are_done_it_is_a_report_that_goes_into_the_talk() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (of, who) = parts(&mut s, 3);
    turns(&mut s, &who, 700, done);
    s.run(200.0);
    assert_eq!((here(&s), s.all(".helpers-came").len()), ("Part 1".into(), 0), "nothing jumps while one reads");
    goes(&mut s, Key::Escape);
    assert_eq!(s.all(".helpers-came").len(), 3);
    assert_eq!(s.each(".helpers-asked")[0], "Look at reads the till and say what is wrong there");
    assert_eq!(s.each(".helpers-says")[0], "Two places are wrong, and both are mended.");
    assert_eq!(s.says(".helpers-many b"), "3 helpers done");
    s.press("#helpers-take");
    s.run(200.0);
    assert_eq!(s.window.nova.desk.front(), View::Thing(of));
    assert_eq!(s.window.nova.desk.paper(of).files.len(), 3);
    let field = s.one(&format!("[id=\"{}\"]", box_id(of)));
    assert_eq!(s.window.ui.focused(), Some(field));
}

/// Twenty five have groups, each with its number. Those that wait are one line, and of those that are done eight have one.
#[test]
fn many_stand_in_groups() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 25);
    away(&mut s);
    turns(&mut s, &who[..1], 700, |it| it.mark = Mark::Asks);
    turns(&mut s, &who[7..13], 701, |it| it.waits = true);
    turns(&mut s, &who[13..], 702, done);
    s.run(300.0);
    assert_eq!(s.each(".helpers-group"), ["Needs you1", "At work6", "Wait for a place6", "Done12"]);
    assert_eq!(s.each(".helpers-pile .fades"), ["Part 8, Part 9, Part 10, Part 11, Part 12, Part 13"]);
    assert_eq!((names(&s).len(), s.says(".helpers .job-more")), (7 + FEW, "4 more".into()));
    let [list, all] = [".helpers-list", ".helpers"].map(|it| s.rect(s.one(it))[3]);
    assert!(list <= all / 2.0 + 0.5, "{list} of {all}");
    s.window.ui.scroll_into_view(s.one(".helpers .job-more"), stencil_ui::ScrollBlock::Nearest);
    s.press(".helpers .job-more");
    s.run(100.0);
    assert_eq!(names(&s).len(), 7 + 12);
}

/// "To all 5" is a choice in the box, and what one began to write to all of them stays there.
#[test]
fn words_to_all_are_a_choice_in_the_box() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    s.say(&format!("{}{}say They are at it.", start("Till", "wait"), start("Stock", "wait")));
    let of = thing(&s);
    s.until("both work", |s| s.window.nova.desk.helpers_of(of).iter().filter(|it| it.took.is_none()).count() == 2);
    s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
    s.until("one of them", |s| here(s) == "Till");
    s.run(200.0);
    assert_eq!(s.says(".helpers-to"), "To Till");
    s.press(".helpers-to");
    s.choose("To all 2");
    s.run(200.0);
    assert!(s.all(".helpers-below").is_empty());
    s.types("Only the front");
    goes(&mut s, Key::Escape);
    s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
    s.run(200.0);
    super::tells_all(&mut s.window.nova, of);
    s.run(200.0);
    assert_eq!(s.typed(".helpers-all textarea"), "Only the front");
    if cfg!(target_os = "macos") {
        assert!(crate::glass_tests::glass(&s, s.one(".helpers-all .box")).1);
    }
    goes(&mut s, Key::Enter);
    let said = |s: &Screen, it: ThingId| s.window.nova.desk.rows(it) > 0;
    let who: Vec<_> = s.window.nova.desk.helpers_of(of).into_iter().filter_map(|it| it.thing).collect();
    s.window.nova.act(|d| d.go(View::Thing(who[0])));
    s.until("the first has it", |s| said(s, who[0]) && s.text().contains("Only the front"));
    s.window.nova.act(|d| d.go(View::Thing(who[1])));
    s.until("and the other", |s| said(s, who[1]) && s.text().contains("Only the front"));
}

/// Enter with an empty box opens the one that is looked at whole, beside its session.
#[test]
fn enter_with_an_empty_box_opens_it_whole() {
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 1.0);
    let (_, who) = parts(&mut s, 3);
    goes(&mut s, Key::Down);
    goes(&mut s, Key::Enter);
    s.run(200.0);
    assert_eq!(s.window.nova.desk.front(), View::Thing(who[1]));
}

/// `NOVA_PICTURES=<folder>`: five at work, one that asks, twenty five, all done, wide, a half and 400.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_those_who_help() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").expect("a folder for the pictures"));
    for (kind, many) in [("five", 5), ("many", 25), ("done", 5)] {
        let mut s = Screen::new();
        s.window.ui.set_viewport(1920.0, 900.0, 2.0);
        let (of, who) = parts(&mut s, many);
        away(&mut s);
        match kind {
            "done" => {
                turns(&mut s, &who, 700, done);
                super::tells_all(&mut s.window.nova, of);
            }
            "many" => {
                turns(&mut s, &who[..1], 700, |it| {
                    (it.mark, it.line) = (Mark::Asks, "May I change the prices?".into())
                });
                turns(&mut s, &who[7..13], 701, |it| it.waits = true);
                turns(&mut s, &who[13..], 702, done);
            }
            _ => turns(&mut s, &who[3..], 700, |it| (it.waits, it.line) = (true, "Waits for a place".into())),
        }
        for (wide, high) in [(1920.0, 900.0), (1440.0, 900.0), (1000.0, 800.0), (400.0, 860.0)] {
            s.window.ui.set_viewport(wide, high, 2.0);
            s.run(500.0);
            s.picture(&folder.join(format!("{kind}-{wide}.png")));
        }
    }
    let mut s = Screen::new();
    s.asks_first();
    s.window.ui.set_viewport(1920.0, 900.0, 2.0);
    s.say(&format!(
        "{}{}{}say They look at it.",
        start("Till", "read pay.ts\\nsay The till rounds twice.\\nrun npm test\\nwait"),
        start("Prices", "read prices.ts\\nsay The till takes the prices from this file and rounds them once more.\\nask npm run prices"),
        start("Letter", "say Two groups name the same gap.\\nwait")
    ));
    let of = thing(&s);
    s.until("one asks", |s| s.window.nova.desk.helpers_of(of).iter().any(|it| it.asks));
    s.window.nova.act_then_type(|d| d.view_beside(of, View::Helpers(of)));
    s.until("its question", |s| !s.all(".helpers .question").is_empty());
    away(&mut s);
    for (wide, high) in [(1920.0, 900.0), (1440.0, 900.0), (400.0, 860.0)] {
        s.window.ui.set_viewport(wide, high, 2.0);
        s.run(400.0);
        if wide < 500.0 {
            s.picture(&folder.join("asks-400-list.png"));
            s.press_with(s.all(".helpers-line .helper")[0], PointerButton::Primary);
            s.run(400.0);
            away(&mut s);
        }
        s.picture(&folder.join(format!("asks-{wide}.png")));
    }
}

/// Going from one to the next, and one that finishes. 120 pictures a second: `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "a film to look at"]
fn film_of_going_from_one_to_the_next() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").expect("a folder for the film"));
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 820.0, 2.0);
    s.window.rate.screen = 120.0;
    let (_, who) = parts(&mut s, 5);
    away(&mut s);
    for n in 0..300_usize {
        match n {
            24 | 84 => {
                s.press_with(s.all(".helpers-line .helper")[if n == 24 { 1 } else { 3 }], PointerButton::Primary)
            }
            100 => leaves(&mut s),
            150 => turns(&mut s, &who[..1], 700, done),
            220 => turns(&mut s, &who[4..], 701, |it| it.mark = Mark::Asks),
            _ => {}
        }
        s.frame_at(s.now + 1000.0 / 120.0);
        s.picture(&folder.join(format!("goes-{n:04}.png")));
    }
    assert_eq!(names(&s), ["Part 5", "Part 2", "Part 3", "Part 4", "Part 1"]);
}

/// In a narrow pane: one comes over the list and goes back. `NOVA_PICTURES=<folder>`.
#[test]
#[ignore = "a film to look at"]
fn film_of_one_that_comes_over_the_list() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_PICTURES").expect("a folder for the film"));
    let mut s = Screen::new();
    s.window.ui.set_viewport(400.0, 700.0, 2.0);
    s.window.rate.screen = 120.0;
    parts(&mut s, 5);
    for n in 0..150_usize {
        match n {
            24 => s.press_with(s.all(".helpers-line .helper")[1], PointerButton::Primary),
            84 => s.press(".helpers-back"),
            _ => {}
        }
        s.frame_at(s.now + 1000.0 / 120.0);
        s.picture(&folder.join(format!("over-{n:04}.png")));
    }
}

/// Five write at once beside the list, and one goes from one to the next: how long a picture takes. In a release build.
#[test]
#[ignore = "a measurement"]
fn what_the_list_costs_while_five_write() {
    let gpu = crate::tests::gpu();
    let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
    let mut s = Screen::new();
    s.window.ui.set_viewport(1600.0, 900.0, 2.0);
    s.window.rate.screen = 120.0;
    let (_, who) = parts(&mut s, 5);
    let mut took = vec![];
    for n in 0..1_200_usize {
        let from = std::time::Instant::now();
        if n % 4 == 0 {
            turns(&mut s, &who[n / 4 % 5..][..1], 1_000 + n as u64, |it| {
                (it.mark, it.line) = (Mark::Working { work: Work::Run }, format!("Reading page {n}"));
            });
        }
        if n % 60 == 30 {
            s.key(if n / 240 % 2 == 0 { Key::Down } else { Key::Up }, Modifiers::default());
        }
        s.frame_at(s.now + 1000.0 / 120.0);
        s.window.ui.scene(&gpu, &mut renderer);
        took.push(from.elapsed().as_secs_f64() * 1_000.0);
    }
    took.sort_unstable_by(f64::total_cmp);
    println!("PANE {:.2} ms at 95 of 100, {:.2} ms at most", took[1_140], took[1_199]);
}
