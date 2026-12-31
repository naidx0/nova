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
use asks::{Found, Seen};
pub use fits::{Room, room};
use nova_agents::Agent;
use nova_model::{
    Down, ModelInfo, No, NoCode, Outcome, Pick, ThingId,
    local::{DoLocal, Goes, Local, LocalIs, LocalModel, Missing, OLLAMA, STUDIO, runs_here},
};
use nova_store::Keep;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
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
    /// What Nova made in Ollama, by its name there.
    made: HashMap<String, Made>,
    /// Being set up when this engine ended.
    goes: Option<Job>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Made {
    /// The name of the one that it was made of.
    from: String,
    /// Another one under the same name is not Nova's. Empty: it is being made.
    digest: String,
    /// Which one `from` was then. Another one under that name has nothing to do with it.
    source: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Job {
    id: String,
    /// So much the press said there is to download. 0: it said nothing of that.
    gets: u64,
    n: u64,
}

pub(crate) struct Here {
    told: Mutex<Local>,
    seen: Mutex<Seen>,
    known: asks::Known,
    /// What each agent named by itself, before those of this computer were put right in it, and whether somebody is signed in.
    named: Mutex<HashMap<String, (Vec<ModelInfo>, Option<bool>)>>,
    /// Which models somebody works with, each by a number of its own: see `Works`.
    busy: Mutex<HashMap<u64, Busy>>,
    /// Held by whoever makes room for a model and loads it. The next one sees what came of that.
    loads: tokio::sync::Mutex<()>,
    news: Notify,
    /// Held by whoever looks: the one that comes meanwhile would see the same.
    looks: tokio::sync::Mutex<()>,
    /// The number of what is being set up. With another number, or none, the one before is over.
    job: watch::Sender<u64>,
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
            busy: Mutex::default(),
            loads: tokio::sync::Mutex::default(),
            job: watch::Sender::new(0),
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
    if let Some(job) = host.saved_local().goes {
        host.sets_up(&job.id, job.gets);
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
        let mut seen = self.local.known.look(&places, own).await;
        seen.knows(&saved.made);
        let looks = move || ((places.room)(), (places.free)());
        let (room, free) = tokio::task::spawn_blocking(looks).await.unwrap_or((Room { card: None, all: 0 }, None));
        // What changes all the time is no news below a tenth of a gigabyte.
        let free = free.map(|it| it - it % 100_000_000);
        let here = rows(&seen, &saved, room);
        let missing = self.missing_local(&seen);
        let offers = if here.iter().any(|it| it.is == LocalIs::Ready) { vec![] } else { offers(&seen, room) };
        *lock(&self.local.seen) = seen;
        self.tells_local(|it| {
            let goes = it.goes.take();
            *it = Local { looks: false, memory: room.whole(), most: room.most(), free, missing, here, offers, goes };
        });
        self.picks_local();
    }

    /// Without another program for models it takes Ollama, also for one of its own, and always an agent that works with them.
    fn missing_local(&self, seen: &Seen) -> Vec<Missing> {
        let goes = lock(&self.local.told).goes.clone().filter(|it| it.no.is_empty());
        let wants = goes.is_some_and(|it| it.id.starts_with(OLLAMA) && seen.find(&it.id).is_none());
        let ollama = (!seen.ollama && (wants || seen.all.is_empty())).then(|| Missing {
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
    pub(crate) async fn with_local(
        self: &Arc<Self>,
        agent: &dyn Agent,
        models: Vec<ModelInfo>,
        signed_in: Option<bool>,
    ) -> Vec<ModelInfo> {
        if !agent.runs_local() || self.limits.local.is_none() {
            return models;
        }
        lock(&self.local.named).insert(agent.name().into(), (models.clone(), signed_in));
        let _ = timeout(WAITS, self.looks_local()).await;
        self.put_right(models)
    }

    fn put_right(&self, named: Vec<ModelInfo>) -> Vec<ModelInfo> {
        let here = lock(&self.local.told).here.clone();
        put_right(named, &here, &lock(&self.local.seen))
    }

    /// Another one can be chosen now, or one is gone.
    fn picks_local(self: &Arc<Self>) {
        for agent in self.local_agents() {
            let Some((named, signed_in)) = lock(&self.local.named).get(agent.name()).cloned() else { continue };
            let models = self.put_right(named);
            let was = lock(&self.models).insert(agent.name().into(), models.clone());
            if was.is_none_or(|was| was == models) {
                continue;
            }
            // Nobody has to sign in for one of these.
            let signed_in = if models.iter().any(|it| it.here.is_some()) { Some(true) } else { signed_in };
            if let Some(info) = lock(&self.lately).get_mut(agent.name()).and_then(|it| it.info.as_mut()) {
                (info.signed_in, info.models) = (signed_in, models);
            }
            self.tells_models(agent.name(), signed_in);
        }
    }

    /// The owner's own hand. It is not written down as other acts are: one of them holds a key.
    pub(crate) async fn does_local(self: &Arc<Self>, act: &DoLocal) -> Outcome {
        if self.limits.local.is_none() {
            return no(NoCode::Missing, "Nova looks for no models on this computer.");
        }
        let gone = || no(NoCode::Missing, "This model is not here any more.");
        let goes = lock(&self.local.told).goes.clone().filter(|it| it.no.is_empty());
        match act {
            DoLocal::SetUp(id) | DoLocal::Get { id, .. } => {
                if goes.as_ref().is_some_and(|it| it.id == *id) {
                    return Outcome::Ok;
                }
                let gets = if let DoLocal::Get { size, .. } = act { *size } else { 0 };
                let there = {
                    let told = lock(&self.local.told);
                    told.here.iter().any(|it| it.id == *id)
                        || gets > 0 && told.offers.iter().any(|it| it.id == *id && it.size == gets)
                };
                if goes.is_none() && !there {
                    return gone();
                }
                if goes.is_some() || !self.sets_up(id, gets) {
                    return no(NoCode::Late, "Another model is being set up. Stop that one first.");
                }
            }
            DoLocal::Stop => {
                let mut n = 0;
                self.tells_local(|it| {
                    it.goes = None;
                    self.local.job.send_modify(|job| {
                        *job += 1;
                        n = *job;
                    });
                });
                // Somebody can have pressed for the next one since.
                self.saves_local(|it| it.goes = it.goes.take().filter(|job| job.n > n));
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
                let same = |it: Goes| {
                    let seen = lock(&self.local.seen);
                    seen.first(&it.id) == seen.first(id)
                };
                if goes.is_some_and(same) {
                    return no(NoCode::Late, "It is being set up. Stop that first.");
                }
                let host = self.clone();
                self.spawn(async move {
                    // Somebody can have put another one there under the same name since.
                    host.looks_local().await;
                    let now = lock(&host.local.seen).all.iter().find(|it| it.id == found.id).cloned();
                    if let Some(now) = now.filter(|it| it.digest == found.digest) {
                        host.deletes(&now).await;
                        host.looks_local().await;
                    }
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
                    // The one of before must not go to the next program.
                    _ if self.servers.has_keys() => self.servers.keys(|keys| keys.remove(KEY)).await,
                    _ => Ok(()),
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
    /// nobody looked for it here. Asked before each turn: its program may have let go of it since, or keep less in mind.
    pub(crate) async fn begins_local(
        self: &Arc<Self>,
        agent: &dyn Agent,
        pick: &Pick,
        thing: Option<ThingId>,
    ) -> Result<Option<nova_agents::Here>, String> {
        let Some(id) = pick.model.as_deref().filter(|it| agent.runs_local() && runs_here(it)) else { return Ok(None) };
        if self.limits.local.is_none() {
            return Ok(None);
        }
        let _one = self.local.loads.lock().await;
        // It was looked at when somebody opened Nova, and what runs it may have been started since.
        self.looks_local().await;
        let all = self.saved_local().tried;
        let ready = |it: &&Found| all.get(&it.id).is_some_and(|one| one.no.is_empty() && one.digest == it.digest);
        let found = {
            let seen = lock(&self.local.seen);
            seen.made_of(id).filter(ready).or_else(|| seen.find(id)).cloned()
        };
        let Some(found) = found else {
            return Err("This model does not answer. Is the program that runs it open?".into());
        };
        let begins = |change: &dyn Fn(&mut Busy)| {
            let mut busy = lock(&self.local.busy);
            busy.values_mut().filter(|it| thing.is_some() && it.thing == thing && !it.begun).for_each(change);
        };
        begins(&|it| it.model.clone_from(&found.id));
        let tried = all.get(&found.id).cloned().unwrap_or_default();
        self.frees(&found, tried.keeps).await?;
        if found.id.starts_with(STUDIO) && found.holds.as_ref().is_none_or(|it| it.keeps < tried.keeps) {
            self.loads(&found, tried.keeps).await?;
        }
        begins(&|it| it.begun = true);
        let held = found.holds.as_ref().map_or(0, |it| it.keeps);
        let keeps = [found.keeps, tried.keeps, held].into_iter().find(|it| *it > 0).unwrap_or(0);
        Ok(Some(nova_agents::Here { model: found.id, url: found.at.url, key: found.at.key, keeps }))
    }

    /// This session begins to work with this model. `begins_local` says when it is loaded.
    pub(crate) fn works_local(self: &Arc<Self>, thing: ThingId, pick: &Pick) -> Option<Works> {
        let model = pick.model.clone().filter(|it| runs_here(it))?;
        Some(self.works_with(Busy { thing: Some(thing), model, begun: false }))
    }

    fn works_with(self: &Arc<Self>, it: Busy) -> Works {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        lock(&self.local.busy).insert(n, it);
        Works(self.clone(), n)
    }

    /// The same without a message: its program works on, or begins by itself, with the model that it has.
    pub(crate) fn works_on(
        self: &Arc<Self>,
        thing: ThingId,
        here: Option<&nova_agents::Here>,
        works: &mut Option<Works>,
        does: bool,
    ) {
        match here.filter(|_| does) {
            Some(it) if works.is_none() => {
                *works = Some(self.works_with(Busy { thing: Some(thing), model: it.model.clone(), begun: true }));
            }
            Some(_) => {}
            None => *works = None,
        }
    }
}

struct Busy {
    /// Nothing: it is being set up.
    thing: Option<ThingId>,
    model: String,
    /// It has its place in memory, or gets it with the next word. Before that it only waits for one.
    begun: bool,
}

/// As long as this is held somebody works with this model, and nobody takes that out of the memory.
pub(crate) struct Works(Arc<Host>, u64);

impl Drop for Works {
    fn drop(&mut self) {
        lock(&self.0.local.busy).remove(&self.1);
    }
}

/// Whether a program that runs with the one can go on with the other.
pub(crate) fn still(was: Option<&nova_agents::Here>, is: Option<&nova_agents::Here>) -> bool {
    match (was, is) {
        (None, None) => true,
        // 0: nobody says it as long as the model is not loaded.
        (Some(was), Some(is)) => {
            let keeps = was.keeps == is.keeps || was.keeps == 0 || is.keeps == 0;
            (&was.model, &was.url, &was.key) == (&is.model, &is.url, &is.key) && keeps
        }
        _ => false,
    }
}

/// A model and what Nova made of it are one.
fn rows(seen: &Seen, saved: &Saved, room: Room) -> Vec<LocalModel> {
    let ours: Vec<&str> = seen.all.iter().filter(|it| !it.of.is_empty()).map(|it| &*it.of).collect();
    let mut all: Vec<LocalModel> =
        seen.all.iter().filter(|it| !ours.contains(&&*it.id)).map(|it| row(it, saved, room)).collect();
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
fn offers(seen: &Seen, room: Room) -> Vec<LocalModel> {
    let mut all = fits::offers(room);
    all.retain(|it| !seen.names.keys().any(|name| it.id == format!("{OLLAMA}/{name}")));
    all
}

/// The agent names what its program finds. Of those it names a model that cannot do it, one that runs elsewhere under the name
/// of this computer, and the same one twice.
fn put_right(named: Vec<ModelInfo>, here: &[LocalModel], seen: &Seen) -> Vec<ModelInfo> {
    let of = |id: &str| here.iter().find(|it| it.id == id || seen.first(&it.id) == id);
    let mut all: Vec<ModelInfo> = vec![];
    let ready = here.iter().filter(|it| it.is == LocalIs::Ready);
    let whole = |row: &LocalModel| {
        let like = named.iter().find(|it| seen.first(&it.id) == seen.first(&row.id));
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
            None if seen.ollama && it.id.starts_with(&format!("{OLLAMA}/")) => {}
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
            label: name.into(),
            size: 7 * GIGA,
            digest: "a".into(),
            ..Found::default()
        }
    }

    fn seen(ollama: bool, all: &[Found]) -> Seen {
        Seen { ollama, all: all.to_vec(), ..Seen::default() }
    }

    /// Nova made it of the other one.
    fn made(id: &str, of: &str) -> Found {
        Found { of: of.into(), label: found(of).label, ..found(id) }
    }

    fn at(all: Vec<Found>, tried: &[(&str, Tried)]) -> Vec<LocalModel> {
        let tried = tried.iter().map(|(id, it)| ((*id).to_owned(), it.clone())).collect();
        let saved = Saved { tried, ..Saved::default() };
        rows(&seen(true, &all), &saved, Room { card: None, all: 24 * GIGA })
    }

    #[test]
    fn a_model_and_what_nova_made_of_it_are_one_row() {
        let tried = Tried { digest: "a".into(), keeps: 65_536, takes: 9, ..Tried::default() };
        let id = "ollama/one-nova:9b";
        let all =
            at(vec![found("ollama/one:9b"), made(id, "ollama/one:9b"), found("ollama/two:9b")], &[(id, tried.clone())]);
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
        let all = vec![
            found("ollama/one:9b"),
            made("ollama/one-nova:9b", "ollama/one:9b"),
            found("ollama/two:9b"),
            found("ollama/mute:9b"),
            found("llama.cpp/three"),
        ];
        let here = at(
            all.clone(),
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
            put_right(named.to_vec(), &here, &seen(ollama, &all))
                .into_iter()
                .map(|it| (it.id, it.here.is_some()))
                .collect::<Vec<_>>()
        };
        let own = |id: &str| (id.to_owned(), true);
        let is =
            [own("ollama/one-nova:9b"), own("llama.cpp/three"), ("deepseek/far".into(), false), own("ollama/two:9b")];
        assert_eq!(ids(true), is);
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
