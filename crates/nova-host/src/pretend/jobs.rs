//! Two-machine scheduling policies for pretend workers. All edits come from the files and live board.
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

type Jobs = BTreeMap<u32, char>;

#[derive(Clone, Copy)]
enum Policy {
    Transfer,
    Swap,
    Either,
}

pub(super) fn steps(folder: &Path, act: &str, board: &Value) -> Vec<String> {
    let job = |entry: fs::DirEntry| {
        let weight = entry.file_name().to_str()?.strip_prefix("job")?.parse::<u32>().ok()?;
        let machine = match fs::read_to_string(entry.path()).ok()?.trim() {
            "a" => 'a',
            "b" => 'b',
            _ => return None,
        };
        (weight > 0).then_some((weight, machine))
    };
    let jobs = fs::read_dir(folder).into_iter().flatten().flatten().filter_map(job).collect();
    let loads = Loads::new(&jobs);
    let policy = match act {
        "job-options" => return vec![format!("tool board {}", json!({"finding":loads.offer()}))],
        "mixed-jobs" => Policy::Either,
        "swap-jobs" => Policy::Swap,
        "schedule-jobs" if board["members"][0]["part"] == "Improve" => Policy::Swap,
        _ => Policy::Transfer,
    };
    let advice = board["members"]
        .as_array()
        .filter(|_| board["left"].as_u64().is_some_and(|n| n > 1))
        .and_then(|members| members.iter().find_map(|m| m["finding"].as_str()?.strip_prefix(OFFERS)));
    loads.choose(policy, advice).into_iter().map(|(n, to)| format!("edit job{n} {to}")).collect()
}

const OFFERS: &str = "Possible transfers and swaps ";

struct Loads {
    from: char,
    heavy: u64,
    light: u64,
    changes: Vec<(u32, u32)>,
}

impl Loads {
    fn new(jobs: &Jobs) -> Self {
        let load = |side| jobs.iter().filter_map(|(&n, &s)| (s == side).then_some(u64::from(n))).sum::<u64>();
        let (a, b) = (load('a'), load('b'));
        let (from, heavy, light) = if a >= b { ('a', a, b) } else { ('b', b, a) };
        let away = jobs.iter().filter_map(|(&n, &side)| (side == from).then_some(n));
        let back = jobs.iter().filter_map(|(&n, &side)| (side != from).then_some(n));
        let changes = away.flat_map(|n| std::iter::once(0).chain(back.clone()).map(move |m| (n, m))).collect();
        Self { from, heavy, light, changes }
    }

    fn offer(&self) -> String {
        let choices = self.changes.iter().map(|(n, m)| format!("{n}/{m}")).collect::<Vec<_>>();
        format!("{OFFERS}{}", choices.join(" "))
    }

    fn choose(&self, policy: Policy, advice: Option<&str>) -> Vec<(u32, char)> {
        // A transfer is a swap with zero work coming back. Accept only proposals valid for this copy.
        let next: Vec<_> = advice
            .into_iter()
            .flat_map(str::split_whitespace)
            .filter_map(|pair| {
                let (n, m) = pair.split_once('/')?;
                let step = (n.parse().ok()?, m.parse().ok()?);
                self.changes.contains(&step).then_some(step)
            })
            .collect();
        let allowed = |&(_, m): &(u32, u32)| match policy {
            Policy::Transfer => m == 0,
            Policy::Swap => m != 0,
            Policy::Either => true,
        };
        let rank = |&(n, m): &(u32, u32)| {
            let a = self.heavy - u64::from(n) + u64::from(m);
            let b = self.light - u64::from(m) + u64::from(n);
            let now = a.max(b);
            let mut later = now;
            // A teammate can follow only a better result, using jobs this step did not move.
            if now < self.heavy {
                for &(x, y) in &next {
                    if x != n && (y == 0 || y != m) {
                        let (x, y) = (u64::from(x), u64::from(y));
                        later = later.min((a - x + y).max(b - y + x));
                    }
                }
            }
            (later, now, m != 0, n, m)
        };
        let to = if self.from == 'a' { 'b' } else { 'a' };
        match self.changes.iter().copied().filter(allowed).min_by_key(rank) {
            Some((n, 0)) => vec![(n, to)],
            Some((n, m)) => vec![(n, to), (m, self.from)],
            None => vec![],
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy)]
enum NextCopy {
    Own,
    Start,
    Best,
}

#[cfg(test)]
fn coverage(weights: &[u32], policies: &[(Policy, Policy, bool, NextCopy)]) -> (u32, Vec<u32>) {
    // Independently sum the resulting machine loads, including the starting state as a candidate.
    fn score(jobs: &Jobs) -> u32 {
        let mut loads = [0, 0];
        for (&n, &side) in jobs {
            loads[usize::from(side == 'b')] += n;
        }
        loads[0].max(loads[1])
    }
    let target = weights.iter().sum::<u32>() / 2;
    let mut starts = 0;
    let mut solved = vec![0; policies.len()];
    for bits in 0..(1 << weights.len()) {
        let start: Jobs =
            weights.iter().enumerate().map(|(i, &n)| (n, if bits & (1 << i) == 0 { 'a' } else { 'b' })).collect();
        if score(&start) == target {
            continue;
        }
        starts += 1;
        let loads = Loads::new(&start);
        let offer = loads.offer();
        assert!(offer.len() <= 200);
        for (i, &(first, second, advice, from)) in policies.iter().enumerate() {
            let mut next = start.clone();
            let hint = offer.strip_prefix(OFFERS).filter(|_| advice);
            next.extend(loads.choose(first, hint));
            // A solo continues in its own copy, even after a worse step. Only a teammate asks for the winner.
            let mut last = match from {
                NextCopy::Own => next.clone(),
                NextCopy::Best if score(&next) < score(&start) => next.clone(),
                NextCopy::Start | NextCopy::Best => start.clone(),
            };
            last.extend(Loads::new(&last).choose(second, None));
            solved[i] += u32::from(score(&next).min(score(&last)) == target);
        }
    }
    (starts, solved)
}

#[test]
fn swarm_job_strategies_over_every_initial_assignment() {
    use Policy::{Swap, Transfer};
    let policies = [
        (Transfer, Transfer, false, NextCopy::Best),
        (Swap, Swap, false, NextCopy::Best),
        (Transfer, Swap, false, NextCopy::Start),
        (Transfer, Swap, false, NextCopy::Best),
    ];
    let (starts, solved) = coverage(&[2, 3, 4, 5, 6, 8], &policies);
    assert_eq!(starts, 60);
    assert_eq!(solved, [30, 46, 42, 58]);
    eprintln!("solved out of {starts} starts, movers / swappers / independent / sharing: {solved:?}");
}

#[test]
fn swarm_render_strategies_over_every_initial_assignment() {
    use Policy::{Either, Swap, Transfer};
    let policies = [
        (Transfer, Transfer, false, NextCopy::Best),
        (Swap, Swap, false, NextCopy::Best),
        (Transfer, Swap, false, NextCopy::Best),
        (Swap, Transfer, false, NextCopy::Best),
        (Either, Either, false, NextCopy::Best),
        (Either, Either, true, NextCopy::Start),
        (Either, Either, true, NextCopy::Best),
        (Transfer, Transfer, false, NextCopy::Own),
        (Swap, Swap, false, NextCopy::Own),
        (Transfer, Swap, false, NextCopy::Own),
        (Swap, Transfer, false, NextCopy::Own),
        (Either, Either, false, NextCopy::Own),
        (Either, Either, true, NextCopy::Own),
    ];
    let weights: Vec<_> = (1..=8).map(|side| side * side).collect();
    let (starts, solved) = coverage(&weights, &policies);
    assert_eq!(starts, 254);
    assert_eq!(solved, [44, 44, 52, 74, 104, 48, 180, 44, 44, 52, 74, 106, 182]);
    eprintln!("render hits in {starts} starts, seven pairs then six solos ending with greedy and planning: {solved:?}");
}
