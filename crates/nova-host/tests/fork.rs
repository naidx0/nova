//! Another session begins with all that was said in one, and nothing ties the two together.
#![allow(clippy::unwrap_used)]

use crate::{
    desk::{puppet::*, *},
    house,
};
use nova_agents::{Event, Tell};
use nova_host::Limits;
use nova_model::*;
use serde_json::json;
use std::{sync::Arc, time::Duration};

const NONE: Duration = Duration::ZERO;
const ENDS: &str = "It ends with the last finished answer.";

/// What a person reads there, in its order.
fn read(w: &Window, thing: ThingId) -> Vec<String> {
    let text = |it: &Item| match &it.body {
        Body::Said(it) => Some(it.text.clone()),
        Body::Words { text, .. } => Some(text.clone()),
        Body::Call(it) => Some(format!("> {}", it.target)),
        Body::Note(it) => Some(format!("* {it}")),
        Body::Ask(it) => Some(format!("? {}", it.text)),
        _ => None,
    };
    w.all(thing).filter_map(text).collect()
}

async fn fork(w: &mut Window, from: ThingId) -> ThingId {
    let id = ThingId::new();
    w.ok(Act::Fork { id, from }).await;
    w.look_at(id).await;
    id
}

fn items(w: &Window, thing: ThingId) -> Vec<Item> {
    w.all(thing).cloned().collect()
}

#[tokio::test]
async fn it_has_all_that_was_said_and_the_first_one_hears_nothing_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "The number is 4711").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.words(&key, "I keep that.").await;
    p.tell(Event::Spent(Spent { input: Some(7), output: Some(3), ..Spent::default() })).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    w.ok(Act::Rename { id: thing, name: "Shop".into() }).await;
    w.wait(100).await;
    let (row, was) = (w.thing(thing).clone(), items(&w, thing));

    let new = fork(&mut w, thing).await;
    assert_eq!(read(&w, new), ["The number is 4711", "I keep that.", "* Forked from Shop"]);
    assert_eq!(w.ends(new), [Why::Done]);
    let it = w.thing(new).clone();
    assert_eq!((&*it.name, it.mark, it.from, &it.kind), ("Fork of Shop", Mark::Idle, None, &row.kind));
    assert_eq!(it.workspace, row.workspace);
    assert_eq!(it.forked.map(|it| (it.from, it.n, it.fresh)), Some((thing, 4, true)));
    let spent = |it: &Item| matches!(&it.body, Body::Ended(it) if it.spent.is_some());
    assert!(was.iter().any(spent) && !w.all(new).any(spent), "what was used counts once");
    let ids: Vec<_> = was.iter().map(|it| it.id).collect();
    assert!(w.all(new).all(|it| !ids.contains(&it.id) && it.thing == new));

    w.wait(200).await;
    assert_eq!((w.thing(thing), items(&w, thing)), (&row, was), "the first one is as it was");
    let told = std::iter::from_fn(|| p.told.try_recv().ok()).find(|it| !matches!(it, Tell::Name(_)));
    assert!(programs.none() && told.is_none(), "nobody was told or started anything");

    // It is called by what is said in it, and not by what was said in the first one.
    w.say(new, "Build the cart").await;
    w.until("its name", |w| w.thing(new).name == "Build the cart").await;
    assert!(w.thing(new).forked.as_ref().is_some_and(|it| !it.fresh));
    assert_eq!(w.thing(thing).name, "Shop");

    // And each goes without the other, once its program has its copy.
    let _p = programs.next().await;
    w.ok(Act::Delete { id: thing }).await;
    w.wait(100).await;
    assert_eq!(read(&w, new)[..3], ["The number is 4711", "I keep that.", "* Forked from Shop"]);
}

/// Nobody waits for the first one, and it does not wait for anybody: its message that waits and its question stay with it.
#[tokio::test]
async fn while_it_works_each_fork_has_all_up_to_its_last_finished_turn() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.ok(Act::Rename { id: thing, name: "Shop".into() }).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    p.answer("One.").await;
    w.ended(thing, 1).await;
    w.say(thing, "second").await;
    let key = p.begin().await;
    p.words(&key, "Half of").await;
    w.say(thing, "third").await;
    w.until("half of it", |w| w.words(thing).len() == 2).await;
    let line = "* Forked from Shop while it was working. a gets a summary.";
    for _ in 0..3 {
        let new = fork(&mut w, thing).await;
        assert_eq!(read(&w, new), ["first", "One.", line]);
        assert!(!w.busy(new) && w.thing(new).waiting.is_empty());
    }
    assert!(programs.none() && w.busy(thing), "it was neither stopped nor told anything");
    p.words(&key, " two.").await;
    p.end(key, Why::Done).await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("what waited is not said") };
    assert_eq!(text, "third");
    p.tell(Event::Began(Some(key.clone()))).await;
    // It waited there when that turn ended, so it stands before its end.
    let new = fork(&mut w, thing).await;
    assert_eq!(read(&w, new), ["first", "One.", "second", "Half of two.", line]);
    assert!(w.all(new).map(|it| it.n).eq(1..=7), "and nothing is missing between them");
    p.end(key, Why::Done).await;
    w.ended(thing, 3).await;
    assert!(w.words(thing).contains(&"Half of two."));
}

#[tokio::test]
async fn there_is_none_of_what_has_no_answer_yet() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    let id = ThingId::new();
    assert_eq!(w.no(Act::Fork { id, from: thing }).await, NoCode::Late, "nothing was said");
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    assert_eq!(w.no(Act::Fork { id, from: thing }).await, NoCode::Late, "nothing was answered");
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    assert_eq!(w.no(Act::Fork { id: thing, from: thing }).await, NoCode::Clash);
    assert_eq!(w.no(Act::Fork { id, from: ThingId::new() }).await, NoCode::Missing);
    w.ok(Act::Fork { id, from: thing }).await;
    assert_eq!(w.no(Act::Fork { id, from: thing }).await, NoCode::Clash);
}

/// One turn of it: what it hears, what it says, and what its program calls the place where it ended.
async fn takes(w: &mut Window, thing: ThingId, p: &mut Program, (said, answer): (&str, &str), place: Option<&str>) {
    let ends = w.ends(thing).len();
    w.say(thing, said).await;
    let key = p.begin().await;
    p.words(&key, answer).await;
    if let Some(place) = place {
        p.tell(Event::Place(place.into())).await;
    }
    p.end(key, Why::Done).await;
    w.ended(thing, ends + 1).await;
}

/// A session of this agent with one turn in it, and its program.
async fn shop(w: &mut Window, programs: &mut Programs, agent: &str, place: Option<&str>) -> (ThingId, Program) {
    let thing = w.thread_with(pick_of(agent)).await;
    w.ok(Act::Rename { id: thing, name: "Shop".into() }).await;
    w.say(thing, "The number is 4711").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.words(&key, "I keep that.").await;
    if let Some(place) = place {
        p.tell(Event::Place(place.into())).await;
    }
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    (thing, p)
}

fn line(w: &Window, thing: ThingId) -> String {
    w.notes(thing).first().unwrap().to_string()
}

fn left(w: &Window, thing: ThingId) -> &str {
    &w.thing(thing).forked.as_ref().unwrap().left
}

/// Its agent goes on with its own copy of all that it knew, up to the end of that turn and not of what was said since.
#[tokio::test]
async fn its_agent_begins_in_a_copy_that_ends_where_that_turn_ended() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = shop(&mut w, &mut programs, "a", Some("p1")).await;
    w.say(thing, "second").await;
    let key = p.begin().await;
    let (early, other) = (fork(&mut w, thing).await, fork(&mut w, thing).await);
    // It says where this turn will end, and has not ended it: that is not the place of what the fork has.
    p.tell(Event::Place("p2".into())).await;
    w.wait(100).await;
    let between = fork(&mut w, thing).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    let late = fork(&mut w, thing).await;
    takes(&mut w, thing, &mut p, ("third", "Three."), Some("p3")).await;
    *a.copies.lock().unwrap() = Some("copy-1".into());
    for (fork, resume) in [
        (early, "fork:a-talk at p1"),
        (other, "fork:a-talk at p1"),
        (between, "fork:a-talk at p1"),
        (late, "fork:a-talk at p2"),
    ] {
        w.say(fork, "go on").await;
        let mut p = programs.next().await;
        assert_eq!(p.resume.as_deref(), Some(resume));
        assert!(!p.about.contains("4711"), "it knows that already: {}", p.about);
        p.answer("On.").await;
        w.ended(fork, if fork == late { 3 } else { 2 }).await;
        let works = if fork == between || fork == early || fork == other { ENDS } else { "" };
        assert_eq!(left(&w, fork), works);
    }
    assert_eq!(line(&w, between), "Forked from Shop while it was working");
    assert_eq!(line(&w, late), "Forked from Shop");
    assert!(programs.none());
    drop(host);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(early).await;
    w.say(early, "and now").await;
    assert_eq!(programs.next().await.resume.as_deref(), Some("copy-1"), "from then on it has a talk of its own");
}

/// Not every program says where a turn ended, and none did before this. Then it is a copy as long as nothing was said there
/// since, and else it is told what was said until then.
#[tokio::test]
async fn without_a_place_it_never_knows_what_was_said_in_the_first_one_later() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = shop(&mut w, &mut programs, "a", None).await;
    let (at_once, later, last) = (fork(&mut w, thing).await, fork(&mut w, thing).await, fork(&mut w, thing).await);
    assert_eq!((line(&w, later), left(&w, later)), ("Forked from Shop".into(), ""));
    w.say(at_once, "go on").await;
    let it = programs.next().await;
    assert_eq!(it.resume.as_deref(), Some("fork:a-talk"));
    takes(&mut w, thing, &mut p, ("The colour is teal", "Teal."), None).await;
    w.say(later, "go on").await;
    let it = programs.next().await;
    assert_eq!(it.resume, None);
    assert!(
        it.about.contains("4711") && it.about.contains("I keep that.") && !it.about.contains("teal"),
        "{}",
        it.about
    );
    let told = |w: &Window| line(w, later) == "Forked from Shop. a gets a summary." && !left(w, later).is_empty();
    w.until("the line", told).await;
    // Nobody can say any more what was said in it.
    w.ok(Act::Delete { id: thing }).await;
    w.say(last, "go on").await;
    let it = programs.next().await;
    assert!(it.resume.is_none() && it.about.contains("4711"));
}

/// One whose program cannot copy, and one that is chosen for it before the first message, are told what was said.
#[tokio::test]
async fn who_cannot_copy_it_is_told_what_was_said_early() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let (b, mut others) = Puppet::new("tells", NONE);
    let _host = Here::start(folder.path(), &[&a, &b]);
    let mut w = Window::open(folder.path());
    let (thing, _b) = shop(&mut w, &mut others, "tells", None).await;
    let new = fork(&mut w, thing).await;
    assert_eq!(line(&w, new), "Forked from Shop. tells gets a summary.");
    w.say(new, "What was the number?").await;
    let it = others.next().await;
    assert!(it.resume.is_none() && it.about.contains("4711"), "{}", it.about);

    let (thing, _a) = shop(&mut w, &mut programs, "a", Some("p1")).await;
    let new = fork(&mut w, thing).await;
    assert_eq!(line(&w, new), "Forked from Shop");
    w.ok(Act::Pick { id: new, pick: pick_of("tells") }).await;
    w.until("the line", |w| line(w, new) == "Forked from Shop. tells gets a summary.").await;
    w.ok(Act::Pick { id: new, pick: Pick { model: Some("big".into()), ..pick_of("a") } }).await;
    w.until("the line", |w| line(w, new) == "Forked from Shop" && left(w, new).is_empty()).await;
    w.ok(Act::Pick { id: new, pick: pick_of("tells") }).await;
    w.say(new, "What was the number?").await;
    let it = others.next().await;
    assert!(it.about.contains("4711"), "{}", it.about);
    assert_eq!(line(&w, new), "Forked from Shop. tells gets a summary.");
    // That was how it began. Who answers later says nothing about it.
    w.ok(Act::Pick { id: new, pick: pick_of("a") }).await;
    w.wait(100).await;
    assert_eq!(line(&w, new), "Forked from Shop. tells gets a summary.");
}

/// The session of its program can be gone, and a new version can have forgotten how to copy. Nobody is asked: the words are here.
#[tokio::test]
async fn when_its_program_opens_no_copy_it_is_told_what_was_said() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, _p) = shop(&mut w, &mut programs, "a", Some("p1")).await;
    let new = fork(&mut w, thing).await;
    a.lost.store(true, std::sync::atomic::Ordering::SeqCst);
    w.say(new, "What was the number?").await;
    let mut it = programs.next().await;
    assert!(it.resume.is_none() && it.about.contains("4711"), "{}", it.about);
    it.answer("4711.").await;
    w.ended(new, 2).await;
    assert_eq!(w.notes(new), ["Forked from Shop. a gets a summary."]);
    assert!(w.decisions.iter().all(|it| it.state != Decided::Open));
}

/// Its program reads all of a long session before it is there, and that can take longer than anybody waits.
#[tokio::test]
async fn when_a_copy_takes_too_long_it_is_told_what_was_said() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, _p) = shop(&mut w, &mut programs, "a", Some("p1")).await;
    let new = fork(&mut w, thing).await;
    a.slow.store(8_000, std::sync::atomic::Ordering::SeqCst);
    w.say(new, "What was the number?").await;
    w.wait(1_000).await;
    a.slow.store(0, std::sync::atomic::Ordering::SeqCst);
    let mut it = programs.next().await;
    assert!(it.resume.is_none() && it.about.contains("4711"), "{:?} {}", it.resume, it.about);
    it.answer("4711.").await;
    w.ended(new, 2).await;
    assert_eq!(w.notes(new), ["Forked from Shop. a gets a summary."]);
}

/// Each has the same file in what was said, and it goes with neither of them.
#[tokio::test]
async fn what_the_person_gave_the_first_one_stays_when_that_one_is_deleted() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    let given = folder.path().join("pasted").join("one");
    std::fs::create_dir_all(&given).unwrap();
    let file = given.join("bill.txt");
    std::fs::write(&file, "twelve").unwrap();
    let files = vec![file.display().to_string()];
    let (item, mut act) = say(thing, "Read it");
    let Act::Say { files: with, .. } = &mut act else { unreachable!() };
    with.clone_from(&files);
    w.ok(act).await;
    programs.next().await.answer("Twelve.").await;
    w.ended(thing, 1).await;
    let new = fork(&mut w, thing).await;
    w.ok(Act::Delete { id: thing }).await;
    w.wait(300).await;
    assert!(file.exists() && w.all(new).all(|it| it.id != item));
    let said = w.all(new).find_map(|it| if let Body::Said(it) = &it.body { Some(it.files.clone()) } else { None });
    assert_eq!(said, Some(files));
}

/// What is put away stays so, what it may not do the other may not either, and a fork can be forked again.
#[tokio::test]
async fn of_a_settled_one_and_of_a_fork_and_never_with_more_rights() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, _p) = shop(&mut w, &mut programs, "a", Some("p1")).await;
    w.ok(Act::RightsHere { thing, rights: Some(Rights::Reads) }).await;
    w.ok(Act::Settle { id: thing, settled: true, at: None }).await;
    w.until("it is settled", |w| w.thing(thing).settled).await;
    let new = fork(&mut w, thing).await;
    assert!(w.thing(thing).settled && !w.thing(new).settled);
    let may = |it: &Thing| it.rights.as_ref().map(|it| it.rights);
    assert_eq!(may(&w.thing(new)), Some(Rights::Reads));

    w.ok(Act::Rename { id: new, name: "Garden".into() }).await;
    let second = fork(&mut w, new).await;
    assert_eq!(may(&w.thing(second)), Some(Rights::Reads));
    assert_eq!(read(&w, second).last().unwrap(), "* Forked from Garden");
    w.say(second, "What was the number?").await;
    let mut it = programs.next().await;
    assert_eq!(
        it.resume.as_deref(),
        Some("fork:a-talk at p1"),
        "a copy of the first one, for the one between never began"
    );
    it.answer("4711.").await;
    w.ended(second, 2).await;
    assert!(w.words(new).len() == w.words(thing).len(), "nothing of it is said anywhere else");
}

/// A project with one commit, and a session of each of these in it that knows something.
async fn git_shop(w: &mut Window, at: &std::path::Path) -> WorkspaceId {
    std::fs::create_dir_all(at).unwrap();
    std::fs::write(at.join("till.ts"), "round()\n").unwrap();
    let own = ["-c", "user.name=Kim", "-c", "user.email=kim@example.com"];
    for args in [&["init", "-q"][..], &["add", "-A"], &["commit", "-qm", "First"]] {
        assert!(std::process::Command::new("git").args(own).args(args).current_dir(at).status().unwrap().success());
    }
    let id = WorkspaceId::new();
    w.ok(Act::MakeWorkspace { id, name: "Shop".into(), folder: Some(at.display().to_string()) }).await;
    id
}

/// However full the disk of this machine is.
fn roomy() -> Limits {
    Limits { room: 0, ..Limits::default() }
}

/// The words of this message, as the driver of its program gets them, and then an answer.
async fn hears(w: &mut Window, thing: ThingId, p: &mut Program, said: &str) -> String {
    let ends = w.ends(thing).len();
    w.say(thing, said).await;
    let Tell::Say { key, text, .. } = p.hear().await else { panic!("not a message") };
    p.tell(Event::Began(Some(key.clone()))).await;
    p.words(&key, "Good.").await;
    p.end(key, Why::Done).await;
    w.ended(thing, ends + 1).await;
    text
}

/// All that it read there has the paths of the first one's folder, and with them it would go on writing in that.
#[tokio::test]
async fn its_agent_hears_that_it_is_in_another_folder_whether_it_has_a_copy_or_a_summary() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut copies) = Puppet::new("a", NONE);
    let (b, mut told) = Puppet::new("tells", NONE);
    let _host = Here::with(&folder.path().join("nova"), &[&a, &b], roomy());
    let mut w = Window::open(&folder.path().join("nova"));
    let at = folder.path().join("shop");
    let space = git_shop(&mut w, &at).await;
    for (agent, programs) in [("a", &mut copies), ("tells", &mut told)] {
        let thing = ThingId::new();
        let kind = Kind::Thread { pick: Some(pick_of(agent)) };
        w.ok(Act::Make { id: thing, workspace: space, kind, name: Some("Shop".into()) }).await;
        w.look_at(thing).await;
        w.say(thing, "The number is 4711").await;
        let mut p = programs.next().await;
        p.answer("I keep that.").await;
        w.ended(thing, 1).await;
        let new = fork(&mut w, thing).await;
        let (said, old) = ("go on", at.display().to_string());
        w.say(new, said).await;
        let mut it = programs.next().await;
        let Tell::Say { key, text, .. } = it.hear().await else { panic!("not a message") };
        let here = w.thing(new).copy.as_ref().unwrap_or_else(|| panic!("{}", left(&w, new))).folder.clone();
        for is in [
            format!("You were forked from another session and work in {here} now."),
            format!("Each path that you know from before in {old} is at the same place in this folder."),
            format!("{old} belongs to that other session: never write there."),
        ] {
            assert!(text.contains(&is), "{agent}: {text}");
        }
        assert!(text.starts_with(said) && !text.contains("middle of its work"), "{text}");
        it.tell(Event::Began(Some(key.clone()))).await;
        it.end(key, Why::Done).await;
        w.ended(new, 2).await;
        let text = hears(&mut w, new, &mut it, "and now").await;
        assert!(!text.contains("forked"), "once is enough: {text}");

        // At work, so its files may be half done. And where both are in one folder there is nothing to say of paths.
        w.say(thing, "second").await;
        let key = p.begin().await;
        let (busy, same) = (fork(&mut w, thing).await, fork(&mut w, thing).await);
        w.ok(Act::InCopy { thing: same, on: false }).await;
        p.end(key, Why::Done).await;
        w.ended(thing, 2).await;
        for fork in [busy, same] {
            assert!(line(&w, fork).starts_with("Forked from Shop while it was working"), "{}", line(&w, fork));
            assert!(left(&w, fork).contains(ENDS), "{}", left(&w, fork));
            w.say(fork, "go on").await;
            let mut it = programs.next().await;
            let Tell::Say { text, .. } = it.hear().await else { panic!("not a message") };
            assert!(text.contains("was in the middle of its work, so files here may have half of it."), "{text}");
            assert_eq!(text.contains("never write there"), fork == busy, "{text}");
        }
    }
}

/// Behind `/` its program takes all that follows for its own words, so it hears that with the one after it.
#[tokio::test]
async fn a_command_first_does_not_keep_it_from_hearing_where_it_is() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(&folder.path().join("nova"), &[&a], roomy());
    let mut w = Window::open(&folder.path().join("nova"));
    let space = git_shop(&mut w, &folder.path().join("shop")).await;
    let (thing, kind) = (ThingId::new(), Kind::Thread { pick: Some(pick_of("a")) });
    w.ok(Act::Make { id: thing, workspace: space, kind, name: Some("Shop".into()) }).await;
    w.look_at(thing).await;
    w.say(thing, "one").await;
    programs.next().await.answer("One.").await;
    w.ended(thing, 1).await;
    let new = fork(&mut w, thing).await;
    w.say(new, "/review").await;
    let mut it = programs.next().await;
    let Tell::Say { key, text, .. } = it.hear().await else { panic!("not a message") };
    assert_eq!(text, "/review");
    it.tell(Event::Began(Some(key.clone()))).await;
    it.end(key, Why::Done).await;
    w.ended(new, 2).await;
    assert!(hears(&mut w, new, &mut it, "and now").await.contains("never write there"));
}

/// A session with one turn in it, whose agent an older Nova told these two: the first at its start, the other with a message.
async fn told_before(folder: &std::path::Path, a: &Arc<Puppet>, programs: &mut Programs, agent: &str) -> Told {
    let host = Here::tools(folder, &[a]);
    let mut w = Window::open(folder);
    let [start, later] = [(); 2].map(|()| MemoryId::new());
    let all = [(start, "Invoices are written in teal."), (later, "Receipts never have a logo.")];
    for (id, text) in all {
        w.ok(Act::Remember { id, text: text.into(), folder: None, at: None }).await;
    }
    let (thing, p) = shop(&mut w, programs, agent, Some("p1")).await;
    drop((p, host));
    let mut store = nova_store::Store::open(&folder.join("nova.db")).unwrap();
    for ((id, text), when) in all.into_iter().zip(["told", "told_since"]) {
        let it = uuid::Uuid::new_v5(&id.0, text.as_bytes());
        store.write(nova_store::Keep::Disk, |w| w.keep(when, thing.0, Some(&json!({agent: [it]})))).unwrap();
    }
    drop(store);
    let host = Here::tools(folder, &[a]);
    let mut w = Window::open(folder);
    w.look_at(thing).await;
    (host, w, thing, start, later)
}

type Told = (Here, Window, ThingId, MemoryId, MemoryId);

/// Its agent knows what the first one was told of memory, in its copy of that talk. What the person has forgotten goes there too.
#[tokio::test]
async fn what_i_have_forgotten_is_gone_in_a_fork_as_in_the_first_one() {
    // The first of them hears its start anew each time, and has in its talk only what came with a message.
    for agent in ["a", "goes on"] {
        let folder = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new(agent, NONE);
        let (_host, mut w, thing, _, later) = told_before(folder.path(), &a, &mut programs, agent).await;
        let (before, keeps) = (fork(&mut w, thing).await, fork(&mut w, thing).await);
        // As long as all of it holds its agent goes on with all that it knew.
        w.say(keeps, "go on").await;
        let mut it = programs.next().await;
        assert!(it.resume.as_deref().is_some_and(|it| it.starts_with("fork:")), "{:?}", it.resume);
        assert_eq!(it.about.contains("teal"), agent == "a", "{}", it.about);
        it.answer("On.").await;
        w.ended(keeps, 2).await;
        w.ok(Act::Forget { id: later, at: None }).await;
        let after = fork(&mut w, thing).await;
        for fork in [before, after, keeps] {
            w.say(fork, "go on").await;
            let it = programs.next().await;
            assert_eq!(it.resume, None, "{agent}");
            assert!(it.about.contains("4711") && !it.about.contains("never have a logo"), "{}", it.about);
        }
        // What was told at the start as well.
        let other = tempfile::tempdir().unwrap();
        let (a, mut programs) = Puppet::new(agent, NONE);
        let (_host, mut w, thing, start, _) = told_before(other.path(), &a, &mut programs, agent).await;
        let new = fork(&mut w, thing).await;
        w.ok(Act::Forget { id: start, at: None }).await;
        w.say(new, "go on").await;
        let it = programs.next().await;
        assert_eq!((it.resume.is_some(), it.about.contains("teal")), (agent == "a", false), "{agent}: {}", it.about);
    }
}

/// Some keep what they were told at the start of a talk, also in a copy. They hear with the first message what holds now.
#[tokio::test]
async fn who_keeps_the_start_of_the_first_one_hears_in_a_fork_what_holds_now() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("keeps", NONE);
    let (_host, mut w, thing, start, _) = told_before(folder.path(), &a, &mut programs, "keeps").await;
    let (same, other) = (fork(&mut w, thing).await, fork(&mut w, thing).await);
    for (new, changed) in [(same, false), (other, true)] {
        if changed {
            w.ok(Act::Forget { id: start, at: None }).await;
        }
        w.say(new, "go on").await;
        let mut it = programs.next().await;
        assert!(it.resume.as_deref().is_some_and(|it| it.starts_with("fork:")), "{:?}", it.resume);
        assert_eq!(it.about.contains("teal"), !changed);
        let Tell::Say { text: said, .. } = it.hear().await else { panic!("not a message") };
        assert_eq!(said.contains("nothing else that you were told of it before:\nNothing."), changed, "{said}");
    }
}

/// Who shared it with only what comes from then on got another agent for it, which knows nothing of before. The fork shows all
/// of it, so its agent hears all of it.
#[tokio::test]
async fn the_agent_of_a_fork_knows_also_what_was_said_before_the_first_one_was_shared() {
    let (folder, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, mut programs) = Puppet::new("a", NONE);
    let (door, host) = house::start_of(folder.path(), vec![a.clone()], None);
    let mut w = Window::open(folder.path());
    let (thing, _p) = shop(&mut w, &mut programs, "a", Some("p1")).await;
    let mut owner = house::here(folder.path()).await;
    let house = house::House { folder, work, door, host, thread: thing, space: w.thing(thing).workspace };
    let _guest = house.guest(&mut owner, rooms::May::Ask, rooms::See::FromNow, "Ada").await;
    w.say(thing, "@agent second").await;
    let mut p = programs.next().await;
    assert!(p.resume.is_none() && !p.about.contains("4711"), "{}", p.about);
    let key = p.begin().await;
    p.words(&key, "Two.").await;
    p.tell(Event::Place("p2".into())).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 2).await;
    let new = fork(&mut w, thing).await;
    assert!(read(&w, new).iter().any(|it| it.contains("4711")));
    w.say(new, "What was the number?").await;
    let it = programs.next().await;
    assert!(
        it.resume.is_none() && it.about.contains("4711") && it.about.contains("Two."),
        "{:?} {}",
        it.resume,
        it.about
    );
}

/// More than new sessions may was for that session alone.
#[tokio::test]
async fn rights_that_were_given_to_one_session_alone_do_not_come_along() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.ok(Act::Rights(Rights::Asks)).await;
    let (thing, _p) = shop(&mut w, &mut programs, "a", Some("p1")).await;
    for (here, comes) in [(Rights::All, None), (Rights::Reads, Some(Rights::Reads))] {
        w.ok(Act::RightsHere { thing, rights: Some(here) }).await;
        let new = fork(&mut w, thing).await;
        assert_eq!(w.thing(new).rights.as_ref().map(|it| it.rights), comes);
    }
}

/// A fork that nobody has used has no talk of its own yet: both would be copies of the first one's, which goes on meanwhile.
#[tokio::test]
async fn the_fork_of_an_unused_fork_never_knows_what_was_said_in_the_first_one_later() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let (thing, mut p) = shop(&mut w, &mut programs, "a", None).await;
    let second = fork(&mut w, thing).await;
    let early = fork(&mut w, second).await;
    takes(&mut w, thing, &mut p, ("The colour is teal", "I keep that too."), None).await;
    let late = fork(&mut w, second).await;
    for new in [early, late] {
        w.say(new, "What was the number?").await;
        let it = programs.next().await;
        assert_eq!(it.resume, None);
        assert!(it.about.contains("4711") && !it.about.contains("teal"), "{}", it.about);
    }
}

/// It was not signed in, offline, or at its limit. That passes, and what its agent knew is still there then. The message never
/// ran, so the fork is as new as it was.
#[tokio::test]
async fn a_start_that_fails_for_another_reason_takes_nothing_from_a_fork() {
    use std::sync::atomic::Ordering::SeqCst;
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let _host = Here::with(folder.path(), &[&a], roomy());
    let mut w = Window::open(folder.path());
    let space = git_shop(&mut w, folder.path()).await;
    let thing = ThingId::new();
    let kind = Kind::Thread { pick: Some(pick_of("a")) };
    w.ok(Act::Make { id: thing, workspace: space, kind, name: Some("Shop".into()) }).await;
    w.look_at(thing).await;
    w.say(thing, "The number is 4711").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.tell(Event::Place("p1".into())).await;
    p.end(key, Why::Done).await;
    w.ended(thing, 1).await;
    let new = fork(&mut w, thing).await;
    a.broken.store(true, SeqCst);
    w.say(new, "What was the number?").await;
    let not_sent = |it: &Item| matches!(&it.body, Body::Said(it) if it.sent == Sent::NotSent);
    w.until("it was not sent", |w| w.all(new).any(not_sent)).await;
    assert_eq!(w.notes(new), ["Forked from Shop"]);
    w.until("it is new again", |w| w.thing(new).forked.as_ref().is_some_and(|it| it.fresh)).await;
    w.ok(Act::InCopy { thing: new, on: false }).await;
    a.broken.store(false, SeqCst);
    w.say(new, "What was the number?").await;
    let mut it = programs.next().await;
    assert_eq!(it.resume.as_deref(), Some("fork:a-talk at p1"));
    it.answer("4711.").await;
    w.ended(new, 3).await;
    assert!(w.thing(new).forked.as_ref().is_some_and(|it| !it.fresh));
    assert_eq!(w.no(Act::InCopy { thing: new, on: true }).await, NoCode::Late);
}

/// Nobody can say why it takes so long. When it does not start with a summary either, it was not the copy.
#[tokio::test]
async fn a_program_that_starts_neither_way_in_time_keeps_its_copy() {
    use std::sync::atomic::Ordering::SeqCst;
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", NONE);
    let limits = Limits { start: Duration::from_millis(500), ..roomy() };
    let _host = Here::with(folder.path(), &[&a], limits);
    let mut w = Window::open(folder.path());
    let (thing, _p) = shop(&mut w, &mut programs, "a", Some("p1")).await;
    let new = fork(&mut w, thing).await;
    a.slow.store(60_000, SeqCst);
    w.say(new, "What was the number?").await;
    let not_sent = |it: &Item| matches!(&it.body, Body::Said(it) if it.sent == Sent::NotSent);
    w.until("it was not sent", |w| w.all(new).any(not_sent)).await;
    assert_eq!(w.notes(new)[0], "Forked from Shop");
    a.slow.store(0, SeqCst);
    w.say(new, "What was the number?").await;
    assert_eq!(programs.next().await.resume.as_deref(), Some("fork:a-talk at p1"));
}
