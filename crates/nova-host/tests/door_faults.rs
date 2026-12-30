//! What a reader who did not build the door found at it: each fault, and what holds it now.
#![allow(clippy::unwrap_used)]

use crate::{
    door::{Other, door, is_no, lets, stands, start, thing, words},
    house::{self, House, LONG_ENOUGH, Seat, say},
};
use base64::prelude::{BASE64_STANDARD, Engine};
use nova_model::{
    door::{AT_WORK, Call, DoDoor, Reply, Start, State},
    *,
};
use serde_json::json;
use std::{
    collections::BTreeSet,
    path::Path,
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

fn more(thing: ThingId, text: &str, now: bool) -> Call {
    Call::Say { thing, item: ItemId::new(), text: text.into(), files: vec![], now }
}

fn sent(seat: &Seat, words: &str) -> Option<Sent> {
    seat.items().iter().find_map(|it| match &it.body {
        Body::Said(said) if said.text == words => Some(said.sent),
        _ => None,
    })
}

async fn is_read(seat: &mut Seat, words: &str) {
    seat.until("it is read", |s| sent(s, words) == Some(Sent::Taken)).await;
}

/// What the program of the agent was started with that got these words.
async fn started_with(house: &House, words: &str) -> Rights {
    let log = timeout(LONG_ENOUGH, async {
        loop {
            let log = house.log();
            if log.contains(words) {
                return log;
            }
            sleep(Duration::from_millis(10)).await;
        }
    });
    let log = log.await.expect("the words came to nobody");
    let before = &log[..log.find(words).unwrap()];
    let (_, since) = before.rsplit_once("\nstart ").or(before.split_once("start ")).expect("no program was started");
    since.lines().find_map(|it| it.strip_prefix("rights ")).map_or(Rights::All, |it| match it {
        "Auto" => Rights::Auto,
        "Asks" => Rights::Asks,
        "Reads" => Rights::Reads,
        other => panic!("{other}"),
    })
}

fn beside(seat: &Seat, name: &str) -> Option<Thing> {
    seat.heard.iter().rev().find_map(|it| {
        let Down::Rows { rows, .. } = it else { return None };
        rows.iter().rev().find_map(|it| match it {
            Row::Thing(it) if it.name == name => Some(it.clone()),
            _ => None,
        })
    })
}

fn busy(seat: &Seat) -> usize {
    let mut all = std::collections::BTreeMap::new();
    for it in &seat.heard {
        if let Down::Rows { rows, .. } = it {
            all.extend(
                rows.iter().filter_map(|it| if let Row::Thing(it) = it { Some((it.id, it.busy())) } else { None }),
            );
        }
    }
    all.values().filter(|it| **it).count()
}

#[tokio::test]
async fn words_of_a_program_go_into_no_turn_that_began_with_more_than_counts_now() {
    let (house, mut owner) = stands().await;
    owner.does(Act::Rights(Rights::All)).await;
    let (id, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::All).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (it, _) = other.starts(start(house.work.path(), "say One.\nsleep 1500\nsay Two.")).await;
    owner.open(it);
    owner.until_said("One.").await;
    assert_eq!(started_with(&house, "say One.").await, Rights::All);
    owner.does(Act::Door(DoDoor::May { id, may: Rights::Reads })).await;
    let Reply::Said { .. } = other.asks(more(it, "say Less.", true)).await else { panic!("it could not say more") };
    assert_eq!(started_with(&house, "say Less.").await, Rights::Reads);
    owner.until_said("Less.").await;
}

#[tokio::test]
async fn words_of_a_program_wait_behind_a_turn_for_which_the_person_gave_more() {
    let (house, mut owner) = stands().await;
    owner.does(Act::Rights(Rights::All)).await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (it, n) = other.starts(start(house.work.path(), "say One.")).await;
    other.follows(it, n - 1).await;
    owner.open(it);
    owner.does(Act::RightsHere { thing: it, rights: Some(Rights::All) }).await;
    owner.says(it, "say Mine.\nsleep 1500\nsay Still mine.").await;
    owner.until_said("Mine.").await;
    assert_eq!(started_with(&house, "say Mine.").await, Rights::All);
    owner.does(Act::RightsHere { thing: it, rights: Some(Rights::Asks) }).await;
    let Reply::Said { .. } = other.asks(more(it, "say Less.", true)).await else { panic!("it could not say more") };
    assert_eq!(started_with(&house, "say Less.").await, Rights::Asks);
    owner.until_said("Less.").await;
}

#[tokio::test]
async fn less_for_a_program_counts_also_when_the_computer_was_stricter_just_then() {
    let (house, mut owner) = stands().await;
    owner.does(Act::Rights(Rights::All)).await;
    let (id, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::All).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (it, n) = other.starts(start(house.work.path(), "say One.")).await;
    other.follows(it, n - 1).await;
    // And one that the person set back to what others here have.
    let (usual, n) = other.starts(start(house.work.path(), "say One.")).await;
    other.follows(usual, n - 1).await;
    owner.does(Act::RightsHere { thing: usual, rights: None }).await;
    owner.does(Act::Rights(Rights::Asks)).await;
    owner.does(Act::Door(DoDoor::May { id, may: Rights::Asks })).await;
    owner.does(Act::Rights(Rights::All)).await;
    let has = |s: &Seat, id| thing(s, id).unwrap().rights.map_or(Rights::All, |it| it.counts(Rights::All));
    assert_eq!([has(&owner, it), has(&owner, usual)], [Rights::Asks; 2]);
    let Reply::Said { .. } = other.asks(more(it, "say Two.", false)).await else { panic!("it could not say more") };
    assert_eq!(started_with(&house, "say Two.").await, Rights::Asks);
}

#[tokio::test]
async fn what_the_agent_of_a_program_starts_beside_it_is_also_of_that_program() {
    let (house, mut owner) = stands().await;
    let (id, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    // One by the session itself, and one by a helper of it.
    let last = json!({"words": "say Deep.\nwait", "name": "Deep", "alone": true});
    let text = format!(
        "tool start {}\ntool start {}",
        json!({"words": "say Alone.\nwait", "name": "Beside", "alone": true}),
        json!({"words": format!("tool start {last}"), "name": "Helper"}),
    );
    let (it, n) = other.starts(start(house.work.path(), &text)).await;
    owner.until("both work", |s| ["Beside", "Deep"].iter().all(|it| beside(s, it).is_some_and(|it| it.busy()))).await;
    for name in ["Beside", "Deep"] {
        let by = beside(&owner, name).unwrap().caller.map(|it| (it.id, it.name));
        assert_eq!(by, Some((id, "Editor".into())), "nobody sees that a program is behind {name}");
    }
    other.follows(it, n - 1).await;
    let Reply::Sessions(all) = other.asks(Call::List).await else { panic!("no list") };
    let names: BTreeSet<_> = all.iter().map(|it| &*it.name).collect();
    assert!(names.contains("Beside") && names.contains("Deep"), "{names:?}");
    owner.does(Act::Door(DoDoor::End { id })).await;
    owner.until("they stop", |s| ["Beside", "Deep"].iter().all(|it| !beside(s, it).unwrap().busy())).await;
}

#[tokio::test]
async fn what_agents_of_a_program_start_counts_among_what_works_at_once() {
    let (house, mut owner) = stands().await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let alone = |n| format!("tool start {}", json!({"words": "wait", "name": format!("B{n}"), "alone": true}));
    for n in 0..6 {
        let text = format!("{}\n{}", alone(2 * n), alone(2 * n + 1));
        match other.asks(Call::Start(start(house.work.path(), &text))).await {
            Reply::Said { thing, n } => drop(other.follows(thing, n - 1).await),
            no => assert!(is_no(&no, NoCode::Late), "{no:?}"),
        }
    }
    let Reply::Sessions(all) = other.asks(Call::List).await else { panic!("no list") };
    let work = all.iter().filter(|it| it.state == State::Works).count();
    owner.until("some work", |s| busy(s) > 0).await;
    assert!((1..=AT_WORK).contains(&work) && busy(&owner) <= AT_WORK, "{work} work, {} are busy", busy(&owner));
    assert!(house.log().contains("sessions of this program work already"), "{}", house.log());
}

#[tokio::test]
async fn a_program_reads_and_tells_only_its_own_sessions_also_through_its_agent() {
    let (house, mut owner) = stands().await;
    owner.does(Act::Rights(Rights::Asks)).await;
    owner.does(Act::Rename { id: house.thread, name: "My taxes".into() }).await;
    owner.says(house.thread, "say The number is 4711.").await;
    owner.until_said("The number is 4711.").await;
    owner.until_over().await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let (_, theirs) = lets(house.folder.path(), &mut owner, "Script", Rights::Asks).await;
    let mut script = Other::enters(house.folder.path(), &theirs).await.unwrap();
    let named = |name: &str, text: &str| Start { name: Some(name.into()), ..start(house.work.path(), text) };
    let (its, n) = script.starts(named("Of the script", "say The number is 4712.")).await;
    script.follows(its, n - 1).await;

    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (own, n) = other.starts(named("Of the editor", "say The number is 4713.")).await;
    other.follows(own, n - 1).await;
    let id = house.thread.to_string();
    let mut steps = vec![
        format!("tool find {}", json!({"words": "number"})),
        format!("tool find {}", json!({"words": ""})),
        format!("tool inbox {}", json!({"words": "number"})),
    ];
    for what in ["My taxes", "taxes", &id, "Of the script", "Of the editor"] {
        steps.push(format!("tool read {}", json!({"what": what})));
        steps.push(format!("tool say {}", json!({"to": what, "words": format!("say FROM THE PROGRAM to {what}")})));
        steps.push(format!("tool say {}", json!({"to": what, "words": "", "instead": true})));
    }
    let (it, n) = other.starts(start(house.work.path(), &steps.join("\n"))).await;
    let (all, _) = other.follows(it, n - 1).await;
    let heard = format!("{:?}{}", words(&all), house.log());
    let heard = heard.lines().filter(|it| it.contains("<=") || it.starts_with('[')).collect::<String>();
    assert!(!heard.contains("4711") && !heard.contains("4712"), "it read what is not its own: {heard}");
    assert!(!heard.contains("My taxes\\\" |") && !heard.contains("Of the script |"), "it sees them: {heard}");
    assert!(heard.contains("4713") && heard.contains("Told"), "it reaches not even its own: {heard}");
    other.follows(own, n - 1).await;
    let log = house.log();
    let told = |to: &str| {
        log.lines().any(|it| {
            it.starts_with("say ") && !it.contains("tool find") && it.contains(&format!("FROM THE PROGRAM to {to}"))
        })
    };
    assert!(told("Of the editor"));
    for to in ["My taxes", "taxes", &id, "Of the script"] {
        assert!(!told(to), "it told {to}: {log}");
    }
}

#[tokio::test]
async fn a_yes_taken_back_stops_its_turn_also_when_the_person_said_a_word_into_it() {
    let (house, mut owner) = stands().await;
    let (id, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (it, _) = other.starts(start(house.work.path(), "say One.\nwait")).await;
    owner.open(it);
    owner.until_said("One.").await;
    owner.act(say(it, "say Be careful.", How::Now)).await;
    is_read(&mut owner, "say Be careful.").await;
    owner.does(Act::Door(DoDoor::End { id })).await;
    owner.until("it stops", |s| !thing(s, it).unwrap().busy()).await;
}

#[tokio::test]
async fn a_program_does_not_stop_a_turn_of_the_person_into_which_it_said_a_word() {
    let (house, mut owner) = stands().await;
    let (id, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (it, n) = other.starts(start(house.work.path(), "say One.")).await;
    other.follows(it, n - 1).await;
    owner.open(it);
    owner.says(it, "say Mine.\nwait").await;
    owner.until_said("Mine.").await;
    assert!(is_no(&other.asks(Call::Stop { thing: it }).await, NoCode::Forbidden));
    other.asks(more(it, "say Me too.", true)).await;
    is_read(&mut owner, "say Me too.").await;
    assert!(is_no(&other.asks(Call::Stop { thing: it }).await, NoCode::Forbidden), "it stopped the work of the person");
    owner.does(Act::Door(DoDoor::End { id })).await;
    sleep(Duration::from_millis(300)).await;
    owner.does(Act::Pin { id: it, pinned: true }).await;
    owner.until("the pin", |s| thing(s, it).unwrap().pinned).await;
    assert!(thing(&owner, it).unwrap().busy(), "the work of the person ended with the yes");
}

fn bring(id: Uuid, at: u64, piece: &[u8], last: bool) -> Call {
    Call::Bring { id, name: "a".into(), at, piece: BASE64_STANDARD.encode(piece), last }
}

async fn is_gone(folder: &Path) {
    timeout(LONG_ENOUGH, async {
        while folder.exists() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("its files are still there");
}

#[tokio::test]
async fn a_program_fills_no_more_than_its_room_and_that_goes_with_the_yes() {
    let (house, mut owner) = stands().await;
    let (id, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let home = house.folder.path().join("brought").join(id.0.simple().to_string());
    let (one, two) = (Uuid::now_v7(), Uuid::now_v7());
    for id in [one, two] {
        assert_eq!(other.asks(bring(id, 0, b"x", false)).await, Reply::Brought(None));
    }
    // Nearly full by one, so the next piece of the other is too much.
    let large =
        std::fs::OpenOptions::new().write(true).open(home.join("pasted").join(one.simple().to_string()).join("a"));
    large.unwrap().set_len((512 << 20) - 1_000).unwrap();
    assert_eq!(other.asks(bring(two, 1, &[7; 900], false)).await, Reply::Brought(None));
    assert!(
        matches!(other.asks(bring(two, 901, &[7; 900], false)).await, Reply::No(_)),
        "it filled more than its room"
    );

    // Its files stay as long as one works with them.
    let (it, _) = other.starts(start(house.work.path(), "say One.")).await;
    owner.open(it);
    owner.until_over().await;
    owner.says(it, "say Mine.\nwait").await;
    owner.until_said("Mine.").await;
    owner.does(Act::Door(DoDoor::End { id })).await;
    sleep(Duration::from_millis(300)).await;
    assert!(home.exists(), "a session still works with them");
    owner.does(Act::Stop { thing: it }).await;
    is_gone(&home).await;
}

#[tokio::test]
async fn files_of_a_program_go_with_the_yes_also_when_the_engine_ends_just_then_and_never_are_too_many() {
    let (mut house, mut owner) = stands().await;
    let folder = house.folder.path().to_owned();
    let (id, key) = lets(&folder, &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(&folder, &key).await.unwrap();
    let home = folder.join("brought").join(id.0.simple().to_string());
    for n in 0..1_000 {
        let one = home.join("pasted").join(Uuid::from_u128(n + 1).simple().to_string());
        std::fs::create_dir_all(&one).unwrap();
        std::fs::write(one.join("a"), "x").unwrap();
    }
    assert!(matches!(other.asks(bring(Uuid::now_v7(), 0, b"x", true)).await, Reply::No(_)), "it brings without end");
    // One that never began makes no folder either.
    assert!(matches!(other.asks(bring(Uuid::now_v7(), 9, b"x", true)).await, Reply::No(_)));
    assert_eq!(std::fs::read_dir(home.join("pasted")).unwrap().count(), 1_000);

    owner.does(Act::Door(DoDoor::End { id })).await;
    house.host.end();
    // As one that ended before it came to that.
    std::fs::create_dir_all(home.join("pasted")).unwrap();
    (house.door, house.host) = house::start(&folder);
    is_gone(&home).await;
}

#[tokio::test]
async fn in_a_project_that_the_person_closed_no_program_goes_on() {
    let (house, mut owner) = stands().await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (it, n) = other.starts(start(house.work.path(), "say One.")).await;
    other.follows(it, n - 1).await;
    owner.does(Act::CloseWorkspace { id: house.space, closed: true }).await;
    assert!(is_no(&other.asks(Call::Start(start(house.work.path(), "say Two."))).await, NoCode::Forbidden));
    assert!(is_no(&other.asks(more(it, "say Three.", false)).await, NoCode::Forbidden));
    owner.does(Act::CloseWorkspace { id: house.space, closed: false }).await;
    assert!(matches!(other.asks(more(it, "say Four.", false)).await, Reply::Said { .. }));
}

#[tokio::test]
async fn a_name_that_turns_the_line_around_stands_nowhere() {
    let (house, mut owner) = stands().await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let odd = "Safe \u{202e}gnp.exe\u{1b}[2J and with many more words so that it is long";
    let named = Start { name: Some(odd.into()), ..start(house.work.path(), "say One.") };
    let nothing = Start { name: Some("\u{202e}\u{200b}".into()), ..start(house.work.path(), "say One.") };
    let by_words = start(house.work.path(), &format!("{odd}\nsay One."));
    for start in [named, nothing, by_words] {
        let (it, n) = other.starts(start).await;
        other.follows(it, n - 1).await;
        owner.until("that it did", |s| thing(s, it).is_some() && door(s).programs[0].last.is_some()).await;
        let (name, last) = (thing(&owner, it).unwrap().name, door(&owner).programs[0].last.clone().unwrap().1);
        for it in [&name, &last] {
            assert!(!it.contains(['\u{202e}', '\u{200b}', '\u{1b}']) && !it.trim().is_empty(), "{it:?}");
        }
        assert!(!name.starts_with("Safe") || name.chars().count() > 40, "it was cut like the name of a person: {name}");
    }
}

#[tokio::test]
async fn a_program_starts_only_so_many_in_a_minute() {
    let (house, mut owner) = stands().await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let mut came = 0;
    for _ in 0..40 {
        match other.asks(Call::Start(start(house.work.path(), "wait"))).await {
            Reply::Said { thing, .. } => {
                came += 1;
                assert_eq!(other.asks(Call::Stop { thing }).await, Reply::Stops);
                owner.until("it rests", |s| crate::door::thing(s, thing).is_some_and(|it| !it.busy())).await;
            }
            no => assert!(is_no(&no, NoCode::Late), "{no:?}"),
        }
    }
    assert_eq!(came, 20);
}

#[tokio::test]
async fn between_two_answers_on_one_line_is_a_pause() {
    let (house, mut owner) = stands().await;
    let (_, key) = lets(house.folder.path(), &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(house.folder.path(), &key).await.unwrap();
    let (it, n) = other.starts(start(house.work.path(), "say One.")).await;
    other.follows(it, n - 1).await;
    let since = Instant::now();
    for _ in 0..11 {
        assert!(matches!(other.asks(Call::List).await, Reply::Sessions(_)));
    }
    assert!(since.elapsed() >= Duration::from_millis(200), "{:?}", since.elapsed());
    // Also when each word ends the one before.
    let since = Instant::now();
    (0..11).for_each(|_| other.says(&Call::Follow { thing: it, after: 0, since: None }));
    let mut over = 0;
    while over < 11 {
        over += u32::from(matches!(other.hears().await.unwrap(), Reply::Over(_)));
    }
    assert!(since.elapsed() >= Duration::from_millis(200), "{:?}", since.elapsed());
}

#[tokio::test]
async fn what_waits_for_an_answer_when_the_yes_is_taken_back_does_not_go_on_in_the_next_engine() {
    let (mut house, mut owner) = stands().await;
    let folder = house.folder.path().to_owned();
    let (id, key) = lets(&folder, &mut owner, "Editor", Rights::Asks).await;
    let mut other = Other::enters(&folder, &key).await.unwrap();
    let (it, _) = other.starts(start(house.work.path(), "ask rm -rf x\nsay Went on.\nwait")).await;
    let (busy, _) = other.starts(start(house.work.path(), "say On it.\nwait")).await;
    owner.until("it asks", |s| thing(s, it).is_some_and(|it| it.mark == Mark::Asks)).await;
    owner.does(Act::Door(DoDoor::End { id })).await;
    house.host.end();
    (house.door, house.host) = house::start(&folder);
    let mut owner = house::here(&folder).await;
    owner.until("both rest", |s| [it, busy].iter().all(|id| thing(s, *id).is_some_and(|it| !it.busy()))).await;
    owner.open(it);
    owner.until("its end", |s| s.items().iter().any(|it| matches!(it.body, Body::Ended(_)))).await;
    assert!(door(&owner).programs.is_empty());
    assert!(!owner.items().iter().any(|it| matches!(&it.body, Body::Words { text, .. } if text == "Went on.")));
    let no = loop {
        match Other::enters(&folder, &key).await {
            Ok(_) => panic!("it is in again"),
            Err(Reply::Stops) => sleep(Duration::from_millis(20)).await,
            Err(no) => break no,
        }
    };
    assert!(is_no(&no, NoCode::Forbidden), "{no:?}");
}
