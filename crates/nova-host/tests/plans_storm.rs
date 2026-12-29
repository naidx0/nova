//! Start is pressed in two windows at the same moment and the engine is killed around it, again and again, while the
//! steps begin, work, wait for each other and end. Every step begins once, in one thread, and the plan comes to its end.
//!
//! `NOVA_SEED=7 NOVA_KILLS=50 cargo nextest run -p nova-host --test plans_storm`.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::{
    plans::{By, DoPlan, Plan, Set, State},
    *,
};
use std::{collections::BTreeMap, path::Path, time::Duration};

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

/// How often each step was begun, as its agent wrote down itself.
fn began(folder: &Path) -> BTreeMap<String, usize> {
    let mut all = BTreeMap::new();
    for line in told(folder).iter().filter_map(|line| line.strip_prefix("began ")) {
        *all.entry(line.to_owned()).or_default() += 1;
    }
    all
}

/// Four steps: two side by side, one that needs both, and one in the thread itself.
async fn written(w: &mut Window, thing: ThingId, luck: &mut Luck) -> Vec<StepId> {
    let steps: Vec<StepId> = (0..4).map(|_| StepId::new()).collect();
    let does = |set, step| Act::Plan(DoPlan::Step { thing, step, set });
    for (at, step) in steps.iter().enumerate() {
        let words = format!("sleep {}\nsay Step {at} is done", luck.to(60));
        w.ok(does(Set::New { words, after: at.checked_sub(1).map(|above| steps[above]) }, *step)).await;
        w.ok(does(Set::By(if at < 3 { By::Helper(None) } else { By::Here }), *step)).await;
        w.ok(does(Set::Folder(format!("part {at}")), *step)).await;
    }
    w.ok(does(Set::Needs(Some(vec![])), steps[1])).await;
    w.ok(does(Set::Needs(Some(steps[..2].into())), steps[2])).await;
    steps
}

async fn storm(seed: u64) {
    let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse::<u64>().ok());
    let seed = number("NOVA_SEED").unwrap_or(1) * 100 + seed;
    let kills = number("NOVA_KILLS").unwrap_or(8);
    let mut luck = Luck(seed);
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let (mut w, mut phone) = (Window::open(at), Window::open(at));
    let (mut killed, mut rounds, mut cut) = (0, 0, 0);
    while killed < kills {
        rounds += 1;
        let home = w.thread().await;
        let steps = written(&mut w, home, &mut luck).await;
        let id = PlanId::of(home);
        phone.until("the plan", |w| w.plans.get(&id).is_some_and(|it| it.steps.len() == 4)).await;
        let before = began(at).len();
        // Pressed on both, and nobody hears yet whether it was done.
        for w in [&w, &phone] {
            w.send(Up::Do(Do { id: ActId::new(), act: Act::Plan(w.plans[&id].start()) }));
        }
        // Three times in a row a step goes on by itself. Then it stops and says so: see `plans.rs`.
        for _ in 0..=luck.to(3) {
            // Every other time one is at work already, however slow the computer is just now.
            let at_work = luck.to(2) == 0;
            while at_work && began(at).len() == before {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            tokio::time::sleep(Duration::from_millis(luck.to(if at_work { 30 } else { 90 }))).await;
            host.kill_and_start();
            killed += 1;
        }
        for w in [&mut w, &mut phone] {
            // A press that the engine did not live to hear is said again by the window.
            w.until("the plan is done", |w| w.plans.get(&id).is_some_and(Plan::over)).await;
        }
        let it = &w.plans[&id];
        assert_eq!(it.starts, 1, "seed {seed}");
        let all = began(at);
        for step in &steps {
            let times = all.get(&tools::short(step.0)).copied().unwrap_or(0);
            assert_eq!(times, 1, "seed {seed}, round {rounds}: a step began {times} times");
        }
        let helpers: Vec<_> =
            w.things.values().filter(|thing| thing.from == Some(home)).map(|thing| thing.id).collect();
        assert_eq!(helpers.len(), 3, "seed {seed}, round {rounds}: a session for each helper");
        for (at, step) in it.steps.iter().enumerate() {
            assert_eq!(step.state, State::Done);
            assert_eq!(step.thing == Some(home), at == 3);
            assert!(step.came == format!("Step {at} is done") || step.came == "I went on", "{step:?}");
            cut += usize::from(step.came == "I went on");
        }
        w.until("its session says so", |w| !w.busy(home)).await;
    }
    assert!(cut > 0, "seed {seed}: none of {killed} kills hit a step at work");
    println!("seed {seed}: {killed} kills in {rounds} plans, {cut} steps were cut off at work and went on");
}

macro_rules! storms {
    ($($name:ident $seed:literal)*) => {$(
        #[tokio::test]
        async fn $name() {
            storm($seed).await;
        }
    )*};
}

// Each beside the others. For the proof: NOVA_KILLS=50, 200 in all.
storms! { killed_around_start_1 1  killed_around_start_2 2  killed_around_start_3 3  killed_around_start_4 4 }
