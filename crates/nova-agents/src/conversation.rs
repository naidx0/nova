//! What Antigravity keeps of one conversation: a database with a blob for each answer and each step, in the way of protocol
//! buffers and without a word on what stands where. Which number is what is known from others who read it: T3 Code
//! (`antigravityUsageReader.ts`) and ccusage.

use crate::{Said, Talk};
use nova_model::{
    Ms,
    health::{Tokens, Untold},
};
use std::collections::HashMap;

/// Its own numbers for the models, for an answer that says no name, or only what the model was there for. By T3 Code.
const MODELS: [(&[u64], &str); 39] = [
    (&[246], "gemini-2.5-pro"),
    (&[312], "gemini-2.5-flash"),
    (&[313, 329], "gemini-2.5-flash-thinking"),
    (&[330], "gemini-2.5-flash-lite"),
    (&[281, 282], "claude-sonnet-4"),
    (&[290, 291], "claude-opus-4"),
    (&[333, 334], "claude-sonnet-4-5"),
    (&[340, 341], "claude-haiku-4-5"),
    (&[342], "gpt-oss-120b-medium"),
    (&[1026], "claude-opus-4-6"),
    (&[1035], "claude-sonnet-4-6"),
    (&[1016, 1036, 1037], "gemini-3.1-pro"),
    (&[1018, 1084, 1047], "gemini-3-flash-preview"),
    (&[1020], "gemini-3.5-flash-medium"),
    (&[1021], "gemini-3.1-flash-image"),
    (&[1050], "gemini-3.1-flash-lite"),
    (&[1071], "gemini-3.6-flash-high"),
    (&[1072], "gemini-3.6-flash-medium"),
    (&[1073], "gemini-3.6-flash-low"),
    (&[1132, 1133], "gemini-3.5-flash-high"),
    (&[1187], "gemini-3.5-flash-extra-low"),
    (&[1196, 1266], "gemini-3.6-flash"),
    (&[1298], "gemini-3.7-flash-high"),
    (&[1299], "gemini-3.7-flash-medium"),
    (&[1300], "gemini-3.7-flash-low"),
    (&[1301], "gemini-3.7-flash-tiered"),
    (&[1318], "gemini-3.8-flash-high"),
    (&[1319], "gemini-3.8-flash-medium"),
    (&[1320], "gemini-3.8-flash-low"),
    (&[1322], "gemini-3.8-flash-tiered"),
    (&[1402], "claude-opus-5-5"),
    (&[1417, 1418, 1419], "gemini-4-argon"),
    (&[1427, 1437], "gemini-4-carbon"),
    (&[1525, 1526, 1527], "gemini-4-hydrogen"),
    (&[1532, 1533], "gemini-4-neon"),
    (&[1537], "gemini-pro-orchestrator-neon"),
    (&[1667], "gemini-pro-orchestrator"),
    (&[1669], "gemini-4-hydrogen-orchestrator"),
    (&[1681], "gemini-pro-orchestrator-argon"),
];

/// Whether the name says which model that is.
fn says_which(name: &str) -> bool {
    let begins =
        |maker: &str| name.strip_prefix(maker).is_some_and(|it| it.starts_with(|it: char| it.is_ascii_digit()));
    let shared = matches!(name.strip_prefix("gemini-3-flash-"), Some("a" | "b" | "agent" | "agent-a" | "agent-b"));
    name.starts_with("gpt-")
        || !shared && ["gemini-", "claude-sonnet-", "claude-opus-", "claude-haiku-"].into_iter().any(begins)
}

/// How a model is called whose price it is. Behind the name it says how much it is to think and what for, and some have a name
/// of their own there. By T3 Code (`antigravityUsageReader.ts`).
pub(crate) fn priced_as(model: &str) -> &str {
    const HOW: [&str; 11] = [
        "-extra-low",
        "-low",
        "-medium",
        "-high",
        "-tiered",
        "-control",
        "-thinking",
        "-agent",
        "-orchestrator",
        "-trial",
        "-n",
    ];
    match model {
        "gemini-3-flash-a" | "gemini-3-flash-b" | "gemini-3-flash-agent" => return "gemini-3.5-flash",
        "gemini-3-flash-agent-a" | "gemini-3-flash-agent-b" => return "gemini-3.5-flash",
        "gemini-3.7-flash-safety-le" => return "gemini-3.7-flash",
        "gemini-pro-orchestrator-neon" => return "gemini-4-neon",
        "gemini-pro-orchestrator-argon" | "gemini-pro-orchestrator-g1-pro" => return "gemini-4-argon",
        "gemini-pro-orchestrator" => return "gemini-4-carbon",
        _ => {}
    }
    let short = ["-b", "-h"].iter().filter(|_| model.starts_with("gemini-")).find_map(|it| model.strip_suffix(it));
    match short.or_else(|| HOW.iter().find_map(|it| model.strip_suffix(it))).unwrap_or(model) {
        "gemini-3-flash" => "gemini-3-flash-preview",
        it => it,
    }
}

/// One answer as it is told in one or more places, each with its own names for it.
#[derive(Clone, Default)]
struct Told {
    names: Vec<String>,
    model: String,
    /// The number of the model.
    of: u64,
    at: Option<Ms>,
    tokens: Tokens,
}

#[derive(Default)]
pub struct Conversation {
    began: Option<Ms>,
    told: Vec<Told>,
    models: HashMap<u64, String>,
}

impl Conversation {
    /// Its tables, and what is read of each.
    pub const TABLES: [(&'static str, &'static str); 3] = [
        ("trajectory_metadata_blob", "SELECT data FROM trajectory_metadata_blob"),
        ("steps", "SELECT metadata FROM steps WHERE metadata IS NOT NULL ORDER BY rowid"),
        ("gen_metadata", "SELECT data FROM gen_metadata ORDER BY rowid"),
    ];

    /// A row of one of `TABLES`. One that is written in another way says nothing.
    pub fn row(&mut self, table: usize, blob: &[u8]) {
        _ = self.reads(table, blob);
    }

    fn reads(&mut self, table: usize, blob: &[u8]) -> Option<()> {
        let all = Fields::of(blob)?;
        if table == 0 {
            self.began = self.began.or(all.within(2)?.when());
            return Some(());
        }
        let step = table == 1;
        let data = if step { all } else { all.within(1)? };
        // Most steps say no name of a model, only its number beside what they used.
        let model = if step { data.within(24).unwrap_or_default() } else { data.clone() };
        let (name, label) = if step { (12, 8) } else { (19, 21) };
        let names = [model.text(name), model.text(label)];
        let any = || names.iter().find(|it| !it.is_empty() && !it.starts_with("model_"));
        let said = names.iter().find(|it| says_which(it)).or_else(any).cloned().unwrap_or_default();
        let number = model.number(if step { 1 } else { 3 });
        let at = if step {
            let when = |n| data.within(n).and_then(|it| it.when());
            when(8).or(when(1))
        } else {
            data.within(9).and_then(|it| it.within(4)?.when())
        };
        let once = data.bytes(if step { 9 } else { 4 }).into_iter();
        // It asked again, perhaps another model.
        let again = data.all(if step { 28 } else { 17 }).filter_map(|it| Fields::of(it)?.bytes(2));
        for usage in once.chain(again).filter_map(Fields::of) {
            let of = Some(usage.number(1)).filter(|it| *it > 0).unwrap_or(number);
            let model = if number == 0 || of == number { said.clone() } else { String::new() };
            if of > 0 && says_which(&model) {
                self.models.entry(of).or_insert_with(|| model.clone());
            }
            let names = [11, 12, 7].map(|n| usage.text(n)).into_iter().filter(|it| !it.is_empty()).collect();
            let written = usage.number(3).max(usage.number(9) + usage.number(10));
            let tokens = Tokens {
                input: usage.number(2),
                kept: usage.number(4),
                hour: 0,
                cached: usage.number(5),
                wrote: written,
                thought: usage.number(9).min(written),
                // What is none is not written there.
                untold: Untold::default(),
            };
            self.told.push(Told { names, model, of, at, tokens });
        }
        Some(())
    }

    /// Every answer once, with the most that was told of it. `changed` is when, where nothing says it.
    pub fn ends(self, talk: &mut Talk, changed: Ms, says: &mut dyn FnMut(&Talk, Said)) {
        let mut all: Vec<Told> = vec![];
        let mut known: HashMap<String, usize> = HashMap::new();
        for it in self.told {
            let mut at = it.names.iter().filter_map(|name| known.get(name)).copied().min();
            let place = *at.get_or_insert_with(|| {
                all.push(Told::default());
                all.len() - 1
            });
            // Two that seemed to be different ones are the same, as this one says.
            let same: Vec<_> =
                it.names.iter().filter_map(|name| known.get(name).copied()).filter(|n| *n != place).collect();
            for n in same {
                let other = std::mem::take(&mut all[n]);
                other.names.iter().for_each(|name| _ = known.insert(name.clone(), place));
                all[place].takes(other);
            }
            it.names.iter().for_each(|name| _ = known.insert(name.clone(), place));
            all[place].takes(it);
        }
        for (n, it) in all.into_iter().enumerate().filter(|(_, it)| it.tokens != Tokens::default()) {
            let name = it.names.into_iter().next().unwrap_or_else(|| format!("{} {n}", talk.session));
            let known = || MODELS.iter().find(|(all, _)| all.contains(&it.of)).map(|it| it.1.to_owned());
            let learned = || self.models.get(&it.of).cloned().or_else(known);
            talk.model = if says_which(&it.model) { it.model } else { learned().unwrap_or(it.model) };
            let at = it.at.or(self.began).unwrap_or(changed);
            says(talk, Said { name, at, tokens: it.tokens, speed: 0, cost: None });
        }
    }
}

impl Told {
    fn takes(&mut self, it: Self) {
        self.names.extend(it.names);
        let better = !says_which(&self.model) && (says_which(&it.model) || self.model.is_empty());
        if better && !it.model.is_empty() {
            (self.model, self.of) = (it.model, it.of);
        } else if self.of == 0 {
            self.of = it.of;
        }
        self.at = self.at.into_iter().chain(it.at).min();
        self.tokens.each(it.tokens, u64::max);
    }
}

/// One message: its numbers and its bytes, each by the number of its field.
#[derive(Clone, Default)]
struct Fields<'a>(Vec<(u64, Is<'a>)>);

#[derive(Clone, Copy)]
enum Is<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

impl<'a> Fields<'a> {
    fn of(mut left: &'a [u8]) -> Option<Self> {
        let mut all = vec![];
        while !left.is_empty() {
            let tag = number(&mut left)?;
            let is = match tag & 7 {
                0 => Is::Number(number(&mut left)?),
                1 | 5 => {
                    left = left.get(if tag & 7 == 1 { 8 } else { 4 }..)?;
                    continue;
                }
                2 => {
                    let long = usize::try_from(number(&mut left)?).ok()?;
                    let (its, more) = left.split_at_checked(long)?;
                    left = more;
                    Is::Bytes(its)
                }
                _ => return None,
            };
            all.push((tag >> 3, is));
        }
        Some(Self(all))
    }

    fn all(&self, n: u64) -> impl Iterator<Item = &'a [u8]> {
        self.0
            .iter()
            .filter_map(move |(of, is)| if let (true, Is::Bytes(it)) = (*of == n, is) { Some(*it) } else { None })
    }

    fn bytes(&self, n: u64) -> Option<&'a [u8]> {
        self.all(n).next()
    }

    fn within(&self, n: u64) -> Option<Self> {
        Self::of(self.bytes(n)?)
    }

    fn number(&self, n: u64) -> u64 {
        let its = |(of, is): &(u64, Is)| if let (true, Is::Number(it)) = (*of == n, is) { Some(*it) } else { None };
        self.0.iter().find_map(its).unwrap_or(0)
    }

    fn text(&self, n: u64) -> String {
        self.bytes(n).map_or(String::new(), |it| String::from_utf8_lossy(it).trim().to_owned())
    }

    /// Seconds, and billionths of one.
    fn when(&self) -> Option<Ms> {
        let seconds = Ms::try_from(self.number(1)).ok().filter(|it| *it > 0)?;
        Some(seconds.checked_mul(1_000)? + (self.number(2) / 1_000_000) as Ms)
    }
}

/// Seven bits in each byte, the last ones first.
fn number(left: &mut &[u8]) -> Option<u64> {
    let mut all = 0;
    for n in 0..10 {
        let (byte, more) = left.split_first()?;
        *left = more;
        all |= u64::from(byte & 127) << (7 * n);
        if *byte < 128 {
            return Some(all);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn puts(n: u64, wire: u64, value: u64) -> Vec<u8> {
        let mut out = vec![];
        for mut it in [n << 3 | wire, value] {
            while it > 127 {
                out.push(it as u8 | 128);
                it >>= 7;
            }
            out.push(it as u8);
        }
        out
    }

    fn holds(n: u64, its: &[u8]) -> Vec<u8> {
        [puts(n, 2, its.len() as u64), its.to_vec()].concat()
    }

    fn usage(names: &[(u64, &str)], [input, stored, written, cached]: [u64; 4]) -> Vec<u8> {
        let mut all: Vec<_> = names.iter().flat_map(|(n, name)| holds(*n, name.as_bytes())).collect();
        for (n, it) in [(1, 1532), (2, input), (4, stored), (3, written), (5, cached)] {
            all.extend(puts(n, 0, it));
        }
        all
    }

    #[test]
    fn an_answer_that_is_told_in_two_places_counts_once() {
        let mut all = Conversation::default();
        all.row(0, &holds(2, &puts(1, 0, 1_798_365_600)));
        let step = |usage: Vec<u8>| {
            [holds(9, &usage), holds(24, &puts(1, 0, 1532)), holds(8, &puts(1, 0, 1_798_365_700))].concat()
        };
        let answer =
            |usage: Vec<u8>| holds(1, &[holds(4, &usage), puts(3, 0, 1532), holds(19, b"gemini-4-neon")].concat());
        all.row(1, &step(usage(&[(11, "a"), (7, "b")], [10, 2, 30, 900])));
        all.row(1, &step(usage(&[(12, "c")], [1, 0, 1, 0])));
        // This one says that the first two are one.
        all.row(2, &answer(usage(&[(7, "b"), (12, "c")], [10, 2, 35, 900])));
        all.row(2, &answer(usage(&[(11, "d")], [5, 0, 5, 0])));
        all.row(2, b"\xff\xff broken");
        let (mut talk, mut said) = (Talk { session: "s".into(), ..Talk::default() }, vec![]);
        all.ends(&mut talk, 7, &mut |talk, it| {
            said.push((it.name, talk.model.clone(), it.tokens.fresh(), it.tokens.cached, it.at))
        });
        let model = || "gemini-4-neon".to_owned();
        assert_eq!(
            said,
            [("a".into(), model(), 47, 900, 1_798_365_700_000), ("d".into(), model(), 10, 0, 1_798_365_600_000)]
        );

        // What it was there for is no name of a model. Its number is.
        let mut all = Conversation::default();
        for (name, number) in [("x", 1318), ("y", 7)] {
            let usage = [holds(7, name.as_bytes()), puts(2, 0, 1)].concat();
            all.row(2, &holds(1, &[holds(4, &usage), puts(3, 0, number), holds(19, b"gemini-flash-worker")].concat()));
        }
        // A step that makes its memory shorter stands only there, with a number and no name, and is told twice.
        for number in [puts(1, 0, 1532), vec![]] {
            all.row(1, &holds(9, &[number, holds(7, b"z"), puts(2, 0, 500)].concat()));
        }
        let mut models = vec![];
        all.ends(&mut Talk::default(), 7, &mut |talk, _| models.push(talk.model.clone()));
        assert_eq!(models, ["gemini-3.8-flash-high", "gemini-flash-worker", "gemini-4-neon"]);
    }
}
