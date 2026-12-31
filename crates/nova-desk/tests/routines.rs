//! Routines are out of sight: whoever has none meets no word of them, and whoever has some reads in one line that they run.

use crate::sees::World;
use nova_desk::{Doable, Where, Wish};
use nova_model::{
    Routine, RoutineId, Row as Fact,
    routines::{DoRoutine, Paused, When},
};

fn world() -> World {
    let mut w = World::new(2);
    for at in [0, 1] {
        w.all[at].make_nova();
    }
    w.rest();
    w
}

fn has(w: &mut World, at: usize, paused: Option<Paused>) -> RoutineId {
    let id = RoutineId(w.all[at].id());
    let it = Routine { paused, ..Routine::new(id, "Look at the orders".into(), When::Red, None, 1) };
    w.all[at].write(vec![Fact::Routine(it)], vec![]);
    w.rest();
    id
}

fn says(w: &World) -> Option<String> {
    w.app.desk.by_itself_now().says()
}

#[test]
fn one_line_says_how_many_routines_still_run() {
    let mut w = world();
    assert_eq!(says(&w), None);
    let one = has(&mut w, 0, None);
    assert_eq!(says(&w).as_deref(), Some("1 routine still runs"));
    let (two, far) = (has(&mut w, 0, None), has(&mut w, 1, None));
    assert_eq!(says(&w).as_deref(), Some("3 routines still run"), "on all computers");
    has(&mut w, 0, Some(Paused::ByYou));
    has(&mut w, 0, Some(Paused::WentWrong("The shop did not answer".into())));
    assert_eq!(says(&w).as_deref(), Some("3 routines still run"), "of those that rest it says nothing");
    assert_eq!((w.app.desk.by_itself_now().run, w.app.desk.by_itself_now().rest), (vec![one, two, far], 2));
}

/// "A routine that runs and cannot be stopped by anybody" must not be, and nor may one that runs be called stopped.
#[test]
fn one_on_a_computer_that_is_away_is_stopped_as_soon_as_that_answers_and_the_line_says_so() {
    let mut w = world();
    let far = has(&mut w, 1, None);
    w.app.cut(&mut w.all, 1);
    assert_eq!(says(&w).as_deref(), Some("1 routine still runs"));
    w.app.desk.do_routine(DoRoutine::Pause { id: far, paused: true });
    let name = w.app.desk.computer_of(1).unwrap().to_owned();
    assert_eq!(says(&w), Some(format!("1 routine is stopped, on {name} as soon as it answers")));
    // And that is not lost with the window.
    w.app.close_and_open(&mut w.all);
    assert_eq!(says(&w), Some(format!("1 routine is stopped, on {name} as soon as it answers")));
}

/// "No row in the list, no line in a menu or in the settings for somebody who has none."
#[test]
fn nobody_without_a_routine_is_led_to_routines() {
    let mut w = world();
    let nova = w.app.desk.nova().unwrap();
    let leads = |w: &World| {
        let found = ["routines", "schedule", "repeat"].map(|words| {
            w.app
                .desk
                .can_do(words)
                .iter()
                .any(|it| it.does == Doable::Go(Where::Routines) || it.name.contains("outine"))
        });
        (found, w.app.desk.act_of(nova, "/routines").is_some())
    };
    assert_eq!(leads(&w), ([false; 3], false));
    assert_eq!(w.app.desk.act_of(nova, "/routine"), None::<Wish>, "and nobody begins one with a word of its own");
    has(&mut w, 0, Some(Paused::ByYou));
    assert_eq!(leads(&w), ([true; 3], true), "one that rests is still there to be found");
    assert_eq!(w.app.desk.act_of(nova, "/routine"), None::<Wish>);
}
