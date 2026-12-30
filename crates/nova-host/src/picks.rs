//! Which agent and model somebody means who writes it as people say it: "Claude Code", "opus high", "Grok".

use crate::{
    Host, lock,
    tools::{plain, refuse},
};
use nova_model::{ModelInfo, NoCode, Pick, of_account};
use nova_store::Result;

/// From the least to the most.
const EFFORTS: [&str; 6] = ["minimal", "low", "medium", "high", "xhigh", "max"];

fn bare(name: &str) -> String {
    name.chars().filter(|it| it.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn parts(name: &str) -> Vec<String> {
    let all = name.split(|it: char| !it.is_alphanumeric()).filter(|it| !it.is_empty());
    all.map(str::to_lowercase).collect()
}

/// "claude opus high", as one gives it with `say` and `start`.
pub fn called(pick: &Pick) -> String {
    let all = [Some(of_account(&pick.agent).0), pick.model.as_deref(), pick.effort.as_deref()];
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

impl Host {
    /// The inner name of the agent that is called so: by that, by its label, or by how one of them begins when no other does.
    pub fn agent_called(&self, said: &str) -> Option<String> {
        let said = bare(said);
        if let Some(name) = self.agent_named(&said) {
            return Some(name);
        }
        let all = self.agents.iter().map(|it| (it.name().to_owned(), [bare(it.name()), bare(&it.label())]));
        let near = |names: &[String; 2]| {
            said.len() > 2 && names.iter().any(|it| it.len() > 2 && (it.starts_with(&said) || said.starts_with(&**it)))
        };
        let mut near = all.filter(|it| near(&it.1));
        near.next().filter(|_| near.next().is_none()).map(|it| it.0)
    }

    fn agent_named(&self, said: &str) -> Option<String> {
        let is = |it: &str| !said.is_empty() && bare(it) == said;
        self.agents.iter().find(|it| is(it.name()) || is(&it.label())).map(|it| it.name().to_owned())
    }

    /// "sonnet high", "high" or "codex sol", for one that works with `now`. What is not said stays, as far as the new one has it.
    pub fn means(&self, now: &Pick, said: &str) -> Result<Pick> {
        let mut words: Vec<&str> = said.split([' ', ',', '(', ')']).filter(|it| !it.is_empty()).collect();
        let models = |agent: &str| lock(&self.models).get(agent).cloned().unwrap_or_default();
        let is_effort = |word: &str| {
            let word = word.to_lowercase();
            EFFORTS.contains(&&*word) || models(&now.agent).iter().any(|it| it.efforts.contains(&word))
        };
        let effort = words.pop_if(|it| is_effort(it)).map(str::to_lowercase);
        if words.is_empty() {
            let its = models(&now.agent).into_iter().find(|it| Some(&it.id) == now.model.as_ref());
            if its.is_some_and(|it| it.efforts.is_empty()) {
                return refuse(NoCode::Invalid, format!("{} has no efforts to choose from.", called(now)));
            }
            return self.meant(Pick { effort, ..now.clone() }, true);
        }
        // An agent stands first, and can be a word of its model as well: "grok 4.5".
        let first = (1..=words.len()).rev().find_map(|n| Some((self.agent_named(&bare(&words[..n].concat()))?, n)));
        let whole = words.join(" ");
        let pick = match first.or_else(|| Some((self.agent_called(&whole)?, words.len()))) {
            Some((agent, n)) => {
                let is = nearly(&models(&agent), &whole).is_some();
                let model = if is { Some(whole) } else { Some(words[n..].join(" ")).filter(|it| !it.is_empty()) };
                let model = model.or_else(|| now.model.clone().filter(|_| agent == now.agent));
                self.meant(Pick { agent, model, effort }, true)?
            }
            None => self.meant(Pick { agent: now.agent.clone(), model: Some(whole), effort }, false)?,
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
