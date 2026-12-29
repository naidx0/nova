//! Made-up talks are held once more, and before each message it is asked what the box would have offered: `habits/README.md`.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use crate::world;
use nova_desk::*;
use nova_model::*;
use world::*;

const SEEN: &str = include_str!("habits/seen.txt");
const ASIDE: &str = include_str!("habits/aside.txt");
/// Written after the way was fixed. The README says how often its sums were seen.
const LAST: &str = include_str!("habits/last.txt");
const DAY: Ms = 24 * 3_600_000;

#[derive(Default)]
struct Turn {
    says: String,
    pasted: bool,
    answer: String,
    was: Vec<String>,
    guess: Option<String>,
}

struct Talk {
    day: Ms,
    project: String,
    agent: String,
    turns: Vec<Turn>,
}

/// Of each person all talks, one after the other.
fn read(all: &str) -> Vec<(String, Vec<Talk>)> {
    let mut out: Vec<(String, Vec<Talk>)> = vec![];
    let mut answers = false;
    for line in all.lines().filter(|it| !it.is_empty()) {
        if let Some(name) = line.strip_prefix("## ") {
            out.push((name.into(), vec![]));
            continue;
        }
        let talks = &mut out.last_mut().unwrap().1;
        if let Some(head) = line.strip_prefix("@ ") {
            let mut head = head.split(' ');
            talks.push(Talk {
                day: head.next().unwrap().parse().unwrap(),
                project: head.next().unwrap().into(),
                agent: head.next().unwrap().into(),
                turns: vec![],
            });
            continue;
        }
        let turns = &mut talks.last_mut().unwrap().turns;
        let sign = line.split_at_checked(2).filter(|it| matches!(it.0, "> " | "< " | "* " | "~ "));
        match (sign, turns.last_mut()) {
            (Some(("> ", says)), _) => {
                let own = says.trim_start_matches("+ pasted");
                turns.push(Turn { says: own.trim().into(), pasted: own != says, ..Turn::default() });
                answers = false;
            }
            (Some(("< ", answer)), Some(turn)) => (turn.answer, answers) = (answer.into(), true),
            (Some(("* ", was)), Some(turn)) => turn.was = was.split(' ').map(Into::into).collect(),
            (Some(("~ ", guess)), Some(turn)) => turn.guess = Some(guess.into()),
            (_, Some(turn)) => {
                let to = if answers { &mut turn.answer } else { &mut turn.says };
                *to = format!("{to}\n{line}").trim().into();
            }
            _ => panic!("{line:?} belongs to nothing"),
        }
    }
    out
}

/// What the program did and how the turn ended, as the engine keeps it.
fn happened(it: &Turn, agent: &str) -> Vec<Body> {
    let has = |what: &str| it.was.iter().any(|was| was == what);
    let call = |tool, target: &str, state, changes| {
        Body::Call(Call { tool, target: target.into(), state, changes, took: Some(900), ..Call::default() })
    };
    let mut all = vec![];
    if has("files") {
        all.push(call(Tool::Write, "src/part.rs", CallState::Done, Some(Changes { files: 1, added: 12, removed: 3 })));
    }
    if has("red") || has("green") {
        all.push(call(Tool::Run, "npm test", if has("red") { CallState::Failed } else { CallState::Done }, None));
    }
    if has("failed") {
        all.push(call(Tool::Run, "npm run build", CallState::Failed, None));
    }
    if has("pr") {
        all.push(call(Tool::Run, "gh pr create --fill", CallState::Done, None));
    }
    all.push(Body::Words { text: it.answer.clone(), done: true });
    let why = match () {
        () if has("limit") => Why::Limit { until: None },
        () if has("stopped") => Why::Stopped,
        () => Why::Done,
    };
    let offers = it.guess.clone().filter(|_| agent == "claude");
    all.push(Body::Ended(Ended { why, took: 9_000, agent: agent.into(), offers, ..Ended::default() }));
    all
}

fn plain(text: &str) -> Vec<String> {
    let bare = |it: &str| it.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    text.split_whitespace().map(bare).filter(|it| !it.is_empty()).collect()
}

/// The same words, or the same first three.
fn is_that(offer: &str, says: &str) -> bool {
    let (offer, says) = (plain(offer), plain(says));
    offer == says || offer.len() >= 3 && says.len() >= 3 && offer[..3] == says[..3]
}

#[derive(Default, Debug)]
struct Count {
    /// Messages behind an answer: only there something could be offered.
    asked: usize,
    shown: usize,
    right: usize,
    /// Letters of all messages, and how many keys were needed with everything that was offered and right.
    letters: usize,
    keys: usize,
    /// How often words were offered behind the caret, and how often they were what came.
    words: usize,
    words_right: usize,
}

impl Count {
    fn says(&self) -> String {
        let of = |n: usize, all: usize| 100.0 * n as f64 / all.max(1) as f64;
        format!(
            "next: shown {} of {} ({:.0}%), right {} of the shown ({:.0}%), of all {:.0}%; words: right {} of {} ({:.0}%); keys {} for {} letters, {:.1}% saved",
            self.shown,
            self.asked,
            of(self.shown, self.asked),
            self.right,
            of(self.right, self.shown),
            of(self.right, self.asked),
            self.words_right,
            self.words,
            of(self.words_right, self.words),
            self.keys,
            self.letters,
            100.0 - of(self.keys, self.letters),
        )
    }

    fn add(&mut self, it: &Self) {
        self.asked += it.asked;
        self.shown += it.shown;
        self.right += it.right;
        self.letters += it.letters;
        self.keys += it.keys;
        self.words += it.words;
        self.words_right += it.words_right;
    }
}

/// Somebody types this and takes with Tab whatever is right.
fn types(near: &Near, says: &str, count: &mut Count) {
    let mut has = String::new();
    let mut last = None;
    while has.len() < says.len() {
        if let Some(hint) = near.hint(&has, has.len()).filter(|it| it.rest.is_some()) {
            let mut then = has.clone();
            then.replace_range(hint.over.clone(), &hint.word);
            // The same words stay while one types through them.
            let anew = last.as_ref() != Some(&then);
            let right = says.starts_with(&then) && says[then.len()..].starts_with(|c: char| !c.is_alphanumeric())
                || says == then;
            count.words += usize::from(anew);
            if right {
                count.words_right += usize::from(anew);
                count.keys += 1;
                has = then;
                if says[has.len()..].starts_with(' ') {
                    has.push(' ');
                }
                last = None;
                continue;
            }
            last = Some(then);
        }
        has.extend(says[has.len()..].chars().next());
        count.keys += 1;
    }
}

fn holds(talks: &[Talk], mut each: impl FnMut(&Talk, &Turn, Option<&str>, bool)) -> Count {
    let mut c = Engine::new("PC", 7);
    (c.calm, c.part) = (true, 1000);
    let mut w = (App::new(1, 1), vec![c], Rng(1));
    w.0.settle(&mut w.1, &mut w.2);
    let (mut count, mut places, begins) = (Count::default(), BTreeMap::new(), w.0.now);
    for talk in talks {
        w.0.now = w.0.now.max(begins + talk.day * DAY);
        let space = *places.entry(&talk.project).or_insert_with(|| w.1[0].space(&talk.project));
        let id = w.1[0].thread(space, "A talk");
        w.0.settle(&mut w.1, &mut w.2);
        w.0.desk.go(View::Thing(id));
        let pick = Pick { agent: talk.agent.clone(), model: None, effort: None };
        w.0.desk.pick(id, pick);
        w.0.settle(&mut w.1, &mut w.2);
        for (n, turn) in talk.turns.iter().enumerate() {
            let offer = w.0.desk.next(id).map(|it| it.1);
            let right = offer.as_ref().is_some_and(|it| is_that(it, &turn.says));
            each(talk, turn, offer.as_deref(), right);
            count.asked += usize::from(n > 0);
            count.shown += usize::from(offer.is_some());
            count.right += usize::from(right);
            count.letters += turn.says.chars().count();
            if offer.is_some_and(|it| plain(&it) == plain(&turn.says)) {
                count.keys += 1;
            } else {
                let mut near = Near::default();
                near.read(&w.0.desk, id);
                types(&near, &turn.says, &mut count);
            }
            if turn.pasted {
                w.0.desk.typed(id, &turn.says);
            } else {
                w.0.desk.typed_by_hand(id, &turn.says);
            }
            w.0.desk.send(id, None);
            w.0.settle(&mut w.1, &mut w.2);
            for body in happened(turn, &talk.agent) {
                w.1[0].add(id, body);
            }
            w.0.now += 60_000;
            w.0.settle(&mut w.1, &mut w.2);
        }
    }
    count
}

#[test]
fn the_talks_are_read_as_they_are_written() {
    let all: Vec<_> = [read(SEEN), read(ASIDE), read(LAST)].into_iter().flatten().collect();
    let names: Vec<_> = all.iter().map(|it| it.0.as_str()).collect();
    assert_eq!(names, ["mara", "jonas", "lin", "kofi", "petra", "noor", "ute", "sam"]);
    let agents: std::collections::BTreeSet<_> = all.iter().flat_map(|it| &it.1).map(|it| it.agent.as_str()).collect();
    assert_eq!(agents.into_iter().collect::<Vec<_>>(), ["antigravity", "claude", "codex", "devin", "grok", "omp"]);
    let turns = || all.iter().flat_map(|it| &it.1).flat_map(|it| &it.turns);
    assert!(turns().all(|it| !it.says.is_empty() && !it.answer.is_empty()));
    assert!(turns().any(|it| it.says.contains("TypeError") && it.says.contains("at Cart")), "what was pasted is whole");
}

/// `NOVA_PICTURES=<folder>`: the numbers go there. Of those aside and of the last ones only the sums.
#[test]
#[ignore = "a measurement"]
fn how_often_the_box_offers_what_is_said() {
    let mut out = String::new();
    for (what, all) in [("seen", SEEN), ("aside", ASIDE), ("last", LAST)] {
        let mut sum = Count::default();
        for (name, talks) in read(all) {
            let one = holds(&talks, |_, turn, offer, right| {
                if let Some(offer) = offer.filter(|_| what == "seen") {
                    out += &format!("    {} {offer:?} for {:?}\n", if right { "yes" } else { "no " }, turn.says);
                }
            });
            out += &format!("{what} {name}: {}\n", one.says());
            sum.add(&one);
        }
        out += &format!("{what} ALL: {}\n\n", sum.says());
    }
    eprintln!("{out}");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        std::fs::write(std::path::Path::new(&folder).join("habits.txt"), out).unwrap();
    }
}
