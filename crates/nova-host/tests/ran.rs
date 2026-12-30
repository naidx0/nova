//! Where and as whom a session really ran: its engine writes it down when a turn begins, and it stays.
#![allow(clippy::unwrap_used)]

use crate::{desk, house};

use desk::{puppet::*, *};
use house::{House, Seat};
use nova_agents::{Event, Tell};
use nova_model::{
    rooms::{May, See},
    *,
};
use std::{path::Path, time::Duration};

const NONE: Duration = Duration::ZERO;

fn of(model: &str) -> Pick {
    Pick { agent: "a".into(), model: Some(model.into()), effort: None }
}

fn started_as(row: &Thing) -> Vec<Option<&str>> {
    row.ran.iter().map(|it| it.pick.model.as_deref()).collect()
}

async fn project(w: &mut Window, folder: &Path) -> WorkspaceId {
    std::fs::create_dir_all(folder).unwrap();
    let id = WorkspaceId::new();
    let folder = Some(folder.display().to_string());
    w.ok(Act::MakeWorkspace { id, name: "Shop".into(), folder }).await;
    id
}

/// The program says which model it is, takes the next message and answers it.
async fn answers(p: &mut Program, model: Option<&str>) {
    let Tell::Say { key, .. } = p.hear().await else { panic!("not a message") };
    p.tell(Event::Began(Some(key.clone()))).await;
    if let Some(model) = model {
        p.tell(Event::Ready { resume: None, model: Some(model.into()) }).await;
    }
    p.end(key, Why::Done).await;
}

#[tokio::test]
async fn a_switch_of_the_model_or_the_folder_adds_a_line_and_nothing_takes_one_away() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (shop, blog) = (folder.path().join("shop"), folder.path().join("blog"));
    let space = project(&mut w, &shop).await;
    let thing = ThingId::new();
    w.ok(Act::Make { id: thing, workspace: space, kind: Kind::Thread { pick: Some(of("opus")) }, name: None }).await;
    w.look_at(thing).await;
    assert_eq!(w.thing(thing).ran, [], "nothing of it ran yet");

    w.say(thing, "one").await;
    let mut p = programs.next().await;
    answers(&mut p, Some("claude-opus-5-6")).await;
    w.ended(thing, 1).await;
    let first = w.thing(thing).ran.clone();
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!((&first[0].pick, first[0].model.as_deref()), (&of("opus"), Some("claude-opus-5-6")));
    assert!(first[0].folder.ends_with("shop") && first[0].at > 0 && !first[0].host.name.is_empty(), "{first:?}");

    // The same again is no news.
    w.say(thing, "two").await;
    answers(&mut p, Some("claude-opus-5-6")).await;
    w.ended(thing, 2).await;
    assert_eq!(w.thing(thing).ran, first);

    // What is chosen has not run yet.
    w.ok(Act::Pick { id: thing, pick: of("sonnet") }).await;
    assert_eq!(w.thing(thing).ran, first);
    w.say(thing, "three").await;
    answers(&mut p, None).await;
    w.ended(thing, 3).await;
    let ran = w.thing(thing).ran.clone();
    assert_eq!((started_as(w.thing(thing)), &ran[0]), (vec![Some("opus"), Some("sonnet")], &first[0]));
    assert_eq!(ran[1].model, None, "it has not said which it is, and the one before is not it");

    let other = project(&mut w, &blog).await;
    w.ok(Act::Move { id: thing, workspace: other }).await;
    w.say(thing, "four").await;
    let mut p = programs.next().await;
    answers(&mut p, None).await;
    w.ended(thing, 4).await;
    let ran = w.thing(thing).ran.clone();
    assert_eq!(ran.len(), 3, "{ran:?}");
    assert!(ran[1].folder.ends_with("shop") && ran[2].folder.ends_with("blog"), "{ran:?}");
    assert!(ran.windows(2).all(|it| it[0].at <= it[1].at));

    drop(p);
    drop(w);
    drop(host);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.until("its row", |w| w.things.contains_key(&thing)).await;
    assert_eq!(w.thing(thing).ran, ran, "and it is there after a restart");
}

/// The words of the program about itself are no fact, and what its driver says of the model is.
#[tokio::test]
async fn another_model_in_the_middle_of_a_turn_is_written_down_and_words_are_not() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(of("opus")).await;
    w.say(thing, "one").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.words("w", "I run on Windows, as gpt-9.").await;
    p.tell(Event::Ready { resume: None, model: Some("claude-opus-5-6".into()) }).await;
    p.tell(Event::Ready { resume: None, model: Some("claude-sonnet-5-6".into()) }).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let ran = &w.thing(thing).ran;
    let said: Vec<_> = ran.iter().map(|it| it.model.as_deref()).collect();
    assert_eq!(said, [Some("claude-opus-5-6"), Some("claude-sonnet-5-6")]);
    assert_eq!(ran[0].host.system, std::env::consts::OS);
}

#[tokio::test]
async fn a_helper_within_a_program_ran_where_that_program_did() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(of("opus")).await;
    w.say(thing, "count").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let call = Call { tool: Tool::Agent, target: "Count".into(), state: CallState::Running, ..Call::default() };
    p.tell(Event::Call { part: "h".into(), call: call.clone() }).await;
    let ready = Event::Ready { resume: None, model: Some("small".into()) };
    p.tell(Event::Helper { part: "h".into(), event: Box::new(ready) }).await;
    let its = |w: &Window| w.things.values().find(|it| it.from == Some(thing)).cloned();
    w.until("its model", |w| its(w).is_some_and(|it| it.answers.is_some_and(|it| it.model.is_some()))).await;
    p.tell(Event::Call { part: "h".into(), call: Call { state: CallState::Done, ..call } }).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let (ran, of) = (its(&w).unwrap().ran, &w.thing(thing).ran);
    assert_eq!(ran.len(), 1, "{ran:?}");
    assert_eq!((&ran[0].host, &ran[0].folder), (&of[0].host, &of[0].folder));
    assert_eq!((ran[0].pick.model.as_deref(), ran[0].model.as_deref()), (None, Some("small")));
}

/// Its program says that it works at its maker. Then it ran on no computer that Nova knows, and never on this one.
#[tokio::test]
async fn a_helper_in_the_cloud_ran_on_no_computer_of_the_person() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(of("opus")).await;
    w.say(thing, "count").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let call = Call { tool: Tool::Agent, target: "Count".into(), state: CallState::Running, ..Call::default() };
    p.tell(Event::Call { part: "h".into(), call: call.clone() }).await;
    let ready = Event::Ready { resume: None, model: Some("small".into()) };
    for event in [Event::Cloud, Event::Began(Some("Count.".into())), ready] {
        p.tell(Event::Helper { part: "h".into(), event: Box::new(event) }).await;
    }
    let its = |w: &Window| w.things.values().find(|it| it.from == Some(thing)).cloned();
    w.until("its model", |w| its(w).is_some_and(|it| it.answers.is_some_and(|it| it.model.is_some()))).await;
    p.tell(Event::Call { part: "h".into(), call: Call { state: CallState::Done, ..call } }).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let it = its(&w).unwrap();
    assert_eq!((it.cloud, it.ran), (true, vec![]));
    assert_eq!((w.thing(thing).cloud, w.thing(thing).ran.len()), (false, 1), "who started it ran here");
}

/// Each computer writes down itself.
#[tokio::test]
async fn two_computers_each_say_who_they_are() {
    let mut all = vec![];
    for _ in 0..2 {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new("a", NONE);
        let _host = Here::start(folder.path(), &[&a]);
        let mut w = Window::open(folder.path());
        let thing = w.thread_with(of("opus")).await;
        w.say(thing, "one").await;
        answers(&mut programs.next().await, None).await;
        w.ended(thing, 1).await;
        all.push(w.thing(thing).ran.first().map(|it| it.host.id));
    }
    assert!(all[0].is_some() && all[0] != all[1], "{all:?}");
}

fn rows(seat: &Seat, thing: ThingId) -> Vec<Thing> {
    let rows = seat.heard.iter().filter_map(|down| if let Down::Rows { rows, .. } = down { Some(rows) } else { None });
    let mine = |row: &Row| if let Row::Thing(t) = row { Some(t).filter(|t| t.id == thing).cloned() } else { None };
    rows.flatten().filter_map(mine).collect()
}

/// What goes over the wire to a guest, and not only what is drawn.
#[tokio::test]
async fn a_guest_hears_neither_the_computer_nor_the_folder() {
    let (house, mut owner) = House::new().await;
    let thing = house.thread;
    let (_, mut all) = house.guest(&mut owner, May::Ask, See::All, "Ben").await;
    let (_, mut now) = house.guest(&mut owner, May::Read, See::FromNow, "Ada").await;
    assert_eq!(owner.says(thing, "@pretend\nsay for all").await, Outcome::Ok);
    for seat in [&mut owner, &mut all, &mut now] {
        seat.until_said("for all").await;
    }
    owner.until_over().await;
    let row = |seat: &Seat| rows(seat, thing).pop().unwrap();
    owner.until("the end in its row", |s| rows(s, thing).last().is_some_and(|it| !it.busy())).await;
    let ran = row(&owner).ran;
    assert_eq!(ran.len(), 1, "the owner has it");
    for seat in [&mut all, &mut now] {
        seat.until("the end", |s| rows(s, thing).last().is_some_and(|it| !it.busy())).await;
        let wire = seat.all();
        assert!(row(seat).ran.is_empty() && !wire.contains("\"ran\""), "{wire}");
        assert!(!wire.contains(&ran[0].host.id.to_string()), "{wire}");
    }
}

/// Every row that goes over the wire has it, so a hundred switches are no hundred computers.
#[test]
fn of_many_switches_the_first_and_the_last_few_stay() {
    let host = Host {
        id: HostId::new(),
        name: "DESKTOP".into(),
        system: "windows".into(),
        laptop: false,
        made: None,
        version: String::new(),
    };
    let mut it = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, "Many".into(), 1);
    for n in 0..100 {
        let pick = of(&n.to_string());
        it.runs(Ran {
            at: n,
            host: host.clone(),
            pick,
            model: None,
            folder: "/shop".into(),
            lies: None,
            rights: None,
            account: None,
        });
        it.runs_with("one", n);
        it.runs_with("two", n);
    }
    let kept: Vec<_> = started_as(&it).into_iter().flatten().collect();
    assert_eq!(kept, ["0", "97", "98", "98", "99", "99"]);
}
