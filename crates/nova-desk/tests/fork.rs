//! Another session with all that was said in one: where it stands, where the keyboard is, and what the first one has of it.

use crate::world::{App, Engine, Rng};
use nova_desk::{Fact, Is, Show, View, Wish};
use nova_model::{Act, Body, Caller, CallerId, Kind, Pick, RoutineId, Row, Thing, ThingId};

struct Shop {
    app: App,
    hosts: [Engine; 1],
    rng: Rng,
    first: ThingId,
    other: ThingId,
}

impl Shop {
    fn new() -> Self {
        let mut desk = Engine::new("Desk", 7);
        desk.calm = true;
        let space = desk.space("Shop");
        let Some((_, Row::Workspace(mut shop))) = desk.file.rows.get(&space.0).cloned() else { unreachable!() };
        shop.folder = Some("/shop".into());
        desk.write(vec![Row::Workspace(shop)], vec![]);
        let [first, other] = ["Order form", "Mail"].map(|name| {
            let id = desk.thread(space, name);
            let kind = Kind::Thread { pick: Some(Pick { agent: "claude".into(), model: None, effort: None }) };
            desk.change(id, |it| (it.kind, it.group) = (kind, Some("Work".into())));
            desk.add(id, Body::Words { text: "I know it".into(), done: true });
            id
        });
        let mut it = Self { app: App::new(1, 1), hosts: [desk], rng: Rng(1), first, other };
        it.settle();
        for id in [first, other] {
            it.app.desk.go(View::Thing(id));
            it.settle();
        }
        it.app.desk.go(View::Thing(first));
        it.settle();
        it
    }

    fn settle(&mut self) {
        self.app.settle(&mut self.hosts, &mut self.rng);
    }

    fn tabs(&self) -> Vec<View> {
        self.app.desk.tabs().iter().map(|it| it.main).collect()
    }
}

/// At once, also before its computer has answered, and the next key is for its box.
#[test]
fn a_fork_opens_at_the_right_of_the_first_one_which_does_not_change() {
    let mut it = Shop::new();
    let (first, was) = (it.first, it.app.desk.thing(it.first).cloned());
    it.app.desk.typed(first, "half a thought");
    let new = it.app.desk.fork(first).unwrap();
    for _ in 0..2 {
        assert_eq!(it.tabs(), [View::Thing(first), View::Thing(new), View::Thing(it.other)]);
        assert_eq!(it.app.desk.front(), View::Thing(new));
        let row = it.app.desk.thing(new).unwrap();
        assert_eq!((&*row.name, row.group.as_deref()), ("Fork of Order form", Some("Work")));
        assert!(row.from.is_none() && it.app.desk.paper(new).text.is_empty());
        it.settle();
    }
    assert_eq!(it.app.desk.thing(first).cloned(), was);
    assert_eq!(it.app.desk.paper(first).text, "half a thought", "what is typed there stays there");
    let desk = &it.app.desk;
    let says = |row: &nova_desk::Row| matches!(&row.is, Is::End(it) if it.starts_with("Forked from"));
    let line = (0..desk.rows(new)).filter_map(|at| desk.row(new, at)).find(says).unwrap().id.item;
    assert_eq!(it.app.desk.forked_at(new, line).map(|it| it.from), Some(first));
    assert!(it.app.desk.forked_at(first, line).is_none());
}

/// The other computer has all that was said and the folder, so it makes the fork and keeps it.
#[test]
fn a_session_of_another_computer_is_forked_there() {
    let mut mini = Engine::new("Mini", 8);
    mini.calm = true;
    let space = mini.space("Shop");
    let first = mini.thread(space, "Order form");
    mini.change(first, |it| {
        it.kind = Kind::Thread { pick: Some(Pick { agent: "codex".into(), model: None, effort: None }) };
    });
    mini.add(first, Body::Words { text: "I know it".into(), done: true });
    let (mut app, mut hosts, mut rng) = (App::here(2, 1), [Engine::new("Desk", 7), mini], Rng(1));
    app.settle(&mut hosts, &mut rng);
    app.desk.go(View::Thing(first));
    app.settle(&mut hosts, &mut rng);
    let new = app.desk.fork(first).unwrap();
    app.settle(&mut hosts, &mut rng);
    let has = |host: &Engine, id: ThingId| host.file.rows.contains_key(&id.0);
    assert!(has(&hosts[1], new) && !has(&hosts[0], new));
    assert_eq!(app.desk.front(), View::Thing(new));
    assert_eq!(app.desk.host_of(new.0), app.desk.host_of(first.0));
}

/// Its computer reads a long talk beside everything else, so a message right behind would come before the fork is there.
#[test]
fn what_is_said_in_a_fork_waits_until_that_is_there() {
    let mut it = Shop::new();
    let new = it.app.desk.fork(it.first).unwrap();
    it.app.desk.typed(new, "Try it with two columns");
    it.app.desk.send(new, None);
    it.app.act(&mut it.hosts);
    let went = |it: &Shop, what: fn(&Act) -> bool| {
        it.app.ups.iter().any(|up| matches!(up, nova_model::Up::Do(it) if what(&it.act)))
    };
    assert!(went(&it, |act| matches!(act, Act::Fork { .. })));
    assert!(!went(&it, |act| matches!(act, Act::Say { .. })), "it is refused there");
    it.settle();
    assert!(went(&it, |act| matches!(act, Act::Say { .. })));
}

/// Asked for before it is there its computer has nothing of it, and then tells only what is new: the line stood alone at the
/// box, the talk came in over it, and now and then it all stayed down there.
#[test]
fn a_fork_is_opened_once_it_is_there() {
    let mut it = Shop::new();
    let new = it.app.desk.fork(it.first).unwrap();
    it.app.act(&mut it.hosts);
    let opens = |it: &Shop| {
        it.app.ups.iter().filter(|up| matches!(up, nova_model::Up::Open { thing, .. } if *thing == new)).count()
    };
    assert_eq!(opens(&it), 0, "it is not there yet");
    it.settle();
    assert_eq!(opens(&it), 1);
    assert!(it.app.desk.rows(new) > 0 && it.app.desk.around(new).loaded);
}

/// Who pressed it in the list stays in no empty tab, and hears why.
#[test]
fn a_fork_that_its_computer_refuses_leaves_no_tab() {
    let mut it = Shop::new();
    it.hosts[0].no_fork = true;
    it.app.desk.fork(it.first);
    it.settle();
    assert_eq!(it.tabs(), [View::Thing(it.first), View::Thing(it.other)]);
    assert_eq!(it.app.desk.front(), View::Thing(it.first));
    assert!(it.app.notes.iter().any(|it| it.contains("no finished answer yet")));
}

#[test]
fn the_box_knows_the_word_for_it_and_what_has_no_talk_cannot_be_forked() {
    let mut it = Shop::new();
    assert!(matches!(it.app.desk.act_of(it.first, "/fork"), Some(Wish::Fork)));
    // It is not offered where it cannot be, and who types it all the same hears why.
    let caller = Caller { id: CallerId::new(), name: "Editor".into() };
    let held: [(&dyn Fn(&mut Thing), &str); 3] = [
        (&|it| it.inside = true, "inside another agent"),
        (&|it| it.routine = Some(RoutineId::new()), "runs automatically"),
        (&|it| it.caller = Some(caller.clone()), "Another app"),
    ];
    let was = it.app.desk.thing(it.first).unwrap().clone();
    for (change, why) in held {
        it.hosts[0].change(it.first, |it| change(it));
        it.settle();
        assert!(!it.app.desk.can_fork(it.first) && it.app.desk.fork(it.first).is_none());
        let says = it.app.desk.act_of(it.first, "/fork");
        assert!(matches!(&says, Some(Wish::NoFork(it)) if it.contains(why)), "{says:?}");
        // So is a helper of it.
        it.hosts[0].change(it.other, |row| row.from = Some(it.first));
        it.settle();
        assert_eq!(it.app.desk.can_fork(it.other), why.starts_with("inside"), "{why}");
        it.hosts[0].change(it.other, |row| row.from = None);
        it.hosts[0].change(it.first, |it| {
            (it.inside, it.routine, it.caller) = (was.inside, was.routine, was.caller.clone());
        });
        it.settle();
    }
    let empty = it.app.desk.new_tab(nova_desk::Strip::Agent);
    assert!(!it.app.desk.can_fork(empty) && it.app.desk.act_of(empty, "/fork").is_none());
}

/// Until its first message, where it works can still be chosen, and the line under the box says so.
#[test]
fn under_the_box_of_a_fork_stands_in_what_it_works() {
    let mut it = Shop::new();
    let new = it.app.desk.fork(it.first).unwrap();
    it.settle();
    let says = |it: &Shop, id| {
        let all = it.app.desk.numbers_of(id);
        all.into_iter().find(|it| it.fact == Fact::Folder).map(|it| it.words)
    };
    assert_eq!(says(&it, it.first).as_deref(), Some("Shop"));
    assert_eq!((it.app.desk.in_copy(new), says(&it, new).as_deref()), (Some(false), Some("Shop, same folder")));
    it.app.desk.works_in_copy(new, true);
    assert_eq!((it.app.desk.in_copy(new), says(&it, new).as_deref()), (Some(true), Some("Shop, separate copy")));
    it.settle();
    assert_eq!(it.app.desk.in_copy(new), Some(true));
    it.app.desk.typed(new, "Build it");
    it.app.desk.send(new, None);
    assert_eq!(it.app.desk.in_copy(new), None, "it has begun");
    assert_eq!(it.app.desk.thing(new).unwrap().name, "Build it");
}

/// What the first one works in is not the project, or something lies in the copy alone: then there is nothing to choose.
#[test]
fn where_the_same_folder_is_no_choice_there_is_nothing_to_press() {
    let mut it = Shop::new();
    let new = it.app.desk.fork(it.first).unwrap();
    it.settle();
    let copy = || Some(Box::new(nova_model::Copied { is: nova_model::Copying::There, ..Default::default() }));
    it.hosts[0].change(new, |row| row.copy = copy());
    it.settle();
    assert!(it.app.desk.picks_folder(new));
    it.hosts[0].change(new, |row| row.copy.as_mut().unwrap().changed = 1);
    it.settle();
    assert!(!it.app.desk.picks_folder(new));
    it.hosts[0].change(new, |row| (row.copy, row.forked.as_mut().unwrap().apart) = (copy(), true));
    it.settle();
    assert!(!it.app.desk.picks_folder(new) && it.app.desk.in_copy(new) == Some(true));
}

/// The line can be in the talk before anybody knows of the row whose it is, and it is drawn by both.
#[test]
fn the_line_is_drawn_anew_when_its_row_changes() {
    let mut it = Shop::new();
    let new = it.app.desk.fork(it.first).unwrap();
    it.settle();
    it.app.shows.clear();
    it.hosts[0].change(new, |it| it.forked.as_mut().unwrap().left = "Only the messages come along.".into());
    it.settle();
    let drawn = it.app.shows.iter().any(|it| matches!(it, Show::Rows { thing, .. } if *thing == new));
    assert!(drawn, "{:?}", it.app.shows);
}
