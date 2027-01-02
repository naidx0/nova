//! Ten threads in two projects that find, say, start, ask and answer at random while the host is killed. What came of it
//! is compared with a truth that is slow and simple: what each agent wrote down of what it did and heard.
//!
//! Another storm: `NOVA_SEED=7 cargo test -p nova-host --test tools_storm`.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_model::*;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};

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

/// What one call was meant to do.
#[derive(Debug)]
enum Meant {
    Say { to: ThingId },
    Start,
    Ask,
}

#[derive(Default)]
struct Truth {
    count: usize,
    meant: BTreeMap<String, Meant>,
}

const PROJECTS: [&str; 2] = ["A", "B"];

impl Truth {
    /// A word that is nowhere else, and says in which project it was said.
    fn token(&mut self, project: usize) -> String {
        self.count += 1;
        format!("tok{}{}x", PROJECTS[project], self.count)
    }

    /// Something for an agent to do. What it tells others to do is in it, two deep.
    fn script(&mut self, luck: &mut Luck, project: usize, near: &[(ThingId, usize)], deep: usize) -> String {
        let me = PROJECTS[project];
        let own: Vec<ThingId> = near.iter().filter(|(_, p)| *p == project).map(|(t, _)| *t).collect();
        let mut lines = vec![format!("say {}", self.token(project))];
        for _ in 0..1 + luck.to(3) {
            let token = self.token(project);
            lines.push(match luck.to(if deep > 0 { 8 } else { 4 }) {
                0 => format!("sleep {}", luck.to(60)),
                1 => format!("tool find {}", json!({"words": (["tok", "tokA", "tokB"][luck.to(3)]), "me": me})),
                2 => format!("tool find {}", json!({ "me": me })),
                3 => {
                    self.meant.insert(token.clone(), Meant::Ask);
                    format!("tool ask {}", json!({"question": token, "me": me}))
                }
                4 | 5 => {
                    let (to, wait) = (own[luck.to(own.len())], luck.to(3) == 0);
                    let words = format!("say {token}\n{}", self.script(luck, project, near, deep - 1));
                    self.meant.insert(token, Meant::Say { to });
                    let when = ["next", "next", "now"][luck.to(3)];
                    let to = tools::short(to.0);
                    format!("tool say {}", json!({"to": to, "words": words, "wait": wait, "when": when, "me": me}))
                }
                _ => {
                    let words = format!("say {token}\n{}", self.script(luck, project, near, deep - 1));
                    self.meant.insert(token.clone(), Meant::Start);
                    format!("tool start {}", json!({"words": words, "name": format!("H{token}"), "me": me}))
                }
            });
        }
        lines.join("\n")
    }
}

fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        // Inside JSON a new line is written as `\n`, and a helper is called after its token.
        .map(|w| w.find("tok").map_or(w, |at| &w[at..]))
        .filter(|w| w.starts_with("tok") && w.ends_with('x') && w.len() > 5)
}

fn open_asks(w: &Window) -> Vec<(ThingId, AskId)> {
    let all = w.items.keys().flat_map(|t| w.asks(*t).into_iter().map(|a| (*t, a)));
    all.filter(|(t, a)| a.state == AskState::Open && w.things.contains_key(t)).map(|(t, a)| (t, a.id)).collect()
}

/// Threads that agents started are looked at, too.
async fn look(w: &mut Window) {
    let new: Vec<ThingId> = w.things.keys().filter(|t| !w.items.contains_key(t)).copied().collect();
    for thing in new {
        w.look_at(thing).await;
    }
}

struct Answered {
    thing: ThingId,
    ask: AskId,
    act: ActId,
    words: String,
}

fn answer(w: &Window, luck: &mut Luck, answers: &mut Vec<Answered>) {
    let open = open_asks(w);
    if open.is_empty() {
        return;
    }
    let (thing, ask) = open[luck.to(open.len())];
    let (act, words) = (ActId::new(), format!("ans{}y", answers.len()));
    w.send(Up::Do(Do { id: act, act: Act::Answer { ask, answer: Answer::Words(words.clone()) } }));
    answers.push(Answered { thing, ask, act, words });
}

async fn storm(seed: u64) {
    let mut luck = Luck(seed);
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::quick(folder.path());
    let mut w = Window::open(folder.path());
    let mut near: Vec<(ThingId, usize)> = vec![];
    for (at, project) in PROJECTS.iter().enumerate() {
        let path = folder.path().join(project);
        std::fs::create_dir(&path).unwrap();
        let (workspace, name) = (WorkspaceId::new(), (*project).into());
        w.ok(Act::MakeWorkspace { id: workspace, name, folder: Some(path.display().to_string()) }).await;
        for n in 0..5 {
            let (id, kind) = (ThingId::new(), Kind::Thread { pick: Some(pick("fine")) });
            w.ok(Act::Make { id, workspace, kind, name: Some(format!("{project}{n}")) }).await;
            near.push((id, at));
        }
    }
    let mut truth = Truth::default();
    let mut stopped: BTreeSet<ThingId> = BTreeSet::new();
    let mut answers = vec![];
    let mut kills = 0;
    for _ in 0..70 {
        match luck.to(20) {
            0..9 => {
                let (thing, project) = near[luck.to(near.len())];
                let script = truth.script(&mut luck, project, &near, 2);
                w.send(Up::Do(Do { id: ActId::new(), act: say(thing, &script).1 }));
            }
            9..13 => answer(&w, &mut luck, &mut answers),
            13 => {
                let busy: Vec<ThingId> = w.things.keys().filter(|t| w.busy(**t)).copied().collect();
                if !busy.is_empty() {
                    let thing = busy[luck.to(busy.len())];
                    stopped.insert(thing);
                    w.send(Up::Do(Do { id: ActId::new(), act: Act::Stop { thing } }));
                }
            }
            14 | 15 => {
                kills += 1;
                host.kill_and_start();
            }
            _ => w.wait(luck.to(120) as u64).await,
        }
        look(&mut w).await;
    }
    // Now everybody comes to an end: each question gets its answer.
    // A busy computer is slow, but it goes on: only when nothing changes for so long will they never rest.
    let (mut quiet, last) = (tokio::time::Instant::now() + LONG_ENOUGH, tokio::time::Instant::now() + LONG_ENOUGH * 6);
    let mut seen = 0;
    loop {
        look(&mut w).await;
        for _ in 0..open_asks(&w).len() {
            answer(&w, &mut luck, &mut answers);
        }
        w.wait(100).await;
        if w.things.keys().all(|t| !w.busy(*t)) && open_asks(&w).is_empty() {
            // Really: the window is not away with an older picture, and nothing begins again a moment later. What it says
            // first goes out before it has asked for the news, the second time after that.
            for _ in 0..2 {
                w.ok(Act::Rename { id: near[0].0, name: "A0".into() }).await;
            }
            w.wait(700).await;
            look(&mut w).await;
            if w.things.keys().all(|t| !w.busy(*t)) {
                break;
            }
        }
        let left: Vec<_> = w.things.values().filter(|t| w.busy(t.id)).map(|t| (&t.name, &t.line, t.mark)).collect();
        let (away, here) = (w.byes, w.starts.len());
        if w.came != seen {
            (seen, quiet) = (w.came, tokio::time::Instant::now() + LONG_ENOUGH);
        }
        assert!(
            tokio::time::Instant::now() < quiet.min(last),
            "seed {seed}: these never rest, {kills} kills, the engine was there {here} times and away {away}: {left:#?}"
        );
    }
    compare(seed, &w, &truth, &told(folder.path()), &stopped, &answers);
    println!(
        "seed {seed}: {} sessions, {} calls meant, {} answers, {kills} kills, {} stops",
        w.things.len() - 1,
        truth.meant.len(),
        answers.len(),
        stopped.len()
    );
    host.kill();
    let file = rusqlite::Connection::open(folder.path().join("nova.db")).unwrap();
    let mut left = file.prepare("SELECT id, thing, upon, held, answer FROM waits").unwrap();
    let left = left.query_map([], |r| {
        Ok((
            r.get::<_, uuid::Uuid>(0)?,
            r.get::<_, uuid::Uuid>(1)?,
            r.get::<_, Option<uuid::Uuid>>(2)?,
            r.get::<_, bool>(3)?,
            r.get::<_, Option<String>>(4)?,
        ))
    });
    if let Some(it) = left.unwrap().next() {
        let it = it.unwrap();
        let all = |id| {
            (
                w.things.get(&ThingId(id)).map(|t| (&t.name, &t.line, t.mark)),
                w.all(ThingId(id)).map(|i| (i.id, i.n, i.run, i.at, &i.body)).collect::<Vec<_>>(),
            )
        };
        panic!("seed {seed}: somebody still waits: {it:?}\nWHO {:#?}\nUPON {:#?}", all(it.1), it.2.map(all));
    }
}

/// How many turns of this message ended for being silent, so that Nova gave it to its agent once more.
fn asked_again(w: &Window, thing: ThingId, token: &str) -> usize {
    let said = |it: &&Item| matches!(&it.body, Body::Said(s) if tokens(&s.text).next() == Some(token));
    let id = w.all(thing).find(said).map(|it| it.id);
    let silent = |it: &&Item| matches!(&it.body, Body::Ended(e) if e.goes_on == id && e.reason == Some(Reason::Silent));
    if id.is_none() { 0 } else { w.all(thing).filter(silent).count() }
}

fn compare(seed: u64, w: &Window, truth: &Truth, log: &[String], stopped: &BTreeSet<ThingId>, answers: &[Answered]) {
    // What agents heard: how often each message, by its first word.
    let mut heard: HashMap<&str, usize> = HashMap::new();
    // The same with Nova's words that it may not have reached them.
    let mut along: HashMap<&str, usize> = HashMap::new();
    // What calls gave back.
    let mut gave: HashMap<&str, (&str, bool)> = HashMap::new();
    let mut results = vec![];
    for line in log {
        if let Some(line) = line.strip_prefix("tool ") {
            let (said, given) = line.rsplit_once(" <= ").unwrap();
            let refused = said.split(' ').nth(1) == Some("refused");
            if said.starts_with("find") {
                // Nobody sees a word of the other project.
                let mine = if given.contains("\"me\":\"A\"") { "tokA" } else { "tokB" };
                let other = tokens(said).find(|t| !t.starts_with(mine));
                assert_eq!(other, None, "seed {seed}: seen from outside: {line}");
            } else if let Some(token) = tokens(given).min_by_key(|t| given.find(t)) {
                assert!(gave.insert(token, (said, refused)).is_none(), "seed {seed}: done twice: {line}");
            }
            results.push(said);
        } else if line.starts_with("say Nova ended in the middle of this") {
            // What was on its way as the engine ended goes along with these words of Nova.
            for own in line.split("it may not have reached you:").skip(1) {
                let own = own.split_once("\">").map_or(own, |(_, words)| words);
                if let Some(token) = tokens(own).next() {
                    *along.entry(token).or_default() += 1;
                }
            }
        } else if (line.starts_with("say ") || line.starts_with("steer ")) && !line.contains("What you waited for") {
            // What Nova has to say about the engine before stands behind it.
            let line = line.split(" /  / Nova ended").next().unwrap();
            let own = line.split_once("\">").map_or(line, |(_, words)| words);
            if let Some(token) = tokens(own).next() {
                *heard.entry(token).or_default() += 1;
            }
        }
    }
    let mut said: HashMap<&str, Vec<(ThingId, &Who, Sent)>> = HashMap::new();
    let mut waited: HashMap<ThingId, Vec<&str>> = HashMap::new();
    for item in w.items.values().flat_map(|all| all.values()) {
        if let Body::Said(s) = &item.body {
            if s.by == Who::Agent(item.thing) && s.text.starts_with("Nova ended in the middle") {
                // What was on its way goes along with it, and is counted by itself.
            } else if s.by == Who::Agent(item.thing) {
                waited.entry(item.thing).or_default().push(&s.text);
            } else if s.text.starts_with("You asked: ") {
                // An answer. It is counted below.
            } else if let Some(token) = tokens(&s.text).next() {
                said.entry(token).or_default().push((item.thing, &s.by, s.sent));
            }
        }
    }
    for (token, all) in &said {
        assert_eq!(all.len(), 1, "seed {seed}: {token} was said {all:?}");
        let [times, along] = [&heard, &along].map(|it| it.get(token).copied().unwrap_or_default());
        assert!(along <= 1, "seed {seed}: {token} went along {along} times");
        if all[0].2 == Sent::Taken && times + along == 0 {
            for l in log {
                if l.contains(*token) {
                    println!("LOG {l}");
                }
            }
            for i in w.all(all[0].0) {
                println!("ITEM {:?} {:?} {:?}", i.n, i.run, i.body);
            }
        }
        match all[0].2 {
            Sent::Taken if along == 1 => assert!(times <= 1, "seed {seed}: {token} was heard {times} times"),
            // On a busy computer one is silent for too long before it did anything. Nova asks it once more, and says so.
            Sent::Taken if times == 2 && asked_again(w, all[0].0, token) == 1 => {}
            Sent::Taken => assert_eq!(times, 1, "seed {seed}: {token} was taken"),
            Sent::Unsure => assert!(times <= 1, "seed {seed}: {token} is unsure, and was heard {times} times"),
            Sent::NotSent | Sent::TakenBack => assert_eq!(times + along, 0, "seed {seed}: {token} was not sent"),
            other => panic!("seed {seed}: {token} is still {other:?}"),
        }
    }
    let named = |name: String| w.things.values().filter(|t| t.name == name).collect::<Vec<_>>();
    for (token, meant) in &truth.meant {
        let (gave, there) = (gave.get(&**token), said.get(&**token).map(|all| &all[0]));
        let done = gave.is_some_and(|(_, refused)| !refused);
        match meant {
            Meant::Say { to } => {
                assert!(!done || there.is_some(), "seed {seed}: {token} was told and is not there: {gave:?}");
                let right = there.is_none_or(|(at, by, _)| at == to && matches!(by, Who::Agent(_)));
                assert!(right, "seed {seed}: {token} went wrong: {there:?}");
            }
            Meant::Start => {
                let all = named(format!("H{token}"));
                let times = all.len();
                assert!(times <= 1 && (!done || times == 1), "seed {seed}: {token} was started {times} times");
                let refused = gave.is_some_and(|(_, refused)| *refused);
                assert!(!refused || times == 0, "seed {seed}: {token} was refused and is there");
                let Some(helper) = all.first() else { continue };
                assert_eq!(there.map(|(at, ..)| *at), Some(helper.id), "seed {seed}: {token} lacks its first words");
                // Its boss hears of it once, unless the person stopped the boss.
                let boss = helper.from.unwrap();
                let title = format!("{} \"{}\" ", tools::short(helper.id.0), helper.name);
                let all: Vec<_> = waited.get(&boss).into_iter().flatten().filter(|t| t.contains(&title)).collect();
                // What another one found and tells it may name that helper too, in the middle of a line.
                let times = all.iter().flat_map(|t| t.lines()).filter(|l| l.starts_with(&title)).count();
                let ok = times == 1 || times == 0 && stopped.contains(&boss);
                assert!(ok, "seed {seed}: {token} came back {times} times: {all:#?}");
                let deep = std::iter::successors(Some(helper.id), |t| w.thing(*t).from).count();
                assert!(deep <= 4, "seed {seed}: {token} is {deep} deep");
            }
            Meant::Ask => {
                let all: Vec<&Ask> = w.items.keys().flat_map(|t| w.asks(*t)).filter(|a| a.text == **token).collect();
                let times = all.len();
                assert!(times <= 1 && (!done || times == 1), "seed {seed}: {token} was asked {times} times");
                assert!(all.iter().all(|a| a.state != AskState::Open), "seed {seed}: {token} is still open");
            }
        }
    }
    for Answered { thing, ask, act, words } in answers {
        let ok = w.done.iter().any(|(id, outcome)| id == act && *outcome == Outcome::Ok);
        let end = format!("My answer: {words}");
        // Each is the last line of its own message. Only the answers to what stood open over a break go together in one. What
        // Nova says again after an end, as it may not have reached the agent, is none of its own.
        let said = |i: &Item| match &i.body {
            Body::Said(s) if s.by != Who::Agent(i.thing) => s.text.lines().filter(|l| *l == end).count(),
            _ => 0,
        };
        let later = w.all(*thing).map(said).sum::<usize>();
        let end = format!("The person answers: {words}");
        let into = results.iter().filter(|said| said.ends_with(&end)).count();
        let right = later + into <= 1 && (ok || later + into == 0);
        assert!(right, "seed {seed}: {words} (taken: {ok}) came {later} and {into} times");
        // While another question of a turn that was cut off is open it waits, and goes along with what is said next.
        let mine = format!("My answer: {words}");
        let along =
            |l: &String| (l.starts_with("say ") || l.starts_with("steer ")) && l.split(" / ").any(|it| it == mine);
        if ok && later + into == 0 && !log.iter().any(along) {
            // Only when the turn that took it was cut off or stopped in that very moment.
            let mut after = w.all(*thing).skip_while(|i| i.id.0 != ask.0);
            let end = after.find_map(|i| if let Body::Ended(e) = &i.body { Some(&e.why) } else { None });
            let question =
                w.asks(*thing).into_iter().find(|a| a.id == *ask).map(|a| a.text.clone()).unwrap_or_default();
            let near: Vec<_> = log.iter().filter(|l| l.contains(&question)).collect();
            assert!(
                matches!(end, Some(Why::CutOff | Why::Stopped)),
                "seed {seed}: {words} is lost, {end:?}\n{near:#?}\n{:#?}",
                w.all(*thing).map(|i| (i.n, i.at, &i.body)).collect::<Vec<_>>()
            );
        }
    }
    for thing in w.things.keys() {
        w.assert_closed(*thing);
    }
}

fn seed() -> u64 {
    std::env::var("NOVA_SEED").ok().and_then(|seed| seed.parse().ok()).unwrap_or(1)
}

#[tokio::test]
async fn what_agents_do_with_each_other_happens_once_however_often_the_host_dies() {
    storm(seed()).await;
}

#[tokio::test]
async fn the_same_with_other_luck() {
    storm(seed() + 1000).await;
}
