//! Pull requests come, change and go, agents ask, rules change, two windows decide, answer, take back and write at the
//! same time, and the host is killed in between. What came of it is compared with a slow and simple truth: what GitHub
//! was told, what the presses were answered, and what stands there at the end.
//!
//! Four other storms: `NOVA_SEED=7 cargo nextest run -p nova-host decisions_storm`.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, File},
    path::Path,
};

struct Luck(u64);

impl Luck {
    fn to(&mut self, below: usize) -> usize {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % below as u64) as usize
    }
}

fn url(n: usize) -> String {
    format!("https://example.com/shop/pull/{n}")
}

fn pull(n: usize, sha: usize, good: bool) -> Value {
    let state = if good { "SUCCESS" } else { "FAILURE" };
    json!({
        "id": format!("PR_{n}"), "url": url(n), "title": format!("Pull {n} at {sha}"), "isDraft": false,
        "additions": 1, "deletions": 2, "headRefOid": format!("sha{sha}"), "mergeStateStatus": "CLEAN",
        "author": {"login": "somebody"},
        "repository": {"name": "shop", "nameWithOwner": "small/shop", "viewerPermission": "ADMIN",
            "viewerDefaultMergeMethod": "MERGE"},
        "latestOpinionatedReviews": {"nodes": []},
        "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": state,
            "contexts": {"nodes": [{"name": "test", "conclusion": state}]}}}}]}
    })
}

/// Changes GitHub, beside what the host does there at the same time.
fn github(folder: &Path, change: impl FnOnce(&mut Value)) -> Value {
    let lock = File::create(folder.join("gh.lock")).unwrap();
    lock.lock().unwrap();
    let mut all = fs::read(folder.join("gh.json")).map_or_else(
        |_| json!({"data": {"asked": {"nodes": []}, "mine": {"nodes": []}}}),
        |all| serde_json::from_slice(&all).unwrap(),
    );
    change(&mut all);
    fs::write(folder.join("gh.json.new"), all.to_string()).unwrap();
    fs::rename(folder.join("gh.json.new"), folder.join("gh.json")).unwrap();
    all
}

fn nodes<'a>(all: &'a mut Value, name: &str) -> &'a mut Vec<Value> {
    all["data"][name]["nodes"].as_array_mut().unwrap()
}

/// What the presses did, as their answers said.
#[derive(Default)]
struct Truth {
    /// Merges that counted, by what the card said: it names the pull request and its commits.
    merges: BTreeMap<String, usize>,
    /// Words that were accepted to go out.
    words: Vec<(DecisionId, String)>,
    /// Cards: what the person decided last. Nothing after they took it back.
    chosen: HashMap<DecisionId, Option<u32>>,
    /// Reviews that got new commits, and how they are called since. Who decides before the host has seen them decided
    /// about the old ones.
    moved: BTreeMap<DecisionId, String>,
    answers: HashMap<AskId, Answer>,
    again: BTreeSet<ThingId>,
}

impl Truth {
    fn decided(&mut self, it: &Decision, choice: u32, outcomes: &[Outcome]) {
        let count = outcomes.iter().filter(|o| **o == Outcome::Ok).count();
        assert!(count <= 1, "one card was decided twice: {it:?}");
        if count == 1 {
            self.chosen.insert(it.id, Some(choice));
            if self.moved.get(&it.id).is_some_and(|now| it.title.contains(now)) {
                self.moved.remove(&it.id);
            }
            if it.choices[choice as usize].label == "Merge" {
                *self.merges.entry(it.title.clone()).or_default() += 1;
            }
        }
    }
}

async fn storm(seed: u64, steps: usize) {
    let mut luck = Luck(seed);
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    github(at, |_| ());
    let mut host = Engine::start(at);
    let mut w = [Window::open(at), Window::open(at)];
    let (mut truth, mut count, mut words) = (Truth::default(), 0, 0);
    let mut threads = vec![];
    let mut rules: Vec<RuleId> = vec![];
    let mut kills = 0;
    for step in 0..steps {
        let (one, two) = (luck.to(2), luck.to(3) == 0);
        let open: Vec<Decision> =
            w[one].decisions.iter().filter(|d| d.state == Decided::Open && !d.busy).cloned().collect();
        match luck.to(20) {
            // GitHub goes on by itself.
            0..=3 => {
                count += 1;
                let (n, name, good) = (count, ["asked", "mine", "mine"][luck.to(3)], luck.to(3) > 0);
                github(at, |all| nodes(all, name).push(pull(n, n, good)));
            }
            4 => {
                count += 1;
                let (sha, name, pick, good) = (count, ["asked", "mine"][luck.to(2)], luck.to(99), luck.to(3) > 0);
                let mut moved = None;
                github(at, |all| {
                    let all = nodes(all, name);
                    if !all.is_empty() {
                        let n = pick % all.len();
                        let id: usize = all[n]["id"].as_str().unwrap()[3..].parse().unwrap();
                        all[n] = pull(id, sha, good);
                        moved = Some(id);
                    }
                });
                if let (Some(n), "asked") = (moved, name) {
                    let mark = |d: &&Decision| d.url.as_deref() == Some(&url(n)) && d.title.starts_with("Look at");
                    let now = format!("\"Pull {n} at {sha}\"");
                    truth.moved.extend(w[one].decisions.iter().find(mark).map(|d| (d.id, now)));
                }
            }
            5 => {
                let (name, pick) = (["asked", "mine"][luck.to(2)], luck.to(99));
                github(at, |all| {
                    let all = nodes(all, name);
                    if !all.is_empty() {
                        all.remove(pick % all.len());
                    }
                });
            }
            6 => {
                let does = ["", "", "no", "lost", "slow"][luck.to(5)];
                github(at, |all| all["does"] = does.into());
            }
            // The person decides, in one window or at the same moment in both.
            7..=10 if !open.is_empty() => {
                let it = &open[luck.to(open.len())];
                let may: Vec<u32> = (0..it.choices.len() as u32)
                    .filter(|n| !matches!(it.choices[*n as usize].does, Does::Open(_)))
                    .collect();
                if let Some(choice) = may.get(luck.to(may.len().max(1))).copied() {
                    let act = it.press(choice).unwrap();
                    let [a, b] = &mut w;
                    let outcomes = if two {
                        let (x, y) = tokio::join!(a.act(act.clone()), b.act(act));
                        vec![x, y]
                    } else {
                        vec![[a, b][one].act(act).await]
                    };
                    truth.decided(it, choice, &outcomes);
                }
            }
            11 | 12 => {
                let can: Vec<DecisionId> = w[one].decisions.iter().filter(|d| d.can_undo()).map(|d| d.id).collect();
                if !can.is_empty() {
                    let decision = can[luck.to(can.len())];
                    if w[one].act(Act::Undo { decision }).await == Outcome::Ok {
                        truth.chosen.insert(decision, None);
                    }
                }
            }
            13 => {
                let can: Vec<&Decision> = open.iter().filter(|d| d.replies).collect();
                if !can.is_empty() {
                    let decision = can[luck.to(can.len())].id;
                    words += 1;
                    let text = format!("words{words}y");
                    let act = Act::Control(DoControl::Reply { decision, text: text.clone() });
                    if w[one].act(act).await == Outcome::Ok {
                        truth.words.push((decision, text));
                    }
                }
            }
            // Agents ask, and are answered.
            14 if threads.len() < 8 => {
                let thing = w[0].thread().await;
                w[1].look_at(thing).await;
                w[0].say(thing, "choose Red, Green\nsay Went on").await;
                threads.push(thing);
            }
            15 | 16 => {
                let all = threads.iter().flat_map(|t| w[one].asks(*t));
                let all: Vec<AskId> = all.filter(|a| a.state == AskState::Open).map(|a| a.id).collect();
                if !all.is_empty() {
                    let (ask, picked) = (all[luck.to(all.len())], luck.to(2) as u32);
                    let act = |n: u32| Act::Answer { ask, answer: Answer::Picked(vec![n]) };
                    let [a, b] = &mut w;
                    let (x, y) = tokio::join!(a.act(act(picked)), b.act(act(1 - picked)));
                    assert!([&x, &y].iter().filter(|o| ***o == Outcome::Ok).count() <= 1, "one question, two answers");
                    for (outcome, n) in [(x, picked), (y, 1 - picked)] {
                        if outcome == Outcome::Ok {
                            truth.answers.insert(ask, Answer::Picked(vec![n]));
                        }
                    }
                }
            }
            17 => {
                if let Some(ask) = truth.answers.keys().min().copied()
                    && w[one].act(Act::Control(DoControl::AskAgain { ask })).await == Outcome::Ok
                {
                    truth.again.extend(threads.iter().find(|t| w[one].asks(**t).iter().any(|a| a.id == ask)));
                }
            }
            18 => {
                let all =
                    ["\"checks failed\" means \"leave it\"", "\"look at\" means \"not now\"", "Merge everything."];
                let text = all[luck.to(all.len())].into();
                let id = if rules.len() < 3 { RuleId::new() } else { rules[luck.to(rules.len())] };
                w[one].ok(Act::Control(DoControl::Rule { id, text })).await;
                if !rules.contains(&id) {
                    rules.push(id);
                }
            }
            19 if step % 2 == 0 => {
                host.kill_and_start();
                kills += 1;
            }
            _ => {}
        }
        for w in &mut w {
            w.wait([0, 5, 60][luck.to(3)]).await;
        }
    }

    // It gets quiet: everything answers again, and what is on its way arrives.
    let last = github(at, |all| all["does"] = "".into());
    for w in &mut w {
        w.until("nothing is on its way", |w| w.decisions.iter().all(|d| !d.busy)).await;
        // The host looks there several times in this while.
        w.wait(1_200).await;
        w.until("nothing works", |w| !w.things.values().any(|t| matches!(t.mark, Mark::Working { .. }))).await;
    }

    // Both windows have the same before them.
    let sorted = |w: &Window| {
        let mut all = w.decisions.clone();
        all.sort_by_key(|d| d.id);
        all
    };
    assert_eq!(sorted(&w[0]), sorted(&w[1]));
    let w = &w[0];

    // What went out went out once, and because of a press.
    let log = fs::read_to_string(at.join("gh.log")).unwrap_or_default();
    let mut merged: BTreeMap<&str, usize> = BTreeMap::new();
    for line in log.lines() {
        let parts: Vec<&str> = line.splitn(3, ' ').collect();
        if parts[0] == "merge" {
            *merged.entry(parts[1]).or_default() += 1;
        } else {
            let pressed = truth.words.iter().filter(|(_, text)| text == parts[2]).count();
            assert_eq!(pressed, 1, "nobody wrote this: {line}");
        }
    }
    // What stands at GitHub is the truth. The log is written after it, and who dies in between leaves no line.
    let there = github(at, |_| {});
    let states = there["states"].as_object().cloned().unwrap_or_default();
    for url in states.iter().filter(|(_, is)| *is == "MERGED").map(|(url, _)| url.as_str()) {
        merged.entry(url).or_insert(1);
    }
    for (url, times) in &merged {
        let number = url.rsplit('/').next().unwrap();
        let pressed: usize =
            truth.merges.iter().filter(|(t, _)| t.contains(&format!("\"Pull {number} at "))).map(|(_, n)| n).sum();
        assert!(*times == 1 && pressed >= 1, "{url} was merged {times} times after {pressed} presses");
    }
    for (_, text) in &truth.words {
        let comments = there["comments"].as_object().into_iter().flat_map(|all| all.values());
        let times = comments.flat_map(|all| all.as_array().unwrap()).filter(|it| it["body"] == **text).count();
        assert!(times <= 1, "{text} was sent {times} times");
        let told = w
            .decisions
            .iter()
            .any(|d| d.title == "Your words were not sent" && d.why.starts_with(&format!("{text}\n")));
        assert!(times == 1 || told, "{text} is lost and nobody was told");
    }

    // Everything that needs the person there stands here, or they or a rule of theirs decided it. Nothing else does.
    let mut now = last.clone();
    let mut stands = BTreeSet::new();
    for name in ["asked", "mine"] {
        for it in nodes(&mut now, name) {
            let (title, url) = (it["title"].as_str().unwrap(), it["url"].as_str().unwrap());
            if merged.contains_key(url) {
                continue;
            }
            let card = w.decisions.iter().find(|d| {
                d.title.contains(&format!("\"{title}\"")) && d.title.starts_with("Look at") == (name == "asked")
            });
            let card = card.unwrap_or_else(|| panic!("{title} is lost\n{:#?}", w.decisions));
            stands.insert(card.id);
            match (&card.state, truth.chosen.get(&card.id)) {
                (Decided::Open, None | Some(None)) => {}
                // It was refused there and came back, or there is something new to look at.
                (Decided::Open, Some(Some(_))) => {
                    // Words written on it afterwards take the place of why.
                    let wrote = truth.words.iter().any(|(id, _)| *id == card.id);
                    let why = !card.came.is_empty() || card.title.starts_with("Merge") && wrote;
                    assert!(why || truth.moved.contains_key(&card.id), "decided and not done: {card:?}");
                }
                (Decided::Chosen { choice, .. }, Some(Some(by))) => assert_eq!(choice, by),
                (Decided::Handled { how, undo: true, .. }, _) => {
                    assert!(how.starts_with("Leave it. Your rule"), "{how}");
                    assert!(name == "asked" || title.starts_with("Pull"), "{card:?}");
                }
                other => panic!("{title}: {other:?}"),
            }
        }
    }
    for it in w.decisions.iter().filter(|d| d.source == "github" && d.state == Decided::Open) {
        assert!(stands.contains(&it.id), "it is over there and still stands here: {it:?}");
    }

    // One answer for each question, and it is the one that was accepted.
    for thing in &threads {
        for ask in w.asks(*thing) {
            match (&ask.state, truth.answers.get(&ask.id)) {
                (AskState::Answered(is), Some(was)) => assert_eq!(is, was),
                (AskState::Answered(is), None) => panic!("nobody answered {is:?}"),
                (AskState::Open, None) => assert_eq!(w.things[thing].mark, Mark::Asks, "nobody sees this question"),
                (AskState::Open, Some(_)) => panic!("an answer is lost"),
                (AskState::Over, _) => {}
            }
        }
        // Work that was cut off stands before the person, unless they decided to leave it.
        if w.things[thing].mark == Mark::Stopped {
            let about = |d: &&Decision| d.source == "trouble" && d.about.is_some_and(|(about, _)| about == *thing);
            let card = w.decisions.iter().find(about);
            let known = card.is_some_and(|d| matches!(d.state, Decided::Open | Decided::Chosen { .. }));
            assert!(known, "{thing} stands still and nobody is told\n{:?}", w.ends(*thing));
        }
    }
    println!(
        "seed {seed}: {count} changes there, {} merged, {} written, {} decided, {} answered, {kills} kills",
        merged.len(),
        truth.words.len(),
        truth.chosen.len(),
        truth.answers.len(),
    );
}

/// Each is a test of its own, so that they run beside each other. `NOVA_SEED` puts another one in the place of all.
async fn whatever_happens(seed: u64) {
    let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse::<u64>().ok());
    let seed = number("NOVA_SEED").map_or(seed, |own| own * 4 + seed);
    println!("seed {seed}");
    storm(seed, number("NOVA_STEPS").unwrap_or(150) as usize).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_goes_out_twice_and_nothing_is_lost_1() {
    whatever_happens(1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_goes_out_twice_and_nothing_is_lost_2() {
    whatever_happens(2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_goes_out_twice_and_nothing_is_lost_3() {
    whatever_happens(3).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_goes_out_twice_and_nothing_is_lost_4() {
    whatever_happens(4).await;
}
