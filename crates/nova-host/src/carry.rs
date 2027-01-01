//! What a person added at one of their computers, for another one of theirs. The other one is asked what there is, and only
//! after the yes for the files of what was ticked, by the stamp of what stood there. So nothing of it is on this computer
//! before that.
//!
//! Between them is the line on which services go, too: only for computers that are paired, and never for a guest. Each side
//! looks for keys by itself, the one that has them before it says a word, and this one before it writes one down.

use crate::{
    Host,
    memory::secret,
    servers::across::{AWAY, OPENS, Pipe, UNKNOWN},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use nova_link::{Computer, Ear, Line, Out};
use nova_model::{
    Ms, No, NoCode,
    carry::{Arrived, AskCarry, Beside, Carried, CarriedFile, Carries, Carry, Coming, FromCarry, GotCarry, Ticked},
};
use nova_store::{Keep, no};
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{task::spawn_blocking, time::timeout};
use uuid::Uuid;

type Came<T> = Result<T, No>;

pub(crate) const HERE: &str = "It is here already";
/// What came is not what was asked for.
pub(crate) const ANOTHER: &str = "It is not what you looked at";
const KEY: &str = "A key is in it";
const NOT_PAIRED: &str = "That computer is no longer paired with this one.";
/// It hangs up. An older Nova does, and so does one that takes nobody any more.
const SILENT: &str = "The other computer gave no answer. It may need the new Nova.";
const LOOKS: Duration = Duration::from_secs(20);
const FETCHES: Duration = Duration::from_secs(120);
/// Far more than anybody has.
const MOST: usize = 4096;
/// What was ticked can come later all the same: it was there, as the list says.
const LATER: [&str; 3] = [AWAY, UNKNOWN, SILENT];
/// What the window said that is here: extensions and settings.
const HAS: &str = "carries";

pub(crate) fn ms(at: SystemTime) -> Option<Ms> {
    at.duration_since(UNIX_EPOCH).ok().and_then(|it| Ms::try_from(it.as_millis()).ok())
}

pub(crate) fn packs(path: String, body: &[u8], runs: bool) -> CarriedFile {
    CarriedFile { path, body: STANDARD.encode(body), runs }
}

fn failed(words: impl Into<String>) -> No {
    no(NoCode::Failed, words)
}

/// Which part it is, and nothing of what stands in it.
fn masks(does: &str) -> String {
    match does.split_once(": ") {
        Some((part, _)) if !secret(part) => format!("{part}: ***"),
        _ => "***".into(),
    }
}

/// With a key in any word of it only what it is made of is said, and that it stays. On both sides, since neither knows the
/// other's.
fn clean(mut it: Carried) -> Carried {
    let starts = serde_json::to_string(&it.starts).unwrap_or_default();
    let all = [&it.about, &it.from, &starts].into_iter().chain(&it.does).chain(&it.wants).chain(&it.value);
    if all.into_iter().any(|word| secret(word)) {
        it.stays.get_or_insert(KEY.into());
    }
    if secret(&it.key) || secret(&it.name) {
        (it.key, it.name, it.stays) = ("?".into(), "?".into(), Some(KEY.into()));
    }
    if it.stays.is_some() {
        (it.about, it.from, it.value) = (String::new(), String::new(), None);
        (it.wants, it.starts) = (vec![], vec![]);
        it.does.iter_mut().filter(|it| secret(it)).for_each(|it| *it = masks(it));
    }
    let short = |text: &mut String, most: usize| {
        text.retain(|c| !c.is_control());
        text.truncate(text.floor_char_boundary(most));
    };
    short(&mut it.name, 200);
    short(&mut it.about, 4096);
    short(&mut it.from, 200);
    it.stays.iter_mut().for_each(|it| short(it, 300));
    it
}

/// Of a setting or an extension: whether both computers have the same.
fn stamp(it: &Carried) -> Uuid {
    let whole = (it.kind, &it.key, &it.value);
    Uuid::new_v5(&Uuid::NAMESPACE_OID, &serde_json::to_vec(&whole).unwrap_or_default())
}

fn is_windows(kind: Carries) -> bool {
    matches!(kind, Carries::Extension | Carries::Setting)
}

impl Host {
    /// All that is on this computer, for another one of the person.
    fn carried(self: &Arc<Self>) -> Came<Vec<Carried>> {
        let mut all = self.carried_plugins()?;
        all.extend(self.carried_services()?);
        all.extend(self.carried_skills());
        all.extend(self.said_by_windows()?);
        all.truncate(MOST);
        Ok(all.into_iter().map(clean).collect())
    }

    fn said_by_windows(self: &Arc<Self>) -> Came<Vec<Carried>> {
        let kept = self.write(Keep::Soon, |w| w.kept::<Vec<Carried>>(HAS, Uuid::nil()));
        Ok(kept.map_err(crate::failed)?.unwrap_or_default())
    }

    /// With when each was changed, as far as the engine saw it. What was there when it heard of it first has no time.
    fn windows_say(self: &Arc<Self>, all: Vec<Carried>) -> Came<()> {
        self.write(Keep::Soon, |w| {
            let before = w.kept::<Vec<Carried>>(HAS, Uuid::nil())?;
            let now = w.now;
            let one = |it: Carried| {
                let mut it = clean(it);
                it.stamp = stamp(&it);
                let same = |had: &&Carried| (had.kind, &had.key) == (it.kind, &it.key);
                let had = before.iter().flatten().find(same).filter(|had| had.stamp == it.stamp);
                it.at = it.at.or(had.map_or(before.is_some().then_some(now), |had| had.at));
                it
            };
            let all: Vec<_> = all.into_iter().filter(|it| is_windows(it.kind)).take(MOST).map(one).collect();
            if before.as_ref() == Some(&all) { Ok(()) } else { w.keep(HAS, Uuid::nil(), Some(&all)) }
        })
        .map_err(crate::failed)
    }

    pub(crate) async fn asked_to_carry(self: &Arc<Self>, ask: AskCarry) -> Came<GotCarry> {
        match ask {
            AskCarry::Has(all) => self.windows_say(all).map(|()| GotCarry::Has),
            AskCarry::From { road } => {
                let mut pipe = Pipe::opens(&self.peer(&road).await?).await?;
                let (_, all) = lists(&mut pipe).await?;
                let host = self.clone();
                let looks = move || {
                    // Each kind is read once, and not for every one of the other computer.
                    let mut own = HashMap::new();
                    let mut one = |it: Carried| {
                        let own = match own.entry(it.kind) {
                            Entry::Occupied(own) => own.into_mut(),
                            Entry::Vacant(own) => own.insert(host.own(it.kind)?),
                        };
                        host.beside(it, own)
                    };
                    all.into_iter().map(&mut one).collect::<Came<Vec<_>>>()
                };
                spawn_blocking(looks)
                    .await
                    .map_err(|_| failed("Nova could not look at this computer."))?
                    .map(GotCarry::There)
            }
            AskCarry::Bring { road, all } => self.brings_over(&road, all).await.map(GotCarry::Came),
        }
    }

    pub(crate) async fn peer(&self, road: &str) -> Came<Computer> {
        let all = timeout(LOOKS, self.computers()).await.map_err(|_| failed(OPENS))??;
        all.into_iter().find(|it| it.id == road).ok_or_else(|| no(NoCode::Missing, NOT_PAIRED))
    }

    /// All of this kind that is here. A service is looked for by what it starts, and not in a list.
    fn own(self: &Arc<Self>, kind: Carries) -> Came<Vec<Carried>> {
        match kind {
            Carries::Plugin => self.carried_plugins(),
            Carries::Skill => Ok(self.carried_skills()),
            Carries::Service => Ok(vec![]),
            Carries::Extension | Carries::Setting => self.said_by_windows(),
        }
    }

    /// How one of the other computer stands to what is here now.
    fn beside(self: &Arc<Self>, it: Carried, own: &[Carried]) -> Came<Coming> {
        if let Some(why) = it.stays.clone() {
            return Ok(Coming { it, beside: Beside::Stays(why) });
        }
        let beside = match (own.iter().find(|had| (had.kind, &had.key) == (it.kind, &it.key)), it.kind) {
            (Some(had), _) if had.stamp == it.stamp => Beside::Same,
            (Some(had), _) => Beside::Other(had.at),
            (None, Carries::Plugin) => self.plugin_beside(&it)?,
            (None, Carries::Skill) => self.skill_beside(&it)?,
            (None, Carries::Service) => self.service_beside(&it)?,
            (None, Carries::Extension | Carries::Setting) => Beside::Missing,
        };
        let lacks = if beside == Beside::Missing { crate::servers::carries::lacks(&it.starts) } else { None };
        Ok(Coming { it, beside: lacks.map_or(beside, Beside::Stays) })
    }

    /// The person said yes to these, one after the other. What one of them cannot do keeps no other one back.
    async fn brings_over(self: &Arc<Self>, road: &str, ticked: Vec<Ticked>) -> Came<Vec<Arrived>> {
        let peer = self.peer(road).await?;
        let looks = async {
            let mut pipe = Pipe::opens(&peer).await?;
            let (computer, all) = lists(&mut pipe).await?;
            Came::Ok((pipe, computer, all))
        };
        let waits = |it: Ticked| Arrived { kind: it.kind, key: it.key, id: None, why: Some(AWAY.into()), waits: true };
        let mut ticked = ticked.into_iter().take(MOST);
        let (mut pipe, computer, all) = match looks.await {
            Err(no) if LATER.contains(&&*no.words) => return Ok(ticked.map(waits).collect()),
            it => it?,
        };
        let mut came = vec![];
        while let Some(one) = ticked.next() {
            let it = all.iter().find(|it| (it.kind, &it.key) == (one.kind, &one.key));
            let went = match it.filter(|it| it.stamp == one.stamp) {
                Some(it) => self.lands(&mut pipe, it.clone(), &one).await,
                None => Err(failed(format!("It changed on {computer} since you looked"))),
            };
            if went.as_ref().is_err_and(|no| LATER.contains(&&*no.words)) {
                came.extend(std::iter::once(one).chain(ticked).map(waits));
                break;
            }
            let (id, why) = went.map_or_else(|no| (None, Some(no.words)), |id| (id, None));
            came.push(Arrived { kind: one.kind, key: one.key, id, why, waits: false });
        }
        Ok(came)
    }

    async fn lands(self: &Arc<Self>, pipe: &mut Pipe, it: Carried, one: &Ticked) -> Came<Option<Uuid>> {
        // Once more, and now: something else may have come since the list was drawn.
        let (host, one_more) = (self.clone(), it.clone());
        let looks = move || host.beside(one_more, &host.own(it.kind)?);
        let looked = spawn_blocking(looks).await.map_err(|_| failed(ANOTHER))??;
        match looked.beside {
            Beside::Missing if is_windows(it.kind) => return Err(no(NoCode::Invalid, ANOTHER)),
            Beside::Missing => {}
            Beside::Same | Beside::Other(_) => return Err(failed(HERE)),
            Beside::Stays(why) => return Err(failed(why)),
        }
        if it.kind == Carries::Service {
            return self.lands_service(&it).await.map(Some);
        }
        let what = Carry::CarryFiles(one.clone());
        let asks = pipe.asks::<FromCarry>(&what, SILENT);
        let FromCarry::Files(files) = timeout(FETCHES, asks).await.map_err(|_| failed(SILENT))?? else {
            return Err(failed(ANOTHER));
        };
        let host = self.clone();
        let lands = move || {
            let one = |it: CarriedFile| Some((it.path, STANDARD.decode(it.body).ok()?, it.runs));
            let files = files.into_iter().map(one).collect::<Option<Vec<_>>>().ok_or_else(|| failed(ANOTHER))?;
            match it.kind {
                Carries::Plugin => host.lands_plugin(&it, files).map(Some),
                _ => host.lands_skill(&it, files).map(|()| None),
            }
        };
        spawn_blocking(lands).await.map_err(|_| failed("Nova could not write it down."))?
    }

    /// Another computer of the person asks. Before each word it is looked at whether it still may.
    pub(crate) async fn serves_carry(
        self: &Arc<Self>,
        mut what: Carry,
        ear: &mut Ear,
        line: &Line,
        active: &(dyn Fn() -> bool + Send + Sync),
    ) {
        while active() {
            let host = self.clone();
            let looks = move || match what {
                Carry::CarryList => host.carried().map(|all| FromCarry::List { computer: host.me.name.clone(), all }),
                Carry::CarryFiles(it) => {
                    let files = match it.kind {
                        Carries::Plugin => host.plugin_files(&it.key, it.stamp)?,
                        Carries::Skill => host.skill_files(&it.key, it.stamp),
                        _ => None,
                    };
                    let changed = || failed(format!("It changed on {} since you looked", host.me.name));
                    files.map(FromCarry::Files).ok_or_else(changed)
                }
            };
            let answer = spawn_blocking(looks).await.unwrap_or_else(|_| Err(failed("Nova could not look there.")));
            let Ok(out) = Out::words(&answer) else { return };
            if !active() {
                return;
            }
            line.send(out);
            let Ok(Ok(next)) = timeout(self.limits.idle, ear.next()).await else { return };
            what = next;
        }
    }
}

/// Of the other computer, and its name. What it says is looked at as anything else from outside.
async fn lists(pipe: &mut Pipe) -> Came<(String, Vec<Carried>)> {
    let asks = pipe.asks::<FromCarry>(&Carry::CarryList, SILENT);
    match timeout(LOOKS, asks).await.map_err(|_| failed(SILENT))?? {
        FromCarry::List { computer, all } => Ok((computer, all.into_iter().take(MOST).map(clean).collect())),
        FromCarry::Files(_) => Err(failed(ANOTHER)),
    }
}
