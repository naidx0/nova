//! The engine is killed right before, at and right after the moment that a routine is due, and in the middle of its runs,
//! while the clock jumps. A program that knows nothing of routines counts what the runs did: each writes a line of its
//! own into a file through a shell.
//!
//! `NOVA_SEED=7 NOVA_KILLS=100 cargo nextest run -p nova-host routines_storm`. With `NOVA_KEEP=<folder>` it leaves what
//! the agent wrote down and the engine's file there, for `docs/proof/raw/helper/count.py`.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::{
    routines::{Came, DoRoutine},
    *,
};
use std::{collections::BTreeMap, fs, path::Path};

struct Luck(u64);

impl Luck {
    fn to(&mut self, below: u64) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % below
    }
}

fn wall() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

fn put_clock(folder: &Path, at: i64) {
    fs::write(folder.join("clock.new"), (at - wall()).to_string()).unwrap();
    fs::rename(folder.join("clock.new"), folder.join("clock")).unwrap();
}

/// How often each run began, as its agent wrote down itself.
fn began(folder: &Path) -> BTreeMap<String, usize> {
    let mut all = BTreeMap::new();
    for line in told(folder).iter().filter_map(|line| line.strip_prefix("began ")) {
        *all.entry(line.to_owned()).or_default() += 1;
    }
    all
}

/// `place`: 0 right before the time, 1 at it, 2 right after it.
async fn killed(place: u64, seed: u64) {
    let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse::<u64>().ok());
    let seed = number("NOVA_SEED").unwrap_or(1) * 100 + place * 10 + seed;
    let kills = number("NOVA_KILLS").unwrap_or(8);
    println!("seed {seed}, {kills} kills");
    let mut luck = Luck(seed);
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let id = RoutineId::new();
    let text = "Every day at 8: type 3\nsay It is done".to_owned();
    w.ok(Act::Routine(DoRoutine::Put { id, text, project: None, name: None })).await;
    w.until("the routine", |w| w.routines.contains_key(&id)).await;
    w.until("Nova", |w| w.nova.is_some()).await;
    let nova = w.nova.unwrap();
    w.look_at(nova).await;
    let mut cut = 0;
    for day in 1..=kills as usize {
        let due = w.routines[&id].next.unwrap();
        let (clock, wait) = match place {
            0 => (due - 30, luck.to(30)),
            1 => (due - 10, 5 + luck.to(15)),
            _ => (due, luck.to(90)),
        };
        put_clock(at, clock);
        tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
        host.kill_and_start();
        if luck.to(4) == 0 {
            // Another one, right after it is back.
            tokio::time::sleep(std::time::Duration::from_millis(luck.to(60))).await;
            host.kill_and_start();
        }
        put_clock(at, due + 1_000);
        w.until("the run of this day is over", |w| {
            let runs = &w.routines[&id].runs;
            w.routines[&id].next.is_some_and(|next| next > due) && runs.first().is_some_and(|r| r.came != Came::Runs)
        })
        .await;
        let run = w.routines[&id].runs[0].clone();
        assert_eq!(
            run.came,
            Came::Done(if run.came == Came::Done("I went on".into()) { "I went on" } else { "It is done" }.into()),
            "day {day}"
        );
        cut += usize::from(run.came == Came::Done("I went on".into()));
        let all = began(at);
        assert_eq!(all.len(), day, "one run a day: {all:?}");
        assert!(all.values().all(|times| *times == 1), "begun twice: {all:?}");
    }
    let threads = w.things.values().filter(|t| t.routine == Some(id)).count();
    assert_eq!(threads, kills as usize, "a session for each");
    w.until("each stands in the talk", |w| w.words(nova).len() == kills as usize).await;
    if let Some(keep) = std::env::var_os("NOVA_KEEP").map(std::path::PathBuf::from) {
        host.kill();
        let to = keep.join(format!("{place}-{seed}-{kills}"));
        fs::create_dir_all(&to).unwrap();
        for file in fs::read_dir(at).unwrap().flatten().filter(|file| file.path().is_file()) {
            fs::copy(file.path(), to.join(file.file_name())).unwrap();
        }
    }
    println!("{kills} days, {cut} runs were cut off in the middle and went on");
}

macro_rules! storms {
    ($($name:ident $place:literal $seed:literal)*) => {$(
        #[tokio::test]
        async fn $name() {
            killed($place, $seed).await;
        }
    )*};
}

// Each beside the others: 4 storms at each of the three places. For the proof: NOVA_KILLS=25, 300 in all.
storms! {
    killed_right_before_1 0 1  killed_right_before_2 0 2  killed_right_before_3 0 3  killed_right_before_4 0 4
    killed_at_the_time_1 1 1   killed_at_the_time_2 1 2   killed_at_the_time_3 1 3   killed_at_the_time_4 1 4
    killed_right_after_1 2 1   killed_right_after_2 2 2   killed_right_after_3 2 3   killed_right_after_4 2 4
}
