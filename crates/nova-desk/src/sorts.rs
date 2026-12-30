//! Which models stand together in the list, in which order, and which ones wait under a closed line.

use std::collections::HashMap;

use crate::Model;

/// A group with more current models than this shows only those that matter to the person.
const MANY: usize = 12;
/// So many of it when the person has used none of them.
const FEW: usize = 5;

/// What tells models apart: the words of the name in any order, and the numbers of the version in theirs.
/// `claude-opus-5-6-20261201`, `Anthropic / Claude Opus 5.6` and `Opus 5.6 (1M context)` are the same one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Named {
    pub family: Vec<String>,
    pub version: Vec<u32>,
}

/// The models of one program, or of one gateway that it reaches them through.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// "OpenCode, OpenRouter"
    pub head: String,
    /// There are too many, so more than the older ones are under the line.
    pub many: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Groups {
    pub all: Vec<Group>,
    /// The group of each model.
    pub of: Vec<usize>,
    /// Whether a model waits under the line of its group.
    pub under: Vec<bool>,
    /// The models in the order of the list. Those of a program without a sign-in are not there.
    pub order: Vec<usize>,
    /// The group of the favourites. It is behind the others, so that these keep their numbers when a star comes or goes. After it
    /// comes that of the last ones.
    pub stars: usize,
}

pub const FAVOURITES: &str = "Favourites";
/// Behind the favourites and before the programs, in a list that one has to look through.
pub const LAST: &str = "Last used";

/// The gateway and the model's own name: "OpenRouter / OpenAI: GPT-6 Luna" is "GPT-6 Luna" there.
pub fn parts(name: &str) -> (&str, &str) {
    let (gateway, own) = name.split_once(" / ").unwrap_or(("", name));
    let own = own.rsplit('/').next().unwrap_or(own);
    let own = own.rsplit(": ").next().unwrap_or(own).trim();
    // Everybody knows who made it.
    (gateway.trim(), own.strip_prefix("Claude ").unwrap_or(own))
}

impl Groups {
    /// Program after program and gateway after gateway, each in its own order: its maker puts the best first. Older ones
    /// wait under a line. `last` stand together before the programs, in this order, and only there. Of a large group
    /// everything does but what was used, the last one first, or the first few. What nobody signed in to cannot be used and
    /// is not here, unless it is the one that is chosen. `used` says how long ago a model was used: 0 is the last one.
    /// Those with a `star` stand together before all others, in its order.
    pub fn new(
        all: &[Model],
        chosen: Option<usize>,
        last: &[usize],
        whose: impl Fn(&Model) -> Option<String>,
        used: impl Fn(&Model) -> Option<usize>,
        star: impl Fn(&Model) -> Option<usize>,
    ) -> Self {
        let mut found: HashMap<(&str, &str), usize> = HashMap::new();
        let mut groups: Vec<Group> = vec![];
        let mut of: Vec<usize> = all
            .iter()
            .map(|m| {
                let gateway = parts(&m.name).0;
                *found.entry((&m.agent, gateway)).or_insert_with(|| {
                    let more = if gateway.is_empty() { String::new() } else { format!(", {gateway}") };
                    let whose = whose(m).map_or_else(String::new, |it| format!(", {it}"));
                    groups.push(Group { head: format!("{}{more}{whose}", m.program), many: false });
                    groups.len() - 1
                })
            })
            .collect();
        let names: Vec<Named> = all.iter().map(Named::of_model).collect();
        let mut newest: HashMap<(usize, &[String]), &[u32]> = HashMap::new();
        for (g, n) in of.iter().zip(&names) {
            let last = newest.entry((*g, &n.family)).or_default();
            *last = (*last).max(&n.version);
        }
        let old = |(g, n): (&usize, &Named)| !n.version.is_empty() && *n.version < *newest[&(*g, n.family.as_slice())];
        let mut under: Vec<bool> = of.iter().zip(&names).map(old).collect();
        let mut current = vec![0; groups.len()];
        of.iter().zip(&under).filter(|(_, old)| !**old).for_each(|(g, _)| current[*g] += 1);
        groups.iter_mut().zip(current).for_each(|(g, n)| g.many = n > MANY);

        // How early it stands in a large group.
        let mut first = vec![0; all.len()];
        for i in (0..all.len()).filter(|i| groups[of[*i]].many) {
            let used = used(&all[i]);
            under[i] = used.is_none();
            first[i] = used.unwrap_or(usize::MAX);
        }
        let stars = groups.len();
        for (at, i) in last.iter().enumerate() {
            (of[*i], under[*i], first[*i]) = (stars + 1, false, at);
        }
        // Nothing but a line would be a riddle.
        for g in (0..groups.len()).filter(|g| groups[*g].many) {
            let theirs = || (0..all.len()).filter(|i| of[*i] == g);
            if theirs().next().is_some() && theirs().all(|i| under[i]) {
                theirs().take(FEW).collect::<Vec<_>>().into_iter().for_each(|i| under[i] = false);
            }
        }
        for i in 0..all.len() {
            if let Some(at) = star(&all[i]) {
                (of[i], under[i], first[i]) = (stars, false, at);
            }
        }
        groups.extend([FAVOURITES, LAST].map(|head| Group { head: head.into(), many: false }));
        let mut order: Vec<usize> = (0..all.len()).collect();
        let turn = |g: usize| if g < stars { 2 } else { g - stars };
        order.sort_by_key(|i| (turn(of[*i]), of[*i], under[*i], first[*i]));
        order.retain(|i| all[*i].signed_in || chosen == Some(*i));
        Self { all: groups, of, under, order, stars }
    }
}

impl Named {
    pub fn of(name: &str) -> Self {
        const MAKERS: [&str; 6] = ["claude", "anthropic", "openai", "gpt", "google", "latest"];
        let lower = name.to_lowercase();
        // What stands in brackets is a remark, and a gateway puts itself and the maker in front: "OpenAI / GPT-6 Astra".
        let bare = lower.split(['(', '[']).next().unwrap_or("");
        let bare = bare.rsplit('/').next().unwrap_or("").rsplit(": ").next().unwrap_or("");
        let mut is = Self::default();
        for word in bare.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
            // "k3" and "qwen4" are a name and a number, "27b" and "a3b" are not.
            let letters = word.trim_end_matches(|c: char| c.is_ascii_digit());
            let number = &word[letters.len()..];
            let whole = !letters.bytes().any(|b| b.is_ascii_digit());
            match number.parse() {
                // A date.
                Ok(_) | Err(_) if letters.is_empty() && number.len() >= 6 => {}
                Ok(number) if whole => {
                    is.version.push(number);
                    is.family.extend((!["", "v"].contains(&letters)).then(|| letters.into()));
                }
                _ => is.family.push(word.into()),
            }
        }
        // "Opus 5.6" is enough, but of "GPT-5.5" nothing would be left.
        if is.family.iter().any(|w| !MAKERS.contains(&w.as_str())) {
            is.family.retain(|w| !MAKERS.contains(&w.as_str()));
        }
        is.family.sort_unstable();
        while is.version.len() > 1 && is.version.last() == Some(&0) {
            is.version.pop();
        }
        is
    }

    /// By the name people read, else by the one the program uses: "Opus" may be `claude-opus-5-6`.
    pub fn of_model(model: &Model) -> Self {
        let id = || Self::of(model.id.as_deref().unwrap_or(""));
        Some(Self::of(&model.name)).filter(|n| !n.version.is_empty()).unwrap_or_else(id)
    }

    /// Which of these its program means by that name: "claude-sonnet-5-6" is the one with this id, else "Sonnet 5.6", else
    /// the "Sonnet" that has no number, but never "Sonnet 5.5".
    pub fn find(all: &[Model], agent: &str, name: &str) -> Option<usize> {
        let at = |is: &dyn Fn(&Model) -> bool| all.iter().position(|m| m.agent == agent && is(m));
        let real = Self::of(name);
        at(&|m| m.id.as_deref() == Some(name))
            .or_else(|| at(&|m| Self::of_model(m) == real))
            .or_else(|| at(&|m| Self::of_model(m) == Self { version: vec![], ..real.clone() }))
    }
}
