//! Models that run on this computer: what is there, what would fit, and the way from nothing to one that works. Nova brings
//! none by itself. It asks the programs that run them (`asks`), and an agent that can work with one takes it from there
//! (`Agent::runs_local`).
//!
//! A model counts as usable once it read a made-up file with a tool. Before that nobody knows: the lists of the makers say
//! what a model was made for, and not whether it does it here.

mod asks;
mod fits;
mod sets;

use crate::{Host, lock};
use asks::{Found, Seen, bare, is_ours};
pub use fits::{Room, room};
use nova_agents::Agent;
use nova_model::{
    Down, ModelInfo, No, NoCode, Outcome, Pick,
    local::{DoLocal, Local, LocalIs, LocalModel, Missing, OLLAMA, STUDIO, runs_here},
};
use nova_store::Keep;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{Notify, watch},
    time::{Instant, sleep, timeout},
};
use uuid::Uuid;

const KIND: &str = "local";
const KEY: &str = "local/address";
pub(crate) const NO_TOOLS: &str = "It cannot use tools.";
const TOO_LARGE: &str = "It is too large for this computer.";
const FORGETS: &str = "It keeps too little in mind for a task.";
/// So long after somebody looked Nova goes on to see whether a missing program is there.
const LOOKS_ON: Duration = Duration::from_secs(10 * 60);
/// How long the look at what is there may hold up the list of agents.
const WAITS: Duration = Duration::from_secs(8);

/// Where the programs answer that run models, each at the port of its maker.
#[derive(Clone, Copy)]
pub struct Places {
    pub ollama: &'static str,
    pub studio: &'static str,
    /// Its port changed once, so older ones answer at the second.
    pub llama: &'static [&'static str],
    pub room: fn() -> Room,
    /// Bytes that are free on the disk.
    pub free: fn() -> Option<u64>,
    /// Ollama is on this computer, whether it runs or not.
    pub has_ollama: fn() -> bool,
    /// Between two looks for a program that is to come, and after a download that broke off.
    pub pause: Duration,
    /// Between two words to the windows.
    pub news: Duration,
}

impl Default for Places {
    fn default() -> Self {
        Self {
            ollama: "http://127.0.0.1:11434",
            studio: "http://127.0.0.1:1234",
            llama: &["http://127.0.0.1:9931", "http://127.0.0.1:8080"],
            room,
            free: || crate::health::disk(&std::env::home_dir()?).ok().map(|it| it[0]),
            has_ollama: || {
                let app = std::path::Path::new("/Applications/Ollama.app");
                nova_agents::process::find(std::path::Path::new("ollama")).is_some()
                    || cfg!(target_os = "macos") && app.exists()
            },
            pause: Duration::from_secs(3),
            news: Duration::from_millis(500),
        }
    }
}

/// What came of a try. It counts for this very model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Tried {
    digest: String,
    /// Empty: it did it.
    no: String,
    takes: u64,
    keeps: u64,
    slow: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// The person typed it. Its key is in the store of the system.
    address: String,
    tried: HashMap<String, Tried>,
    /// Being set up when this engine ended.
    goes: String,
}

pub(crate) struct Here {
    told: Mutex<Local>,
    seen: Mutex<Seen>,
    known: asks::Known,
    /// What each agent named by itself, before those of this computer were put right in it.
    named: Mutex<HashMap<String, Vec<ModelInfo>>>,
    news: Notify,
    /// Held by whoever looks: the one that comes meanwhile would see the same.
    looks: tokio::sync::Mutex<()>,
    /// Told when what is being set up is to stop.
    stops: watch::Sender<u64>,
    asked: Mutex<Option<Instant>>,
}

impl Default for Here {
    fn default() -> Self {
        Self {
            told: Mutex::default(),
            seen: Mutex::default(),
            known: asks::Known::default(),
            named: Mutex::default(),
            news: Notify::new(),
            looks: tokio::sync::Mutex::default(),
            stops: watch::Sender::new(0),
            asked: Mutex::default(),
        }
    }
}

fn no(code: NoCode, words: &str) -> Outcome {
    Outcome::No(No { code, words: words.into() })
}

/// For whoever looks into it later. The person reads a sentence of Nova's.
fn log(what: &str, why: &dyn std::fmt::Debug) {
    // Not `eprintln`: that breaks when nobody can read it.
    _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("local models: {what}: {why:?}\n"));
}

/// Tells the windows, sees whether a missing program came, and goes on with what was cut off.
pub(crate) async fn keep(host: Arc<Host>) {
    let Some(places) = host.limits.local else { return };
    let id = host.saved_local().goes;
    if !id.is_empty() {
        host.looks_local().await;
        host.sets_up(&id);
    }
    loop {
        tokio::select! {
            () = host.local.news.notified() => {
                let told = lock(&host.local.told).clone();
                host.core().send(&Down::Local(told), |w| w.local && w.guest.is_none());
                sleep(places.news).await;
            }
            () = sleep(places.pause) => {
                let waits = !lock(&host.local.told).missing.is_empty()
                    && lock(&host.local.asked).is_some_and(|at| at.elapsed() < LOOKS_ON);
                if waits {
                    host.looks_local().await;
                }
            }
        }
    }
}

impl Host {
    fn saved_local(self: &Arc<Self>) -> Saved {
        self.write(Keep::Soon, |w| w.kept(KIND, Uuid::nil())).ok().flatten().unwrap_or_default()
    }

    fn saves_local(self: &Arc<Self>, change: impl FnOnce(&mut Saved)) {
        let _ = self.write(Keep::Disk, |w| {
            let mut it: Saved = w.kept(KIND, Uuid::nil())?.unwrap_or_default();
            change(&mut it);
            w.keep(KIND, Uuid::nil(), Some(&it))
        });
    }

    /// The windows hear it when it is another one than before.
    fn tells_local(&self, change: impl FnOnce(&mut Local)) {
        let told = &mut *lock(&self.local.told);
        let was = told.clone();
        change(told);
        if *told != was {
            self.local.news.notify_one();
        }
    }

    /// A window wants to see them. What is known already it hears at once.
    pub(crate) fn asked_local(self: &Arc<Self>, window: u64) {
        if let Some(it) = self.core().windows.get_mut(&window) {
            it.local = true;
        }
        *lock(&self.local.asked) = Some(Instant::now());
        if self.limits.local.is_some() && lock(&self.local.seen).all.is_empty() {
            lock(&self.local.told).looks = true;
        }
        self.local.news.notify_one();
        if self.limits.local.is_none() {
            // Nobody else tells it then.
            return self.core().send(&Down::Local(Local::default()), |w| w.local && w.guest.is_none());
        }
        let host = self.clone();
        self.spawn(async move { host.looks_local().await });
    }

    /// Those that work with such a model.
    fn local_agents(&self) -> impl Iterator<Item = &Arc<dyn Agent>> {
        self.agents.iter().filter(|it| it.runs_local())
    }

    /// What is there now. Everybody who wants to know hears it.
    pub(crate) async fn looks_local(self: &Arc<Self>) {
        let Some(places) = self.limits.local else { return };
        let _one = self.local.looks.lock().await;
        let saved = self.saved_local();
        let own = if saved.address.is_empty() {
            None
        } else {
            let key = self.servers.keys(|keys| keys.get(KEY)).await.ok().flatten();
            Some(asks::At { url: saved.address.clone(), key })
        };
        let seen = self.local.known.look(&places, own).await;
        let room = tokio::task::spawn_blocking(places.room).await.unwrap_or(Room { card: None, all: 0 });
        let here = rows(&seen, &saved, room);
        let missing = self.missing_local(&seen);
        let offers = if here.iter().any(|it| it.is == LocalIs::Ready) { vec![] } else { offers(&here, room) };
        *lock(&self.local.seen) = seen;
        self.tells_local(|it| {
            let goes = it.goes.take();
            *it = Local { looks: false, memory: room.whole(), most: room.most(), missing, here, offers, goes };
        });
        self.picks_local();
    }

    /// Without another program for models it takes Ollama, and always one that works with them.
    fn missing_local(&self, seen: &Seen) -> Vec<Missing> {
        let ollama = (!seen.ollama && seen.all.is_empty()).then(|| Missing {
            name: "Ollama".into(),
            page: "https://ollama.com/download".into(),
            there: self.limits.local.is_some_and(|it| (it.has_ollama)()),
            ..Missing::default()
        });
        let there = |it: &Arc<dyn Agent>| {
            let found = || it.program().and_then(nova_agents::process::find).is_some();
            self.core().here.contains(it.name()) || found()
        };
        let agent = self.local_agents().next().filter(|_| !self.local_agents().any(there));
        let agent = agent.map(|it| Missing { name: it.label(), agent: it.name().into(), ..Missing::default() });
        ollama.into_iter().chain(agent).collect()
    }

    /// What an agent named, with the models of this computer as they are. It looks for them itself while it is asked.
    pub(crate) async fn with_local(self: &Arc<Self>, agent: &dyn Agent, models: Vec<ModelInfo>) -> Vec<ModelInfo> {
        if !agent.runs_local() || self.limits.local.is_none() {
            return models;
        }
        lock(&self.local.named).insert(agent.name().into(), models.clone());
        let _ = timeout(WAITS, self.looks_local()).await;
        self.put_right(models)
    }

    fn put_right(&self, named: Vec<ModelInfo>) -> Vec<ModelInfo> {
        put_right(named, &lock(&self.local.told).here, lock(&self.local.seen).ollama)
    }

    /// Another one can be chosen now, or one is gone.
    fn picks_local(self: &Arc<Self>) {
        for agent in self.local_agents() {
            let Some(named) = lock(&self.local.named).get(agent.name()).cloned() else { continue };
            let models = self.put_right(named);
            let was = lock(&self.models).insert(agent.name().into(), models.clone());
            if was.is_none_or(|was| was == models) {
                continue;
            }
            if let Some(info) = lock(&self.lately).get_mut(agent.name()).and_then(|it| it.info.as_mut()) {
                // Nobody has to sign in for one of these.
                info.signed_in = if models.iter().any(|it| it.here.is_some()) { Some(true) } else { info.signed_in };
                info.models = models;
            }
            self.tells_renewal(agent.name());
        }
    }

    /// The owner's own hand. It is not written down as other acts are: one of them holds a key.
    pub(crate) async fn does_local(self: &Arc<Self>, act: &DoLocal) -> Outcome {
        if self.limits.local.is_none() {
            return no(NoCode::Missing, "Nova looks for no models on this computer.");
        }
        let gone = || no(NoCode::Missing, "This model is not here any more.");
        let (row, goes) = {
            let told = lock(&self.local.told);
            let id = match act {
                DoLocal::SetUp(id) | DoLocal::LetGo(id) | DoLocal::Delete(id) => id,
                _ => "",
            };
            let row = told.here.iter().chain(&told.offers).find(|it| it.id == id).cloned();
            (row, told.goes.clone().filter(|it| it.no.is_empty()))
        };
        match act {
            DoLocal::SetUp(id) => {
                if goes.as_ref().is_some_and(|it| it.id == *id) {
                    return Outcome::Ok;
                }
                if goes.is_some() {
                    return no(NoCode::Late, "Another model is being set up. Stop that one first.");
                }
                if row.is_none() {
                    return gone();
                }
                self.sets_up(id);
            }
            DoLocal::Stop => {
                self.saves_local(|it| it.goes.clear());
                self.local.stops.send_modify(|it| *it += 1);
                self.tells_local(|it| it.goes = None);
            }
            DoLocal::LetGo(id) => {
                let Some(found) = lock(&self.local.seen).find(id).cloned() else { return gone() };
                let host = self.clone();
                self.spawn(async move {
                    host.unloads(&found).await;
                    host.looks_local().await;
                });
            }
            DoLocal::Delete(id) => {
                let Some(found) = lock(&self.local.seen).find(id).cloned() else { return gone() };
                if !found.id.starts_with(OLLAMA) {
                    return no(NoCode::Invalid, &format!("Nova cannot delete it. Do that in {}.", found.by));
                }
                if goes.is_some_and(|it| bare(&it.id) == bare(id)) {
                    return no(NoCode::Late, "It is being set up. Stop that first.");
                }
                let host = self.clone();
                self.spawn(async move {
                    host.deletes(&found).await;
                    host.looks_local().await;
                });
            }
            DoLocal::Address { url, key } => {
                let typed = url.trim();
                let at = asks::address(typed);
                if at.is_none() && !typed.is_empty() {
                    let words = "Only a program on this computer, such as http://127.0.0.1:8000.";
                    return no(NoCode::Invalid, words);
                }
                let key = key.0.trim().to_owned();
                let kept = match &at {
                    Some(_) if !key.is_empty() => self.servers.keys(move |keys| keys.put(KEY, &key)).await,
                    _ => self.servers.keys(|keys| keys.remove(KEY)).await.or(Ok(())),
                };
                if let Err(words) = kept {
                    return no(NoCode::Failed, &words);
                }
                self.saves_local(|it| it.address = at.unwrap_or_default());
                let host = self.clone();
                self.spawn(async move { host.looks_local().await });
            }
        }
        Outcome::Ok
    }

    /// How the agent reaches the model it is to begin with, and that there is room for it. Nothing: it runs elsewhere, or
    /// nobody looked for it here.
    pub(crate) async fn begins_local(
        self: &Arc<Self>,
        agent: &dyn Agent,
        pick: &Pick,
    ) -> Result<Option<nova_agents::Here>, String> {
        let Some(id) = pick.model.as_deref().filter(|it| agent.runs_local() && runs_here(it)) else { return Ok(None) };
        if self.limits.local.is_none() {
            return Ok(None);
        }
        // It was looked at when somebody opened Nova, and what runs it may have been started since.
        self.looks_local().await;
        let Some(found) = lock(&self.local.seen).find(id).cloned() else {
            return Err("This model does not answer. Is the program that runs it open?".into());
        };
        let tried = self.saved_local().tried.get(&found.id).cloned().unwrap_or_default();
        self.frees(&found, tried.takes).await?;
        if found.id.starts_with(STUDIO) && found.holds.as_ref().is_none_or(|it| it.keeps < tried.keeps) {
            self.loads(&found, tried.keeps).await?;
        }
        let held = found.holds.as_ref().map_or(0, |it| it.keeps);
        let keeps = [found.keeps, tried.keeps, held].into_iter().find(|it| *it > 0).unwrap_or(0);
        Ok(Some(nova_agents::Here { url: found.at.url, key: found.at.key, keeps }))
    }
}

/// A model and what Nova made of it are one.
fn rows(seen: &Seen, saved: &Saved, room: Room) -> Vec<LocalModel> {
    let ours: Vec<String> = seen.all.iter().filter(|it| is_ours(&it.name)).map(|it| bare(&it.id)).collect();
    let mut all: Vec<LocalModel> =
        seen.all.iter().filter(|it| !ours.contains(&it.id)).map(|it| row(it, saved, room)).collect();
    let order = |it: &LocalModel| match it.is {
        LocalIs::Ready => 0,
        LocalIs::Untried => 1,
        LocalIs::No(_) => 2,
    };
    all.sort_by(|a, b| order(a).cmp(&order(b)).then_with(|| a.label.cmp(&b.label)));
    all
}

fn row(it: &Found, saved: &Saved, room: Room) -> LocalModel {
    let tried = saved.tried.get(&it.id).filter(|tried| tried.digest == it.digest);
    let holds = it.holds.clone().unwrap_or_default();
    // Its program runs it already, or it is the business of whoever set it up there.
    let given = it.size == 0 || it.holds.is_some();
    let fits = room.keeps(it.size, it.can);
    let known = [tried.map_or(0, |it| it.keeps), it.keeps, holds.keeps, fits.unwrap_or(0)];
    let keeps = known.into_iter().find(|it| *it > 0).unwrap_or(0);
    let is = match tried {
        _ if !it.no.is_empty() => LocalIs::No(it.no.clone()),
        Some(tried) if tried.no.is_empty() => LocalIs::Ready,
        Some(tried) => LocalIs::No(tried.no.clone()),
        None if it.can > 0 && it.can < fits::LEAST => LocalIs::No(FORGETS.into()),
        None if fits.is_none() && !given => LocalIs::No(TOO_LARGE.into()),
        None => LocalIs::Untried,
    };
    let guess = if it.size == 0 { 0 } else { fits::with(it.size, keeps) };
    LocalModel {
        id: it.id.clone(),
        label: it.label.clone(),
        by: it.by.clone(),
        size: it.size,
        takes: tried.map(|it| it.takes).filter(|it| *it > 0).unwrap_or(guess),
        keeps,
        holds: holds.all,
        slow: if it.holds.is_some() { holds.beside > 0 } else { tried.is_some_and(|it| it.slow) },
        is,
        words: String::new(),
    }
}

/// None that is here already.
fn offers(here: &[LocalModel], room: Room) -> Vec<LocalModel> {
    let mut all = fits::offers(room);
    all.retain(|it| !here.iter().any(|one| bare(&one.id) == it.id));
    all
}

/// The agent names what its program finds. Of those it names a model that cannot do it, one that runs elsewhere under the name
/// of this computer, and the same one twice.
fn put_right(named: Vec<ModelInfo>, here: &[LocalModel], ollama: bool) -> Vec<ModelInfo> {
    let of = |id: &str| here.iter().find(|it| it.id == id || bare(&it.id) == id);
    let mut all: Vec<ModelInfo> = vec![];
    let ready = here.iter().filter(|it| it.is == LocalIs::Ready);
    let whole = |row: &LocalModel| {
        let like = named.iter().find(|it| bare(&it.id) == bare(&row.id));
        ModelInfo {
            id: row.id.clone(),
            label: row.label.clone(),
            efforts: like.map(|it| it.efforts.clone()).unwrap_or_default(),
            usual: like.and_then(|it| it.usual.clone()),
            is: None,
            here: Some(row.size),
        }
    };
    all.extend(ready.map(whole));
    for it in &named {
        match of(&it.id) {
            Some(row) if row.is == LocalIs::Untried => {
                if !all.iter().any(|one| one.id == row.id) {
                    all.push(whole(row));
                }
            }
            Some(_) => {}
            // It is not among what Ollama has here: one of its cloud, or one that does not talk.
            None if ollama && it.id.starts_with(&format!("{OLLAMA}/")) => {}
            None => all.push(it.clone()),
        }
    }
    all
}

/// Whether the program has to begin anew for this model: what runs with one of this computer can reach no other, and the
/// other way round.
pub(crate) fn another(was: &Pick, is: &Pick) -> bool {
    let here = |it: &Pick| it.model.as_deref().is_some_and(runs_here);
    was.model != is.model && (here(was) || here(is))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fits::GIGA;

    fn found(id: &str) -> Found {
        let name = id.split_once('/').unwrap().1;
        Found {
            id: id.into(),
            name: name.into(),
            label: bare(name),
            size: 7 * GIGA,
            digest: "a".into(),
            ..Found::default()
        }
    }

    fn at(all: Vec<Found>, tried: &[(&str, Tried)]) -> Vec<LocalModel> {
        let tried = tried.iter().map(|(id, it)| ((*id).to_owned(), it.clone())).collect();
        let saved = Saved { tried, ..Saved::default() };
        rows(&Seen { ollama: true, all }, &saved, Room { card: None, all: 24 * GIGA })
    }

    #[test]
    fn a_model_and_what_nova_made_of_it_are_one_row() {
        let tried = Tried { digest: "a".into(), keeps: 65_536, takes: 9, ..Tried::default() };
        let id = "ollama/one-nova:9b";
        let all = at(vec![found("ollama/one:9b"), found(id), found("ollama/two:9b")], &[(id, tried.clone())]);
        let is: Vec<_> = all.iter().map(|it| (&*it.id, &*it.label, &it.is, it.takes)).collect();
        assert_eq!(is[0], (id, "one:9b", &LocalIs::Ready, 9));
        assert_eq!((is.len(), is[1].0, is[1].2), (2, "ollama/two:9b", &LocalIs::Untried));

        // Somebody put another model under its name.
        let other = Found { digest: "b".into(), ..found(id) };
        assert_eq!(at(vec![other], &[(id, tried)])[0].is, LocalIs::Untried);
    }

    #[test]
    fn one_that_cannot_work_here_says_why() {
        let small = Found { can: 8_192, ..found("ollama/small:1b") };
        let large = Found { size: 60 * GIGA, ..found("ollama/large:120b") };
        let runs = Found { holds: Some(asks::Holds { all: 20 * GIGA, beside: 1, keeps: 65_536 }), ..large.clone() };
        let is = |it: Found| at(vec![it], &[]).remove(0);
        assert_eq!(is(small).is, LocalIs::No(FORGETS.into()));
        assert_eq!(is(large).is, LocalIs::No(TOO_LARGE.into()));
        let runs = is(runs);
        assert_eq!((runs.is, runs.slow, runs.holds), (LocalIs::Untried, true, 20 * GIGA), "it runs, so it fits");
    }

    #[test]
    fn the_agent_names_each_once_and_none_that_runs_elsewhere() {
        let tried = Tried { digest: "a".into(), ..Tried::default() };
        let no = Tried { no: NO_TOOLS.into(), ..tried.clone() };
        let here = at(
            vec![
                found("ollama/one:9b"),
                found("ollama/one-nova:9b"),
                found("ollama/two:9b"),
                found("ollama/mute:9b"),
                found("llama.cpp/three"),
            ],
            &[("ollama/one-nova:9b", tried.clone()), ("ollama/mute:9b", no), ("llama.cpp/three", tried)],
        );
        let named = ["deepseek/far", "ollama/one:9b", "ollama/two:9b", "ollama/mute:9b", "ollama/huge:cloud"];
        let named = named.map(|id| ModelInfo {
            id: id.into(),
            label: id.into(),
            efforts: vec!["low".into()],
            usual: None,
            is: None,
            here: None,
        });
        let ids = |ollama| {
            put_right(named.to_vec(), &here, ollama)
                .into_iter()
                .map(|it| (it.id, it.here.is_some()))
                .collect::<Vec<_>>()
        };
        let own = |id: &str| (id.to_owned(), true);
        let all =
            [own("ollama/one-nova:9b"), own("llama.cpp/three"), ("deepseek/far".into(), false), own("ollama/two:9b")];
        assert_eq!(ids(true), all);
        assert!(ids(false).contains(&("ollama/huge:cloud".into(), false)), "nobody knows better");
    }

    #[test]
    fn a_program_begins_anew_between_here_and_elsewhere() {
        let pick = |model: &str, effort: &str| Pick {
            agent: "one".into(),
            model: (!model.is_empty()).then(|| model.into()),
            effort: Some(effort.into()),
        };
        for (was, is, anew) in [
            ("ollama/a", "deepseek/b", true),
            ("deepseek/b", "ollama/a", true),
            ("", "ollama/a", true),
            ("ollama/a", "ollama/b", true),
            ("ollama/a", "ollama/a", false),
            ("deepseek/a", "deepseek/b", false),
        ] {
            assert_eq!(another(&pick(was, "low"), &pick(is, "high")), anew, "{was} {is}");
        }
    }
}
