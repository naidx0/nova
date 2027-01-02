//! Many programs at the door at once. Some die in the middle of a word, the engine ends and comes again, and the person takes
//! a yes back while its sessions work. Nothing is done twice, nothing is lost, and no one gets at what is another's.
//!
//! Another storm: `NOVA_SEED=7 cargo nextest run -p nova-host --test all door_storm`.
#![allow(clippy::unwrap_used)]

use crate::{
    door::{Other, door, lets, opens, start},
    house::{self, House, LONG_ENOUGH, Seat},
    rooms_storm::Luck,
};
use nova_link::{Local, Road};
use nova_model::{
    door::{Call, DoDoor, PLACE, Reply, Start, State, Told},
    *,
};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    task::JoinSet,
    time::{sleep, timeout},
};

const PROGRAMS: usize = 6;
const OF_EACH: usize = 8;
/// So many of them begin when the engine ends no more, so all of these are done.
const AFTER: usize = 3;

/// A line to an engine that may just be on its way. Nothing: the person took it back.
async fn enters(folder: &Path, key: &str) -> Option<Other> {
    loop {
        match Other::enters(folder, key).await {
            Ok(it) => return Some(it),
            Err(Reply::Bye(no)) if no.words.contains("access was removed") => return None,
            _ => sleep(Duration::from_millis(10)).await,
        }
    }
}

/// One program goes on with one piece of work whatever happens to its line.
async fn works(folder: PathBuf, key: String, it: Start, mut luck: Luck) -> Option<(ThingId, Vec<String>, State)> {
    let (thing, mut from) = (it.thing, (0, None));
    // Each by its id: what came twice counts once.
    let mut words: BTreeMap<ItemId, String> = BTreeMap::new();
    loop {
        let mut other = enters(&folder, &key).await?;
        other.says(&Call::Start(it.clone()));
        if luck.to(4) == 0 {
            continue;
        }
        match timeout(LONG_ENOUGH, other.ear()).await.unwrap() {
            Ok(Reply::Said { thing: its, .. }) => assert_eq!(its, thing),
            // So many of it work already.
            Ok(Reply::No(no)) if no.code == NoCode::Late => {
                sleep(Duration::from_millis(30)).await;
                continue;
            }
            Ok(Reply::Bye(_)) | Err(_) => continue,
            other => panic!("{other:?}"),
        }
        other.says(&Call::Follow { thing, after: from.0, since: from.1 });
        let mut heard = 0;
        loop {
            match timeout(LONG_ENOUGH, other.ear()).await.unwrap() {
                Ok(Reply::Told(Told::Words { id, text })) => drop(words.insert(id, text)),
                Ok(Reply::Told(_)) => {}
                Ok(Reply::UpTo(since)) => from.1 = Some(since),
                Ok(Reply::Over(it)) => return Some((thing, words.into_values().collect(), it.state)),
                Ok(Reply::Bye(_)) | Err(_) => break,
                other => panic!("{other:?}"),
            }
            heard += 1;
            if heard > 3 && luck.to(12) == 0 {
                break;
            }
        }
    }
}

/// What is no program of ours: bytes of all kinds, and lines that end in the middle.
async fn noise(folder: PathBuf, mut luck: Luck) {
    for _ in 0..60 {
        if let Ok(mut line) = Local::of(&folder.join(PLACE)).unwrap().dial().await {
            let bytes: Vec<u8> = (0..luck.to(200)).map(|_| luck.to(256) as u8).collect();
            let head = (luck.to(64) as u32).to_le_bytes();
            _ = line.write_all(if luck.to(2) == 0 { &head } else { &[] }).await;
            _ = line.write_all(&bytes).await;
        }
        sleep(Duration::from_millis(luck.to(20) as u64)).await;
    }
}

fn rows(seat: &Seat) -> BTreeMap<ThingId, Thing> {
    let mut all = BTreeMap::new();
    for down in &seat.heard {
        if let Down::Rows { rows, .. } = down {
            for row in rows {
                if let Row::Thing(it) = row {
                    all.insert(it.id, it.clone());
                }
            }
        }
    }
    all
}

async fn a_storm(seed: u64) {
    let (mut house, mut owner) = House::new().await;
    let folder = house.folder.path().to_owned();
    opens(&mut owner, &folder).await;
    let mut luck = Luck(seed);
    let mut keys = vec![];
    for n in 0..=PROGRAMS {
        keys.push(lets(&folder, &mut owner, &format!("Program {n}"), Rights::Asks).await);
    }
    let (gone, gone_key) = keys.pop().unwrap();

    let mut all = JoinSet::new();
    let begins = |all: &mut JoinSet<_>, luck: &mut Luck, n: usize, some: std::ops::Range<usize>| {
        for one in some {
            let text = format!("say First {n} {one}.\nsleep {}\nran ls => x\nsay Last {n} {one}.", luck.to(300));
            let it = start(house.work.path(), &text);
            let own = Luck(luck.to(usize::MAX) as u64);
            let (folder, key) = (folder.clone(), keys[n].1.clone());
            all.spawn(async move { (n, one, works(folder, key, it, own).await) });
        }
    };
    (0..PROGRAMS).for_each(|n| begins(&mut all, &mut luck, n, 0..OF_EACH - AFTER));
    // One whose yes is taken back while all of its sessions work, and what is no program at all.
    let mut taken = JoinSet::new();
    for _ in 0..3 {
        let it = start(house.work.path(), "say On it.\nwait");
        taken.spawn(works(folder.clone(), gone_key.clone(), it, Luck(luck.to(1 << 30) as u64)));
    }
    taken.spawn({
        let noise = noise(folder.clone(), Luck(luck.to(1 << 30) as u64));
        async {
            noise.await;
            None
        }
    });
    owner
        .until("its sessions work", |s| {
            rows(s).values().filter(|it| it.caller.as_ref().is_some_and(|by| by.id == gone) && it.busy()).count() == 3
        })
        .await;
    owner.does(Act::Door(DoDoor::End { id: gone })).await;
    while let Some(done) = timeout(LONG_ENOUGH, taken.join_next()).await.expect("one hung after its yes was taken back")
    {
        assert_eq!(done.unwrap(), None);
    }
    owner
        .until("its sessions rest", |s| {
            !rows(s).values().any(|it| it.caller.as_ref().is_some_and(|by| by.id == gone) && it.busy())
        })
        .await;

    // The engine ends in the middle, twice.
    for _ in 0..2 {
        sleep(Duration::from_millis(100 + luck.to(200) as u64)).await;
        house.host.end();
        (house.door, house.host) = house::start(&folder);
    }
    let mut owner = house::here(&folder).await;
    (0..PROGRAMS).for_each(|n| begins(&mut all, &mut luck, n, OF_EACH - AFTER..OF_EACH));

    let (mut seen, mut done_whole) = (HashSet::new(), 0);
    while let Some(done) = timeout(3 * LONG_ENOUGH, all.join_next()).await.expect("one never came to its end") {
        let (n, one, done) = done.unwrap();
        let (thing, words, state) = done.expect("nobody took this one back");
        assert!(seen.insert(thing));
        assert!(one < OF_EACH - AFTER || state == State::Done, "nothing cut {n} {one} off, and it is {state:?}");
        // One that worked when the engine ended goes on once by itself, and rests when it ends once more. The others are
        // whole.
        let whole = [format!("First {n} {one}."), format!("Last {n} {one}.")];
        let went_on = |it: &String| it == "I went on";
        assert!(words.iter().all(|it| whole.contains(it) || went_on(it)), "it heard what is another's: {words:?}");
        match state {
            State::Done if words.iter().any(went_on) => {
                assert!(one < OF_EACH - AFTER && went_on(words.last().unwrap()), "{words:?}");
            }
            State::Done => {
                assert_eq!(words, whole);
                done_whole += 1;
            }
            State::Stopped | State::Failed => {}
            other => panic!("it is over and {other:?}"),
        }
    }
    assert!(done_whole >= PROGRAMS * AFTER, "only {done_whole} are done");
    let begun: Vec<_> = seen.iter().copied().collect();
    owner.until("all of them", |s| begun.iter().all(|it| rows(s).contains_key(it))).await;
    let of_programs = rows(&owner).into_values().filter(|it| it.caller.is_some()).count();
    assert_eq!(of_programs, PROGRAMS * OF_EACH + 3, "one was started twice, or is gone");
    owner
        .until("nobody is there any more", |s| {
            door(s).programs.len() == PROGRAMS && door(s).programs.iter().all(|it| !it.here)
        })
        .await;
    let door = door(&owner);
    assert_eq!((door.programs.len(), door.asks.len(), door.broken), (PROGRAMS, 0, None));
    assert!(door.programs.iter().all(|it| it.last.is_some()));
    // Each was told to its agent at most once.
    let log = house.log();
    for n in 0..PROGRAMS {
        for one in 0..OF_EACH {
            let says = format!("say First {n} {one}.");
            // Or once more with the word that it may not have reached it, as the engine ended in that very moment.
            let (along, told): (Vec<_>, Vec<_>) = log
                .lines()
                .filter(|it| it.contains(&says))
                .partition(|it| it.starts_with("say Nova ended in the middle"));
            assert!(told.len() <= 1 && along.len() <= 1, "First {n} {one} was told {} times", told.len());
            assert!(along.iter().all(|it| it.contains("it gives you no new rights")), "{along:?}");
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_programs_an_engine_that_restarts_and_a_yes_that_is_taken_back() {
    a_storm(std::env::var("NOVA_SEED").ok().and_then(|it| it.parse().ok()).unwrap_or(652)).await;
}
