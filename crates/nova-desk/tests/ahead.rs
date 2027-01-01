//! The window comes up and its session stands there. So what is in sight is asked for when the window calls its engine, and
//! not when the engine has greeted: the thread that draws hears of that only with its first picture, and the answer would
//! come after it.
#![allow(clippy::unwrap_used)]

use crate::world::*;
use nova_desk::*;
use nova_model::*;

/// Shop was in front when the window closed, and the one behind it was not.
fn closed(mut app: App) -> (App, Vec<Engine>, ThingId) {
    let mut pc = vec![Engine::new("PC", 7)];
    pc[0].calm = true;
    let space = pc[0].space("Work");
    let [shop, _] = ["Shop", "Taxes"].map(|name| {
        let id = pc[0].thread(space, name);
        pc[0].add(id, Body::Words { text: format!("{name} is open"), done: true });
        id
    });
    app.settle(&mut pc, &mut Rng(7));
    app.desk.go(View::Thing(shop));
    app.settle(&mut pc, &mut Rng(7));
    app.close_and_open(&mut pc);
    app.ups.clear();
    (app, pc, shop)
}

fn opened(app: &App) -> Vec<ThingId> {
    app.ups.iter().filter_map(|up| if let Up::Open { thing, .. } = up { Some(*thing) } else { None }).collect()
}

fn agents(app: &App) -> usize {
    app.ups.iter().filter(|up| matches!(up, Up::Get { get: Get::Agents, .. })).count()
}

fn says(app: &App, thing: ThingId) -> String {
    (0..app.desk.rows(thing)).map(|at| format!("{:?}", app.desk.row(thing, at).unwrap().is)).collect()
}

#[test]
fn what_is_in_sight_is_asked_for_before_the_engine_greets_and_only_once() {
    let (mut app, mut pc, shop) = closed(App::here(1, 7));
    app.act(&mut pc);
    assert_eq!((opened(&app), agents(&app)), (vec![shop], 1), "nobody has greeted yet");
    app.settle(&mut pc, &mut Rng(7));
    assert_eq!((opened(&app), agents(&app)), (vec![shop], 1), "and not again after it");
    assert!(says(&app, shop).contains("Shop is open"));
}

/// It could be off for days, and until then its session would stand there as if the words were on their way.
#[test]
fn another_computer_is_asked_when_it_is_there() {
    let (mut app, mut pc, shop) = closed(App::new(1, 7));
    app.act(&mut pc);
    assert_eq!((opened(&app), agents(&app)), (vec![], 0));
    app.settle(&mut pc, &mut Rng(7));
    assert_eq!((opened(&app), agents(&app)), (vec![shop], 1));
}

/// Somebody signed in, and the engine has not greeted yet. That look counts as at any other time: what is asked waits for the
/// greeting. For another computer nothing waits: it is asked when it is there.
#[test]
fn who_looks_again_before_the_engine_greets_is_heard() {
    for (app, first, then) in [(App::here(1, 7), 1, 2), (App::new(1, 7), 0, 0)] {
        let (mut app, mut pc, _) = closed(app);
        app.act(&mut pc);
        assert_eq!(agents(&app), first);
        app.desk.look_again();
        app.act(&mut pc);
        assert_eq!(agents(&app), then, "it was asked for");
        app.settle(&mut pc, &mut Rng(7));
        assert_eq!(agents(&app), then.max(1), "and once is enough");
    }
}

/// The folder was put back, or is a new one.
#[test]
fn another_engine_in_the_folder_is_met_as_one_that_nobody_knows() {
    let (mut app, _, shop) = closed(App::here(1, 7));
    let mut other = vec![Engine::new("Other", 8)];
    other[0].calm = true;
    let space = other[0].space("Else");
    let fresh = other[0].thread(space, "Fresh");
    other[0].add(fresh, Body::Words { text: "Fresh is open".into(), done: true });
    app.act(&mut other);
    app.settle(&mut other, &mut Rng(7));
    assert!(!says(&app, shop).contains("Shop is open"));
    app.desk.go(View::Thing(fresh));
    app.settle(&mut other, &mut Rng(7));
    assert!(says(&app, fresh).contains("Fresh is open"));
    assert!(agents(&app) >= 1, "it is asked for its own agents");
}

/// The first picture shows what the engine has now, and nothing that this window saw last. So nothing is answered twice.
#[test]
fn a_question_that_was_answered_meanwhile_stands_there_answered() {
    let (mut app, mut pc, shop) = closed(App::here(1, 7));
    let id = AskId(pc[0].id());
    let ask = |state| Ask {
        id,
        kind: AskKind::Choice { options: vec![], many: false, free: true },
        text: "Delete it?".into(),
        why: String::new(),
        window: None,
        needs: None,
        would: None,
        helper: None,
        wants: Wants::Word,
        state,
    };
    let mut item = pc[0].item(shop, None, Body::Ask(ask(AskState::Open)));
    item.id = ItemId(id.0);
    pc[0].write(vec![], vec![item]);
    app.settle(&mut pc, &mut Rng(7));
    assert!(says(&app, shop).contains("open: true"), "{}", says(&app, shop));
    app.close_and_open(&mut pc);
    let mut item = pc[0].file.items[&shop].last().unwrap().clone();
    item.body = Body::Ask(ask(AskState::Answered(Answer::Words("No".into()))));
    pc[0].write(vec![], vec![item]);
    // Each time before anything is drawn.
    for _ in 0..1000 {
        app.act(&mut pc);
        assert!(!says(&app, shop).contains("open: true"), "{}", says(&app, shop));
        if !app.step(&mut pc, 0, &mut Rng(7)) {
            break;
        }
    }
    assert!(says(&app, shop).contains("open: false"), "{}", says(&app, shop));
}

/// What stands there at the end, and whether the words of Shop ever did.
fn comes_back(app: App, change: impl FnOnce(&mut Engine, ThingId)) -> (String, bool) {
    let (mut app, mut pc, shop) = closed(app);
    change(&mut pc[0], shop);
    let mut flash = false;
    loop {
        app.act(&mut pc);
        flash |= says(&app, shop).contains("Shop is open");
        if !app.step(&mut pc, 0, &mut Rng(7)) {
            break;
        }
    }
    let d = &app.desk;
    let tabs: Vec<_> = d.tabs().iter().map(|tab| tab.look.name.clone()).collect();
    let lists = (d.threads().to_vec(), d.settled().to_vec());
    let front = d.front().thing();
    (format!("{tabs:?} {front:?} {lists:?} {:?} {}", app.notes, says(&app, shop)), flash)
}

/// Somebody did that on another device while this window was closed. A window that asks later is the one of before.
#[test]
fn a_session_that_was_deleted_or_settled_meanwhile_ends_as_it_did_and_a_deleted_one_never_shows_its_words() {
    let delete = |pc: &mut Engine, shop| {
        pc.delete(shop);
        // As the store does it: its words go with it.
        pc.file.items.remove(&shop);
    };
    let (early, flash) = comes_back(App::here(1, 7), delete);
    let (late, _) = comes_back(App::new(1, 7), delete);
    assert_eq!((early, flash), (late, false));
    let settle = |pc: &mut Engine, shop| pc.change(shop, |it| it.settled = true);
    let (early, _) = comes_back(App::here(1, 7), settle);
    let (late, _) = comes_back(App::new(1, 7), settle);
    assert_eq!(early, late);
}

/// A room is on the computer of whoever invited one, and only that one can say that it is not open any more.
#[test]
fn a_room_that_was_in_front_is_not_asked_for_before_its_computer_answers() {
    let mut all = vec![Engine::new("Mine", 7), Engine::new("Room", 8)];
    all.iter_mut().for_each(|it| it.calm = true);
    let space = all[1].space("Shop");
    let talk = all[1].thread(space, "Refunds");
    all[1].add(talk, Body::Words { text: "Between us".into(), done: true });
    let mut app = App::here(2, 7);
    app.settle(&mut all, &mut Rng(7));
    app.desk.go(View::Thing(talk));
    app.settle(&mut all, &mut Rng(7));
    assert!(says(&app, talk).contains("Between us"));
    app.close_and_open(&mut all);
    app.ups.clear();
    app.act(&mut all);
    assert_eq!((opened(&app), agents(&app)), (vec![], 1), "only the agents of this computer");
    assert!(says(&app, talk).is_empty());
    let left = app.road(1);
    app.desk.forget_computer(&left);
    app.act(&mut all);
    app.desk.hear(HERE, Down::Bye { words: "Nobody is there.".into() });
    assert!(opened(&app).is_empty() && app.desk.thing(talk).is_none() && says(&app, talk).is_empty());
}
