//! What some programs say only in a talk: who is signed in, their models, and what they do behind `/`. Asking opens a talk,
//! and for each the program may start the person's own servers. So it is kept with the version that said it, and every talk
//! that the person has says it anew (`Event::Who`).

use crate::{By, Host, Last, health, lock, tools};
use nova_agents::{Agent, Opened};
use nova_model::{AgentInfo, Listed, ModelInfo, Ms, Slash, ThingId, WorkspaceId, of_account};
use nova_store::{Keep, Write, now};
use serde::{Deserialize, Serialize};
use std::{env, path::PathBuf, sync::Arc};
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
}

/// Behind `/`, in one folder.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Behind {
    version: String,
    at: Ms,
    all: Vec<Slash>,
}

impl Host {
    fn said(self: &Arc<Self>, agent: &str) -> Option<Said> {
        self.write(Keep::Soon, |w| w.kept(SAID, health::key(SAID, agent))).ok().flatten()
    }

    fn says(self: &Arc<Self>, agent: &str, said: &Said) {
        let _ = self.write(Keep::Soon, |w| w.keep(SAID, health::key(SAID, agent), Some(said)));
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
        let said = lock(&self.lately).get(name).and_then(|it| it.signed_in);
        lock(&self.mute).contains(name) || said.or_else(|| Some(self.said(name)?.signed_in)) == Some(false)
    }

    /// What a look left open: of some only a talk says who is signed in. A program may bring up its sign-in in one, so by itself
    /// Nova opens it only where somebody was signed in, once for each version. Else what was said last stands until the person
    /// asks. Whoever calls this is the one that asks (`one_asks`).
    pub(crate) async fn with_said(self: &Arc<Self>, agent: &dyn Agent, info: AgentInfo, by: By) -> AgentInfo {
        // To open a talk in one that was silent would be to wait as long once more.
        let version = info.version.clone().filter(|it| !it.is_empty());
        let (name, Some(version)) = (agent.name(), version) else { return info };
        if info.signed_in == Some(false) || info.says_who && info.signed_in.is_some() {
            return info;
        }
        // Each sign-in keeps its own.
        let key = self.key_in_use(name);
        let known = self.said(&key);
        let was = known.as_ref().map(|it| it.signed_in);
        // A program can keep a sign-in that is worth nothing any more. Its last talk knew better.
        if info.signed_in.is_some() && was != Some(false) && !info.models.is_empty() {
            return info;
        }
        let new = known.as_ref().is_none_or(|it| it.version != version);
        let opens = match by {
            By::Person => new || was != Some(true),
            _ => new && was.or(info.signed_in) == Some(true) && !lock(&self.mute).contains(name),
        };
        let said = if opens { self.says_in_a_talk(agent, env::temp_dir(), false).await } else { None };
        if opens && said.is_none() && matches!(by, By::Person | By::Update) {
            return info;
        }
        let said = said.and_then(|it| {
            Some(Said { version: version.clone(), signed_in: it.signed_in?, models: it.models, of: None })
        });
        if let Some(said) = &said {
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

    /// A talk of the person has said it, that of this thread.
    pub(crate) fn hears_who(self: &Arc<Self>, thing: ThingId, agent: &str, signed_in: bool, models: Vec<ModelInfo>) {
        if !models.is_empty() {
            lock(&self.models).insert(agent.into(), models.clone());
        }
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
        let said = Said { version: version.unwrap_or_else(|| known.version.clone()), signed_in, models, of };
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
        let is_in = lock(&self.lately).get(agent.name()).and_then(|it| it.signed_in);
        let is_in = is_in.or_else(|| Some(self.said(agent.name())?.signed_in)) == Some(true);
        if !is_in || lock(&self.mute).contains(agent.name()) {
            return known.all;
        }
        let Some(it) = self.says_in_a_talk(agent, folder, true).await else { return known.all };
        if it.signed_in == Some(false) {
            self.hears_who(ThingId::default(), agent.name(), false, vec![]);
            return known.all;
        }
        let it = Behind { version: version.unwrap_or_default(), at: now(), all: it.slashes };
        let _ = self.write(Keep::Soon, |w| w.keep(SAID, key, Some(&it)));
        it.all
    }
}
