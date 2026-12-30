//! Which agent and model somebody means who writes it as people say it: "Claude Code", "opus high", "Grok".

use crate::{
    Host, lock,
    tools::{plain, refuse},
};
use nova_model::{EFFORTS, ModelInfo, Ms, NoCode, Pick, health::Span, of_account};
use nova_store::{Result, now};
use std::{collections::HashMap, sync::Arc};
use tokio::time::timeout;

/// So many models of one agent stand in the answer about all of them.
const MODELS: usize = 12;
/// What one asks for beside the names of agents.
const ABOUT: &str =
    "agent agents model models effort efforts price prices plan plans quota quotas limit limits usage and";

/// An agent, a model and an effort, as far as they are said.
pub type Named = (Option<String>, Option<String>, Option<String>);

fn words(said: &str) -> Vec<&str> {
    said.split([' ', ',', '(', ')']).filter(|it| !it.is_empty()).collect()
}

fn bare(name: &str) -> String {
    name.chars().filter(|it| it.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn parts(name: &str) -> Vec<String> {
    let all = name.split(|it: char| !it.is_alphanumeric()).filter(|it| !it.is_empty());
    all.map(str::to_lowercase).collect()
}

/// "claude opus high", as one gives it with `say` and `start`. The model that an agent takes by itself has no name.
pub fn called(pick: &Pick) -> String {
    let model = pick.model.as_deref().filter(|it| *it != "default");
    let all = [Some(of_account(&pick.agent).0), model, pick.effort.as_deref()];
    all.into_iter().flatten().map(plain).collect::<Vec<_>>().join(" ")
}

/// The one that has all these words in its name and the fewest others, of two alike the first: "opus" is "claude-opus-5-6".
pub fn nearly<'a>(all: &'a [ModelInfo], said: &str) -> Option<&'a ModelInfo> {
    let said = parts(said);
    if !said.iter().any(|it| it.chars().any(char::is_alphabetic)) {
        return None;
    }
    let more = |it: &ModelInfo| {
        let of = |name: &str| {
            let mut has = parts(name);
            // Each once: "5.5" is not in "5.6".
            let all = said.iter().all(|word| has.iter().position(|it| it == word).map(|at| has.remove(at)).is_some());
            all.then_some(has.len())
        };
        of(&it.id).into_iter().chain(of(&it.label)).min()
    };
    all.iter().filter_map(|it| Some((more(it)?, it))).min_by_key(|it| it.0).map(|it| it.1)
}

/// The same with an effort at its end: "opus high".
fn nearly_with(all: &[ModelInfo], said: &str) -> Option<(String, Option<String>)> {
    if let Some(it) = nearly(all, said) {
        return Some((it.id.clone(), None));
    }
    let (name, effort) = said.trim().rsplit_once(' ')?;
    let effort = effort.to_lowercase();
    let it = nearly(all, name)?;
    (EFFORTS.contains(&&*effort) || it.efforts.contains(&effort)).then(|| (it.id.clone(), Some(effort)))
}

/// "opus (low, medium, high)".
pub fn with_efforts(it: &ModelInfo) -> String {
    let id = plain(&it.id);
    if it.efforts.is_empty() { id } else { format!("{id} ({})", it.efforts.join(", ")) }
}

fn long(ms: Ms) -> String {
    match (ms / 60_000).max(1) {
        min if min < 60 => format!("{min} min"),
        min if min < 2_880 => format!("{} h", min / 60),
        min => format!("{} days", min / 1_440),
    }
}

fn dollars(it: f64) -> String {
    let it = format!("{it:.2}");
    format!("${}", it.strip_suffix(".00").unwrap_or(&it))
}

impl Host {
    /// Whose models these words ask for. Nothing: they ask for something else. No name in it: all of them.
    fn asks_models(&self, words: &str) -> Option<Vec<String>> {
        let (about, names): (Vec<_>, Vec<_>) =
            parts(words).into_iter().partition(|it| ABOUT.split(' ').any(|word| word == it));
        let models = about.iter().any(|it| it == "models");
        // Alone it is a word that stands in many files.
        if !models || about.len() + names.len() < 2 {
            return None;
        }
        if names.is_empty() {
            return about.iter().any(|it| it.starts_with("agent")).then(Vec::new);
        }
        // Whole names only: "code models" and "open models" are looked for.
        let (mut rest, mut all) = (&names[..], vec![]);
        while !rest.is_empty() {
            let (name, n) = self.begins_with(rest)?;
            (rest, all) = (&rest[n..], [all, vec![name]].concat());
        }
        Some(all)
    }

    /// Before the first window nobody has asked the agents which models they have.
    pub async fn knows_models(self: &Arc<Self>) {
        if self.agents.iter().any(|it| !lock(&self.lately).contains_key(it.name())) {
            let look = self.begin_look();
            let all = async {
                loop {
                    let more = look.more.notified();
                    if lock(&look.said).iter().all(Option::is_some) {
                        return;
                    }
                    let _ = timeout(crate::LOOK, more).await;
                }
            };
            let _ = timeout(self.limits.looks, all).await;
        }
    }

    /// Which agents, models and efforts there are and how much of each plan is used, when these words ask for that. Only what
    /// Nova knows: it asks no maker for it.
    pub async fn models_for(self: &Arc<Self>, words: &str) -> Option<String> {
        let whose = self.asks_models(words)?;
        self.knows_models().await;
        let prices = self.price();
        let plans = self.core().plans.clone();
        let models: HashMap<_, _> = lock(&self.models).clone();
        let mut out = vec!["$ are list prices for a million tokens. Without them nobody knows the price.".to_owned()];
        for agent in self.agents.iter().filter(|it| whose.is_empty() || whose.iter().any(|name| name == it.name())) {
            let (name, label) = (agent.name(), plain(&agent.label()));
            let last = lock(&self.lately).get(name).map(|it| {
                let info = it.info.as_ref();
                (info.is_none_or(|it| it.version.is_some()), info.is_some_and(|it| it.waits), it.signed_in)
            });
            let head = format!("{name} ({label})");
            let no = match last {
                None => Some("it has not answered yet"),
                Some((_, true, _)) => Some("the person has not added it"),
                Some((false, ..)) => Some("not on this computer"),
                Some((.., Some(false))) => Some("signed out"),
                Some(_) => None,
            };
            if let Some(no) = no {
                out.push(format!("{head}: {no}"));
                continue;
            }
            let key = self.key_in_use(name);
            let full = |model: Option<&String>| {
                self.swarm.full(&Pick { agent: key.clone(), model: model.cloned(), effort: None }, &plans)
            };
            let new = |until: Ms| format!("new in {}", long(until - now()));
            let plan = plans.iter().find(|it| it.agent == key);
            let called = plan.map(|it| plain(&it.plan.replace('_', " "))).filter(|it| !it.is_empty());
            let head = head + &called.map(|it| format!(", plan {it}")).unwrap_or_default();
            // One whose time is over began anew, and nobody said how much of it is used since then.
            let counts = |it: &&Span| it.until.is_none_or(|until| until > now());
            let spans = plan.into_iter().flat_map(|it| &it.spans).filter(counts).map(|it| {
                let of = it.minutes.map(|min| format!(" of {}", long(Ms::from(min) * 60_000))).unwrap_or_default();
                let whose = if it.model.is_empty() { String::new() } else { format!(" for {}", plain(&it.model)) };
                let until = it.until.map(|it| format!(", {}", new(it))).unwrap_or_default();
                format!("{} %{of} used{whose}{until}", it.percent)
            });
            let spans: Vec<_> = spans.collect();
            let used = match full(None) {
                Some(until) => format!("used up, {}", new(until)),
                None if spans.is_empty() => "nobody knows what is used".into(),
                None => spans.join("; "),
            };
            out.push(format!("{head}: {used}"));
            let all = models.get(name).map(Vec::as_slice).unwrap_or_default();
            if all.is_empty() {
                out.push("Nobody knows its models.".into());
                continue;
            }
            let most = if whose.is_empty() { MODELS } else { all.len() };
            let mut line: Vec<_> = all
                .iter()
                .take(most)
                .map(|it| {
                    let price = prices(name, it.is.as_ref().unwrap_or(&it.id)).map(|it| it.million());
                    let price = price.filter(|(read, wrote)| *read > 0.0 && *wrote > 0.0);
                    let price = price.map(|(read, wrote)| format!(" {} in, {} out", dollars(read), dollars(wrote)));
                    let full = full(Some(&it.id)).filter(|_| full(None).is_none());
                    let full = full.map(|it| format!(" used up, {}", new(it)));
                    with_efforts(it) + &price.unwrap_or_default() + &full.unwrap_or_default()
                })
                .collect();
            if all.len() > most {
                line.push(format!("and {} more, `find` with \"{name} models\"", all.len() - most));
            }
            out.push(line.join("; "));
        }
        Some(out.join("\n"))
    }

    /// What `start` and a step of a plan say of who does it, by the names that they have here. An agent can be named with its
    /// model, "Claude Haiku", and one that is none can be a model: "opus".
    pub fn names(&self, (agent, model, effort): Named) -> Result<Named> {
        let Some(said) = agent else { return Ok((None, model, effort)) };
        // "Codex CLI" is what its maker calls the program.
        let words: Vec<_> = words(&said).into_iter().filter(|it| !it.eq_ignore_ascii_case("cli")).collect();
        if let Some((agent, its, high)) = self.splits(&words) {
            // Both say it: they have to be about the same one.
            let model = match (its, model) {
                (Some(its), Some(model)) if !parts(&its).iter().all(|it| parts(&model).contains(it)) => {
                    Some(format!("{its} {model}"))
                }
                (its, model) => model.or(its),
            };
            return Ok((Some(agent), model, effort.or(high)));
        }
        if model.is_none() && lock(&self.models).values().any(|all| nearly_with(all, &said).is_some()) {
            return Ok((None, Some(said), effort));
        }
        let all: Vec<_> = self.agents.iter().map(|it| it.name()).collect();
        let no = format!("There is no agent {} here. There are: {}.", plain(&said), all.join(", "));
        refuse(NoCode::Invalid, no)
    }

    /// An agent stands first and what is behind it says the model, with an effort at its end or that alone. Its name can be a
    /// word of its model as well: "grok 4.5".
    fn splits(&self, words: &[&str]) -> Option<(String, Option<String>, Option<String>)> {
        let bare = match words {
            [bare @ .., last] if !bare.is_empty() && self.is_effort(last) => bare,
            _ => words,
        };
        let short = || Some((self.agent_called(&bare.concat())?, bare.len()));
        let (agent, n) = self.begins_with(words).or_else(short)?;
        let all = lock(&self.models).get(&agent).cloned().unwrap_or_default();
        let whole = |it: &[&str]| it.len() > n && nearly(&all, &it.join(" ")).is_some();
        let (model, effort) = match &words[n..] {
            [] => (None, None),
            _ if whole(words) || whole(bare) => (Some(words.join(" ")), None),
            [effort] if self.is_effort(effort) => (None, Some(effort.to_lowercase())),
            rest => (Some(rest.join(" ")), None),
        };
        Some((agent, model, effort))
    }

    /// The agent whose whole name these words begin with, and how many of them that takes.
    fn begins_with<T: AsRef<str>>(&self, words: &[T]) -> Option<(String, usize)> {
        let of = |n: usize| words[..n].iter().map(|it| bare(it.as_ref())).collect::<String>();
        (1..=words.len()).rev().find_map(|n| Some((self.agent_named(&of(n))?, n)))
    }

    fn is_effort(&self, word: &str) -> bool {
        let word = word.to_lowercase();
        EFFORTS.contains(&&*word) || lock(&self.models).values().flatten().any(|it| it.efforts.contains(&word))
    }

    /// The model that is nearly called so, of this agent or of another one.
    pub fn meant_nearly(&self, models: &HashMap<String, Vec<ModelInfo>>, pick: &Pick, named: bool) -> Option<Pick> {
        let said = pick.model.as_deref()?;
        let others = self.agents.iter().map(|it| it.name()).filter(|it| !named && *it != pick.agent);
        std::iter::once(&*pick.agent).chain(others).find_map(|agent| {
            let all = models.get(agent)?;
            let (model, effort) = nearly_with(all, said)?;
            let effort = effort.or_else(|| pick.effort.clone());
            ModelInfo::meant(all, Pick { agent: agent.into(), model: Some(model), effort })
        })
    }

    /// The inner name of the agent that is called so: by that, by its label, or by how one of them begins when no other does.
    fn agent_called(&self, said: &str) -> Option<String> {
        let said = bare(said);
        let begins = |it: &str| said.len() > 2 && bare(it).starts_with(&said);
        self.agent_named(&said).or_else(|| {
            let mut near = self.agents.iter().filter(|it| begins(it.name()) || begins(&it.label()));
            near.next().filter(|_| near.next().is_none()).map(|it| it.name().to_owned())
        })
    }

    fn agent_named(&self, said: &str) -> Option<String> {
        let is = |it: &str| !said.is_empty() && bare(it) == said;
        self.agents.iter().find(|it| is(it.name()) || is(&it.label())).map(|it| it.name().to_owned())
    }

    /// "sonnet high", "high" or "codex sol", for one that works with `now`. What is not said stays, as far as the new one has it.
    pub fn means(&self, now: &Pick, said: &str) -> Result<Pick> {
        let words = words(said);
        let models = |agent: &str| lock(&self.models).get(agent).cloned().unwrap_or_default();
        if let [effort] = words[..]
            && self.is_effort(effort)
        {
            let its = models(&now.agent).into_iter().find(|it| Some(&it.id) == now.model.as_ref());
            if its.is_some_and(|it| it.efforts.is_empty()) {
                return refuse(NoCode::Invalid, format!("{} has no efforts to choose from.", called(now)));
            }
            return self.meant(Pick { effort: Some(effort.to_lowercase()), ..now.clone() }, true);
        }
        let pick = match self.splits(&words) {
            Some((agent, model, effort)) => {
                let model = model.or_else(|| now.model.clone().filter(|_| agent == now.agent));
                self.meant(Pick { agent, model, effort }, true)?
            }
            None => self.meant(Pick { agent: now.agent.clone(), model: Some(words.join(" ")), effort: None }, false)?,
        };
        if pick.effort.is_some() {
            return Ok(pick);
        }
        let has = |it: &ModelInfo| Some(&it.id) == pick.model.as_ref();
        let its = models(&pick.agent).into_iter().find(has).map(|it| it.efforts).unwrap_or_default();
        Ok(Pick { effort: now.effort.clone().filter(|it| its.contains(it)), ..pick })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Claude Code has this word for the one that it takes by itself, and not every list has it.
    #[test]
    fn nobody_is_called_by_a_word_that_is_no_name() {
        let pick =
            |model: &str| Pick { agent: "claude".into(), model: Some(model.into()), effort: Some("high".into()) };
        assert_eq!(
            (called(&pick("default")), called(&pick("opus"))),
            ("claude high".into(), "claude opus high".into())
        );
    }

    #[test]
    fn a_model_is_found_by_the_words_that_people_have_for_it() {
        let one = |id: &str, label: &str| ModelInfo {
            id: id.into(),
            label: label.into(),
            efforts: vec![],
            usual: None,
            is: None,
        };
        let all = [
            one("claude-opus-5-6[1m]", "Opus 5.6 (1M context)"),
            one("claude-opus-5-6", "Opus 5.6"),
            one("claude-opus-5-5", "Opus 5.5"),
            one("gpt-6-sol", "GPT 6 Sol"),
            one("gpt-6-sol-mini", "GPT 6 Sol Mini"),
        ];
        for (said, is) in [
            ("opus", Some("claude-opus-5-6")),
            ("Opus 5.5", Some("claude-opus-5-5")),
            ("claude opus 5.6", Some("claude-opus-5-6")),
            ("sol", Some("gpt-6-sol")),
            ("sol mini", Some("gpt-6-sol-mini")),
            ("sonnet", None),
            ("opus 9", None),
            ("5", None),
            ("", None),
        ] {
            assert_eq!(nearly(&all, said).map(|it| &*it.id), is, "{said}");
        }
    }
}
