//! What is pressed while no line is there: a Stop that arrives late, a server in the list, and what did not go.

use nova_desk::{Round, View};
use nova_link::{Later, Road, Stream};
use nova_model::ThingId;

use crate::{
    engine::{Engine, Talk},
    nova::HERE,
    tests::{Screen, notes},
};

/// Nobody answers at its end, and nobody says so.
struct Silent;

impl Road for Silent {
    fn dial(&self) -> Later<'_, std::io::Result<Box<dyn Stream>>> {
        Box::pin(std::future::pending())
    }
}

/// The window makes a wholly new link, on a line that does not come about.
fn loses(s: &mut Screen) {
    s.window.nova.link(HERE, |hear| Talk::start(Silent, hear));
    s.run(100.0);
}

/// And one more, which does.
fn finds(s: &mut Screen) {
    let engine = Engine::of(&s.window.nova.data, None, true).expect("the folder");
    s.window.nova.link(HERE, |hear| Talk::start(engine, hear));
}

fn button(s: &Screen, of: ThingId) -> Round {
    s.window.nova.desk.button(of)
}

/// The turn that one saw is stopped at another window, and the next one is at work there when the line is back.
#[test]
fn a_stop_that_arrives_late_leaves_what_began_since_and_says_so() {
    let mut a = Screen::new();
    a.say("say One\nwait");
    a.until("it works", |s| s.says(".answer").contains("One"));
    let it = a.window.nova.here().unwrap();
    let mut b = a.beside();
    b.until("the other has it", |s| s.window.nova.desk.thing(it).is_some());
    b.window.nova.act(|d| d.go(View::Thing(it)));
    b.until("it is open there", |s| button(s, it) == Round::Stop && s.says(".answer").contains("One"));
    loses(&mut a);
    a.press(".send");
    a.run(100.0);
    assert_eq!(button(&a, it), Round::Stopping);
    b.press(".send");
    b.until("it is stopped there", |s| button(s, it) != Round::Stop && !s.window.nova.desk.running().contains(&it));
    b.say("say Two\nwait");
    b.until("the next one is at work", |s| s.text().contains("Two") && button(s, it) == Round::Stop);
    finds(&mut a);
    a.until("the first one hears it", |s| s.window.nova.note().is_some());
    a.run(400.0);
    assert_eq!(a.says(".note"), "It had already finished. What's running now continues.");
    a.until("its Stop is there for that one", |s| button(s, it) == Round::Stop);
    notes("late-stop", &a.says(".note"));
    a.still("late-stop");
    // That one is really at work, and really stopped by a press of now.
    b.run(300.0);
    assert!(b.window.nova.desk.running().contains(&it));
    a.press(".send");
    a.until("it rests", |s| !s.window.nova.desk.running().contains(&it));
}

#[test]
fn a_server_stands_in_the_list_while_the_line_is_made_and_its_stop_waits() {
    let mut s = Screen::new();
    s.say("say Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.here().unwrap();
    crate::fresh::tests::runs(&mut s, talk, &crate::fresh::tests::FIVE[..1]);
    s.press(".side-turns");
    s.run(300.0);
    let lists = |s: &Screen| s.each(".run .goes-first");
    assert_eq!(lists(&s), ["Shop"], "{}", s.text());
    loses(&mut s);
    assert_eq!(lists(&s), ["Shop"], "while the line is made");
    s.still("server-without-a-line");
    s.press(".run .run-does");
    s.run(100.0);
    assert_eq!((lists(&s), s.window.nova.note()), (vec!["Shop".to_owned()], None));
    // This engine never had it, and says so: the press arrived.
    finds(&mut s);
    s.until("an answer", |s| s.window.nova.note() == Some("This is no longer running here."));
    s.until("the list of now", |s| lists(s).is_empty());
}

/// It went away with its link. The line says which, and one press does it.
#[test]
fn a_press_that_did_not_go_can_be_done_again() {
    let mut s = Screen::new();
    s.say("called Kitchen\nsay Hello");
    s.until("it rests", |s| s.says(".answer").contains("Hello") && s.window.nova.desk.running().is_empty());
    let talk = s.window.nova.here().unwrap();
    s.until("its name", |s| s.window.nova.desk.thing(talk).is_some_and(|it| it.name == "Kitchen"));
    s.window.nova.desk.name_anew(talk);
    loses(&mut s);
    assert_eq!(s.window.nova.note(), None);
    finds(&mut s);
    s.until("it is told", |s| s.window.nova.note().is_some());
    s.run(400.0);
    assert_eq!(
        (s.says(".note span"), s.says("#note-undo")),
        ("No response: renamed Kitchen".into(), "Do it now".into())
    );
    s.still("not-sent");
    s.press("#note-undo");
    s.until("it has a name again", |s| s.window.nova.desk.thing(talk).is_some_and(|it| it.name != "Kitchen"));
}
