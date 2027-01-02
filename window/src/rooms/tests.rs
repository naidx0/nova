//! Two windows, each with its own engine, on this computer only: one invites, the other comes in.

use std::time::{Duration, Instant};

use iroh::address_lookup::memory::MemoryLookup;
use nova_desk::{Is, words};
use nova_model::rooms::{Share, Shared};
use stencil_ui::{EditCommand, InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton};

use super::*;
use crate::control::came::tests::{boat, opens, row_of};
use crate::devices::tests::{joins_with, screen_with};
use crate::terminal::tests as shells;
use crate::tests::Screen;
use crate::windows::tests as lent;

struct Two {
    a: Screen,
    b: Screen,
    thing: ThingId,
}

impl Two {
    /// The first window has a thread in which something was said already.
    fn new() -> Self {
        Self::with(|_| ())
    }

    /// `before`: what the first computer has already.
    fn with(before: impl FnOnce(&std::path::Path)) -> Self {
        Self::both(before, |_| ())
    }

    /// And what the second one has.
    fn both(before: impl FnOnce(&std::path::Path), there: impl FnOnce(&std::path::Path)) -> Self {
        let book = MemoryLookup::new();
        let (mut a, b) = (screen_with("Desk", &book, before), screen_with("Laptop", &book, there));
        a.say("say Before anybody came");
        a.until("the answer", |s| s.says(".answer").contains("Before anybody came"));
        let thing = a.window.nova.here().unwrap();
        a.until("its end", |s| s.window.nova.desk.running().is_empty());
        Self { a, b, thing }
    }

    /// As far as the link and the digits. `choose`: what is pressed on the way.
    fn offer(&mut self, choose: &[&str]) -> (String, String) {
        let (a, thing) = (&mut self.a, self.thing);
        a.window.nova.shut();
        a.run(300.0);
        let pane = a.window.nova.desk.tab().unwrap().at;
        a.press(&format!("#more-{pane}"));
        if of(&a.window.nova, thing).is_some() {
            a.choose("People in this session");
            a.press("#room-invite");
        } else {
            a.choose("Invite people");
        }
        a.run(200.0);
        choose.iter().for_each(|key| a.press(key));
        a.press("#room-make");
        a.until("the digits", |s| !s.all("#room-digits").is_empty());
        let Step::Offer { made: Some(it), .. } = &a.window.nova.see::<Rooms>().step else { panic!("no digits") };
        (it.link().into(), it.digits().into())
    }

    fn comes(&mut self, choose: &[&str], name: &str) {
        let (link, digits) = self.offer(choose);
        joins_with(&mut self.b, &link, &digits);
        self.there("it asks for a name", |s| !s.all("#room-named").is_empty());
        self.b.run(200.0);
        self.b.say(name);
        self.here("the sheet says who came", |s| s.says(".room-person").contains(name));
    }

    /// Until it is so, in one of them. Both go on: what a window says waits for its disk, and then for its next turn.
    fn go(&mut self, what: &str, so: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !so(self) {
            assert!(Instant::now() < end, "never: {what}\n{}\nThere:\n{}", self.a.text(), self.b.text());
            self.a.frame();
            self.b.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.a.run(48.0);
        self.b.run(48.0);
    }

    fn here(&mut self, what: &str, so: impl Fn(&Screen) -> bool) {
        self.go(what, |two| so(&two.a));
    }

    fn there(&mut self, what: &str, so: impl Fn(&Screen) -> bool) {
        self.go(what, |two| so(&two.b));
    }

    fn guest(&self) -> PersonId {
        self.a.window.nova.desk.room(self.thing).unwrap().guests[0].who.id
    }

    /// Who is in it, in the window of its owner.
    fn people(&mut self) {
        if !self.a.window.nova.is_open(NAME) {
            self.a.press(&format!("#people-{}", self.thing));
            self.a.run(200.0);
        }
    }
}

fn escape(s: &mut Screen) {
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
}

/// The hint of the box, and whether one can write in it.
fn field(s: &Screen, thing: ThingId) -> (String, bool) {
    let node = s.one(&format!("#box-{thing}"));
    let hint = s.window.ui.attr(node, "placeholder").and_then(|it| it.text()).unwrap_or_default().into_owned();
    // The box begins it with a space, so that it stands clear of the caret.
    (hint.trim_start().into(), s.window.ui.attr(node, "disabled").is_none())
}

fn card(s: &Screen, thing: ThingId) -> Option<Shared> {
    let rows = (0..s.window.nova.desk.rows(thing)).filter_map(|at| s.window.nova.desk.row(thing, at));
    rows.filter_map(|row| if let Is::Shared(it) = row.is { Some(it.clone()) } else { None }).last()
}

#[test]
fn somebody_is_invited_writes_asks_the_agent_and_is_let_go_with_one_press() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Ben");
    let thing = two.thing;
    assert!(two.a.says(".room-person").contains("BenCan use the agent"), "{}", two.a.says(".room-sheet"));
    // What was there before is not theirs, nor is anything else of that computer.
    assert_eq!(two.b.window.nova.here(), Some(thing), "the room is in front");
    assert!(!two.b.text().contains("Before anybody"), "{}", two.b.text());
    assert_eq!(two.b.says(&format!("#people-{thing}")), "Owner");
    assert_eq!(two.b.all(&format!("#model-{thing}, #plus-{thing}")), [], "whose plan it is chooses the model");
    assert!(two.b.window.nova.desk.projects().is_empty(), "nothing can be started there");

    escape(&mut two.a);
    assert_eq!(two.a.says(&format!("#people-{thing}")), "Ben");
    two.b.say("Hello from the train");
    two.here("their words", |s| s.says(".said").contains("Hello from the train"));
    assert!(two.a.says(".said .from").contains("Ben"), "and whose they are: {}", two.a.says(".said"));
    assert!(!two.a.log().contains("Hello from the train"), "nobody called the agent");
    two.b.say("@agent say Done for both\nwait");
    two.there("the answer there", |s| s.says(".answer").contains("Done for both"));
    two.here("the answer here", |s| s.says(".answer").contains("Done for both"));
    assert!(!two.b.log().contains("Done for both"), "the agent is that of the room");

    // In the middle of its turn.
    two.people();
    let guest = two.guest();
    two.a.press(&format!("#end-{guest}"));
    two.here("they are gone", |s| of(&s.window.nova, thing).is_none());
    two.there("it says so", |s| shut(&s.window.nova, thing));
    assert_eq!(field(&two.b, thing), (ENDED.to_owned(), false), "nothing gets there");
    assert_eq!(two.b.all(".send"), []);
    two.b.press(&format!("#people-{thing}"));
    assert!(two.b.says(".room-sheet").contains("The owner removed your access"), "{}", two.b.says(".room-sheet"));
    two.b.press("#room-leave");
    two.there("nothing of it stays", |s| s.window.nova.desk.thing(thing).is_none() && s.window.nova.roads() == [HERE]);
    assert_eq!(two.b.window.nova.desk.computers().len(), 1);
    let b = two.b.again();
    assert!(b.window.nova.desk.thing(thing).is_none(), "also not the next time");
}

/// What an agent asks in a room is answered by whoever may ask it, and everybody sees the answer. Who may only write reads it.
/// A file of a guest lies on another computer than the agent, so it goes the way that files go there: with the box.
#[test]
fn a_card_in_a_room_is_answered_by_whoever_may_ask_its_agent() {
    const SEND: &str = "[data-does=send-card]";
    let mut two = Two::new();
    two.comes(&["#may-write"], "Visitor");
    escape(&mut two.a);
    let (thing, guest) = (two.thing, two.guest());
    let asks = crate::shown::card_tests::EASTER.replace('\n', "\\n");
    two.a.say(&format!("@agent say {asks}"));
    two.here("the card at its owner", |s| !s.all(SEND).is_empty());
    two.there("the card at the guest", |s| !s.all(".ask-foot").is_empty());
    assert!(two.b.all(SEND).is_empty(), "nothing there does nothing");
    assert_eq!(two.b.says(".ask-foot"), "You don't have permission to answer");
    two.a.window.nova.act(|d| d.let_guest(thing, guest, May::Ask));
    two.there("they may ask now", |s| !s.all(SEND).is_empty());
    let line = two.b.all(".ask-line")[3];
    two.b.press_with(line, PointerButton::Primary);
    two.b.run(200.0);
    assert!(two.b.all("[data-does=choose-file]").is_empty());
    assert!(two.b.says(".ask-body.is-open").contains("Add the file to the box below"), "{}", two.b.says(".ask-card"));
    two.b.press(SEND);
    let answered = |s: &Screen| s.all(SEND).is_empty() && s.each(".ask-line.is-done").len() == 4;
    two.go("both see the answer", |t| answered(&t.a) && answered(&t.b));
    for s in [&two.a, &two.b] {
        assert_eq!(s.each(".said .bubble").last().map(String::as_str), Some("Used the agent's guesses"));
    }
    two.go("its agent has it", |t| t.a.log().contains("Which boxes? | Small, Family | as you guessed"));
    two.go("and is done", |t| t.a.window.nova.desk.running().is_empty());
    // The same for a choice of one thing.
    two.a.say("@agent say ```choice\\nThe blue one\\nThe green one\\n```");
    two.there("a choice, and no more of it comes", |s| !s.all(".part-asks:not(.still-comes) .part-pick").is_empty());
    // It comes up from behind the box, and nobody presses it there.
    two.b.run(600.0);
    let blue = two.b.all(".part-pick")[0];
    two.b.press_with(blue, PointerButton::Primary);
    two.b.press("[data-does=send-picks]");
    two.go("its agent has that too", |t| {
        t.a.log().lines().any(|it| it.contains("The blue one") && !it.contains("choice"))
    });
}

/// Who puts a question aside does it for their own window alone. It stands at the others as it was, and opened
/// again it has what it had, whatever this guest may do.
#[test]
fn a_question_is_put_aside_in_ones_own_window_alone() {
    for may in ["#may-ask", "#may-write"] {
        let mut two = Two::new();
        two.comes(&[may], "Visitor");
        escape(&mut two.a);
        let thing = two.thing;
        two.a.say("@agent choose Which paper? White, Cream");
        two.here("the question at its owner", |s| s.all(".question .pill").len() == 2);
        two.there("and at the guest", |s| s.text().contains("Which paper?"));
        two.b.run(600.0);
        let is = |s: &Screen| {
            let can = |it: &NodeId| s.window.ui.attr(*it, "disabled").is_none();
            (s.says(".question"), s.all(".question .pill").iter().filter(|it| can(it)).count())
        };
        let had = is(&two.b);
        assert!(had.0.contains("Which paper?"), "{may}: {}", two.b.text());
        two.b.press("[data-does=minimize]");
        two.b.run(400.0);
        assert_eq!(two.b.says(".aside-line"), "Which paper?");
        two.a.run(400.0);
        assert!(two.a.all(".aside-line").is_empty() && two.a.all(".question .pill").len() == 2);
        assert_eq!(two.a.window.nova.desk.questions(thing).len(), 1);
        two.b.press(".aside-line");
        two.b.run(600.0);
        assert_eq!(is(&two.b), had);
    }
}

#[test]
fn what_nobody_chose_is_the_smallest_and_it_can_be_changed_while_they_are_there() {
    let mut two = Two::new();
    two.comes(&[], "Ben");
    let (thing, guest) = (two.thing, two.guest());
    let room = two.a.window.nova.desk.room(thing).unwrap();
    assert!(!room.guests[0].workspace);
    assert_eq!((room.guests[0].may, room.guests[0].see), (May::Read, See::FromNow));
    assert_eq!(field(&two.b, thing), (words::ONLY_READ.to_owned(), false));
    two.a.press(&format!("#change-{guest}"));
    two.a.press("#let-write");
    two.there("a box", |s| field(s, thing).1);
    two.b.window.nova.focus_box();
    two.b.run(48.0);
    two.b.say("Now I can");
    two.here("their words", |s| s.says(".said").contains("Now I can"));
    two.b.press(&format!("#people-{thing}"));
    two.b.press("#room-rename");
    let name = two.b.one("#room-name");
    assert_eq!(two.b.window.ui.input_value(name), "Ben", "it begins with the name one has");
    two.b.say("jamin");
    two.here("the other name", |s| s.says(&format!("#people-{thing}")) == "Benjamin");
    // Another one can come with the same sheet, and one press leaves.
    two.b.run(300.0);
    two.b.press(&format!("#people-{thing}"));
    two.b.press("#room-leave");
    two.there("it is gone there", |s| s.window.nova.desk.thing(thing).is_none());
    two.here("and here", |s| of(&s.window.nova, thing).is_none());
    two.comes(&["#may-write", "#see-all"], "Ben again");
    two.there("all of it", |s| s.says(".answer").contains("Before anybody came"));
}

/// Their agent is somebody else's, and what one is signed in to in one's own Chrome is not for it.
#[test]
fn a_tab_of_my_chrome_is_never_lent_into_somebody_elses_room() {
    let mut two = Two::new();
    let thing = two.thing;
    two.comes(&[], "Ada");
    two.there("they are in it", |s| s.window.nova.here() == Some(thing));
    let said = lent::tab(&mut two.b, 1, "Till");
    assert!(lent::ended(&said) && two.b.all(".tab-line").is_empty(), "{}", two.b.text());
    assert!(
        two.b.says(".note").contains("This session isn't yours. Open one of yours and click again"),
        "and Nova says why"
    );
    // In the room of one's own it is one's own agent.
    let said = lent::tab(&mut two.a, 1, "Till");
    assert!(!lent::ended(&said) && two.a.says(".tab-line").contains("Can use Till"));
}

/// The sixth digit is enough, and many press Enter after it all the same. When they were in by then that Enter was an empty
/// name: the sheet went before anybody had read it, and nobody was asked again.
#[test]
fn the_enter_behind_the_digits_is_no_name() {
    let mut two = Two::new();
    let (link, digits) = two.offer(&[]);
    joins_with(&mut two.b, &link, &digits);
    two.there("it asks for a name", |s| !s.all("#room-named").is_empty());
    let b = &mut two.b;
    b.key(Key::Enter, Modifiers::default());
    b.run(400.0);
    assert!(!b.all("#room-named").is_empty(), "it still asks");
    b.press("#room-named");
    b.run(400.0);
    b.types("Ada");
    assert_eq!(b.typed("#room-name"), "Ada", "also with its button, and the keyboard is where the name goes");
    b.key(Key::Enter, Modifiers::default());
    two.here("the sheet says who came", |s| s.says(".room-person").contains("Ada"));
    assert!(two.b.all("#room-named").is_empty());
    // Who gives none goes without one: with "Not now", and with Escape.
    let not_now: fn(&mut Screen) = |s| s.press("#room-cancel");
    for leaves in [not_now, escape] {
        let mut two = Two::new();
        let (link, digits) = two.offer(&[]);
        joins_with(&mut two.b, &link, &digits);
        two.there("it asks for a name", |s| !s.all("#room-named").is_empty());
        two.b.run(200.0);
        leaves(&mut two.b);
        two.b.run(400.0);
        assert!(two.b.all("#room-named").is_empty(), "it lets them go");
    }
}

/// The letter of the boat over the first session of the list, and let go.
fn pulls_the_boat(s: &mut Screen) {
    pulls_the(s, "The boat");
}

fn pulls_the(s: &mut Screen, letter: &str) {
    opens(s);
    s.until("the list", |s| s.all(".mail-one").len() == 3);
    let (from, to) = (s.middle(row_of(s, letter)), s.middle(s.one(".session .what")));
    s.pulls(from, to);
    s.run(300.0);
}

/// What came to a person is not for others in the session before the person says so, and the question names them.
#[test]
fn a_letter_goes_into_a_room_only_after_who_will_see_it_was_said() {
    let mut two = Two::with(boat);
    let thing = two.thing;
    two.comes(&[], "Ben");
    escape(&mut two.a);
    let lies = |two: &Two| two.a.window.nova.desk.paper(thing).files.len();
    for (answer, there) in [("#gives-no", 0), ("#gives-yes", 1)] {
        pulls_the_boat(&mut two.a);
        assert_eq!(lies(&two), 0, "not before the answer");
        assert!(two.a.says(".deletes").contains("The boat for the week in May\" with Ben?"), "{}", two.a.text());
        two.a.press(answer);
        two.a.run(300.0);
        assert_eq!(lies(&two), there);
    }
    two.b.run(300.0);
    assert!(!two.b.text().contains("The boat") && !two.b.text().contains("Place 14"), "nothing left yet");
    two.a.press(".session .what");
    two.a.say("@agent What is left for me?");
    two.here("the agent has it", |s| s.log().contains(nova_model::FROM_INBOX));
    assert!(two.a.all("#gives-yes").is_empty(), "it was said already");
}

/// The sheet asks before it is shared, for what it names and for nothing else in the box.
#[test]
fn each_letter_in_the_box_is_asked_about_by_its_name() {
    let mut two = Two::with(boat);
    let thing = two.thing;
    pulls_the_boat(&mut two.a);
    two.a.press(".session .what");
    two.comes(&[], "Ben");
    escape(&mut two.a);
    pulls_the(&mut two.a, "Your order");
    assert!(two.a.says(".deletes").contains("Your order\" with Ben?"), "{}", two.a.says(".deletes"));
    two.a.press("#gives-yes");
    two.a.run(300.0);
    assert_eq!(two.a.window.nova.desk.paper(thing).files.len(), 2);
    two.a.press(".session .what");
    two.a.say("@agent What is left for me?");
    two.here("the question", |s| s.says(".deletes").contains("The boat for the week in May\" with Ben?"));
    assert!(!two.a.log().contains(nova_model::FROM_INBOX));
    two.a.press("#gives-yes");
    two.here("the agent has both", |s| s.log().contains(nova_model::FROM_INBOX));
}

/// The session of somebody else does not light up, and the hand says why. Let go there it goes back.
#[test]
fn over_the_session_of_somebody_else_a_letter_says_why_it_cannot_go_there() {
    let mut two = Two::both(|_| (), boat);
    two.comes(&["#may-ask"], "Ben");
    let (thing, s) = (two.thing, &mut two.b);
    s.run(300.0);
    opens(s);
    s.until("the list", |s| s.all(".mail-one").len() == 3);
    let line = s.one(&format!("#side-{thing}, #in-{thing}"));
    let (from, to) = (s.middle(row_of(s, "The boat")), s.middle(line));
    s.carries(from, to);
    assert_eq!((s.says(".gives-to"), s.all(".lands").len()), ("This isn't your session".into(), 0));
    // It opens for nobody who holds something that it cannot take.
    s.run(900.0);
    assert_eq!(s.window.nova.desk.front(), View::Control);
    let ((x, y), pointer, mods) = (to, Pointer::default(), Modifiers::default());
    s.does(InputEvent::PointerUp { x, y, button: PointerButton::Primary, pointer, mods });
    s.run(600.0);
    assert!(s.all(".carried").is_empty() && s.window.nova.desk.paper(thing).files.is_empty());
    assert_eq!((s.all(".mail-one").len(), s.window.nova.note()), (3, None));
}

/// Whose it is not says so, and no new session has it instead.
#[test]
fn a_file_over_the_session_of_somebody_else_goes_nowhere() {
    use crate::gives::files_tests::{comes, drops, file, nothing_is_left};
    let mut two = Two::both(|_| (), boat);
    two.comes(&["#may-ask"], "Ben");
    let (thing, s) = (two.thing, &mut two.b);
    s.run(300.0);
    let path = file(s, "prices.txt");
    let line = s.one(&format!("#side-{thing}, #in-{thing}"));
    let (at, tabs) = (s.middle(line), s.window.nova.desk.tabs().len());
    comes(s, at, 1);
    assert_eq!((s.says(".gives-to"), s.all(".lands").len()), ("This isn't your session".into(), 0));
    drops(s, at, &[&path]);
    assert_eq!((s.window.nova.desk.paper(thing).files.len(), s.window.nova.desk.tabs().len()), (0, tabs));
    nothing_is_left(s);
}

/// It lay in the box when somebody came in: they are asked about before it goes.
#[test]
fn a_letter_that_lay_there_before_somebody_came_waits_for_a_yes() {
    let mut two = Two::with(boat);
    pulls_the_boat(&mut two.a);
    assert!(two.a.all("#gives-yes").is_empty(), "nobody else is there");
    two.a.press(".session .what");
    two.comes(&[], "Ben");
    escape(&mut two.a);
    two.a.say("@agent What is left for me?");
    two.here("the question", |s| s.says(".deletes").contains("The boat for the week in May\" with Ben?"));
    assert!(!two.a.log().contains(nova_model::FROM_INBOX) && !two.b.text().contains("What is left"));
    two.a.press("#gives-yes");
    two.here("the agent has it", |s| s.log().contains(nova_model::FROM_INBOX));
}

#[test]
fn an_invitation_goes_with_its_sheet() {
    let mut two = Two::new();
    let ways: [fn(&mut Screen); 2] = [escape, |s| s.press("#room-cancel")];
    for way in ways {
        let (link, digits) = two.offer(&["#may-ask"]);
        way(&mut two.a);
        assert_eq!(two.a.all("#room-digits"), []);
        assert!(matches!(two.a.window.nova.see::<Rooms>().step, Step::People));
        joins_with(&mut two.b, &link, &digits);
        two.there("a no", |s| !s.all(".device-trouble").is_empty());
        two.b.press("#device-cancel");
    }
    assert!(of(&two.a.window.nova, two.thing).is_none());
    assert_eq!(two.b.window.nova.roads(), [HERE]);
}

#[test]
fn a_file_that_goes_with_a_message_is_read_by_everybody_until_it_is_ended() {
    let mut two = Two::new();
    two.comes(&[], "Ben");
    let thing = two.thing;
    escape(&mut two.a);
    let file = two.a.window.nova.data.join("prices.txt");
    std::fs::write(&file, "Coffee 3\nTea 2").unwrap();
    two.a.window.nova.act(|d| d.attach(thing, vec![file.display().to_string()]));
    two.a.window.nova.focus_box();
    two.a.run(48.0);
    let chip = two.a.one(".chip");
    let heard = two.a.window.ui.attr(chip, "aria-label").and_then(|it| it.text()).unwrap().into_owned();
    assert_eq!(heard, "Remove prices.txt, for everyone here");
    two.a.say("Our prices");
    two.here("its card", |s| card(s, thing).is_some());
    two.there("the card", |s| s.says(".room-card").contains("prices.txtFile, as it was when shared"));
    let id = card(&two.b, thing).unwrap().id;
    two.b.press(&format!("#card-{id}"));
    two.there("its words", |s| s.says(".room-reads").contains("Coffee 3") && s.says(".room-reads").contains("Tea 2"));
    two.b.run(300.0);
    let [copy, sheet] = ["#room-copy", ".sheet"].map(|it| {
        let node = two.b.one(it);
        let r = two.b.rect(node);
        r[0] + r[2]
    });
    assert!(copy < sheet, "Copy ends at {copy}, the sheet at {sheet}");
    two.people();
    two.a.press(&format!("#unshare-{id}"));
    two.there("it goes from the screen", |s| s.says(".room-reads").contains("This is no longer shared."));
    assert!(!two.b.text().contains("Coffee 3"), "{}", two.b.text());
    two.here("and says so here", |s| s.says(".room-card").contains("prices.txtNo longer shared"));
}

#[test]
fn of_a_long_file_that_goes_with_a_message_only_the_lines_in_sight_are_made() {
    let mut two = Two::new();
    two.comes(&[], "Ben");
    let thing = two.thing;
    escape(&mut two.a);
    let file = two.a.window.nova.data.join("prices.txt");
    std::fs::write(&file, (0..2_000).map(|n| format!("Coffee {n}\n")).collect::<String>()).unwrap();
    two.a.window.nova.act(|d| d.attach(thing, vec![file.display().to_string()]));
    two.a.window.nova.focus_box();
    two.a.run(48.0);
    two.a.say("Our prices");
    two.there("the card", |s| card(s, thing).is_some());
    let id = card(&two.b, thing).unwrap().id;
    two.b.press(&format!("#card-{id}"));
    two.there("its words", |s| s.says(".room-reads").contains("Coffee 3"));
    two.b.run(300.0);
    two.b.makes_few_rows(".room-text", ".room-code-lines");
}

#[test]
fn a_terminal_goes_in_with_a_drag_or_one_key_and_is_only_looked_at() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Ben");
    let thing = two.thing;
    escape(&mut two.a);
    let terminal = shells::shell(&mut two.a);
    two.a.window.nova.act(|d| d.go(View::Thing(thing)));
    two.a.run(64.0);
    // A terminal stands among the tabs and never in the list, which has sessions only. So it is dragged from there.
    let tab = two.a.window.nova.desk.tabs().iter().find(|t| t.main == View::Thing(terminal)).unwrap().id;
    let nodes = [two.a.one(&format!("#tab-{tab}")), two.a.one(&format!("#paper-{thing}"))];
    let [from, onto] = nodes.map(|node| two.a.middle(node));
    two.a.carries(from, onto);
    assert_eq!(two.a.says(".lands"), "Drop to share with Ben");
    let ((x, y), pointer, mods) = (onto, Pointer::default(), Modifiers::default());
    two.a.does(InputEvent::PointerUp { x, y, button: PointerButton::Primary, pointer, mods });
    two.a.run(64.0);
    two.here("its card", |s| card(s, thing).is_some_and(|it| it.open));
    let id = card(&two.a, thing).unwrap().id;
    two.there("the card", |s| card(s, thing).is_some() && s.window.nova.desk.thing(terminal).is_some());
    two.b.press(&format!("#card-{id}"));
    assert_eq!(two.b.window.nova.desk.front(), View::Thing(terminal));
    two.a.window.nova.act(|d| d.go(View::Thing(terminal)));
    two.a.window.nova.focus_box();
    two.a.run(48.0);
    two.a.say("echo seen-$((20+3))");
    two.there("what the owner does", |s| shells::screen(s, terminal).contains("seen-23"));
    two.b.window.nova.focus_box();
    two.b.run(48.0);
    two.b.say("echo by-the-guest");

    // Its sign stands on it, and leads to where it ends.
    assert_eq!(two.a.says("#head-with"), "Ben");
    two.a.press("#head-with");
    two.a.run(200.0);
    two.a.press(&format!("#unshare-{id}"));
    two.there("it is gone there", |s| s.window.nova.desk.thing(terminal).is_none());
    assert!(!shells::screen(&two.a, terminal).contains("by-the-guest"));
    // And back with one key.
    escape(&mut two.a);
    two.a.window.nova.act(|d| d.go(View::Thing(terminal)));
    two.a.window.nova.focus_box();
    two.a.run(48.0);
    two.a.key(Key::Char('s'), SHARES);
    two.a.run(300.0);
    two.a.key(Key::Enter, Modifiers::default());
    two.there("it is there again", |s| s.window.nova.desk.thing(terminal).is_some());
}

const SHARES: Modifiers = Modifiers { primary: true, shift: true, secondary: false, alt: false, alt_right: false };

/// It names what is in front and who gets it. Enter shares, Escape leaves, and what is shared already is not shared twice.
#[test]
fn the_key_for_sharing_opens_a_sheet_that_says_who_gets_it() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Ben");
    let thing = two.thing;
    escape(&mut two.a);
    let terminal = shells::shell(&mut two.a);
    let shared = |two: &Two| of(&two.a.window.nova, thing).unwrap().shared.len();
    let sheet = |two: &mut Two| {
        two.a.window.nova.act(|d| d.go(View::Thing(terminal)));
        two.a.window.nova.focus_box();
        two.a.run(48.0);
        two.a.key(Key::Char('s'), SHARES);
        two.a.run(300.0);
        two.a.says(".deletes")
    };
    for leaves in [true, false] {
        assert!(sheet(&mut two).contains("Share \"Shop\" with Ben?"), "{}", two.a.text());
        for _ in 0..20 {
            two.a.frame();
            two.b.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(shared(&two), 0, "nothing has left yet");
        if leaves {
            escape(&mut two.a);
            assert_eq!((shared(&two), two.a.all(".deletes").len(), two.a.window.nova.note()), (0, 0, None));
            two.a.say("echo still-$((20+3))");
            two.here("one writes on in it", |s| shells::screen(s, terminal).contains("still-23"));
        }
    }
    two.a.key(Key::Enter, Modifiers::default());
    two.go("it is shared", |two| shared(two) == 1);
    assert_eq!(two.a.window.nova.note(), Some("Shared with Ben"));
    two.there("they have it", |s| s.window.nova.desk.thing(terminal).is_some());
    assert_eq!(sheet(&mut two), "", "once is enough");
    assert_eq!((shared(&two), two.a.window.nova.note()), (1, Some("Already shared with Ben")));

    // What a session changed has the same sheet.
    two.a.window.nova.act(|d| d.go(View::Thing(thing)));
    let pane = two.a.window.nova.desk.tab().unwrap().at;
    two.a.window.nova.act(|d| d.open_tool(pane, nova_desk::Opens::Changes));
    two.a.until("changes beside the talk", |s| s.all(".pane").len() == 2);
    two.a.window.nova.act(|d| d.go(View::Changes(thing)));
    two.a.run(300.0);
    assert_eq!(two.a.window.nova.desk.front(), View::Changes(thing));
    two.a.key(Key::Char('s'), SHARES);
    two.a.run(300.0);
    assert!(two.a.says(".deletes").starts_with("Share \"Changes\" with Ben?"), "{}", two.a.says(".deletes"));
}

/// The sign says who gets it only under the pointer.
#[test]
fn the_sign_for_sharing_opens_the_sheet_that_the_key_opens() {
    const SIGN: &str = "button[aria-label=\"Share with Ben\"]";
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Ben");
    let thing = two.thing;
    escape(&mut two.a);
    two.a.window.nova.act(|d| d.go(View::Thing(thing)));
    let terminal = crate::terminal::beside(&mut two.a.window.nova, "echo Hi".into(), None);
    two.a.until("its sign", |s| s.all(SIGN).len() == 1);
    let shared = |two: &Two| of(&two.a.window.nova, thing).unwrap().shared.len();
    for leaves in [true, false] {
        two.a.press(SIGN);
        two.a.run(300.0);
        assert!(two.a.says(".deletes").contains("with Ben?"), "{}", two.a.text());
        for _ in 0..20 {
            two.a.frame();
            two.b.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(shared(&two), 0, "nothing has left yet");
        if leaves {
            escape(&mut two.a);
            assert_eq!((shared(&two), two.a.all(".deletes").len(), two.a.window.nova.note()), (0, 0, None));
        }
    }
    two.a.key(Key::Enter, Modifiers::default());
    two.go("it is shared", |two| shared(two) == 1);
    assert_eq!(two.a.window.nova.note(), Some("Shared with Ben"));
    two.there("they have it", |s| s.window.nova.desk.thing(terminal).is_some());
    assert!(two.a.all(SIGN).is_empty(), "it is in there");
}

/// Not a check of looks: it leaves pictures for somebody to look at.
#[test]
#[ignore = "for a person to look at"]
fn pictures() {
    let shoot = |s: &mut Screen, name: &str| s.shots(name, &[(700.0, 900.0), (1440.0, 900.0)], 400.0);
    let mut two = Two::new();
    let thing = two.thing;
    two.offer(&["#may-ask"]);
    shoot(&mut two.a, "offer");
    two.a.press("#room-cancel");
    two.comes(&["#may-ask"], "Ben");
    two.b.say("The refund page still says 14 days. Can we make that 30?");
    two.b.say("@agent say I changed **14 days** to **30 days** on the refund page.");
    two.here("the answer", |s| s.says(".answer").contains("refund page."));
    escape(&mut two.a);
    let file = two.a.window.nova.data.join("refund.md");
    std::fs::write(&file, "# Refunds\n\nYou have 30 days to send it back.\nWe pay the way.\n").unwrap();
    two.a.window.nova.act(|d| d.put_in(thing, Share::File { path: file.display().to_string() }));
    two.there("the card", |s| card(s, thing).is_some());
    shoot(&mut two.a, "talk");
    two.people();
    shoot(&mut two.a, "people");
    let guest = two.guest();
    two.a.press(&format!("#change-{guest}"));
    shoot(&mut two.a, "change");
    two.a.press("#room-invite");
    shoot(&mut two.a, "choose");
    shoot(&mut two.b, "guest");
    let id = card(&two.b, thing).unwrap().id;
    two.b.press(&format!("#card-{id}"));
    two.there("its words", |s| s.says(".room-reads").contains("Refunds"));
    shoot(&mut two.b, "reads");
    escape(&mut two.b);
    two.b.press(&format!("#people-{thing}"));
    shoot(&mut two.b, "theirs");
    two.b.press("#room-rename");
    shoot(&mut two.b, "name");
}

#[test]
fn workspace_scope_is_opt_in_and_independent_of_permission() {
    let mut two = Two::new();
    two.comes(&["#scope-workspace", "#may-write", "#see-all"], "Green");
    let guest = &two.a.window.nova.desk.room(two.thing).unwrap().guests[0];
    assert!(guest.workspace);
    assert_eq!((guest.may, guest.see), (May::Write, See::All));
    assert!(two.a.says(".room-person").contains("in this workspace"));
    let thing = two.thing;
    two.there("owner group", |s| s.window.nova.desk.thing(thing).is_some_and(|t| t.group.is_some()));
}

#[test]
#[ignore = "offscreen invitation pictures"]
fn workspace_pictures() {
    let mut two = Two::new();
    let a = &mut two.a;
    let pane = a.window.nova.desk.tab().unwrap().at;
    a.press(&format!("#more-{pane}"));
    a.choose("Invite people");
    a.run(200.0);
    for (name, choice) in [("session", "#scope-session"), ("workspace", "#scope-workspace")] {
        a.press(choice);
        a.shots(name, &[(900.0, 900.0), (1440.0, 900.0)], 400.0);
    }
    a.press("#room-cancel");
    two.comes(&["#scope-workspace", "#see-all"], "Green");
    let thing = two.thing;
    two.a.window.nova.act(|d| {
        d.start_beside(thing, nova_model::Kind::Thread { pick: None }, "Release notes");
    });
    two.there("both sessions in the owner's group", |s| {
        let d = &s.window.nova.desk;
        d.group_of(thing).is_some()
            && d.things().any(|t| t.name == "Release notes" && d.group_of(t.id) == d.group_of(thing))
    });
    two.b.window.nova.act(|d| d.unfold_to(thing));
    for wide in [900.0, 1440.0] {
        two.b.window.ui.set_viewport(wide, 900.0, 2.0);
        two.b.run(400.0);
        two.b.shot(&format!("guest-{wide}"));
    }
}

/// The words that are pressed say it, and no sentence under them.
#[test]
fn the_choices_of_an_invitation_say_themselves_what_they_give() {
    let mut two = Two::new();
    let a = &mut two.a;
    let pane = a.window.nova.desk.tab().unwrap().at;
    a.press(&format!("#more-{pane}"));
    a.choose("Invite people");
    a.run(200.0);
    for (what, says) in [
        ("#scope-workspace", "This workspace, including new sessions"),
        ("#may-ask", "Use the agent, on your plan"),
        ("#see-now", "New messages only"),
        ("#see-all", "Full history"),
    ] {
        a.press(what);
        assert_eq!(a.says(what), says);
        assert_eq!(a.all(".room-sheet .room-more").len(), 0);
    }
    // What the agent does for them is no part of those words, so it is said once somebody chooses that.
    assert_eq!(a.says("#may-means"), "The agent can edit files and asks before running commands");
    a.press("#may-write");
    assert!(a.all("#may-means").is_empty());
    assert_eq!(a.sees(".room-in .head"), ["Share", "Permissions", "History", "Your name, as others see it"]);
}

#[test]
fn room_names_call_the_agent_from_either_window() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let thing = two.thing;
    for owner in [true, false] {
        let s = if owner { &mut two.a } else { &mut two.b };
        s.press(&format!("#box-{thing}"));
        s.types("@");
        assert_eq!(s.says(".name-row.on .whose"), "Agent", "{}", s.text());
        assert!(s.says(".name-row").contains(if owner { "Visitor" } else { "Owner" }));
        assert_eq!(s.says(".name-row").contains("Add an agent"), owner);
        s.key(Key::Tab, Modifiers::default());
        let words = s.window.ui.input_value(s.one(&format!("#box-{thing}")));
        assert!(words.starts_with('@') && words.ends_with(' '), "{words}");
        let answer = if owner { "From here" } else { "From there" };
        s.say(&format!("say {answer}"));
        two.go("called by name", |t| [&t.a, &t.b].iter().all(|s| s.says(".answer").contains(answer)));
    }
}

#[test]
#[ignore = "offscreen room picker pictures"]
fn room_names_pictures() {
    let mut two = Two::with(|data| {
        std::fs::write(data.join("agents.json"), crate::able_tests::agents(&[]).to_string()).unwrap();
    });
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let thing = two.thing;
    let file = two.a.window.nova.data.join("guide.md");
    std::fs::write(&file, "Release notes").unwrap();
    two.a.window.nova.act(|d| d.put_in(thing, Share::File { path: file.display().to_string() }));
    two.there("the card", |s| card(s, thing).is_some());
    for (side, s) in [("owner", &mut two.a), ("guest", &mut two.b)] {
        s.press(&format!("#box-{thing}"));
        s.types("@");
        assert!(s.says(".name-row").contains("guide.md"));
        for ground in ["night", "black"] {
            s.window.nova.act(|d| d.set("frame", ground));
            s.shots(&format!("names-{side}-{ground}"), &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
        }
    }
    let s = &mut two.a;
    s.key(Key::Up, Modifiers::default());
    s.key(Key::Enter, Modifiers::default());
    s.until("both kinds of agent", |s| s.says(".name-row").contains("Includes your personal instructions"));
    for ground in ["night", "black"] {
        s.window.nova.act(|d| d.set("frame", ground));
        s.shots(&format!("names-add-{ground}"), &[(860.0, 900.0), (1440.0, 900.0)], 400.0);
        assert!(s.says(".name-row").contains("Includes your personal instructions"));
        assert!(!s.all(".name-row:disabled").is_empty());
        assert!(!s.all(".name-row.on:not(:disabled)").is_empty());
    }
}

#[test]
fn room_names_stay_under_the_hand_when_a_card_arrives() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let thing = two.thing;
    two.a.window.nova.act(|d| d.call_me(thing, "Desk owner"));
    let first = two.a.window.nova.data.join("first.md");
    std::fs::write(&first, "First").unwrap();
    two.a.window.nova.act(|d| d.put_in(thing, Share::File { path: first.display().to_string() }));
    two.there("first card", |s| card(s, thing).is_some());
    two.there("new name", |s| s.says(&format!("#people-{thing}")).contains("Desk owner"));
    two.b.press(&format!("#box-{thing}"));
    two.b.types("@");
    two.b.key(Key::Down, Modifiers::default());
    let file = two.a.window.nova.data.join("guide.md");
    std::fs::write(&file, "Guide").unwrap();
    two.a.window.nova.act(|d| d.put_in(thing, Share::File { path: file.display().to_string() }));
    two.there("the card", |s| card(s, thing).is_some());
    two.there("both cards", |s| s.says(".name-row").contains("guide.md"));
    assert_eq!(two.b.sees(".name-row .is"), ["Pretend", "Desk owner", "first.md", "guide.md"]);
    assert!(!two.b.says(".name-row").contains("Visitor"));
    two.b.key(Key::Enter, Modifiers::default());
    assert_eq!(two.b.window.ui.input_value(two.b.one(&format!("#box-{thing}"))), "@Desk owner ");
}

#[test]
fn room_names_narrow_and_escape_returns_to_the_room() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let s = &mut two.a;
    s.press(&format!("#box-{}", two.thing));
    s.types("@");
    s.key(Key::Up, Modifiers::default());
    s.key(Key::Enter, Modifiers::default());
    assert!(!s.says(".name-row").contains("Visitor"));
    s.types("xyznoagent");
    assert!(s.all(".name-row").is_empty());
    escape(s);
    assert_eq!(s.window.ui.input_value(s.one(&format!("#box-{}", two.thing))), "@");
    s.key(Key::Up, Modifiers::default());
    s.key(Key::Enter, Modifiers::default());
    s.types("pre");
    assert_eq!(s.sees(".name-row .is"), ["Pretend"]);
    escape(s);
    assert!(s.says(".name-row").contains("Visitor"), "{}", s.text());
    assert!(!s.says(".name-row").contains("Owner"));
}

#[test]
fn room_names_do_not_reveal_the_project_when_the_owner_is_away() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    let d = &mut two.b.window.nova.desk;
    let thing = two.thing;
    let road = d.road_of(thing).unwrap().to_owned();
    let (_, rows) = d.offers(thing, "@").unwrap();
    assert_eq!(rows.iter().map(|r| r.group.as_str()).collect::<Vec<_>>(), ["Agent", "Person"]);
    d.hear(&road, nova_model::Down::Bye { words: nova_link::AWAY.into() });
    assert_eq!(d.computer_at(&road).unwrap().reach, Reach::Away);
    assert_eq!(d.offers(thing, "@").unwrap().1, rows);
}

#[test]
fn room_names_stay_private_when_the_last_guest_leaves_offline() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    let d = &mut two.b.window.nova.desk;
    let thing = two.thing;
    let road = d.road_of(thing).unwrap().to_owned();
    let mut room = d.room(thing).unwrap().clone();
    room.guests.clear();
    room.rev += 1;
    d.hear(&road, nova_model::Down::Rows { rev: room.rev, rows: vec![nova_model::Row::Room(room)], anew: false });
    d.hear(&road, nova_model::Down::Bye { words: nova_link::AWAY.into() });
    assert_eq!(d.computer_at(&road).unwrap().reach, Reach::Away);
    assert!(d.room(thing).unwrap().alone());
    assert!(d.offers(thing, "@").is_none());
}

#[test]
fn room_names_distinguish_two_people_and_the_agent_keeps_its_word() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Pretend");
    escape(&mut two.a);
    let thing = two.thing;
    two.a.window.nova.act(|d| d.call_me(thing, "Pretend"));
    two.there("distinct name", |s| s.says(&format!("#people-{thing}")).contains("Pretend 2"));
    for (s, words) in [(&mut two.b, "@Pretend 2 "), (&mut two.a, "@Pretend ")] {
        s.press(&format!("#box-{thing}"));
        s.types("@");
        s.key(Key::Down, Modifiers::default());
        assert_eq!(s.says(".name-row.on .whose"), "Person");
        s.key(Key::Enter, Modifiers::default());
        assert_eq!(s.window.ui.input_value(s.one(&format!("#box-{thing}"))), words);
    }
    // Who was chosen is who is meant, so nobody works. The same word typed by hand is that of the agent.
    two.a.say("say a person hears");
    two.there("the words", |s| s.text().contains("a person hears"));
    assert!(!two.a.says(".answer").contains("a person hears"));
    two.a.press(&format!("#box-{thing}"));
    two.a.say("@Pretend say agent replied");
    two.there("agent wins", |s| s.says(".answer").contains("agent replied"));
    assert!(!two.b.says(".answer").contains("a person hears"));
}

/// Second reader: an invitation was made and nobody came, so its owner is alone and has the whole list.
#[test]
fn read_what_is_chosen_is_done_where_an_invitation_was_only_made() {
    let mut two = Two::new();
    let thing = two.thing;
    let settings = |s: &mut Screen| {
        s.press(&format!("#box-{thing}"));
        s.types("/set");
        while !s.says(".name-row.on .is").eq("settings") {
            s.key(Key::Down, Modifiers::default());
        }
        s.key(Key::Enter, Modifiers::default());
        s.run(500.0);
        s.window.nova.desk.over() == nova_desk::Over::Settings
    };
    assert!(settings(&mut two.a), "before the invitation");
    escape(&mut two.a);
    two.offer(&["#may-ask"]);
    escape(&mut two.a);
    escape(&mut two.a);
    // The digits are there a moment before its engine has written the invitation down.
    two.a.until("nobody came", |s| s.window.nova.desk.room(thing).is_some_and(|it| it.alone()));
    assert!(settings(&mut two.a), "after it: {}", two.a.window.ui.input_value(two.a.one(&format!("#box-{thing}"))));
}

fn two_cards(two: &mut Two) -> [nova_model::ItemId; 2] {
    let thing = two.thing;
    ["first.md", "second.md"].map(|name| {
        let file = two.a.window.nova.data.join(name);
        std::fs::write(&file, name).unwrap();
        two.a.window.nova.act(|d| d.put_in(thing, Share::File { path: file.display().to_string() }));
        two.there(name, |s| card(s, thing).is_some_and(|it| it.name == name));
        card(&two.b, thing).unwrap().id
    })
}

/// The agent, the owner and both cards. A card is in the talk a moment before it is among the names.
fn four_names(s: &mut Screen) {
    s.until("all four names", |s| s.all(".name-row").len() == 4);
}

/// The row whose middle is nearest to this height.
fn under(s: &mut Screen, y: f32) -> String {
    let rows = s.all(".name-row");
    let names = s.sees(".name-row .is");
    let at = rows.into_iter().position(|it| {
        let r = s.window.ui.rect(it).raw();
        r.y <= y && y < r.y + r.h
    });
    at.map_or("nothing".into(), |at| names[at].clone())
}

#[test]
fn read_the_row_under_the_pointer_stays_when_one_comes() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let thing = two.thing;
    two_cards(&mut two);
    two.b.press(&format!("#box-{thing}"));
    two.b.types("@");
    let row = two.b.all(".name-row")[1];
    let y = two.b.middle(row).1;
    two.b.over(row);
    assert_eq!(under(&mut two.b, y), "Owner");
    let file = two.a.window.nova.data.join("third.md");
    std::fs::write(&file, "third").unwrap();
    two.a.window.nova.act(|d| d.put_in(thing, Share::File { path: file.display().to_string() }));
    two.there("the third", |s| s.says(".name-row").contains("third.md"));
    assert_eq!(under(&mut two.b, y), "Owner", "{:?}", two.b.sees(".name-row .is"));
}

#[test]
fn read_the_row_under_the_pointer_stays_when_one_goes() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let thing = two.thing;
    let cards = two_cards(&mut two);
    two.b.press(&format!("#box-{thing}"));
    two.b.types("@");
    four_names(&mut two.b);
    assert_eq!(two.b.sees(".name-row .is"), ["Pretend", "Owner", "second.md", "first.md"]);
    let row = two.b.all(".name-row")[2];
    let y = two.b.middle(row).1;
    two.b.over(row);
    assert_eq!(under(&mut two.b, y), "second.md");
    two.a.window.nova.act(|d| d.unshare(thing, cards[0]));
    two.there("the first went", |s| !s.says(".name-row").contains("first.md"));
    assert_eq!(under(&mut two.b, y), "second.md", "{:?}", two.b.sees(".name-row .is"));
}

#[test]
fn read_a_message_that_ends_with_the_agent_is_sent_by_enter() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let thing = two.thing;
    let s = &mut two.a;
    s.press(&format!("#box-{thing}"));
    s.types("what do you think @agent");
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    let left = s.window.ui.input_value(s.one(&format!("#box-{thing}"))).to_owned();
    assert_eq!((left.as_str(), s.all(".name-row").len()), ("", 0));
}

fn in_box(s: &Screen, thing: ThingId) -> String {
    s.window.ui.input_value(s.one(&format!("#box-{thing}"))).to_owned()
}

/// The upper and the lower edge of the list, where they are drawn.
fn edges(s: &mut Screen) -> [f32; 2] {
    let r = s.window.ui.rect(s.one(".names")).raw();
    [r.y, r.y + r.h]
}

#[test]
fn room_names_all_agents_stand_behind_the_letters_that_found_them() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let (s, thing) = (&mut two.a, two.thing);
    s.press(&format!("#box-{thing}"));
    s.types("@add");
    assert_eq!(s.sees(".name-row.on .is"), ["Add an agent"]);
    s.key(Key::Enter, Modifiers::default());
    s.run(48.0);
    assert_eq!((in_box(s, thing).as_str(), s.sees(".name-row .is")), ("@", vec!["Pretend".to_owned()]));
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(in_box(s, thing), "@pretend ");
}

/// `@agent` says all that it has to, also beside somebody whose name begins with it.
#[test]
fn room_names_the_word_agent_is_whole_beside_a_name_that_begins_with_it() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Agent Smith");
    escape(&mut two.a);
    let (s, thing) = (&mut two.a, two.thing);
    s.press(&format!("#box-{thing}"));
    s.types("say it works @agent");
    assert_eq!((s.sees(".name-row .is"), s.all(".name-row.on").len()), (vec!["Agent Smith".to_owned()], 0));
    s.key(Key::Enter, Modifiers::default());
    s.until("the answer of the agent", |s| s.says(".answer").contains("it works"));
    assert_eq!(in_box(s, thing), "");
    // Who wants the person goes there.
    s.types("@agent");
    s.key(Key::Down, Modifiers::default());
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(in_box(s, thing), "@Agent Smith ");
}

#[test]
fn room_names_nobody_stands_in_for_the_one_that_went() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let thing = two.thing;
    let cards = two_cards(&mut two);
    let s = &mut two.b;
    s.press(&format!("#box-{thing}"));
    s.types("look at @");
    four_names(s);
    s.key(Key::Down, Modifiers::default());
    s.key(Key::Down, Modifiers::default());
    assert_eq!(s.says(".name-row.on .is"), "second.md");
    two.a.window.nova.act(|d| d.unshare(thing, cards[1]));
    two.there("the second went", |s| !s.says(".name-row").contains("second.md"));
    let s = &mut two.b;
    assert_eq!((s.all(".name-row").len(), s.all(".name-row.on").len()), (3, 0));
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert_eq!((in_box(s, thing).as_str(), s.all(".names").len()), ("", 0));
    two.here("the words as they were written", |s| s.text().contains("look at @"));
    // The only one that fitted went: the list goes, and the words stay for the box.
    let s = &mut two.b;
    s.types("read @fir");
    assert_eq!(s.sees(".name-row.on .is"), ["first.md"]);
    two.a.window.nova.act(|d| d.unshare(thing, cards[0]));
    two.there("the list went", |s| s.all(".names").is_empty());
    let s = &mut two.b;
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert_eq!(in_box(s, thing), "");
    two.here("these too", |s| s.text().contains("read @fir"));
}

#[test]
fn room_names_a_row_that_cannot_be_chosen_never_holds_enter() {
    let mut two = Two::with(|data| {
        std::fs::write(data.join("agents.json"), crate::able_tests::agents(&[]).to_string()).unwrap();
    });
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let (s, thing) = (&mut two.a, two.thing);
    s.press(&format!("#box-{thing}"));
    s.types("@add");
    s.key(Key::Enter, Modifiers::default());
    s.until("both kinds of agent", |s| !s.all(".name-row:disabled").is_empty());
    let name = s.sees(".name-row:disabled .is")[0].clone();
    s.types(&name);
    assert_eq!((s.sees(".name-row .is"), s.all(".name-row.on").len()), (vec![name], 0));
    s.key(Key::Enter, Modifiers::default());
    s.run(300.0);
    assert_eq!((in_box(s, thing).as_str(), s.all(".names").len()), ("", 0));
}

#[test]
fn room_names_who_is_renamed_keeps_their_row() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let thing = two.thing;
    two_cards(&mut two);
    let s = &mut two.b;
    s.press(&format!("#box-{thing}"));
    s.types("@");
    four_names(s);
    s.key(Key::Down, Modifiers::default());
    assert_eq!(s.says(".name-row.on .is"), "Owner");
    two.a.window.nova.act(|d| d.call_me(thing, "Zoe"));
    two.there("the new name", |s| s.says(".name-row").contains("Zoe"));
    let s = &mut two.b;
    assert_eq!(s.sees(".name-row .is"), ["Pretend", "Zoe", "second.md", "first.md"]);
    assert_eq!(s.says(".name-row.on .is"), "Zoe");
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(in_box(s, thing), "@Zoe ");
}

/// Neither edge moves under the hand: who came is reached by going down, and who went leaves their place empty.
#[test]
fn room_names_no_edge_moves_when_one_comes_or_goes() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let thing = two.thing;
    let cards = two_cards(&mut two);
    let s = &mut two.b;
    s.press(&format!("#box-{thing}"));
    s.types("@");
    s.run(48.0);
    let row = s.all(".name-row")[1];
    s.over(row);
    let before = edges(s);
    two.a.window.nova.act(|d| d.unshare(thing, cards[1]));
    two.there("the second went", |s| !s.says(".name-row").contains("second.md"));
    assert_eq!(edges(&mut two.b), before, "one went");
    let file = two.a.window.nova.data.join("third.md");
    std::fs::write(&file, "third").unwrap();
    two.a.window.nova.act(|d| d.put_in(thing, Share::File { path: file.display().to_string() }));
    two.there("the third", |s| s.says(".name-row").contains("third.md"));
    let s = &mut two.b;
    assert_eq!(edges(s), before, "one came");
    // With the keys alone it comes into sight.
    s.key(Key::Up, Modifiers::default());
    assert_eq!(s.says(".name-row.on .is"), "third.md");
    let at = s.window.ui.rect(s.one(".name-row.on")).raw();
    assert!(before[0] <= at.y + 0.5 && at.y + at.h <= before[1] + 0.5, "{at:?} in {before:?}");
    // The next letter makes it as high as what fits.
    s.types("third");
    s.run(48.0);
    assert_eq!(s.sees(".name-row .is"), ["third.md"]);
    let now = edges(s);
    assert!(now[1] - now[0] < before[1] - before[0], "{now:?} {before:?}");
}

fn hundred_files(s: &mut Screen, thing: ThingId) {
    let d = &mut s.window.nova.desk;
    let road = d.road_of(thing).unwrap().to_owned();
    let mut room = d.room(thing).unwrap().clone();
    let one = |n: usize| Shared {
        id: nova_model::ItemId::new(),
        is: nova_model::rooms::SharedIs::File,
        name: format!("a file with a long name for its place {n:03}.md"),
        from: None,
        open: true,
    };
    room.open = (0..100).map(one).collect();
    room.rev += 1;
    s.window.nova.act(|d| {
        d.hear(&road, nova_model::Down::Rows { rev: room.rev, rows: vec![nova_model::Row::Room(room)], anew: false });
    });
    s.run(48.0);
}

#[test]
fn room_names_a_hundred_files_stay_inside_a_narrow_window() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    let (s, thing) = (&mut two.b, two.thing);
    hundred_files(s, thing);
    s.window.ui.set_viewport(400.0, 700.0, 1.0);
    s.run(400.0);
    s.press(&format!("#box-{thing}"));
    s.types("@");
    s.run(48.0);
    assert_eq!(s.all(".name-row").len(), 102);
    let list = s.window.ui.rect(s.one(".names")).raw();
    assert!(list.x >= 0.0 && list.x + list.w <= 400.0 && list.y >= 0.0 && list.y + list.h <= 700.0, "{list:?}");
    s.key(Key::Up, Modifiers::default());
    s.run(48.0);
    let last = s.window.ui.rect(s.one(".name-row.on")).raw();
    assert!(list.y <= last.y + 0.5 && last.y + last.h <= list.y + list.h + 0.5, "{last:?} in {list:?}");
    let name = s.says(".name-row.on .is");
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(in_box(s, thing), format!("@{name} "));
}

#[test]
#[ignore = "offscreen room picker pictures"]
fn room_names_narrow_pictures() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    let (s, thing) = (&mut two.b, two.thing);
    hundred_files(s, thing);
    s.window.ui.set_viewport(400.0, 700.0, 2.0);
    s.run(400.0);
    s.press(&format!("#box-{thing}"));
    s.types("@");
    for ground in ["night", "black"] {
        s.window.nova.act(|d| d.set("frame", ground));
        s.shots(&format!("names-narrow-{ground}"), &[(400.0, 700.0)], 400.0);
        assert_eq!(s.all(".name-row").len(), 102);
    }
}

#[test]
fn room_names_nobody_is_chosen_when_the_last_guest_leaves_under_the_list() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Visitor");
    escape(&mut two.a);
    let thing = two.thing;
    let s = &mut two.a;
    s.press(&format!("#box-{thing}"));
    s.types("@");
    s.key(Key::Down, Modifiers::default());
    assert_eq!(s.says(".name-row.on .is"), "Visitor");
    two.b.window.nova.act(|d| d.leave_room(thing));
    two.here("the guest left", |s| s.window.nova.desk.room(thing).is_none_or(|it| it.alone()));
    let s = &mut two.a;
    s.run(48.0);
    assert!(s.all(".name-row.on").is_empty() && !s.says(".name-row").contains("Visitor"), "{}", s.says(".name-row"));
}

/// Of two that are written alike the first is marked and deleted. The box knows which one went, so the other stays itself.
#[test]
fn room_names_the_one_that_stays_is_itself_when_one_written_alike_is_deleted() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "pretend");
    escape(&mut two.a);
    let (s, thing) = (&mut two.a, two.thing);
    s.press(&format!("#box-{thing}"));
    s.types("@pre");
    s.key(Key::Enter, Modifiers::default());
    s.types("@pre");
    s.key(Key::Down, Modifiers::default());
    s.key(Key::Enter, Modifiers::default());
    assert_eq!(in_box(s, thing), "@pretend @pretend ");
    let field = s.one(&format!("#box-{thing}"));
    s.window.ui.select_input_range(field, 0, 9);
    s.does(InputEvent::Command(EditCommand::DeleteBackward));
    s.run(32.0);
    assert_eq!(in_box(s, thing), "@pretend ");
    s.does(InputEvent::Command(EditCommand::MoveDocEnd { extend: false }));
    s.types("say it is for you");
    assert_eq!(in_box(s, thing), "@pretend say it is for you");
    s.key(Key::Enter, Modifiers::default());
    two.there("the words", |s| s.text().contains("say it is for you"));
    // An answer to it would come before the one to the next.
    two.a.press(&format!("#box-{thing}"));
    two.a.say("@agent say agent replied");
    two.here("the next answer", |s| s.says(".answer").contains("agent replied"));
    assert!(!two.a.says(".answer").contains("it is for you"), "it was for the person: {}", two.a.text());
}

/// Whoever comes into a room sees nothing of where the things of its owner work, nor that they have another computer.
#[test]
fn a_guest_sees_nothing_of_what_works_where() {
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Ben");
    crate::control::tests::connected(&mut two.b);
    two.b.run(400.0);
    let says = two.b.says(".set");
    assert!(two.b.all(".plug-places").is_empty(), "one computer of their own: {says}");
    for word in [
        "Works here",
        "works here",
        "work here",
        "Needs the other",
        "Needs another",
        "Works while",
        "Works via",
        "Sign in to all",
        "a sign-in",
        "Desk",
    ] {
        assert!(!says.contains(word), "{word} in {says}");
    }
    assert_eq!(two.b.window.nova.desk.own_computers().len(), 1);
}

/// By hand the card says who gets it before one lets go. Nothing says so in the menu, so it asks before it is shared, and
/// tells what became of it.
#[test]
fn from_the_menu_it_asks_before_it_is_shared() {
    use crate::float::Under;
    use crate::gives;
    let mut two = Two::new();
    two.comes(&["#may-ask"], "Ben");
    let thing = two.thing;
    escape(&mut two.a);
    let terminal = shells::shell(&mut two.a);
    two.a.window.nova.act(|d| d.go(View::Thing(thing)));
    let to = two.a.window.nova.desk.thing(thing).unwrap().name.clone();
    for search in [false, true] {
        for (answer, there) in [("#gives-no", false), ("#gives-yes", true)] {
            let was = card(&two.a, thing).map(|it| it.id);
            let given = gives::held(&two.a.window.nova, terminal).unwrap();
            gives::chooses(&mut two.a.window.nova, given, Under::Node("tabs".into()));
            two.a.run(300.0);
            if search {
                two.a.choose("Search sessions");
                two.a.run(400.0);
                two.a.types(&to[..5]);
                two.a.until("it is found", |s| s.all(".hit").len() == 1);
                two.a.key(Key::Enter, Modifiers::default());
            } else {
                two.a.choose(&to);
            }
            two.a.run(300.0);
            assert!(two.a.says(".deletes").contains("Shop\" with Ben?"), "{}", two.a.text());
            assert_eq!(card(&two.a, thing).map(|it| it.id), was, "not before the answer");
            let has = two.a.window.ui.focused().is_some_and(|it| two.a.window.ui.matches(it, "#gives-no"));
            assert!(has, "a quick Enter shows nothing, from the search: {search}");
            two.a.press(answer);
            if there {
                two.here("its card", |s| card(s, thing).is_some_and(|it| it.open && Some(it.id) != was));
                assert_eq!(two.a.window.nova.note(), Some("Shared with Ben"));
                let id = card(&two.a, thing).unwrap().id;
                two.a.window.nova.act(|d| d.unshare(thing, id));
                two.here("it is shared no more", |s| card(s, thing).is_some_and(|it| !it.open));
            } else {
                two.a.run(300.0);
                assert_eq!(card(&two.a, thing).map(|it| it.id), was);
            }
        }
    }
}

/// The card of what was shared, and the question before something is: each at what was pressed.
#[test]
fn a_shared_file_opens_at_its_card() {
    use crate::float::at_press_tests::{presses, stands_at};
    let mut two = Two::new();
    two.comes(&[], "Ben");
    let thing = two.thing;
    escape(&mut two.a);
    let file = two.a.window.nova.data.join("prices.txt");
    std::fs::write(&file, "Coffee 3\nTea 2").unwrap();
    two.a.window.nova.act(|d| d.attach(thing, vec![file.display().to_string()]));
    two.a.window.nova.focus_box();
    two.a.run(48.0);
    two.a.say("Our prices");
    two.here("its card", |s| card(s, thing).is_some());
    two.there("the card", |s| s.says(".room-card").contains("prices.txt"));
    let id = card(&two.b, thing).unwrap().id;
    let was = presses(&mut two.b, &format!("#card-{id}"));
    two.there("its words", |s| s.says(".room-reads").contains("Coffee 3"));
    two.b.run(400.0);
    stands_at(&mut two.b, &was);
}
