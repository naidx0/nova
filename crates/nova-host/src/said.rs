//! What some programs say only in a talk: who is signed in, their models, and what they do behind `/`. Asking opens a talk,
//! and for each the program may start the person's own servers. So it is kept with the version that said it, and every talk
//! that the person has says it anew (`Event::Who`).

use crate::{By, Catalog, Host, Last, health, lock, tools};
use nova_agents::{Agent, Opened};
use nova_model::{AgentInfo, Listed, ModelInfo, Ms, Slash, ThingId, WorkspaceId, of_account};
use nova_store::{Keep, Write, now};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, env, path::PathBuf, sync::Arc};
use tokio::time::Instant;

const SAID: &str = "said in a talk";
/// Words behind `/` come and go with what the person installs.
const OLD: Ms = 24 * 60 * 60_000;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Said {
    version: String,
    signed_in: bool,
    models: Vec<ModelInfo>,
    /// The project whose talk named them. Nothing: they were heard in none.
    of: Option<WorkspaceId>,
    /// The person signed out here. That counts until the program itself says that somebody is there.
    out: bool,
}

/// Behind `/`, in one folder.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Behind {
    version: String,
    at: Ms,
    all: Vec<Slash>,
}

<<<<<<< the-base
/// Nobody is there now, also after a new start: the models of the old one are not those of the next.
pub(crate) fn is_out(w: &mut Write, agent: &str) -> nova_store::Result<()> {
    w.keep(SAID, health::key(SAID, agent), Some(&Said { out: true, ..Said::default() }))
}

||||||| 8ce786ddd7
=======
/// A partial catalog can fill in efforts we have seen, but only for models still offered.
pub(super) fn learned(models: &mut [ModelInfo], old: &[ModelInfo], selected: Option<&str>) {
    let known: HashMap<_, _> = old.iter().filter(|it| !it.efforts.is_empty()).map(|it| (it.id.as_str(), it)).collect();
    for it in models.iter_mut().filter(|it| it.efforts.is_empty() && Some(it.id.as_str()) != selected) {
        if let Some(before) = known.get(it.id.as_str()) {
            it.efforts.clone_from(&before.efforts);
            it.usual.clone_from(&before.usual);
        }
    }
}

fn efforts(models: &mut [ModelInfo], model: &str, choices: Vec<String>) -> bool {
    let Some(it) = models.iter_mut().find(|it| it.id == model) else { return false };
    if it.efforts == choices {
        return false;
    }
    it.usual = it.usual.take().filter(|level| choices.contains(level));
    it.efforts = choices;
    true
}

impl Last {
    fn available(&self) -> Option<bool> {
        self.signed_in.or_else(|| {
            let it = self.info.as_ref()?;
            (it.works_without_sign_in && !it.models.is_empty()).then_some(true)
        })
    }
}

>>>>>>> as-it-was
impl Host {
    fn said(self: &Arc<Self>, agent: &str) -> Option<Said> {
        self.write(Keep::Soon, |w| w.kept(SAID, health::key(SAID, agent))).ok().flatten()
    }

    /// The person signed out here, and nobody is said to be in since.
    pub(crate) fn is_out(self: &Arc<Self>, agent: &str) -> bool {
        self.said(agent).is_some_and(|it| it.out)
    }

    /// The program itself says that somebody is there, so that the person signed out before counts no more.
    fn is_in_again(self: &Arc<Self>, agent: &str) {
        if self.said(agent).is_some_and(|it| it.out) {
            let _ = self.write(Keep::Soon, |w| w.keep::<Said>(SAID, health::key(SAID, agent), None));
        }
    }

    fn says(self: &Arc<Self>, agent: &str, said: &Said) {
        let _ = self.write(Keep::Soon, |w| w.keep(SAID, health::key(SAID, agent), Some(said)));
    }

    /// Both a new talk and a resumed one can open after a sign-in outside Nova.
    /// That lifts a refusal, but free models mean it says nothing about who is signed in.
    pub(crate) fn lifts_refusal(self: &Arc<Self>, key: &str) {
        let name = of_account(key).0;
        let active = self.key_in_use(name) == key;
        let mut lifted = false;
        if active {
            lock(&self.mute).remove(name);
            let mut lately = lock(&self.lately);
            if lately.get(name).is_some_and(|last| last.signed_in == Some(false)) {
                lately.remove(name);
                lifted = true;
            }
        }
        let id = health::key(SAID, key);
        let _ = self.write(Keep::Soon, |w| {
            if w.kept::<Said>(SAID, id)?.is_some_and(|it| !it.signed_in) {
                w.keep::<Said>(SAID, id, None)?;
                lifted = true;
            }
            Ok(())
        });
        if active && lifted {
            self.tells_change(name, true);
        }
    }

    /// One asks each program at a time: who comes meanwhile finds what that one was told.
    pub(crate) fn one_asks(&self, agent: &str) -> Arc<tokio::sync::Mutex<()>> {
        lock(&self.asks).entry(agent.into()).or_default().clone()
    }

    /// Known without a start: nobody is signed in there, or it gave no answer.
    pub(crate) fn wants_a_sign_in(self: &Arc<Self>, key: &str) -> bool {
        let name = of_account(key).0;
        if self.key_in_use(name) != key {
            return false;
        }
<<<<<<< the-base
        let said = lock(&self.lately).get(name).and_then(|it| it.signed_in);
        lock(&self.mute).contains(name)
            || said.or_else(|| Some(self.said(key).filter(|it| !it.out)?.signed_in)) == Some(false)
||||||| 8ce786ddd7
        let said = lock(&self.lately).get(name).and_then(|it| it.signed_in);
        lock(&self.mute).contains(name) || said.or_else(|| Some(self.said(name)?.signed_in)) == Some(false)
=======
        let said = lock(&self.lately).get(name).and_then(Last::available);
        lock(&self.mute).contains(name) || said.or_else(|| Some(self.said(name)?.signed_in)) == Some(false)
>>>>>>> as-it-was
    }

    /// What a look left open: of some only a talk says who is signed in. A program may bring up its sign-in in one, so by itself
    /// Nova opens it only where somebody was signed in, once for each version. Else what was said last stands until the person
    /// asks. Whoever calls this is the one that asks (`one_asks`).
    /// `began`: the programs as they were when the look began. Who signed out since is not the one that it is about.
    pub(crate) async fn with_said(
        self: &Arc<Self>,
        agent: &dyn Agent,
        mut info: AgentInfo,
        by: By,
        began: u64,
    ) -> AgentInfo {
        // To open a talk in one that was silent would be to wait as long once more.
        let version = info.version.clone().filter(|it| !it.is_empty());
        let (name, Some(version)) = (agent.name(), version) else { return info };
<<<<<<< the-base
        // Each sign-in keeps its own.
        let key = self.key_in_use(name);
        if info.signed_in == Some(true) && self.core().programs == began {
            self.is_in_again(&key);
        }
        // It can work without a sign-in, and its last talk was good.
        let last = || self.said(&key).is_some_and(|it| !it.out && it.signed_in && it.version == version);
        let doubted = info.signed_in == Some(false) && agent.works_without() && last();
        if doubted {
            info.signed_in = None;
        }
        if info.signed_in == Some(false) || info.says_who && info.signed_in.is_some() {
||||||| 8ce786ddd7
        if info.signed_in == Some(false) || info.says_who && info.signed_in.is_some() {
=======
        // Some programs only confirm a sign-in in a talk, even when they already gave a list of models.
        if info.signed_in == Some(false)
            || info.says_who && info.signed_in.is_some()
            || info.works_without_sign_in
            || info.catalog_failed
        {
>>>>>>> as-it-was
            return info;
        }
        let known = self.said(&key).filter(|it| !it.out || info.signed_in != Some(true));
        let was = known.as_ref().map(|it| it.signed_in);
        // A program can keep a sign-in that is worth nothing any more. Its last talk knew better.
        if info.signed_in.is_some() && was != Some(false) && !info.models.is_empty() {
            return info;
        }
        let new = known.as_ref().is_none_or(|it| it.version != version);
        let opens = match by {
            By::Person => new || doubted || was != Some(true),
            _ => new && was.or(info.signed_in) == Some(true) && !lock(&self.mute).contains(name),
        };
        let said = if opens { self.says_in_a_talk(agent, env::temp_dir(), false).await } else { None };
        if opens && said.is_none() && matches!(by, By::Person | By::Update) {
            return info;
        }
        let said = said.and_then(|it| {
            let (version, signed_in) = (version.clone(), it.signed_in?);
            Some(Said { version, signed_in, models: it.models, of: None, out: false })
        });
        if let Some(said) = said.as_ref().filter(|_| self.core().programs == began) {
            self.says(&key, said);
        }
        let Some(said) = said.or(known) else { return info };
        if !info.models.is_empty() {
            return AgentInfo { signed_in: Some(said.signed_in), ..info };
        }
        let listed = said.of.filter(|_| said.version == version).map_or(Listed::Unknown, Listed::In);
        AgentInfo { signed_in: Some(said.signed_in), models: said.models, listed, ..info }
    }

    /// One that says nothing in a talk is not asked in one again before the person does something.
    async fn says_in_a_talk(&self, agent: &dyn Agent, folder: PathBuf, slashes: bool) -> Option<Opened> {
        let it = agent.opens(folder, slashes).await;
        if it.as_ref().is_none_or(|it| it.signed_in == Some(false)) {
            lock(&self.mute).insert(agent.name().into());
        }
        it
    }

<<<<<<< the-base
    /// A talk of the person has said it, that of this thread.
    pub(crate) fn hears_who(self: &Arc<Self>, thing: ThingId, agent: &str, signed_in: bool, models: Vec<ModelInfo>) {
        if !models.is_empty() {
            lock(&self.models).insert(agent.into(), models.clone());
||||||| 8ce786ddd7
    /// A talk of the person has said it.
    pub(crate) fn hears_who(self: &Arc<Self>, agent: &str, signed_in: bool, models: Vec<ModelInfo>) {
        if !models.is_empty() {
            lock(&self.models).insert(agent.into(), models.clone());
=======
    fn tells_models(self: &Arc<Self>, agent: &str, models: Vec<ModelInfo>) {
        if let Some(info) = lock(&self.lately).get_mut(agent).and_then(|it| it.info.as_mut()) {
            info.models = models;
>>>>>>> as-it-was
        }
        self.tells_renewal(agent);
    }

    pub(crate) fn hears_efforts(self: &Arc<Self>, agent: &str, model: &str, choices: Vec<String>) {
        let models = {
            let mut known = lock(&self.models);
            let Some(models) = known.get_mut(agent) else { return };
            if !efforts(&mut models.all, model, choices) {
                return;
            }
            models.all.clone()
        };
        self.tells_models(agent, models);
    }

    /// A talk of the person has said it.
    pub(crate) fn hears_who(
        self: &Arc<Self>,
        agent: &str,
        signed_in: Option<bool>,
        mut models: Vec<ModelInfo>,
        selected: Option<&str>,
        opened: Instant,
    ) {
        let changed = if models.is_empty() {
            false
        } else {
            // Model freshness belongs to the catalog. Signing in or out cannot change its date.
            let mut known = lock(&self.models);
            let mut old = known.get_mut(agent);
            if signed_in.is_none()
                && let Some(catalog) = old.as_deref_mut()
                && catalog.at > opened
            {
                // A switch repeats the old list. Only the selected model is new, including its default.
                let Some(next) = models.into_iter().find(|it| Some(it.id.as_str()) == selected) else { return };
                let Some(current) = catalog.all.iter_mut().find(|it| it.id == next.id) else { return };
                if *current == next {
                    return;
                }
                *current = next;
                models = catalog.all.clone();
                true
            } else {
                if signed_in.is_none()
                    && let Some(old) = &old
                {
                    learned(&mut models, &old.all, selected);
                }
                let changed = old.is_none_or(|old| old.all != models);
                known.insert(agent.into(), Catalog { at: opened, all: models.clone() });
                changed
            }
        };
        let Some(signed_in) = signed_in else {
            if changed {
                self.tells_models(agent, models);
            }
            return;
        };
        let name = of_account(agent).0;
        if self.key_in_use(name) == agent {
            if signed_in {
                lock(&self.mute).remove(name);
            } else {
                lock(&self.mute).insert(name.into());
            }
            let mut lately = lock(&self.lately);
            let info = lately.remove(name).and_then(|it| it.info);
            let info = info.map(|it| AgentInfo { signed_in: Some(signed_in), ..it });
            lately.insert(name.into(), Last { at: Instant::now(), signed_in: Some(signed_in), info });
        }
        let known = self.said(agent).unwrap_or_default();
        let version = lock(&self.versions).get(name).cloned().filter(|it| !it.is_empty());
        let (models, of) = if models.is_empty() {
            (known.models.clone(), known.of)
        } else {
            let project = |w: &mut Write| Ok(w.thing(thing)?.map(|it| it.workspace));
            (models, self.write(Keep::Soon, project).ok().flatten())
        };
        let version = version.unwrap_or_else(|| known.version.clone());
        let said = Said { version, signed_in, models, of, out: false };
        if said != known {
            self.says(agent, &said);
        }
    }

    /// What it does behind `/` in this folder. `typed`: somebody wants to know it now, so a talk may be opened for it.
    pub(crate) async fn behind(self: &Arc<Self>, agent: &dyn Agent, folder: PathBuf, typed: bool) -> Vec<Slash> {
        let all = self.asking(agent, agent.slashes(folder.clone())).await;
        if !all.is_empty() {
            return all;
        }
        let key = health::key(SAID, &format!("{} {}", agent.name(), tools::key(&folder)));
        let known = || self.write(Keep::Soon, |w| w.kept::<Behind>(SAID, key)).ok().flatten().unwrap_or_default();
        if !typed {
            return known().all;
        }
        let gate = self.gate(agent.name());
        let _asks = gate.asks.read().await;
        let one = self.one_asks(agent.name());
        let _one = one.lock().await;
        let (known, version) = (known(), lock(&self.versions).get(agent.name()).cloned());
        // Before the first look nobody knows the version, and what lies there will do.
        if version.as_ref().is_none_or(|it| *it == known.version) && (0..OLD).contains(&(now() - known.at)) {
            return known.all;
        }
        let is_in = lock(&self.lately).get(agent.name()).and_then(Last::available);
        let is_in = is_in.or_else(|| Some(self.said(agent.name())?.signed_in)) == Some(true);
        if !is_in || lock(&self.mute).contains(agent.name()) {
            return known.all;
        }
        let Some(it) = self.says_in_a_talk(agent, folder, true).await else { return known.all };
        if it.signed_in == Some(false) {
<<<<<<< the-base
            self.hears_who(ThingId::default(), agent.name(), false, vec![]);
||||||| 8ce786ddd7
            self.hears_who(agent.name(), false, vec![]);
=======
            self.hears_who(agent.name(), Some(false), vec![], None, Instant::now());
>>>>>>> as-it-was
            return known.all;
        }
        let it = Behind { version: version.unwrap_or_default(), at: now(), all: it.slashes };
        let _ = self.write(Keep::Soon, |w| w.keep(SAID, key, Some(&it)));
        it.all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, efforts: &[&str]) -> ModelInfo {
        ModelInfo {
            id: id.into(),
            label: id.into(),
            efforts: efforts.iter().copied().map(String::from).collect(),
            usual: efforts.first().copied().map(String::from),
            is: None,
        }
    }

    #[test]
    fn a_list_of_models_does_not_mean_the_agent_can_work_without_a_sign_in() {
        let info = AgentInfo { models: vec![model("first", &[])], ..AgentInfo::default() };
        let mut last = Last { at: Instant::now(), signed_in: None, info: Some(info) };
        assert_eq!(last.available(), None);
        if let Some(info) = &mut last.info {
            info.works_without_sign_in = true;
        }
        assert_eq!(last.available(), Some(true));
        assert_eq!(last.signed_in, None);
        for answer in [false, true] {
            last.signed_in = Some(answer);
            assert_eq!(last.available(), Some(answer));
        }
    }

    #[test]
    fn when_a_model_loses_its_efforts_only_unobserved_choices_survive() {
        let known = [model("first", &["high"]), model("other", &["max", "default"])];
        let mut next = [model("first", &[]), model("other", &[])];
        // At startup the selected model comes first. It no longer has thought_level.
        learned(&mut next, &known, Some("first"));
        assert_eq!(next, [model("first", &[]), known[1].clone()]);
        let mut switched = [model("first", &[]), model("other", &[])];
        learned(&mut switched, &known, Some("other"));
        assert_eq!(switched, [known[0].clone(), model("other", &[])]);
    }

    #[test]
    fn another_talk_cannot_forget_learned_efforts_or_bring_back_a_disconnected_model() {
        let known = [model("first", &["high"]), model("other", &["max", "default"]), model("gone", &["low"])];
        let mut next = [model("first", &["low"]), model("other", &[]), model("new", &[])];
        learned(&mut next, &known, Some("first"));
        assert_eq!(next, [model("first", &["low"]), model("other", &["max", "default"]), model("new", &[])]);
        // A saved selection is no evidence of a default.
        assert!(!efforts(&mut next, "gone", vec!["high".into()]));
        assert!(efforts(&mut next, "new", vec!["low".into()]));
        assert!(!efforts(&mut next, "new", vec!["low".into()]));
        assert_eq!(next[2].usual, None);
        assert_eq!(next[2].efforts, ["low"]);
        assert_eq!(next[0].id, "first");
        assert!(efforts(&mut next, "other", vec!["max".into()]));
        assert_eq!(next[1].usual.as_deref(), Some("max"));
        assert!(efforts(&mut next, "other", vec![]));
        assert_eq!(next[1].usual, None);
    }
}
