//! Compare the available models using a local Artificial Analysis snapshot or a custom table.

use crate::{Desk, Host, models::AGAIN, sorts::Named, words};

/// UTF-8 with a header, then place, model, effort, score in percent and dollars per task.
pub const SOURCE: &str = "comparison.csv";
pub(crate) const INDEX: &str = "intelligence.csv";

const NAMES: &[(&str, &str)] = &[
    ("Gemini Neon", "Gemini 4 Neon"),
    ("Gemini Carbon", "Gemini 4 Carbon"),
    ("Gemini Hydrogen", "Gemini 4 Hydrogen"),
    ("Gemini Argon", "Gemini 4 Argon"),
    ("Amazon Ergo", "Ergo"),
];

/// Who made it, by a word of its name.
const MAKERS: &[(&str, &str)] = &[
    ("Anthropic", "fable opus sonnet haiku"),
    ("OpenAI", "gpt astra sol terra luna"),
    ("Google", "gemini"),
    ("xAI", "grok"),
    ("Meta", "muse"),
    ("Amazon", "ergo"),
];

pub(crate) struct Tried {
    is: Named,
    /// As the programs call it, and nothing where the test names none.
    effort: String,
    score: f32,
    cost: f32,
}

pub(crate) fn table(bytes: &[u8]) -> Vec<Tried> {
    std::str::from_utf8(bytes).unwrap_or_default().lines().skip(1).filter_map(tried).collect()
}

fn tried(line: &str) -> Option<Tried> {
    let mut fields = line.split(',').map(str::trim);
    let (_, model, effort, score, cost) =
        (fields.next()?, fields.next()?, fields.next()?, fields.next()?, fields.next()?);
    let (score, cost) = (score.parse::<f32>().ok()?, cost.parse::<f32>().ok()?);
    // Costs use a logarithmic axis.
    if fields.next().is_some()
        || model.is_empty()
        || !(0.0..=100.0).contains(&score)
        || !cost.is_finite()
        || cost <= 0.0
    {
        return None;
    }
    let ours = NAMES.iter().find(|it| it.0 == model).map_or(model, |it| it.1);
    let effort = if effort == "Extra High" { "xhigh".into() } else { effort.to_lowercase() };
    Some(Tried { is: Named::of(ours), effort, score, cost })
}

/// One model of the list and how it did.
#[derive(Clone, Debug, PartialEq)]
pub struct Dot {
    /// Its place in `Choosing::all`: of the chosen way, or else of the first.
    pub model: usize,
    /// Every way that leads to it.
    pub ways: Vec<usize>,
    pub maker: &'static str,
    /// It waits under the line of the older ones, or did until that was opened.
    pub older: bool,
    /// The step it stands at while it is not the chosen one.
    pub usual: usize,
    /// At each effort one can choose, from the lowest up. Never empty.
    pub did: Vec<Did>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Did {
    /// The step of the slider. Nothing where its program lets nobody choose one, or not this one.
    pub effort: Option<usize>,
    /// Effort, score and cost after the model name.
    pub says: String,
    /// Index points (percent for local tables), and dollars a task.
    pub score: f32,
    pub cost: f32,
}

impl Dot {
    /// How it did at this step, or at the nearest that was tried, and whether that is the same.
    pub fn at(&self, step: usize) -> (&Did, bool) {
        let far = |it: &&Did| it.effort.map_or(usize::MAX, |effort| effort.abs_diff(step));
        let near = self.did.iter().min_by_key(far).filter(|it| it.effort.is_some());
        // Without steps it is the one in the middle, and where the test names no effort that is the only one.
        let it = near.unwrap_or(&self.did[self.did.len() / 2]);
        (it, it.effort == Some(step) || near.is_none() && self.did.len() == 1)
    }
}

fn maker(is: &Named) -> &'static str {
    let made = |words: &str| words.split(' ').any(|word| is.family.iter().any(|it| it == word));
    MAKERS.iter().find(|(_, words)| made(words)).map_or("", |(name, _)| name)
}

impl Desk {
    pub fn uses_index(&self) -> bool {
        self.index
    }

    /// The models that this person has: those of the list when nothing is typed whose program is signed in, as far as the
    /// test knows them, each once.
    pub fn chart(&self) -> Vec<Dot> {
        if self.tried.is_empty() {
            return vec![];
        }
        let Some(c) = &self.choosing else { return vec![] };
        let at = self.host_for(c.thing);
        let mut models: Vec<(Named, usize, Vec<usize>)> = vec![];
        // Where each provider is one line, it offers the older ones as well.
        let listed = |i: &usize| (c.folds() || c.stands(*i)) && c.all[*i].signed_in && c.all[*i].computer == at;
        for i in c.groups.order.iter().copied().filter(listed) {
            let is = Named::of_model(&c.all[i]);
            if self.index && !self.tried.iter().any(|it| it.is == is) {
                continue;
            }
            if let Some((_, model, ways)) = models.iter_mut().find(|(other, ..)| *other == is) {
                ways.push(i);
                if c.chosen == Some(i) {
                    *model = i;
                }
            } else {
                models.push((is, i, vec![i]));
            }
        }
        let dot = |(is, model, ways): (Named, usize, Vec<usize>)| {
            let step = |it: &Tried| c.all[model].efforts.iter().position(|effort| *effort == it.effort);
            let mut did: Vec<_> = self
                .tried
                .iter()
                .filter(|it| it.is == is)
                .filter(|it| {
                    !self.uses_index()
                        || step(it).is_some()
                        || (it.effort.is_empty() && c.all[model].efforts.is_empty())
                })
                .map(|it| {
                    let named =
                        if it.effort.is_empty() { String::new() } else { format!(", {}", words::effort(&it.effort)) };
                    let says = if self.uses_index() {
                        format!(
                            "{named}: {} on the Artificial Analysis Intelligence Index, ${} a task",
                            it.score, it.cost
                        )
                    } else {
                        format!("{named}: {:.1} %, ${:.2} a task", it.score, it.cost)
                    };
                    Did { effort: step(it), says, score: it.score, cost: it.cost }
                })
                .collect();
            if did.iter().any(|it| it.effort.is_some()) {
                did.retain(|it| it.effort.is_some());
            }
            did.sort_by(|a, b| a.effort.cmp(&b.effort).then(a.cost.total_cmp(&b.cost)));
            let (maker, older, usual) = (
                maker(&is),
                c.groups.under[model],
                if self.uses_index() { c.compared[model] } else { c.all[model].usual },
            );
            (!did.is_empty()).then_some(Dot { model, ways, maker, older, usual, did })
        };
        models.into_iter().filter_map(dot).collect()
    }

    /// Whether it belongs beside the list that opens now: something stands in it, or one that is slow is asked again and
    /// may still say its models.
    pub fn has_chart(&self) -> bool {
        if self.tried.is_empty() {
            return false;
        }
        let Some(c) = &self.choosing else { return false };
        let asks = |h: &Host| h.silent.0 > 0 && h.silent.1 < AGAIN;
        !self.chart().is_empty() || self.hosts.get(self.host_for(c.thing)).is_some_and(asks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_rows_cannot_supply_points() {
        for row in [
            "1,Opus,,NaN,1",
            "1,Opus,,101,1",
            "1,Opus,,-1,1",
            "1,Opus,,50,0",
            "1,Opus,,50,-1",
            "1,Opus,,50,inf",
            "1,Opus,,50,NaN",
            "1,,,50,1",
            "1,Opus,,50",
            "1,Opus,,50,1,2",
        ] {
            assert!(tried(row).is_none(), "{row}");
        }
        assert!(tried("1,Opus,,0,1").is_some());
        assert!(table(b"header\n\xff").is_empty());
    }

    #[test]
    fn the_rows_are_those_of_the_synthetic_table() {
        let rows = include_str!("../tests/synthetic-comparison.csv");
        let parsed = table(rows.as_bytes());
        assert_eq!((rows.lines().count() - 1, parsed.len()), (106, 106), "each line was read");
        let of = |name: &str, effort: &str| {
            let found: Vec<_> = parsed.iter().filter(|it| it.is == Named::of(name) && it.effort == effort).collect();
            assert_eq!(found.len(), 1, "{name} {effort}");
            (found[0].score, found[0].cost)
        };
        assert_eq!(of("GPT-6.3 Astra", "max"), (50.0, 20.0));
        assert_eq!(of("Claude Opus 5.6", "high"), (76.0, 8.0));
        assert_eq!(of("GPT-6 Luna", "none"), (14.0, 0.18));
        assert_eq!(
            (of("Gemini 4 Neon", "xhigh"), of("Ergo", "")),
            ((66.0, 4.24), (22.0, 2.0)),
            "under the names of our lists"
        );
        for (theirs, _) in NAMES {
            assert!(rows.contains(&format!(",{theirs},")), "{theirs} is a name of the table");
        }
        assert!(parsed.iter().all(|it| !maker(&it.is).is_empty()), "each has a maker");
    }
}
