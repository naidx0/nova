//! Routines are out of sight: nothing of them for whoever has none, and one line for whoever has some, with the way to look at
//! them, to stop them and to take that back.

use nova_model::{
    Routine, RoutineId, Row,
    routines::{DoRoutine, Paused},
};

use super::memory::Studio;
use super::*;

const LINE: &str = "#routines-say";

fn place(s: &mut Screen) {
    s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
    s.press("#nova-tile");
    s.until("its place", |s| !s.all(".nova-does").is_empty());
    s.run(300.0);
}

fn makes(s: &mut Screen, words: &str) -> RoutineId {
    let many = s.window.nova.desk.routines().len();
    assert!(s.window.nova.act(|d| d.add_routine(words)));
    s.until("the engine has it", |s| s.window.nova.desk.routines().get(many).is_some_and(|it| it.rev > 0));
    s.run(300.0);
    s.window.nova.desk.routines()[many].id
}

fn runs(s: &Screen, id: RoutineId) -> bool {
    s.window.nova.desk.routine(id).unwrap().paused.is_none()
}

/// "For somebody who has none there is no row for them, no line in a menu and none in the settings."
#[test]
fn whoever_has_no_routine_meets_no_word_of_them() {
    let mut s = Screen::new();
    place(&mut s);
    assert!(s.all("#routines, #new-routine, .to-start").is_empty());
    assert!(!s.says(".nova-does").contains("outine"), "{}", s.says(".nova-does"));
    s.press(".pane.on .field");
    s.types("/rou");
    s.run(200.0);
    assert!(!s.text().contains("outine"), "{}", s.text());
}

/// "3 routines still run", to look at, to stop and to take that back. One that rested before stays at rest.
#[test]
fn routines_that_run_are_one_line_to_look_at_stop_and_take_back() {
    let mut s = Screen::new();
    place(&mut s);
    let one = makes(&mut s, "Every day at 8 say Two orders came");
    assert_eq!(s.says(LINE), "1 routine still runs");
    let two = makes(&mut s, "Every day at 9 say Three orders came");
    let rests = makes(&mut s, "Every day at 10 say Four orders came");
    s.window.nova.act(|d| d.do_routine(DoRoutine::Pause { id: rests, paused: true }));
    s.until("one rests", |s| s.says(LINE) == "2 routines still run");
    assert!(s.all("[id^=itself-]").is_empty(), "one line and no more: {}", s.says(".nova-does"));
    s.press("#routines-look");
    s.run(300.0);
    assert_eq!(s.all("[id^=itself-]").len(), 3, "also the one that rests");
    s.press("#routines-look");
    s.run(300.0);
    assert!(s.all("[id^=itself-]").is_empty());
    s.press("#routines-stop");
    s.until("none runs", |s| ![one, two, rests].into_iter().any(|id| runs(s, id)));
    s.run(200.0);
    assert_eq!((s.says(LINE), s.all("#routines-stop").len()), ("3 routines are stopped".to_owned(), 0));
    s.press("#routines-back");
    s.until("as before", |s| [one, two, rests].map(|id| runs(s, id)) == [true, true, false]);
    s.run(200.0);
    assert_eq!(s.says(LINE), "2 routines still run");
    assert_eq!(s.window.nova.desk.routines().len(), 3, "nothing that is stored is lost");
}

/// One that an earlier Nova made is there after the next start, runs on, and can be stopped, and so it stays.
#[test]
fn a_routine_from_before_runs_on_after_a_new_start_and_can_be_stopped() {
    let mut s = Screen::new();
    place(&mut s);
    let id = makes(&mut s, "Every day at 8 say Two orders came");
    let mut s = s.again();
    place(&mut s);
    s.until("it runs on", |s| s.window.nova.desk.routine(id).is_some_and(|it| it.next.is_some()));
    assert_eq!(s.says(LINE), "1 routine still runs");
    s.press("#routines-stop");
    s.until("the engine stopped it", |s| s.window.nova.desk.routine(id).is_some_and(|it| it.next.is_none()));
    let mut s = s.again();
    place(&mut s);
    s.until("it is there", |s| s.window.nova.desk.routine(id).is_some());
    s.run(300.0);
    assert_eq!((s.says(LINE), runs(&s, id)), ("1 routine is stopped".to_owned(), false));
    // Who stopped it before the start finds it in the list, with its switch.
    s.press("#routines-look");
    s.run(300.0);
    s.press(&format!("#switch-{id}"));
    s.until("it runs again", |s| runs(s, id));
}

#[test]
fn a_routine_of_another_computer_is_in_that_line_and_can_be_stopped() {
    let mut s = Screen::new();
    place(&mut s);
    let mut studio = Studio::new(&s);
    let id = RoutineId::new();
    let (when, what) = nova_model::routines::read("Every day at 8 say Two orders came").unwrap();
    let mut it = Routine::new(id, what, when, None, studio.now);
    it.rev = 1;
    studio.has(Row::Routine(it));
    studio.comes(&mut s);
    s.until("its line", |s| !s.all(LINE).is_empty());
    assert_eq!(s.says(LINE), "1 routine still runs");
    s.press("#routines-stop");
    s.run(200.0);
    assert_eq!(s.window.nova.desk.routine(id).unwrap().paused, Some(Paused::ByYou));
    assert!(s.says(LINE).starts_with("1 routine is stopped"), "{}", s.says(LINE));
}

#[test]
#[ignore = "takes pictures into NOVA_PICTURES"]
fn pictures_of_routines_that_still_run() {
    let mut s = Screen::new();
    place(&mut s);
    let sizes = [(1440.0, 900.0), (480.0, 900.0)];
    let both = |s: &mut Screen, name: &str| {
        for look in ["night", "black"] {
            s.window.nova.act(|d| _ = d.set("frame", look));
            for size in sizes {
                s.window.ui.set_viewport(size.0, size.1, 1.0);
                s.run(300.0);
                if size.0 < 1000.0 {
                    s.press("#itself");
                    s.run(400.0);
                }
                s.shots(&format!("still-{name}-{look}"), &[size], 400.0);
                if size.0 < 1000.0 {
                    key(s, Key::Escape);
                    s.run(300.0);
                }
            }
            s.window.ui.set_viewport(1440.0, 900.0, 1.0);
            s.run(300.0);
        }
    };
    both(&mut s, "none");
    for words in ["Every day at 8 say Two orders came", "Fridays at 16 say What was done", "Mondays at 9 say The stock"]
    {
        makes(&mut s, words);
    }
    both(&mut s, "run");
    s.press("#routines-look");
    s.run(300.0);
    both(&mut s, "look");
    s.press("#routines-look");
    s.press("#routines-stop");
    s.run(300.0);
    both(&mut s, "stopped");
}
