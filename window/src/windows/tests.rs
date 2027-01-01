//! Lending without a screen: what the person sees and presses, over pretend windows. What really happens in a window is
//! tested in nova-windows.

use nova_desk::View;
use nova_model::ThingId;
use nova_windows::{Holder, News, Open, Program, WindowId};
use stencil_ui::{Key, Modifiers};
use uuid::Uuid;

use super::{Lending, hears, seen};
use crate::tests::Screen;

pub fn window(id: usize, name: &str, no: Option<&'static str>) -> Open {
    Open {
        id: WindowId(id),
        name: name.into(),
        program: "Shop".into(),
        of: Some(Program { process: 7, since: 1 }),
        size: (600, 400),
        no,
    }
}

/// One thread, and windows of another program, of which one cannot be lent.
fn start() -> (Screen, ThingId) {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("an answer", |s| s.says(".answer").contains("Hello"));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    let no = "It has more rights than Nova.";
    s.window.nova.my::<Lending>().pretend =
        vec![window(1, "Order form", None), window(2, "Rights", Some(no)), window(3, "Stock list", None)];
    let thing = s.window.nova.here().unwrap();
    (s, thing)
}

pub fn news(s: &mut Screen, news: News) {
    let id = seen(&s.window.nova).lent[0].id;
    hears(&mut s.window.nova, id, news);
    s.run(48.0);
}

fn sheet(s: &mut Screen, thing: ThingId) {
    s.press(&format!("#plus-{thing}"));
    s.choose("Let an agent use a window");
    s.run(300.0);
}

fn lend(s: &mut Screen, thing: ThingId) {
    sheet(s, thing);
    s.press("#window-0");
    s.run(300.0);
}

fn shown(s: &Screen, thing: ThingId) -> bool {
    s.window.nova.desk.tab().unwrap().panes().iter().any(|p| p.view == View::Windows(thing))
}

fn names(s: &Screen) -> Vec<String> {
    seen(&s.window.nova).lent.iter().map(|it| it.name.clone()).collect()
}

/// What the agent was told last by a tool.
fn told(s: &Screen) -> String {
    s.log().lines().rev().find(|l| l.starts_with("tool ")).unwrap_or_default().into()
}

pub fn lies_open(s: &mut Screen, all: Vec<Open>) {
    s.window.nova.my::<Lending>().pretend = all;
}

/// What was lent is given back, as the system says it. A pretended window says nothing by itself.
pub fn all_gone(s: &mut Screen) {
    let all: Vec<_> = seen(&s.window.nova).lent.iter().map(|it| it.id).collect();
    all.into_iter().for_each(|id| hears(&mut s.window.nova, id, News::Gone(String::new())));
    s.run(48.0);
}

pub fn is_ended(s: &Screen) -> bool {
    seen(&s.window.nova).did.last() == Some(&"end")
}

pub fn did(s: &mut Screen) -> Vec<&'static str> {
    std::mem::take(&mut s.window.nova.my::<Lending>().did)
}

#[test]
fn the_plus_lends_a_window_with_three_presses() {
    let (mut s, thing) = start();
    sheet(&mut s, thing);
    let all = s.says(".lend-tile");
    assert_eq!(
        all, "Order formShop\nStock listShop\nRightsIt has more rights than Nova.",
        "what cannot be lent stands last"
    );
    let last = s.one("#window-2");
    s.press_with(last, stencil_ui::PointerButton::Primary);
    assert!(names(&s).is_empty() && s.all(".lend-sheet").len() == 1, "and cannot be pressed");
    s.press("#window-0");
    s.run(300.0);
    assert!(s.all(".lend-sheet").is_empty());
    assert_eq!(s.says(".lent-pill"), "Nova may use this windowStop lending");
    let front = s.window.nova.desk.front();
    assert!(shown(&s, thing) && front == View::Thing(thing), "it is shown beside the session, where one types on");
    s.say("tool read {\"what\":\"Order form\"}");
    s.until("the agent reaches it", |s| told(s).contains("not lent any more"));

    sheet(&mut s, thing);
    assert!(s.says(".lend-tile").starts_with("Stock listShop"), "what is lent is not offered again");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert!(s.all(".lend-sheet").is_empty() && names(&s) == ["Order form"]);
}

/// There is no thread yet that a pane could belong to. It comes with the first words.
#[test]
fn a_window_lent_in_a_new_tab_is_shown_when_its_thread_begins() {
    let (mut s, _) = start();
    s.press("#new-tab");
    let new = s.window.nova.here().unwrap();
    lend(&mut s, new);
    assert!(s.says(".box .chip") == "Order form" && !shown(&s, new), "in the box, like a file");
    s.say("say Here");
    s.until("it is shown", |s| shown(s, new));
    assert!(s.all(".box .chip").is_empty(), "and once");
    s.types("and more");
    assert_eq!(s.window.nova.desk.paper(new).text, "and more", "where one types on");
}

#[test]
fn a_yes_lends_the_window_that_an_agent_means() {
    let (mut s, thing) = start();
    let asks = |s: &mut Screen, window: &str| {
        s.say(&format!("tool borrow {{\"window\":\"{window}\",\"why\":\"The numbers are only there.\"}}"));
        s.until("it asks", |s| !s.all(".question .pill.likely").is_empty() && !s.all(".meant").is_empty());
        // A question that follows another within a second ignores a second press for 350 ms.
        s.run(400.0);
    };
    asks(&mut s, "stock");
    assert_eq!(s.says(".meant"), "Stock list, Shop");
    assert!(names(&s).is_empty(), "nothing is lent by asking");
    s.press(".question .pill:nth-child(3)");
    s.until("it hears the no", |s| told(s).contains("Do without that window"));
    assert!(names(&s).is_empty());

    s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.all(".question").is_empty());
    // One that comes within a second after the last does not take a press at once: that could be a double one.
    s.run(1100.0);
    asks(&mut s, "stock");
    s.press(".question .pill.likely");
    s.until("it has it", |s| told(s).contains("lends it to you"));
    assert_eq!(names(&s), ["Stock list"]);

    // By a name that says nothing: the yes leads to the choice, and without one nothing is answered.
    s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.all(".question").is_empty());
    s.run(1100.0);
    asks(&mut s, "warehouse");
    assert_eq!(s.says(".meant"), "You choose the window next.");
    s.press(".question .pill.likely");
    s.run(300.0);
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert!(s.all(".lend-sheet").is_empty() && s.all(".question").len() == 1, "the question still stands");
    s.press(".question .pill.likely");
    s.run(300.0);
    s.press("#window-0");
    s.until("it has that one", |s| told(s).contains("Order form"));
    assert_eq!(names(&s), ["Stock list", "Order form"]);
    assert!(shown(&s, thing) && s.window.nova.desk.front() == View::Thing(thing), "and the keyboard stays in the box");
}

/// A program that is on this computer and not open.
pub fn installed(s: &mut Screen, name: &str, whole: bool) {
    let it = nova_windows::Installed { name: name.into(), file: name.into(), runs: name.into(), whole };
    s.window.nova.my::<Lending>().opening.pretend.push(it);
}

pub fn of(id: usize, name: &str, program: &str, process: u32) -> Open {
    Open { program: program.into(), of: Some(Program { process, since: 1 }), ..window(id, name, None) }
}

#[test]
fn a_program_that_is_not_open_opens_once_after_the_question_and_its_window_is_lent() {
    let (mut s, _) = start();
    installed(&mut s, "Ledger", true);
    did(&mut s);
    borrows(&mut s, "Ledger");
    s.until("it is found", |s| s.says(".meant") == "Ledger isn't open yet.");
    assert_eq!(s.says(".question .pill"), "Open and lend\nOpen and lend all of Ledger\nNot now");
    assert!(!did(&mut s).contains(&"starts"), "nothing opens by asking");
    let asked = |s: &Screen| {
        let question =
            s.window.ui.attr(s.one(".question"), "aria-label").and_then(|it| it.text()).unwrap().into_owned();
        (s.says(".question .asked span"), question)
    };
    let opens = "May I open Ledger?".to_owned();
    assert_eq!(asked(&s), (opens.clone(), opens.clone()), "no window is there to use");
    s.press(".question .pill:nth-child(2)");
    s.until("it opens", |s| s.says(".meant") == "Ledger is opening.");
    assert_eq!(s.says(".question .pill"), "Not now", "it opens once, and one can still say no");
    assert_eq!(asked(&s).0, opens, "the words stay while it opens");
    // A window that shows for a moment only, as many programs begin, and one of another program.
    let mut all =
        vec![window(1, "Order form", None), of(20, "Ledger", "Ledger", 30), of(21, "Ledger help", "Paper", 31)];
    lies_open(&mut s, all.clone());
    s.run(700.0);
    all[1] = of(22, "Book of 2026", "Ledger", 30);
    lies_open(&mut s, all.clone());
    s.run(700.0);
    assert!(names(&s).is_empty(), "it waits until one stays");
    s.until("it has it", |s| told(s).contains("lends it to you, and every other window"));
    assert_eq!(names(&s), ["Book of 2026"]);
    assert_eq!(did(&mut s).iter().filter(|it| **it == "starts").count(), 1);
    all.push(of(23, "Book of 2025", "Ledger", 30));
    lies_open(&mut s, all);
    borrows_unasked(&mut s, "Book of 2025");
}

#[test]
fn a_no_while_a_program_opens_lends_nothing() {
    let (mut s, _) = start();
    installed(&mut s, "Ledger", true);
    borrows(&mut s, "Ledger");
    s.until("it is found", |s| s.says(".meant").contains("isn't open yet."));
    s.press(".question .pill:nth-child(1)");
    s.press(".question .pill");
    s.run(100.0);
    assert_eq!(s.says(".meant"), "Ledger is opening.", "a double press is no no");
    s.run(400.0);
    s.press(".question .pill");
    s.until("it hears the no", |s| told(s).contains("Do without that window"));
    lies_open(&mut s, vec![of(22, "Book of 2026", "Ledger", 30)]);
    s.run(3000.0);
    assert!(names(&s).is_empty());
}

#[test]
fn a_program_that_opens_no_window_is_said_and_not_opened_again() {
    let (mut s, _) = start();
    installed(&mut s, "Ledger", true);
    did(&mut s);
    borrows(&mut s, "Ledger");
    s.until("it is found", |s| s.says(".meant").contains("isn't open yet."));
    s.press(".question .pill:nth-child(1)");
    s.until("it opens", |s| s.says(".meant") == "Ledger is opening.");
    s.window.nova.my::<Lending>().opening.hurries();
    s.until("it is said", |s| s.text().contains("Ledger showed no window that Nova can lend."));
    s.until("the person chooses", |s| s.says(".meant") == "You choose the window next.");
    s.run(400.0);
    s.press(".question .pill:nth-child(1)");
    s.run(300.0);
    assert_eq!(s.all(".lend-sheet").len(), 1);
    assert_eq!(did(&mut s).iter().filter(|it| **it == "starts").count(), 1);
}

/// A terminal and the like open too, and one window of them is lent as ever.
#[test]
fn a_program_that_is_lent_window_by_window_opens_without_the_answer_for_all_of_it() {
    let (mut s, _) = start();
    installed(&mut s, "Terminal", false);
    borrows(&mut s, "Terminal");
    s.until("it is found", |s| s.says(".meant") == "Terminal isn't open yet.");
    assert_eq!(s.says(".question .pill"), "Open and lend\nNot now");
    s.press(".question .pill:nth-child(1)");
    s.until("it opens", |s| s.says(".meant") == "Terminal is opening.");
    lies_open(&mut s, vec![Open { of: None, ..of(22, "Prompt", "Terminal", 30) }]);
    s.until("it has it", |s| told(s).contains("lends it to you"));
    s.until("one window alone", |s| s.says(".lent-pill") == "Nova may use this windowStop lending");
}

/// An agent asks for a window, and the question stands there.
fn borrows(s: &mut Screen, window: &str) {
    rests(s);
    s.say(&format!("tool borrow {{\"window\":\"{window}\"}}"));
    s.until("it asks", |s| !s.all(".question .pill").is_empty() && !s.all(".meant").is_empty());
    s.run(400.0);
}

/// Nothing is asked and nobody works. A question that follows another within a second takes no press at once.
fn rests(s: &mut Screen) {
    s.until("it rests", |s| s.window.nova.desk.running().is_empty() && s.all(".question").is_empty());
    s.run(1100.0);
}

fn borrows_unasked(s: &mut Screen, window: &str) {
    rests(s);
    s.say(&format!("tool borrow {{\"window\":\"{window}\"}}"));
    s.until("it has it without a question", |s| {
        told(s).contains("lends you its whole program") && told(s).contains(window)
    });
}

#[test]
fn a_yes_for_a_program_lends_its_other_windows_without_a_question_until_it_is_taken_back() {
    let (mut s, _) = start();
    let mut all = seen(&s.window.nova).pretend.clone();
    // It says the same of itself and is another one.
    all.push(Open { of: Some(Program { process: 7, since: 2 }), ..window(4, "Price tags", None) });
    all.push(Open {
        of: Some(Program { process: 9, since: 1 }),
        program: "Paper".into(),
        ..window(5, "Letters", None)
    });
    lies_open(&mut s, all);
    borrows(&mut s, "Stock list");
    assert_eq!(s.says(".question .pill"), "Share window\nLend Shop for this session\nNot now");
    s.press(".question .pill:nth-child(2)");
    s.until("it has it", |s| told(s).contains("lends it to you"));
    assert_eq!(names(&s), ["Stock list"]);
    s.until("one sees that it is all of it", |s| s.says(".lent-pill") == "Nova can use all of ShopStop lending");

    did(&mut s);
    borrows_unasked(&mut s, "Order form");
    assert_eq!(names(&s), ["Stock list", "Order form"]);
    assert!(did(&mut s).contains(&"warns"), "nobody chose this one by hand, so what it sends waits a moment");
    assert!(s.text().contains("Took \"Order form\" of Shop"), "the talk says so: {}", s.text());

    // One that only says that it is the same program, and another one.
    for other in ["Price tags", "Letters"] {
        borrows(&mut s, other);
        s.press(".question .pill:nth-child(3)");
        s.until("it hears the no", |s| told(s).contains("Do without that window"));
    }

    rests(&mut s);
    did(&mut s);
    s.press(".lent:nth-child(1) .lent-pill button");
    s.run(300.0);
    assert_eq!(did(&mut s), ["end", "end"], "its windows go with it");
}

/// There is one way to end it, and it stands there while an agent works in it too. Escape takes only the window it is in.
#[test]
fn a_whole_program_is_one_press_from_its_end_while_an_agent_works_in_it() {
    let (mut s, _) = start();
    borrows(&mut s, "Stock list");
    s.press(".question .pill:nth-child(2)");
    s.until("it has it", |s| told(s).contains("lends it to you"));
    borrows_unasked(&mut s, "Order form");
    rests(&mut s);
    s.say("wait");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    news(&mut s, News::Held(Holder::Agent(Uuid::now_v7())));
    assert!(s.says(".lent-pill").starts_with("Nova uses this windowStop lending"), "{}", s.says(".lent-pill"));
    did(&mut s);
    s.key(Key::Escape, Modifiers::default());
    s.run(100.0);
    assert_eq!(did(&mut s), ["take"]);
    news(&mut s, News::Held(Holder::Agent(Uuid::now_v7())));
    s.press(".lent:nth-child(1) .lent-pill button");
    s.run(300.0);
    assert_eq!(did(&mut s), ["end", "end"]);
}

/// A second document, or a question of the program itself in a window of its own. What was open before stays where it is.
#[test]
fn a_new_window_of_a_program_that_is_lent_comes_along_and_one_of_another_program_does_not() {
    let (mut s, _) = start();
    borrows(&mut s, "Stock list");
    s.press(".question .pill:nth-child(2)");
    s.until("it has it", |s| told(s).contains("lends it to you"));
    rests(&mut s);
    let mut all = seen(&s.window.nova).pretend.clone();
    all.push(window(4, "Save changes?", None));
    all.push(Open {
        of: Some(Program { process: 9, since: 1 }),
        program: "Paper".into(),
        ..window(5, "Letters", None)
    });
    // One that is lent window by window, as a terminal is, also when the lent one started it.
    all.push(Open { of: None, program: "Terminal".into(), ..window(9, "Prompt", None) });
    lies_open(&mut s, all.clone());
    did(&mut s);
    s.say("tool read {\"what\":\"Stock list\"}");
    s.until("it came along", |s| told(s).contains("opened while you worked"));
    assert_eq!(names(&s), ["Stock list", "Save changes?"]);
    assert!(did(&mut s).contains(&"warns"), "nobody chose this one by hand");

    // At most three are lent, and the others wait until they are asked for.
    rests(&mut s);
    all.extend([window(6, "Till one", None), window(7, "Till two", None)]);
    lies_open(&mut s, all);
    s.say("tool read {\"what\":\"Stock list\"}");
    s.until("one more came", |s| names(s).len() == 3);
    rests(&mut s);
    assert_eq!(names(&s), ["Stock list", "Save changes?", "Till one"]);
}

/// It opened after the yes and the agent asked for it by its name, before Nova saw that it is new.
#[test]
fn a_new_window_that_an_agent_borrows_by_name_is_lent_once() {
    let (mut s, _) = start();
    borrows(&mut s, "Stock list");
    s.press(".question .pill:nth-child(2)");
    s.until("it has it", |s| told(s).contains("lends it to you"));
    lies_open(&mut s, vec![window(3, "Stock list", None), window(4, "Prices", None)]);
    borrows_unasked(&mut s, "Prices");
    assert_eq!(names(&s), ["Stock list", "Prices"]);
}

/// What stood on the button is lent and nothing else: the window that fits became one of another program meanwhile.
#[test]
fn a_press_lends_no_program_that_came_into_the_question_just_now() {
    for (button, now, says) in [
        (2, "Paper", "Share Paper for this session"),
        (1, "Paper", "Share window"),
        // Another one that calls itself the same.
        (2, "Shop", "Share Shop for this session"),
    ] {
        let (mut s, _) = start();
        borrows(&mut s, "Stock list");
        let other =
            Open { of: Some(Program { process: 9, since: 1 }), program: now.into(), ..window(8, "Stock list", None) };
        lies_open(&mut s, vec![other]);
        // While the button goes down it is looked at anew.
        s.window.nova.my::<Lending>().fits_at = 0.0;
        s.press(&format!(".question .pill:nth-child({button})"));
        s.run(100.0);
        assert!(names(&s).is_empty(), "{says} was not read");
        assert!(s.says(".question .pill").contains(says), "the question stands with the new one");
        s.run(400.0);
        s.press(&format!(".question .pill:nth-child({button})"));
        s.until("it has it", |s| told(s).contains("lends it to you"));
        assert_eq!(names(&s), ["Stock list"]);
    }
}

#[test]
fn whoever_stops_lending_one_window_of_a_program_is_asked_again() {
    let (mut s, _) = start();
    borrows(&mut s, "Stock list");
    s.press(".question .pill:nth-child(2)");
    s.until("it has it", |s| told(s).contains("lends it to you"));
    s.until("it may use it", |s| s.says(".lent-pill").contains("Stop sharing"));
    s.press(".lent-pill button");
    s.run(300.0);
    borrows(&mut s, "Order form");
    assert_eq!(names(&s).iter().filter(|it| *it == "Order form").count(), 0);
}

#[test]
fn a_yes_for_a_program_ends_with_its_session_and_is_for_no_other_one() {
    let (mut s, thing) = start();
    borrows(&mut s, "Stock list");
    s.press(".question .pill:nth-child(2)");
    s.until("it has it", |s| told(s).contains("lends it to you"));
    rests(&mut s);
    s.press("#new-tab");
    borrows(&mut s, "Order form");
    s.press(".question .pill:nth-child(3)");
    s.until("it hears the no", |s| told(s).contains("Do without that window"));
    rests(&mut s);
    // Put away and taken out again it is asked anew.
    s.window.nova.act(|d| d.settle(thing, true));
    s.run(300.0);
    s.window.nova.act(|d| d.settle(thing, false));
    s.window.nova.act_then_type(|d| d.go(View::Thing(thing)));
    s.run(300.0);
    borrows(&mut s, "Order form");
}

/// A browser, a terminal and the like are lent one window at a time.
#[test]
fn where_only_single_windows_are_lent_nothing_offers_the_whole_program() {
    let (mut s, _) = start();
    lies_open(&mut s, vec![Open { of: None, ..window(1, "Clock", None) }]);
    borrows(&mut s, "Clock");
    assert_eq!(s.says(".question .pill"), "Share window\nNot now");
    // Nor where it is not clear which window it is.
    s.press(".question .pill:nth-child(2)");
    s.until("it hears the no", |s| told(s).contains("Do without that window"));
    borrows(&mut s, "warehouse");
    assert_eq!(s.says(".question .pill"), "Share window\nNot now");
}

#[test]
fn one_pill_under_the_picture_says_who_has_it_and_what_one_can_do() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    assert_eq!(s.says(".lent-pill"), "Nova may use this windowStop lending");
    assert!(!s.says(".dock-in").contains("Order form"), "and nothing of it above the box: {}", s.says(".dock-in"));
    assert!(!s.says(".left").contains("Order form"), "nor in the list: it is inside its session");
    s.say("wait");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());

    news(&mut s, News::Held(Holder::Agent(Uuid::now_v7())));
    news(&mut s, News::Step("Presses \"Save\"".into()));
    assert_eq!(s.says(".lent-pill"), "Nova uses this windowTake back");
    news(&mut s, News::Small(true));
    assert_eq!(s.says(".lent-pill"), "Made small, so the picture stands stillTake back");
    news(&mut s, News::Small(false));
    news(&mut s, News::Mouse(Some("to press \"Save\"".into())));
    s.until("it asks for the mouse", |s| s.says(".asked").contains("Let Nova use your mouse to press \"Save\"?"));
    assert!(s.says(".question .why").starts_with("In \"Order form\", on the computer "), "{}", s.says(".question"));
    assert_eq!(s.says(".question .pill"), "Let it press\nNot now");
    assert_eq!(s.says(".lent-pill"), "Needs your mouseLet it press");
    s.until("its row says so", |s| s.all(".session.asks").len() == 1);
    assert_eq!(did(&mut s), Vec::<&str>::new());
    // A question that follows another within a second ignores a press for 350 ms.
    s.run(400.0);
    s.press(".question .pill.main");
    s.until("the mouse is lent", |s| seen(&s.window.nova).did == ["mouse"]);
    s.until("its question goes", |s| s.all(".question").is_empty() && s.all(".session.asks").is_empty());
    // The same words again: another question.
    s.run(1100.0);
    news(&mut s, News::Mouse(Some("to press \"Save\"".into())));
    s.until("it asks again", |s| !s.all(".question").is_empty());
    let _ = did(&mut s);
    s.run(500.0);
    s.press(".question .pill:not(.main)");
    s.until("no", |s| seen(&s.window.nova).did == ["no mouse"]);
    // At its picture.
    s.run(1100.0);
    news(&mut s, News::Mouse(Some("to press \"Send\"".into())));
    s.until("it asks for that", |s| s.says(".asked").contains("Send"));
    let _ = did(&mut s);
    s.press(".lent-pill button");
    s.until("a yes there", |s| seen(&s.window.nova).did == ["mouse"]);
    // It gave up waiting.
    news(&mut s, News::Mouse(Some("to press \"Pay\"".into())));
    s.until("and once more", |s| s.says(".asked").contains("Pay"));
    news(&mut s, News::Mouse(None));
    s.until("nobody has to answer", |s| s.all(".question").is_empty());
    assert_eq!(s.says(".lent-pill"), "Nova uses this windowTake back");

    news(&mut s, News::Held(Holder::Person));
    assert_eq!(s.says(".lent-pill"), "You have itLet it go on");
    news(&mut s, News::YourTurn("Type your name, then I go on.".into()));
    assert_eq!(s.says(".lent-pill"), "Your turn hereLet it go on");
    let _ = did(&mut s);
    s.press(".lent-pill button");
    assert_eq!(did(&mut s), ["give back"]);
    s.until("the agent hears it", |s| s.text().contains("I am done in the window. Go on."));

    news(&mut s, News::Gone("It is closed.".into()));
    assert!(
        s.all(".lent-pill").is_empty() && s.says("#lend-one") == "Let an agent use a window",
        "the pane offers another one"
    );
}

/// A turn that is over leaves the window, but not one in which the person has something to do.
#[test]
fn a_window_is_free_again_when_the_turn_is_over() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    for (turn, freed) in [(None, true), (Some("Sign in, please."), false)] {
        s.say("wait");
        s.until("it works", |s| !s.window.nova.desk.running().is_empty());
        news(&mut s, News::Held(Holder::Agent(Uuid::now_v7())));
        if let Some(why) = turn {
            news(&mut s, News::Held(Holder::Person));
            news(&mut s, News::YourTurn(why.into()));
        }
        let _ = did(&mut s);
        s.window.nova.act(|d| d.stop(thing));
        s.until("it rests", |s| s.window.nova.desk.running().is_empty());
        s.run(100.0);
        assert_eq!(did(&mut s).contains(&"give back"), freed, "{turn:?}");
        news(&mut s, News::Held(Holder::Nobody));
    }
}

/// What I took from it stays mine when its turn is over, until I let it go on or say something else to it.
#[test]
fn a_window_that_i_took_waits_until_i_let_it_go_on() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    for says in [false, true] {
        s.say("wait");
        s.until("it works", |s| !s.window.nova.desk.running().is_empty());
        news(&mut s, News::Held(Holder::Agent(Uuid::now_v7())));
        s.press(".lent-pill button");
        news(&mut s, News::Held(Holder::Person));
        s.key(Key::Enter, Modifiers::default());
        assert_eq!(did(&mut s), ["take"], "the button says something else now, and Enter does not press that");
        s.window.nova.act(|d| d.stop(thing));
        s.until("it rests", |s| s.window.nova.desk.running().is_empty());
        s.run(100.0);
        assert_eq!((s.says(".lent-pill"), did(&mut s)), ("You have itLet it go on".into(), vec![]));
        let answer = if says {
            s.say("say Something else");
            "Something else"
        } else {
            s.press(".lent-pill button");
            "You said: I am done in the window. Go on."
        };
        s.until("it is free", |s| seen(&s.window.nova).did.contains(&"give back"));
        // The window says so at once, before the agent begins.
        news(&mut s, News::Held(Holder::Nobody));
        s.until("the agent goes on", |s| {
            s.all(".talk-rows .answer").iter().any(|it| s.window.ui.text_content(*it).contains(answer))
        });
        s.until("it rests", |s| s.window.nova.desk.running().is_empty());
        assert_eq!(
            s.text().matches("I am done in the window. Go on.").count(),
            2,
            "one press, and the agent repeats it"
        );
        assert_eq!(did(&mut s), ["give back"], "once");
    }
}

/// The agent can begin before the window has said that it is free. What it does there then is not cut off.
#[test]
fn it_is_given_back_once_though_the_agent_is_quicker_than_the_window() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    news(&mut s, News::Held(Holder::Person));
    s.press(".lent-pill button");
    s.until("the agent goes on", |s| s.text().matches("I am done in the window. Go on.").count() == 2);
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.run(100.0);
    assert_eq!(did(&mut s), ["give back"]);

    // The person takes it again, and the window is late again.
    news(&mut s, News::Held(Holder::Nobody));
    news(&mut s, News::Held(Holder::Person));
    s.say("say Something else");
    s.until("the agent goes on", |s| s.says(".talk-rows .answer").contains("Something else"));
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.run(100.0);
    assert_eq!(did(&mut s), ["give back"]);
}

#[test]
fn a_short_turn_in_two_posts_gives_the_window_back_once() {
    short_turn(Delivery::TwoPosts);
}

#[test]
fn a_short_turn_in_one_post_gives_the_window_back_once() {
    short_turn(Delivery::OnePost);
}

#[test]
fn a_short_turn_in_one_rows_message_gives_the_window_back_once() {
    short_turn(Delivery::OneMessage);
}

#[test]
fn a_short_turn_seen_while_working_gives_the_window_back_once() {
    short_turn(Delivery::Between);
}

enum Delivery {
    TwoPosts,
    OnePost,
    OneMessage,
    Between,
}

fn short_turn(how: Delivery) {
    use crate::nova::Nova;
    use nova_desk::{HERE, Out, Reach, Show};
    use nova_model::{
        Down, Get, Got, Host, HostId, Kind, Mark, Needs, PROTOCOL, Row, StartId, Thing, Up, Work, WorkspaceId,
    };

    let folder = tempfile::tempdir().unwrap();
    let mut n = Nova::alone(folder.path().into(), false).unwrap();
    let id = HostId::new();
    let welcome = Down::Welcome {
        protocol: PROTOCOL,
        host: Host { id, name: "Test".into(), system: "test".into(), laptop: false, made: None, version: "1".into() },
        start: StartId::new(),
        nova: ThingId(id.0),
    };
    let (to, other) = (ThingId::new(), ThingId::new());
    let space = WorkspaceId::new();
    let thread = |id, rev| {
        let mut t = Thing::new(id, space, Kind::Thread { pick: None }, "Order".into(), 1);
        (t.rev, t.mark) = (rev, Mark::Fresh);
        Row::Thing(t)
    };
    n.desk.link(HERE);
    let rows = vec![thread(other, 1), thread(to, 2)];
    n.hear(HERE, vec![welcome, Down::Rows { rev: 2, rows, anew: true }]);
    let id = n
        .desk
        .take()
        .into_iter()
        .find_map(|out| match out {
            Out::Say { road, up: Up::Get { id, get: Get::Older { count: 0, .. } } } if road == HERE => Some(id),
            _ => None,
        })
        .expect("list fence");
    n.hear(HERE, vec![Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) }]);
    assert_eq!(n.desk.computer_at(HERE).unwrap().reach, Reach::Here);

    let windows = [window(1, "Order", None), window(2, "Stock", None), window(3, "Till", None)];
    n.my::<Lending>().pretend = windows.to_vec();
    super::lend(&mut n, &windows[0], to, None);
    super::lend(&mut n, &windows[1], other, None);
    let [mine, theirs] = [0, 1].map(|i| seen(&n).lent[i].id);
    hears(&mut n, mine, News::Held(Holder::Person));
    hears(&mut n, theirs, News::Held(Holder::Person));
    hears(&mut n, theirs, News::YourTurn("Check stock".into()));
    super::turn(&mut n);
    let question = seen(&n).lent[1].needs.clone().unwrap();
    assert_eq!((question.what, question.text.as_str()), (Needs::Turn, "Check stock"));
    let unchanged = |n: &Nova| {
        let one = &seen(n).lent[1];
        assert_eq!((one.id, one.to, one.held), (theirs, other, Holder::Person));
        assert!(!one.works);
        assert_eq!(one.turn.as_deref(), Some("Check stock"));
        assert_eq!(one.needs.as_ref(), Some(&question));
        assert_eq!(seen(n).told[HERE][1].needs.as_ref(), Some(&question));
    };

    let resting = n.desk.thing(to).unwrap().clone();
    assert_eq!((resting.rev, resting.mark), (2, Mark::Fresh));
    let working = Mark::Working { work: Work::Think };
    let row = |rev, mark| Row::Thing(Thing { rev, mark, ..resting.clone() });
    let rows = |rev, rows| Down::Rows { rev, rows, anew: false };
    // A newer envelope carries an old copy. The other thread asks for the person's existing turn.
    let asks = Thing { rev: 3, mark: Mark::Asks, ..n.desk.thing(other).unwrap().clone() };
    n.hear(HERE, vec![rows(3, vec![row(1, working), Row::Thing(asks.clone())])]);
    super::turn(&mut n);
    assert_eq!(n.desk.thing(to), Some(&resting));
    assert_eq!(n.desk.thing(other), Some(&asks));
    unchanged(&n);
    let one = &seen(&n).lent[0];
    assert!(one.known && !one.works && one.turn.is_none() && one.needs.is_none());
    assert_eq!(one.held, Holder::Person);
    assert!(seen(&n).did.is_empty());

    // Only a full windows::turn will notice this new loan on the other thread.
    super::lend(&mut n, &windows[2], other, None);
    assert!(!seen(&n).lent[2].known);
    let _ = n.desk.take();
    let (start, end) = (row(4, working), row(5, Mark::Fresh));
    let post = n.post();
    let between = matches!(how, Delivery::Between);
    match how {
        Delivery::TwoPosts | Delivery::Between => {
            post.send(move |n| {
                n.hear(HERE, vec![rows(4, vec![start])]);
                let t = n.desk.thing(to).unwrap();
                assert_eq!((t.rev, t.mark), (4, working));
                assert!(!seen(n).lent[2].known);
                if between {
                    super::turn(n);
                    assert_eq!(seen(n).did, ["give back"]);
                }
            });
            post.send(move |n| n.hear(HERE, vec![rows(5, vec![end])]));
        }
        Delivery::OnePost => post.send(move |n| n.hear(HERE, vec![rows(4, vec![start]), rows(5, vec![end])])),
        Delivery::OneMessage => post.send(move |n| n.hear(HERE, vec![rows(5, vec![start, end])])),
    }
    assert!(n.listen());
    assert_eq!(seen(&n).lent[2].known, between);
    let t = n.desk.thing(to).unwrap();
    assert_eq!((t.rev, t.mark), (5, Mark::Fresh));
    // A revision alone does not redraw this thread. Both changes of mark must have reached the desk.
    let changes = n.desk.take().into_iter().filter(|out| matches!(out, Out::Show(Show::Thing(id)) if *id == to));
    assert_eq!(changes.count(), 2);
    unchanged(&n);
    super::turn(&mut n);
    assert!(seen(&n).lent[2].known);
    assert_eq!(seen(&n).did, ["give back"]);
    let one = &seen(&n).lent[0];
    assert_eq!((one.id, one.to, one.held), (mine, to, Holder::Nobody));
    assert!(!one.works && one.turn.is_none() && one.needs.is_none());
    unchanged(&n);
    super::turn(&mut n);
    hears(&mut n, mine, News::Held(Holder::Nobody));
    super::turn(&mut n);
    assert_eq!(seen(&n).did, ["give back"]);
    assert_eq!(seen(&n).lent[0].held, Holder::Nobody);
    unchanged(&n);
    n.leave();
}

#[test]
fn a_say_that_touches_then_works_at_one_revision_returns_the_window_while_working() {
    handback_after_say(true);
}

#[test]
fn a_say_that_touches_then_works_at_one_revision_returns_the_window_after_rest() {
    handback_after_say(false);
}

fn handback_after_say(draw: bool) {
    use nova_desk::HERE;
    use nova_model::{Down, Mark, Row, Thing, Work};

    with_native_loan(|n, to, id| {
        hears(n, id, News::Held(Holder::Person));
        super::turn(n);
        assert!(seen(n).did.is_empty());
        let before = n.desk.thing(to).unwrap();
        assert_eq!((before.rev, before.mark), (1, Mark::Fresh));
        // A single host write touches the thread before goes_on changes its mark.
        let touched = Thing { rev: 2, touched: before.touched + 1, ..before.clone() };
        let working = Mark::Working { work: Work::Think };
        let starts = Thing { mark: working, ..touched.clone() };
        let rows = vec![Row::Thing(touched), Row::Thing(starts.clone())];
        n.hear(HERE, vec![Down::Rows { rev: 2, rows, anew: false }]);
        assert_eq!(n.desk.thing(to), Some(&starts));
        if draw {
            super::turn(n);
            assert_eq!(seen(n).did, ["give back"]);
            assert_eq!(seen(n).lent[0].held, Holder::Nobody);
        }
        let rows = vec![Row::Thing(Thing { rev: 3, mark: Mark::Fresh, ..starts })];
        n.hear(HERE, vec![Down::Rows { rev: 3, rows, anew: false }]);
        super::turn(n);
        assert_eq!(seen(n).lent[0].held, Holder::Nobody);
        hears(n, id, News::Held(Holder::Nobody));
        super::turn(n);
        assert_eq!(seen(n).did, ["give back"]);
    });
}

#[test]
fn a_take_during_work_lasts_until_the_next_turn_even_without_a_resting_draw() {
    handback_after_restart(false);
}

#[test]
fn a_handoff_during_work_lasts_until_the_next_turn_even_without_a_resting_draw() {
    handback_after_restart(true);
}

fn handback_after_restart(question: bool) {
    use nova_desk::HERE;
    use nova_model::{Down, Mark, Row, Thing, Work};

    with_native_loan(|n, to, id| {
        let before = n.desk.thing(to).unwrap().clone();
        let row =
            |rev, mark| Down::Rows { rev, rows: vec![Row::Thing(Thing { rev, mark, ..before.clone() })], anew: false };
        let working = Mark::Working { work: Work::Think };
        n.hear(HERE, vec![row(2, working)]);
        hears(n, id, News::Held(Holder::Agent(Uuid::new_v4())));
        super::turn(n);
        if question {
            hears(n, id, News::YourTurn("Check the order".into()));
        }
        hears(n, id, News::Held(Holder::Person));
        n.hear(HERE, vec![row(3, Mark::Working { work: Work::Read })]);
        super::turn(n);
        let one = &seen(n).lent[0];
        assert_eq!(one.held, Holder::Person);
        assert_eq!(one.turn.as_deref(), question.then_some("Check the order"));
        assert!(one.works && one.needs.is_none() && seen(n).did.is_empty());

        n.hear(HERE, vec![row(4, Mark::Fresh), row(5, working)]);
        assert_eq!(n.desk.thing(to).unwrap().mark, working);
        super::turn(n);
        assert_eq!(seen(n).did, ["give back"]);
        let one = &seen(n).lent[0];
        assert_eq!(one.held, Holder::Nobody);
        assert!(one.works && one.turn.is_none() && one.needs.is_none());
        n.hear(HERE, vec![row(6, Mark::Fresh)]);
        super::turn(n);
        assert!(seen(n).told[HERE][0].needs.is_none());
        assert_eq!(seen(n).did, ["give back"]);
    });
}

#[test]
fn a_late_mouse_clear_does_not_cancel_the_return_for_a_new_turn() {
    use nova_desk::HERE;
    use nova_model::{Down, Mark, Row, Thing, Work};

    with_native_loan(|n, to, id| {
        let before = n.desk.thing(to).unwrap().clone();
        let row =
            |rev, mark| Down::Rows { rev, rows: vec![Row::Thing(Thing { rev, mark, ..before.clone() })], anew: false };
        let working = Mark::Working { work: Work::Think };
        n.hear(HERE, vec![row(2, working)]);
        hears(n, id, News::Held(Holder::Agent(Uuid::new_v4())));
        hears(n, id, News::Mouse(Some("to press Save".into())));
        super::turn(n);
        assert!(seen(n).lent[0].mouse.is_some());
        hears(n, id, News::Held(Holder::Person));
        n.hear(HERE, vec![row(3, Mark::Fresh)]);
        super::turn(n);
        let one = &seen(n).lent[0];
        assert_eq!(one.held, Holder::Person);
        assert!(!one.works && one.mouse.is_none() && one.needs.is_none() && seen(n).did.is_empty());

        n.hear(HERE, vec![row(4, working)]);
        hears(n, id, News::Mouse(None));
        super::turn(n);
        assert_eq!(seen(n).lent[0].held, Holder::Nobody);
        super::turn(n);
        assert_eq!(seen(n).did, ["give back"]);
    });
}

fn with_native_loan(check: impl FnOnce(&mut crate::nova::Nova, ThingId, nova_windows::LentId)) {
    use crate::nova::Nova;
    use nova_desk::{HERE, Out, Reach};
    use nova_model::{Down, Get, Got, Host, HostId, Kind, Mark, PROTOCOL, Row, StartId, Thing, Up, WorkspaceId};

    let folder = tempfile::tempdir().unwrap();
    let mut n = Nova::alone(folder.path().into(), false).unwrap();
    let id = HostId::new();
    let welcome = Down::Welcome {
        protocol: PROTOCOL,
        host: Host { id, name: "Test".into(), system: "test".into(), laptop: false, made: None, version: "1".into() },
        start: StartId::new(),
        nova: ThingId(id.0),
    };
    let to = ThingId::new();
    let mut t = Thing::new(to, WorkspaceId::new(), Kind::Thread { pick: None }, "Order".into(), 1);
    (t.rev, t.mark) = (1, Mark::Fresh);
    n.desk.link(HERE);
    n.hear(HERE, vec![welcome, Down::Rows { rev: 1, rows: vec![Row::Thing(t)], anew: true }]);
    let id = n
        .desk
        .take()
        .into_iter()
        .find_map(|out| match out {
            Out::Say { road, up: Up::Get { id, get: Get::Older { count: 0, .. } } } if road == HERE => Some(id),
            _ => None,
        })
        .expect("list fence");
    n.hear(HERE, vec![Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) }]);
    assert_eq!(n.desk.computer_at(HERE).unwrap().reach, Reach::Here);
    let order = window(1, "Order", None);
    n.my::<Lending>().pretend = vec![order.clone()];
    super::lend(&mut n, &order, to, None);
    let id = seen(&n).lent[0].id;
    check(&mut n, to, id);
    n.leave();
}

/// The person sits somewhere else: there, too, the session needs them, and what they answer there is done here.
#[test]
fn what_a_window_waits_for_is_asked_and_answered_on_another_computer_too() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    s.say("wait");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    let mut b = s.beside();
    b.until("its session", |b| b.all(".session").len() == 1);
    let both = |s: &mut Screen, b: &mut Screen, what: &str, so: &dyn Fn(&Screen, &Screen) -> bool| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !so(s, b) {
            assert!(std::time::Instant::now() < end, "never: {what}\n{}\n---\n{}", s.text(), b.text());
            s.frame();
            b.frame();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    news(&mut s, News::Held(Holder::Agent(Uuid::now_v7())));
    news(&mut s, News::Mouse(Some("to press \"Save\"".into())));
    both(&mut s, &mut b, "it needs me there", &|_, b| !b.all(".session.asks").is_empty());
    b.press(".session .what");
    b.until("the question", |b| b.says(".asked").contains("Let Nova use your mouse"));
    let _ = did(&mut s);
    b.press(".question .pill.main");
    both(&mut s, &mut b, "the mouse is lent here", &|s, _| seen(&s.window.nova).did == ["mouse"]);
    news(&mut s, News::Mouse(None));

    // Its turn is over, and only the person can go on.
    news(&mut s, News::Held(Holder::Person));
    news(&mut s, News::YourTurn("Type your name, then I go on.".into()));
    s.window.nova.act(|d| d.stop(thing));
    both(&mut s, &mut b, "my turn", &|_, b| {
        !b.all(".session.asks").is_empty() && b.says(".asked").contains("Type your name")
    });
    let _ = did(&mut s);
    b.run(1100.0);
    s.run(1100.0);
    assert!(did(&mut s).is_empty(), "it is still in my hands");
    b.press(".question .pill");
    both(&mut s, &mut b, "it goes on", &|s, b| {
        s.text().contains("I am done in the window. Go on.") && b.all(".question").is_empty()
    });
    assert!(did(&mut s).iter().all(|it| *it == "give back"));
    s.run(300.0);
    assert_eq!(s.text().matches("I am done in the window. Go on.").count(), 1, "said once");
}

/// The pill under the picture and the question over the box say the same, so a press on either is the answer.
#[test]
fn the_pill_answers_the_question_that_stands_in_the_thread() {
    it_goes_on_after(".lent-pill button");
}

#[test]
fn a_press_in_the_question_lets_it_go_on_in_the_window() {
    it_goes_on_after(".question .pill");
}

fn it_goes_on_after(press: &str) {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    news(&mut s, News::Held(Holder::Person));
    news(&mut s, News::YourTurn("Type your name, then I go on.".into()));
    s.until("the question", |s| s.says(".question").contains("Type your name"));
    s.run(250.0);
    assert_eq!(s.says(".lent-pill"), "Your turn hereLet it go on");
    assert_eq!(s.window.nova.desk.button(thing), nova_desk::Round::Rests, "nobody works, so there is nothing to stop");
    s.press(press);
    s.until("the agent hears it", |s| s.text().contains("I am done in the window. Go on."));
    s.until("the question goes", |s| s.all(".question:not(.question-goes)").is_empty());
    assert!(!s.text().contains("Not answered"), "{}", s.text());
}

/// The picture gives way, and not what one can do.
#[test]
fn what_one_can_do_stays_in_sight_in_a_low_window() {
    let (mut s, thing) = start();
    s.window.ui.set_viewport(1440.0, 420.0, 1.0);
    lend(&mut s, thing);
    let [line, pane] = [".lent-pill", ".lent-pane"].map(|it| {
        let node = s.one(it);
        let r = s.rect(node);
        r[1] + r[3]
    });
    assert!(line <= pane, "its pill ends at {line}, the pane at {pane}");
}

/// The system draws the picture over everything, so it goes while a menu or a sheet lies there.
#[test]
fn the_living_picture_stands_in_its_place_and_goes_while_something_lies_over_it() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    let placed = |s: &Screen| seen(&s.window.nova).lent[0].stage().unwrap().placed();
    let node = s.one(".lent-live");
    let r = s.rect(node);
    let (whole, _) = placed(&s).expect("it is shown");
    // Which part of it, and how close, is decided where the agent's pointer is known.
    let place = [whole.left, whole.top, whole.wide(), whole.high()];
    assert!(place.iter().zip(r).all(|(at, r)| (*at as f32 - r).abs() <= 1.0), "{whole:?} in {r:?}");
    s.press(&format!("#plus-{thing}"));
    s.run(100.0);
    assert_eq!(placed(&s), None, "a menu is open");
    s.key(Key::Escape, Modifiers::default());
    s.run(400.0);
    assert!(placed(&s).is_some());
    s.press("#new-tab");
    s.run(100.0);
    assert_eq!(placed(&s), None, "another tab is in front");
}

/// Escape closes what lies on top first. Then it takes the window, and leaves the turn of the agent alone.
#[test]
fn escape_takes_the_window_back() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    s.say("wait");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    let _ = did(&mut s);
    news(&mut s, News::Held(Holder::Agent(Uuid::now_v7())));
    s.press(&format!("#plus-{thing}"));
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert!(did(&mut s).is_empty(), "first the menu");
    s.key(Key::Escape, Modifiers::default());
    s.run(100.0);
    assert_eq!(did(&mut s), ["take"]);
    assert!(!s.window.nova.desk.running().is_empty(), "its turn goes on");
}

/// One cannot say yes to words that one cannot read to their end.
#[test]
fn what_the_person_decides_on_is_never_cut() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    let long = "Quartalsabrechnung_2026-Q4_final_v12 mit Anmerkungen der Buchhaltung und allen Tabellen von Oktober bis Dezember";
    news(&mut s, News::Name(long.into()));
    s.say("wait");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    news(&mut s, News::Held(Holder::Agent(Uuid::now_v7())));
    news(&mut s, News::Mouse(Some(format!("to press \"{long}\""))));
    s.until("the question", |s| s.says(".asked").contains(long));
    for wide in [1440.0, 1000.0, 700.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(100.0);
        for place in [".asked span", ".question .why"] {
            let node = s.one(place);
            let (r, all) = (s.rect(node), s.window.ui.scroll_size(node));
            assert!(
                r[3] >= 20.0 && all.w <= r[2] + 0.5 && all.h <= r[3] + 0.5,
                "{wide}, {place}: all of {all:?} is in {r:?}"
            );
        }
        // The pill stays whole in its pane, under the picture.
        let [pill, pane, live] = [".lent-pill", ".lent-pane", ".lent-live"].map(|it| s.all(it).first().copied());
        let (Some(pill), Some(pane), Some(live)) = (pill, pane, live) else { continue };
        let (pill, pane, live) = (s.rect(pill), s.rect(pane), s.rect(live));
        assert!(pill[0] >= pane[0] && pill[0] + pill[2] <= pane[0] + pane[2], "{wide}: {pill:?} in {pane:?}");
        assert!(pill[1] >= live[1] + live[3], "{wide}: {pill:?} under {live:?}");
    }
}

#[test]
fn the_name_under_a_picture_ends_where_the_picture_ends() {
    let (mut s, thing) = start();
    s.window.nova.my::<Lending>().pretend = vec![window(1, &"Order form of the shop ".repeat(4), None)];
    sheet(&mut s, thing);
    let [picture, name] = [".lend-picture", ".lend-name"].map(|it| {
        let node = s.one(it);
        let r = s.rect(node);
        r[0] + r[2]
    });
    assert_eq!(name, picture);
}

#[test]
fn the_tab_beside_the_talk_says_which_window_it_is() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    assert_eq!(s.says(".tool-name"), "Order form");
    news(&mut s, News::Name("Order 17".into()));
    assert_eq!(s.says(".tool-name"), "Order 17");
    lend(&mut s, thing);
    assert_eq!(s.says(".tool-name"), "2 windows");
    all_gone(&mut s);
    assert_eq!(s.says(".tool-name"), "Window");
}

/// Nothing is drawn while a window is lent and nobody does anything.
#[test]
fn a_lent_window_costs_no_pictures() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    s.run(500.0);
    s.window.nova.take_news();
    s.window.nova.turn();
    assert!(s.window.nova.take_news().is_empty());
}

/// What Nova says to a tab, kept instead of sent to Chrome.
pub type Said = std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>;

/// The window's real loan reports, without starting a screen or a browser.
pub(crate) fn loan_tab(n: &mut crate::nova::Nova, to: ThingId, number: u64) -> (nova_chrome::Tab, Said) {
    use nova_chrome::{Tab, What};

    n.act(|d| d.go(View::Thing(to)));
    let post = n.post();
    let said = Said::default();
    let into = said.clone();
    let tab = Tab::new(
        move |word| into.lock().unwrap().push(word),
        move |news| post.send(move |n| super::tab::said(n, number, What::News(news))),
    );
    super::tab::said(n, number, What::Lent(tab.clone()));
    (tab, said)
}

pub(crate) fn handoff(n: &mut crate::nova::Nova, tab: &nova_chrome::Tab, number: u64, words: &str) {
    tab.take();
    assert!(n.listen());
    let news = nova_pages::News::YourTurn { reason: nova_pages::Turn::Other, words: words.into() };
    super::tab::said(n, number, nova_chrome::What::News(news));
    super::turn(n);
}

pub(crate) fn native_question(n: &mut crate::nova::Nova, to: ThingId) -> impl FnOnce(&mut crate::nova::Nova) + use<> {
    let order = window(1, "Order", None);
    n.my::<Lending>().pretend = vec![order.clone()];
    super::lend(n, &order, to, None);
    let id = seen(n).lent.last().unwrap().id;
    hears(n, id, News::Held(Holder::Person));
    hears(n, id, News::YourTurn("Check the order".into()));
    super::turn(n);
    move |n: &mut crate::nova::Nova| hears(n, id, News::Gone("Closed".into()))
}

/// The person presses Nova's button in Chrome.
pub fn tab(s: &mut Screen, number: u64, title: &str) -> Said {
    tab_posted(s, number, title, |_| {})
}

fn tab_posted(
    s: &mut Screen,
    number: u64,
    title: &str,
    posted: impl Fn(nova_pages::News) + Send + Sync + 'static,
) -> Said {
    let said = Said::default();
    let into = said.clone();
    // What the tab says comes back as it does through the door that Chrome comes in by.
    let post = s.window.nova.post();
    let hear = move |news: nova_pages::News| {
        let word = news.clone();
        post.send(move |n| super::tab::said(n, number, nova_chrome::What::News(word)));
        posted(news);
    };
    let tab = nova_chrome::Tab::new(move |word| into.lock().unwrap().push(word), hear);
    let id = said.lock().unwrap().iter().find(|w| w["method"] == "Page.getFrameTree").unwrap()["id"].clone();
    let frame = serde_json::json!({ "id": "page", "url": "https://till.example/" });
    tab.heard(&serde_json::json!({ "id": id, "result": { "frameTree": { "frame": frame } } }));
    super::tab::said(&mut s.window.nova, number, nova_chrome::What::Lent(tab));
    chrome(s, number, nova_pages::News::Title(title.into()));
    said
}

fn chrome(s: &mut Screen, number: u64, news: nova_pages::News) {
    super::tab::said(&mut s.window.nova, number, nova_chrome::What::News(news));
    s.run(48.0);
}

pub fn ended(said: &Said) -> bool {
    said.lock().unwrap().iter().any(|word| word["end"] == true)
}

#[test]
fn losing_the_last_tab_in_the_goodbye_batch_replaces_its_report() {
    use crate::nova::Nova;
    use nova_chrome::{Tab, What};
    use nova_desk::{HERE, Reach};
    use nova_model::{Down, Host, HostId, Kind, Needs, PROTOCOL, Row, StartId, Thing, WorkspaceId};
    use nova_pages::{News as Says, Turn};

    fn welcome(id: HostId) -> Down {
        Down::Welcome {
            protocol: PROTOCOL,
            host: Host {
                id,
                name: "Test".into(),
                system: "test".into(),
                laptop: false,
                made: None,
                version: "1".into(),
            },
            start: StartId::new(),
            nova: ThingId(id.0),
        }
    }

    // A list is complete only after the link answers the fence queued on Welcome.
    fn listed(n: &mut Nova, at: &str) {
        use nova_desk::Out;
        use nova_model::{Get, Got, Up};
        let id = n
            .desk
            .take()
            .into_iter()
            .find_map(|out| match out {
                Out::Say { road, up: Up::Get { id, get: Get::Older { count: 0, .. } } } if road == at => Some(id),
                _ => None,
            })
            .expect("list fence");
        assert_eq!(n.desk.computer_at(at).unwrap().reach, Reach::Coming);
        n.hear(at, vec![Down::Got { id, got: Ok(Got::Older { items: vec![], older: false }) }]);
        assert_eq!(n.desk.computer_at(at).unwrap().reach, Reach::Here);
    }

    fn waiting(n: &mut Nova, road: &str, host: HostId, number: u64, words: &str) -> (ThingId, Tab) {
        n.desk.link(road);
        n.hear(road, vec![welcome(host)]);
        let to = ThingId::new();
        let thing = Thing::new(to, WorkspaceId::new(), Kind::Thread { pick: None }, "Till".into(), 1);
        n.desk.hear(road, Down::Rows { rev: 1, rows: vec![Row::Thing(thing)], anew: true });
        listed(n, road);
        assert_eq!(n.desk.road_of(to), Some(road));
        n.act(|d| d.go(View::Thing(to)));
        let post = n.post();
        let tab = Tab::new(|_| {}, move |news| post.send(move |n| super::tab::said(n, number, What::News(news))));
        super::tab::said(n, number, What::Lent(tab.clone()));
        tab.take();
        assert!(n.listen());
        let question = Says::YourTurn { reason: Turn::Other, words: words.into() };
        super::tab::said(n, number, What::News(question));
        super::turn(n);
        let reports = n.queued_lent(road);
        let [one] = reports.last().unwrap().as_slice() else { panic!("one tab on {road}") };
        assert!(one.tab && one.to == to);
        let ask = one.needs.as_ref().unwrap();
        assert_eq!((ask.what, ask.text.as_str()), (Needs::Turn, words));
        (to, tab)
    }

    let folder = tempfile::tempdir().unwrap();
    let mut n = Nova::alone(folder.path().into(), false).unwrap();
    let host = HostId::new();
    let (lost, tab) = waiting(&mut n, HERE, host, 1, "Check the total");
    let before = n.queued_lent(HERE);
    let (live, _other) = waiting(&mut n, "other", HostId::new(), 2, "Check the order");
    assert_eq!(n.queued_lent(HERE), before);
    let other = n.queued_lent("other");

    // Chrome posts Failed (Gone) behind Bye. No picture or second drain can report the tab in between.
    n.post().send(|n| n.hear(HERE, vec![Down::Bye { words: "Disconnected".into() }]));
    tab.heard(&serde_json::json!({ "ended": "Closed" }));
    assert!(n.listen());
    assert_eq!(n.desk.computer_at(HERE).unwrap().reach, Reach::Away);
    assert!(super::lent_last(&n, lost).is_none());
    super::turn(&mut n);
    let away = n.queued_lent(HERE);
    n.hear(HERE, vec![welcome(host), Down::Rows { rev: 2, rows: vec![], anew: false }]);
    listed(&mut n, HERE);
    n.listen();
    super::turn(&mut n);
    assert_eq!(n.desk.computer_at(HERE).unwrap().reach, Reach::Here);
    assert_eq!(n.queued_lent("other"), other, "no replacement on the live road");
    assert!(super::waits_there(&n, live));
    assert_eq!(seen(&n).lent[0].needs, other.last().unwrap()[0].needs);
    let back = n.queued_lent(HERE);
    n.leave();

    assert_eq!(away.last(), Some(&vec![]), "the link still has the lost tab and its question");
    assert!(away.starts_with(&before) && away.len() > before.len());
    assert!(away[before.len()..].iter().flatten().all(|it| it.needs.is_none()));
    // The returning Welcome retires the lost tab's question but keeps its queued reports in order.
    let stale = &before.last().unwrap()[0].needs;
    assert_eq!(away.iter().flatten().filter(|loan| &loan.needs == stale).count(), 1);
    let mut expected = away;
    expected[before.len() - 1][0].needs = None;
    let (prefix, tail) = back.split_at(expected.len());
    assert_eq!(prefix, expected.as_slice());
    assert!(tail.iter().all(Vec::is_empty), "nothing returns on Welcome");
}

#[test]
fn a_live_tab_question_stays_with_the_person() {
    tab_question(Disconnect::Never);
}

#[test]
fn a_fresh_tab_question_survives_two_returns_in_the_same_batch() {
    use nova_desk::HERE;
    use nova_model::{LentId, WindowAsk, WindowWant};

    let (mut s, thing) = start();
    let (sent, posted) = std::sync::mpsc::channel();
    let _said = tab_posted(&mut s, 1, "Till", move |news| {
        if let nova_pages::News::YourTurn { words, .. } = news {
            sent.send(words).unwrap();
        }
    });
    let n = &mut s.window.nova;
    let lent = LentId(seen(n).lent[0].id.0);
    let ask = |n: &mut crate::nova::Nova, words: &str| {
        let want = WindowWant::Run { program: format!("yourTurn('{words}')") };
        super::asked(n, HERE, WindowAsk { id: Uuid::new_v4(), lent, limit: 60_000, want });
        assert_eq!(posted.recv_timeout(std::time::Duration::from_secs(10)).unwrap(), words);
    };
    ask(n, "Old question");
    // Both returns and the next ask precede delivery of even the first holder notification.
    super::left(n, HERE);
    super::left(n, HERE);
    ask(n, "New question");
    assert!(n.listen());
    super::turn(n);
    let one = &seen(n).lent[0];
    assert_eq!(one.held, Holder::Person);
    assert_eq!(one.turn.as_deref(), Some("New question"));
    assert_eq!(one.needs.as_ref().unwrap().text, "New question");
    assert!(super::waits_there(n, thing));
    assert!(seen(n).asked.is_empty());
}

#[test]
fn a_tab_question_is_withdrawn_when_the_road_leaves() {
    tab_question(Disconnect::After);
}

#[test]
fn a_tab_question_posted_behind_the_goodbye_cannot_return() {
    tab_question(Disconnect::Before);
}

#[derive(Clone, Copy)]
enum Disconnect {
    Never,
    Before,
    After,
}

fn tab_question(when: Disconnect) {
    use nova_desk::{HERE, Reach};
    use nova_model::{Down, LentId, Needs, WindowAsk, WindowWant};
    use nova_pages::{Holder as Has, News as Says};

    fn bye(n: &mut crate::nova::Nova) {
        n.hear(HERE, vec![Down::Bye { words: "Disconnected".into() }]);
    }

    let (mut s, thing) = start();
    let post = s.window.nova.post();
    let (sent, posted) = std::sync::mpsc::channel();
    let said = tab_posted(&mut s, 1, "Till", move |news| match news {
        // The tab posts Agent synchronously, before starting the program.
        Says::Held(Has::Agent(_)) => {
            post.send(move |n| {
                assert_eq!(seen(n).lent[0].held, Holder::Agent(thing.0));
                if matches!(when, Disconnect::Before) {
                    bye(n);
                }
            });
        }
        Says::YourTurn { .. } | Says::Held(Has::Nobody) => sent.send(news).unwrap(),
        _ => {}
    });
    let n = &mut s.window.nova;
    assert_eq!(n.desk.road_of(thing), Some(HERE));
    assert_eq!(n.desk.computer_at(HERE).unwrap().reach, Reach::Here);
    let lent = LentId(seen(n).lent[0].id.0);
    let id = Uuid::new_v4();
    let want = WindowWant::Run { program: "yourTurn('Check the total')".into() };
    n.hear(HERE, vec![Down::Window(WindowAsk { id, lent, limit: 60_000, want })]);
    assert!(seen(n).asked.contains_key(&id));
    let next = || posted.recv_timeout(std::time::Duration::from_secs(10)).expect("posted tab news");
    let words = "Check the total";
    assert_eq!(next(), Says::YourTurn { reason: nova_pages::Turn::Other, words: words.into() });
    assert!(n.listen());
    assert!(seen(n).asked.is_empty(), "the posted completion retired the call");
    if !matches!(when, Disconnect::Before) {
        super::turn(n);
        let one = &seen(n).lent[0];
        assert_eq!(one.held, Holder::Person);
        assert_eq!(one.turn.as_deref(), Some(words));
        let needs = one.needs.as_ref().expect("the person is asked");
        assert_eq!((needs.what, needs.text.as_str()), (Needs::Turn, words));
        assert!(super::waits_there(n, thing));
        assert_eq!(seen(n).told[HERE][0].needs, one.needs);
        if matches!(when, Disconnect::Never) {
            return;
        }
        n.post().send(bye);
        assert!(n.listen());
    }

    // The return posts Nobody during listen. A picture can be drawn before the next snapshot.
    super::turn(n);
    let between = seen(n).told[HERE][0].needs.clone();
    assert_eq!(next(), Says::Held(Has::Nobody));
    assert!(n.listen(), "the tab posted its return");
    super::turn(n);
    let one = &seen(n).lent[0];
    assert_eq!(n.desk.computer_at(HERE).unwrap().reach, Reach::Away);
    assert_eq!(seen(n).did, ["give back"]);
    assert!(!ended(&said));
    assert_eq!(one.held, Holder::Nobody);
    assert_eq!(one.turn, None);
    assert_eq!(one.needs, None);
    assert!(!super::waits_there(n, thing));
    assert!(seen(n).asked.is_empty());
    assert_eq!(seen(n).told[HERE][0].needs, None);
    assert_eq!(between, None, "no stale question even for one picture");
}

#[test]
fn cutting_a_refused_look_does_not_stop_the_one_using_the_tab() {
    use nova_model::{Down, LentId, Up, WindowAsk, WindowWant};

    let (mut s, _) = start();
    let _said = tab(&mut s, 1, "Till");
    s.say("wait");
    s.until("the turn", |s| !s.window.nova.desk.running().is_empty());
    let lent = LentId(seen(&s.window.nova).lent[0].id.0);
    let look = |id| Down::Window(WindowAsk { id, lent, limit: 60_000, want: WindowWant::Look });
    let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
    // The busy reply is posted to the next frame. The cut can be in this same batch.
    s.window.nova.hear(nova_desk::HERE, vec![look(a), look(b), Down::PageCut { id: b }]);
    let replied =
        |s: &Screen, call: Uuid| s.window.nova.asked.iter().any(|up| matches!(up, Up::Paged { id, .. } if *id == call));
    s.until("the busy reply", |s| replied(s, b));
    assert!(!replied(&s, a));
    s.window.nova.hear(nova_desk::HERE, vec![Down::PageCut { id: a }]);
    s.until("the first look ends on its own cut", |s| replied(s, a));
}

#[test]
fn a_tab_of_chrome_goes_to_the_talk_that_is_open() {
    let (mut s, thing) = start();
    let said = tab(&mut s, 1, "Till");
    assert_eq!(s.says(".tab-line"), "May use TillStop lending");
    let line = s.one(".tab-line");
    let name = s.window.ui.attr(line, "aria-label").and_then(|it| it.text()).unwrap_or_default().into_owned();
    assert_eq!(name, "Till, a tab of Chrome", "whoever only hears it knows which one");
    // It stands on the edges of the words, as all that floats above the box does.
    let [icon, does, words] = [".tab-line .ico", ".tab-does", ".talk-rows .answer"].map(|it| {
        let node = s.one(it);
        s.rect(node)
    });
    assert_eq!(
        (icon[0], does[0] + does[2]),
        (words[0], words[0] + words[2] + 10.0),
        "the button is 10 wider than its word"
    );
    assert!(!shown(&s, thing) && s.all(".lent-pill").is_empty(), "Chrome shows it already");
    s.say("tool read {\"what\":\"Till\"}");
    // The first ten numbers are not those of a program that an agent runs.
    s.until("its agent works there", |_| said.lock().unwrap().iter().any(|w| w["id"].as_u64() > Some(9)));
    s.until("the line says so", |s| s.says(".tab-line") == "Works on TillTake back");
    assert_eq!(s.text().matches("Take back").count(), 1, "one, and nowhere else");

    s.press(".tab-does");
    s.until("the agent hears that it was taken", |s| told(s).contains("the person took the page"));
    // As a page and a window: what I took stays mine after its turn, until I let it go on.
    s.until("it rests", |s| s.window.nova.desk.running().is_empty());
    s.run(100.0);
    assert_eq!(s.says(".tab-line"), "You have TillLet it go on");
    s.press(".tab-does");
    s.until("it is free", |s| s.says(".tab-line") == "May use TillStop lending");

    // One press ends it here, and Chrome is told.
    s.press(".tab-does");
    assert!(ended(&said));
    s.run(48.0);
    assert!(names(&s).is_empty() && s.all(".tab-line").is_empty());
}

#[test]
fn what_only_the_person_can_do_in_a_tab_is_asked_once() {
    use nova_pages::News;
    let (mut s, thing) = start();
    let _said = tab(&mut s, 1, "Till");
    chrome(&mut s, 1, News::Held(nova_pages::Holder::Person));
    chrome(&mut s, 1, News::YourTurn { reason: nova_pages::Turn::SignIn, words: "Sign in, then I go on.".into() });
    s.until("the question", |s| s.says(".question").contains("Sign in, then I go on."));
    s.until("the line gives way", |s| s.says(".tab-line") == "You have Till");
    s.run(250.0);
    s.press(".question .pill");
    s.until("the agent hears it", |s| s.text().contains(nova_desk::words::GO_ON));
    assert_eq!(did(&mut s).last(), Some(&"give back"));
    assert_eq!(s.window.nova.here(), Some(thing));
}

/// Pressed in Chrome while one chooses here, it is the answer to that choice.
#[test]
fn a_tab_answers_the_question_that_one_chooses_for() {
    let (mut s, thing) = start();
    s.say("tool borrow {\"window\":\"warehouse\",\"why\":\"The numbers are only there.\"}");
    s.until("it asks", |s| !s.all(".question .pill.likely").is_empty() && !s.all(".meant").is_empty());
    s.run(400.0);
    s.press(".question .pill.likely");
    s.run(300.0);
    assert_eq!(s.all(".lend-sheet").len(), 1);
    let _said = tab(&mut s, 1, "Warehouse");
    s.run(300.0);
    assert!(s.all(".lend-sheet").is_empty(), "the choice is made");
    s.until("it has it", |s| told(s).contains("lends it to you") && told(s).contains("tab \"Warehouse\""));
    assert_eq!(seen(&s.window.nova).lent[0].to, thing);
}

/// A terminal or a page has no agent that could use it: beside a talk it is for that one, alone for nobody.
#[test]
fn a_tab_is_lent_to_an_agent_or_not_at_all() {
    let (mut s, thing) = start();
    s.press("#new-tab");
    s.press("#new-terminal");
    s.until("a terminal", |s| {
        s.window.nova.here().is_some_and(|it| it != thing && s.window.nova.desk.thing(it).is_some())
    });
    let said = tab(&mut s, 1, "Till");
    assert!(names(&s).is_empty() && ended(&said), "Chrome does not think that it is lent");
    assert!(s.says(".note").contains("Open a session, then click Nova's button again"), "{}", s.text());

    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.window.nova.act(|d| d.go(View::Changes(thing)));
    s.run(300.0);
    let _said = tab(&mut s, 2, "Till");
    assert_eq!(seen(&s.window.nova).lent[0].to, thing, "what is beside a talk belongs to it");
}

/// Nobody could take it back there any more.
#[test]
fn what_was_lent_in_a_new_tab_ends_when_that_is_left_unused() {
    let (mut s, thing) = start();
    s.press("#new-tab");
    s.run(100.0);
    assert_ne!(s.window.nova.here(), Some(thing));
    let said = tab(&mut s, 1, "Till");
    assert_eq!(s.says(".tab-line"), "May use TillStop lending", "one sees it before the first word");
    s.window.nova.act(|d| d.go(View::Thing(thing)));
    s.run(100.0);
    assert!(ended(&said), "an empty tab goes when it is left, and what it had is given back");
}

#[test]
fn escape_and_the_end_of_the_window_reach_a_tab() {
    use nova_pages::News;
    let (mut s, thing) = start();
    let said = tab(&mut s, 1, "Till");
    s.say("wait");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    chrome(&mut s, 1, News::Held(nova_pages::Holder::Agent(thing.0)));
    let _ = did(&mut s);
    s.key(Key::Escape, Modifiers::default());
    assert_eq!(did(&mut s), ["take"]);
    assert!(!ended(&said));
    s.window.nova.leave();
    assert!(ended(&said));
}

/// Only a Nova that Chrome may know says how, and it says it where one lends.
#[test]
fn the_sheet_says_how_a_tab_is_lent() {
    let (mut s, thing) = start();
    sheet(&mut s, thing);
    assert!(s.all(".lend-tab").is_empty(), "one that is only tried says nothing");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    let folder = s.folder().to_path_buf();
    s.window.nova.my::<Lending>().chrome = super::tab::Chrome::of(folder.clone());
    sheet(&mut s, thing);
    assert!(s.says(".lend-tab").contains("Needs a small Chrome extension"));
    s.press("#lend-tab");
    s.run(100.0);
    let folder = folder.join("chrome").join("extension").display().to_string();
    assert!(s.says(".lend-steps").contains("chrome://extensions") && s.says(".lend-folder") == folder);
    s.press("#copy-folder");
    assert_eq!(s.says(".note"), "Copied");

    let _said = tab(&mut s, 1, "Till");
    s.run(300.0);
    sheet(&mut s, thing);
    assert!(s.says(".lend-tab").contains("Click Nova's button on that tab"), "the steps are for the first time");
}

/// What one can do stays in sight, however low the window is and whatever a tab is called.
#[test]
fn the_foot_and_the_line_stay_whole() {
    let (mut s, thing) = start();
    let folder = s.folder().to_path_buf();
    s.window.nova.my::<Lending>().chrome = super::tab::Chrome::of(folder);
    let long = "Quartalsabrechnung_2026-Q4_final_v12 mit Anmerkungen der Buchhaltung und allen Tabellen ".repeat(3);
    let _said = tab(&mut s, 1, &long);
    s.window.nova.my::<Lending>().pretend = (0..14).map(|n| window(n, "Order form", None)).collect();
    for (wide, high) in [(1440.0, 900.0), (700.0, 520.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(100.0);
        let [line, does, pane] = [".tab-line", ".tab-does", ".pane.on"].map(|it| {
            let node = s.one(it);
            s.rect(node)
        });
        assert!(
            does[0] + does[2] <= line[0] + line[2] + 0.5 && line[0] + line[2] <= pane[0] + pane[2],
            "{does:?} {line:?} {pane:?}"
        );
        steps_are_in_the_sheet(&mut s, thing);
    }
    // The box of a new tab stands in the middle, and has less room above it.
    s.press("#new-tab");
    s.run(300.0);
    let new = s.window.nova.here().unwrap();
    for (wide, high) in [(1280.0, 800.0), (1000.0, 700.0)] {
        s.window.ui.set_viewport(wide, high, 1.0);
        s.run(100.0);
        steps_are_in_the_sheet(&mut s, new);
    }
}

fn steps_are_in_the_sheet(s: &mut Screen, thing: ThingId) {
    s.window.nova.my::<Lending>().chrome = super::tab::Chrome::of(s.folder().to_path_buf());
    sheet(s, thing);
    s.press("#lend-tab");
    s.run(100.0);
    let [all, copy, steps] = [".sheet", "#copy-folder", ".lend-steps"].map(|it| {
        let node = s.one(it);
        s.rect(node)
    });
    let ends = |r: [f32; 4]| r[1] + r[3];
    assert!(
        copy[1] > all[1] && ends(copy) <= steps[1] && ends(steps) <= ends(all),
        "{copy:?} and {steps:?} in {all:?}"
    );
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
}

#[test]
#[ignore = "pictures to look at"]
fn pictures() {
    let long = "Quartalsabrechnung_2026-Q4_final_v12 (Kopie) mit Anmerkungen der Buchhaltung.xlsx - Tabellen";
    let (mut s, thing) = start();
    let names = [long, "Jo", "Order form", "Stock list"];
    let programs = ["Northwind Industries Holdings Document Viewer", "Jo", "Shop"];
    s.window.nova.my::<Lending>().pretend = (0..11)
        .map(|n| Open {
            program: programs[n % 3].into(),
            ..window(n, names[n % 4], (n == 5).then_some("It has more rights than Nova."))
        })
        .collect();
    let shoot =
        |s: &mut Screen, name: &str| s.shots(&format!("windows-{name}"), &[(700.0, 900.0), (1440.0, 900.0)], 500.0);
    s.window.nova.my::<Lending>().blind = true;
    sheet(&mut s, thing);
    shoot(&mut s, "blind");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.window.nova.my::<Lending>().blind = false;
    sheet(&mut s, thing);
    shoot(&mut s, "sheet");
    s.press("#window-0");
    s.run(300.0);
    shoot(&mut s, "one");
    news(&mut s, News::Unseen(true));
    shoot(&mut s, "unseen");
    news(&mut s, News::Unseen(false));
    lend(&mut s, thing);
    let [one, two] = [0, 1].map(|n| seen(&s.window.nova).lent[n].id);
    s.say("wait");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    hears(&mut s.window.nova, one, News::Held(Holder::Agent(Uuid::now_v7())));
    hears(&mut s.window.nova, one, News::Mouse(Some(format!("to press \"{long}\""))));
    hears(&mut s.window.nova, two, News::Held(Holder::Person));
    hears(&mut s.window.nova, two, News::YourTurn(format!("Please sign in, open {long} and press Go on.")));
    s.until("the question", |s| !s.all(".question").is_empty());
    shoot(&mut s, "two");
}

/// The same for a tab of Chrome: `windows::tests::pictures_of_a_tab`.
#[test]
#[ignore = "pictures to look at"]
fn pictures_of_a_tab() {
    let (mut s, thing) = start();
    let shoot = |s: &mut Screen, name: &str| s.shots(&format!("tab-{name}"), &[(700.0, 520.0), (1280.0, 800.0)], 500.0);
    s.window.nova.my::<Lending>().pretend = (0..11).map(|n| window(n, "Order form", None)).collect();
    s.window.nova.my::<Lending>().chrome = super::tab::Chrome::of(s.folder().to_path_buf());
    sheet(&mut s, thing);
    s.press("#lend-tab");
    shoot(&mut s, "steps");
    let _one = tab(&mut s, 1, "Harbour Table");
    let _two =
        tab(&mut s, 2, "Quartalsabrechnung_2026-Q4_final_v12 (Kopie) mit Anmerkungen der Buchhaltung.xlsx - Tabellen");
    shoot(&mut s, "free");
    s.say("wait");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    chrome(&mut s, 1, nova_pages::News::Held(nova_pages::Holder::Agent(thing.0)));
    chrome(&mut s, 2, nova_pages::News::Held(nova_pages::Holder::Person));
    shoot(&mut s, "works");
    s.press("#new-tab");
    let _three = tab(&mut s, 3, "Till");
    shoot(&mut s, "new");
}

/// However many stand side by side, together they are as wide as the sheet.
#[test]
fn the_windows_to_lend_leave_no_hole_at_the_right() {
    let (mut s, thing) = start();
    s.window.nova.my::<Lending>().pretend = (1..=6).map(|n| window(n, &format!("Order form {n}"), None)).collect();
    for wide in [1440.0, 700.0] {
        s.window.ui.set_viewport(wide, 900.0, 1.0);
        s.run(300.0);
        sheet(&mut s, thing);
        let all = s.one(".lend-all");
        let [x, _, w, _] = s.rect(all);
        let end = s.all(".lend-tile").into_iter().map(|it| s.rect(it)).map(|r| r[0] + r[2]).fold(0.0, f32::max);
        assert!((x + w - end).abs() < 2.0, "at {wide} they end at {end}, the sheet at {}", x + w);
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
    }
}

/// Nova never makes a Mac ask by itself: one press of the person does, and lending works without it.
#[test]
fn a_mac_that_shows_no_windows_is_asked_only_by_the_press_of_the_person() {
    let (mut s, thing) = start();
    sheet(&mut s, thing);
    assert!(s.all("#let-see").is_empty(), "where Nova may see there is nothing to ask");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.window.nova.my::<Lending>().blind = true;
    sheet(&mut s, thing);
    assert!(s.says(".lend-blind").contains("Allow screen recording to see your windows"), "{}", s.says(".lend-sheet"));
    assert!(s.says(".lend-tile").starts_with("Order formShop"), "they are there by name and program");
    assert!(did(&mut s).is_empty(), "nothing is asked by looking");
    s.press("#let-see");
    s.run(100.0);
    assert_eq!(did(&mut s), ["asks"]);
    assert!(s.says(".note").contains("Privacy & Security"), "the system asks once, so it is said where that is later");
    s.press("#window-0");
    s.run(300.0);
    assert_eq!(names(&s), ["Order form"]);
}

#[test]
fn a_picture_that_the_system_ends_says_so_and_the_window_stays_lent() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    assert_eq!(s.says(".lent-live"), "");
    news(&mut s, News::Unseen(true));
    assert_eq!(s.says(".lent-live"), "macOS won't let Nova show this window. It's still shared.");
    assert_eq!(s.says(".lent-pill"), "Nova may use this windowStop lending");
    news(&mut s, News::Unseen(false));
    assert_eq!(s.says(".lent-live"), "");
}

#[test]
fn matching_windows_take_back_the_one_chosen_in_the_sheet() {
    let (mut s, thing) = start();
    lies_open(&mut s, vec![window(1, "Order", None), window(2, "Order", None)]);
    sheet(&mut s, thing);
    assert_eq!(s.all(".lend-tile").len(), 2);
    s.press("#window-1");
    s.run(300.0);
    assert_eq!(seen(&s.window.nova).lent.len(), 1);
    assert_eq!(seen(&s.window.nova).lent[0].window(), Some(WindowId(2)));
    s.say("wait");
    s.until("the agent starts", |s| !s.window.nova.desk.running().is_empty());
    news(&mut s, News::Held(Holder::Agent(thing.0)));
    news(&mut s, News::Step("Presses \"Save\"".into()));
    assert_eq!(s.says(".lent-pill"), "Nova uses this windowTake back");
    let _ = did(&mut s);
    s.press(".lent-pill button");
    assert_eq!(did(&mut s), ["take"]);
    news(&mut s, News::Held(Holder::Person));
    assert_eq!(s.says(".lent-pill"), "You have itLet it go on");
    s.window.nova.act(|d| d.stop(thing));
}

/// Nobody watches it, and it works on: a sign over the box counts it, and a press in its menu shows the window beside the talk.
#[test]
fn a_lent_window_out_of_sight_is_in_the_menu_over_the_box() {
    let (mut s, thing) = start();
    lend(&mut s, thing);
    s.say("wait");
    s.until("it works", |s| !s.window.nova.desk.running().is_empty());
    news(&mut s, News::Held(Holder::Agent(thing.0)));
    assert!(shown(&s, thing) && s.all(".over-sign").is_empty(), "it is in sight");
    let pane = s.window.nova.desk.tab().unwrap().panes().iter().find(|p| p.view == View::Windows(thing)).unwrap().id;
    s.window.nova.act(|d| d.close_pane(pane));
    s.run(300.0);
    assert_eq!((shown(&s, thing), s.says(".over-sign")), (false, "1".into()));
    news(&mut s, News::YourTurn("Type your name, then I go on.".into()));
    assert_eq!(s.says(".over-sign.calls-you"), "1 needs you");
    s.press(".over-sign");
    assert_eq!(
        (s.says(".calls-you .going-name"), s.says(".calls-you .going-says")),
        ("Order form".into(), "Type your name, then I go on.".into())
    );
    s.press(".going-go");
    s.run(300.0);
    assert!(shown(&s, thing) && s.all(".over-sign").is_empty());
}
