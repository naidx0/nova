//! What a person added at one of their computers, for another one of theirs. The other one is asked what there is, and only
//! after the yes for the files of what was ticked, by the stamp of what stood there. So nothing of it is on this computer
//! before that.
//!
//! Between them is the line on which services go, too: only for computers that are paired, and never for a guest. Each side
//! looks for keys by itself, the one that has them before it says a word, and this one before it writes one down.

mod swaps;
use crate::{
    Host,
    memory::secret,
    servers::across::{AWAY, OPENS, Pipe, UNKNOWN},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use nova_link::{Computer, Ear, Line, Out};
use nova_model::{
    Ms, No, NoCode, ServerId,
    carry::{
        Arrived, AskCarry, Beside, Carried, CarriedFile, Carries, Carry, Coming, FromCarry, GotCarry, Over, Stays,
        Ticked, Undone, Words, pair,
    },
};
use nova_store::{Keep, Write, no};
use std::{
    collections::{BTreeMap, HashMap, HashSet, hash_map::Entry},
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
/// So many lines of two skills one reads before the yes. Whoever wants all of it opens the skill.
const LINES: usize = 400;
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

/// What the windows said that is here, and what they are still to set.
fn said(w: &Write) -> nova_store::Result<Vec<Carried>> {
    let mut all = w.kept::<Vec<Carried>>(HAS, Uuid::nil())?.unwrap_or_default();
    for (key, to, at) in swaps::to_be(w)? {
        if let Some(it) = all.iter_mut().find(|it| it.kind == Carries::Setting && it.key == key) {
            (it.value, it.at) = (Some(to), Some(at));
            it.stamp = stamp(it);
        }
    }
    Ok(all)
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
        self.write(Keep::Soon, |w| said(w)).map_err(crate::failed)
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
                let it = lists(&mut pipe).await?;
                let host = self.clone();
                let puts = it.puts;
                let looks = move || {
                    // Each kind is read once, and not for every one of the other computer.
                    let mut own = HashMap::new();
                    let decided: HashSet<_> = host.decided()?.into_iter().chain(it.decided).collect();
                    let mut one = |it: Carried| {
                        let own = match own.entry(it.kind) {
                            Entry::Occupied(own) => own.into_mut(),
                            Entry::Vacant(own) => own.insert(host.own(it.kind)?),
                        };
                        let mut one = host.beside(it, own)?;
                        one.here = one.here.filter(|_| puts);
                        one.decided =
                            one.here.as_ref().is_some_and(|had| decided.contains(&pair(had.stamp, one.it.stamp)));
                        Ok(one)
                    };
                    it.all.into_iter().map(&mut one).collect::<Came<Vec<_>>>()
                };
                spawn_blocking(looks)
                    .await
                    .map_err(|_| failed("Nova could not look at this computer."))?
                    .map(GotCarry::There)
            }
            AskCarry::Bring { road, all } => self.brings_over(&road, all).await.map(GotCarry::Came),
            AskCarry::Swaps => {
                let host = self.clone();
                swaps::blocking(move || host.swapped()).await.map(GotCarry::Swaps)
            }
            AskCarry::Set(ids) => self.is_set(&ids).map(|()| GotCarry::Has),
            AskCarry::Undo { road, here, there } => {
                let mut came = self.undoes(here).await;
                if !there.is_empty() {
                    came.extend(self.undoes_there(&road, there).await);
                }
                Ok(GotCarry::Undone(came))
            }
            AskCarry::Words { road, one } => self.compares(&road, one).await.map(GotCarry::Words),
        }
    }

    pub(crate) async fn peer(&self, road: &str) -> Came<Computer> {
        let all = timeout(LOOKS, self.computers()).await.map_err(|_| failed(OPENS))??;
        all.into_iter().find(|it| it.id == road).ok_or_else(|| no(NoCode::Missing, NOT_PAIRED))
    }

    /// All of this kind that is here.
    fn own(self: &Arc<Self>, kind: Carries) -> Came<Vec<Carried>> {
        match kind {
            Carries::Plugin => self.carried_plugins(),
            Carries::Skill => Ok(self.carried_skills()),
            Carries::Service => self.carried_services(),
            Carries::Extension | Carries::Setting => self.said_by_windows(),
        }
    }

    /// How one of the other computer stands to what is here now.
    fn beside(self: &Arc<Self>, it: Carried, own: &[Carried]) -> Came<Coming> {
        if let Some(why) = it.stays.clone() {
            return Ok(Coming { it, beside: Beside::Stays(why), here: None, decided: false });
        }
        let had = own.iter().find(|had| (had.kind, &had.key) == (it.kind, &it.key));
        let beside = match (had, it.kind) {
            // It is the same one by what it starts, under whatever name.
            (_, Carries::Service) => self.service_beside(&it)?,
            (Some(had), _) if had.stamp == it.stamp => Beside::Same,
            (Some(had), _) => Beside::Other(had.at),
            (None, Carries::Plugin) => self.plugin_beside(&it)?,
            (None, Carries::Skill) => self.skill_beside(&it)?,
            (None, Carries::Extension | Carries::Setting) => Beside::Missing,
        };
        let lacks = if beside == Beside::Same { None } else { crate::servers::carries::lacks(&it.starts) };
        // An extension comes from its maker, and is the same one by its name.
        let can = matches!(beside, Beside::Other(_)) && lacks.is_none() && it.kind != Carries::Extension;
        let here = had.filter(|had| can && had.stays.is_none()).cloned().map(clean).filter(|had| had.stays.is_none());
        let lacks = lacks.filter(|_| beside == Beside::Missing);
        Ok(Coming { it, beside: lacks.map_or(beside, Beside::Stays), here, decided: false })
    }

    /// The person said yes to these, one after the other. What one of them cannot do keeps no other one back.
    async fn brings_over(self: &Arc<Self>, road: &str, ticked: Vec<Ticked>) -> Came<Vec<Arrived>> {
        let peer = self.peer(road).await?;
        let looks = async {
            let mut pipe = Pipe::opens(&peer).await?;
            let it = lists(&mut pipe).await?;
            Came::Ok((pipe, it.computer, it.all))
        };
        let waits = |it: Ticked| Arrived {
            kind: it.kind,
            key: it.key,
            id: None,
            why: Some(AWAY.into()),
            waits: true,
            swap: None,
        };
        let mut ticked = ticked.into_iter().take(MOST);
        let (mut pipe, computer, all) = match looks.await {
            Err(no) if LATER.contains(&&*no.words) => return Ok(ticked.map(waits).collect()),
            it => it?,
        };
        let mut came = vec![];
        while let Some(one) = ticked.next() {
            let it = all.iter().find(|it| (it.kind, &it.key) == (one.kind, &one.key));
            let went = match (it, &one.over) {
                // That computer knows whether it stands there already, for the answer can have been lost.
                (Some(it), Some(over)) if over.stays == Stays::Here => {
                    self.settles_two(&mut pipe, it, &one, over).await.map(|swap| (None, swap))
                }
                (Some(it), over) if it.stamp == one.stamp => match over {
                    None => self.lands(&mut pipe, it.clone(), &one).await.map(|id| (id, None)),
                    Some(over) => self.settles_two(&mut pipe, it, &one, over).await.map(|swap| (None, swap)),
                },
                _ => Err(failed(format!("It changed on {computer} since you looked"))),
            };
            if went.as_ref().is_err_and(|no| LATER.contains(&&*no.words)) {
                came.extend(std::iter::once(one).chain(ticked).map(waits));
                break;
            }
            let ((id, swap), why) = went.map_or_else(|no| ((None, None), Some(no.words)), |it| (it, None));
            came.push(Arrived { kind: one.kind, key: one.key, id, why, waits: false, swap });
        }
        Ok(came)
    }

    /// Both have it, and the person said which one stays. By what this gives the one before it comes back.
    async fn settles_two(
        self: &Arc<Self>,
        pipe: &mut Pipe,
        it: &Carried,
        one: &Ticked,
        over: &Over,
    ) -> Came<Option<Uuid>> {
        match over.stays {
            Stays::Both => self.decides_two(pair(over.here, one.stamp)).map(|()| None),
            Stays::There => {
                let files = if it.files > 0 { fetches(pipe, one).await? } else { vec![] };
                self.swaps_in(it.clone(), files, over.here, None).await
            }
            Stays::Here => {
                let (host, kind, key, is) = (self.clone(), one.kind, one.key.clone(), over.here);
                let mine = move || {
                    let it = host.own(kind)?.into_iter().find(|it| it.key == key && it.stamp == is).map(clean);
                    let it = it.filter(|it| it.stays.is_none()).ok_or_else(|| failed(ANOTHER))?;
                    let files = if it.files > 0 { host.carried_files(kind, &key, is)? } else { Some(vec![]) };
                    Ok((it, files.ok_or_else(|| failed(ANOTHER))?))
                };
                let (it, files) = swaps::blocking(mine).await?;
                let computer = self.me.name.clone();
                let put = Carry::CarryPut { computer, it: Box::new(it), over: one.stamp, files };
                let asks = pipe.asks::<FromCarry>(&put, SILENT);
                match timeout(FETCHES, asks).await.map_err(|_| failed(SILENT))?? {
                    FromCarry::Put(id) => Ok(id),
                    _ => Err(failed(ANOTHER)),
                }
            }
        }
    }

    fn carried_files(self: &Arc<Self>, kind: Carries, key: &str, is: Uuid) -> Came<Option<Vec<CarriedFile>>> {
        match kind {
            Carries::Plugin => self.plugin_files(key, is),
            Carries::Skill => Ok(self.skill_files(key, is)),
            _ => Ok(None),
        }
    }

    /// From another computer of the person: this one is to stand here in the place of the one they saw.
    async fn put_here(
        self: &Arc<Self>,
        mut computer: String,
        it: Carried,
        over: Uuid,
        files: Vec<CarriedFile>,
    ) -> Came<Option<Uuid>> {
        let it = clean(it);
        if let Some(why) = it.stays {
            return Err(failed(why));
        }
        computer.retain(|c| !c.is_control());
        computer.truncate(computer.floor_char_boundary(200));
        self.swaps_in(it, files, over, Some(computer)).await
    }

    async fn undoes_there(self: &Arc<Self>, road: &str, ids: Vec<Uuid>) -> Vec<Undone> {
        let asks = async {
            let mut pipe = Pipe::opens(&self.peer(road).await?).await?;
            let what = Carry::CarryUndo(ids.clone());
            match timeout(FETCHES, pipe.asks::<FromCarry>(&what, SILENT)).await.map_err(|_| failed(SILENT))?? {
                FromCarry::Undone(all) => Ok(all),
                _ => Err(failed(ANOTHER)),
            }
        };
        asks.await.unwrap_or_else(|no: No| {
            let waits = LATER.contains(&&*no.words);
            ids.into_iter().map(|id| Undone { id, why: Some(no.words.clone()), waits, gone: false }).collect()
        })
    }

    /// What is not the same in two skills, file by file. What the one that stays has is added.
    async fn compares(self: &Arc<Self>, road: &str, one: Ticked) -> Came<Vec<Words>> {
        let Some(over) = one.over.clone().filter(|_| one.kind == Carries::Skill) else { return Err(failed(ANOTHER)) };
        let mut pipe = Pipe::opens(&self.peer(road).await?).await?;
        let theirs = fetches(&mut pipe, &one).await?;
        let host = self.clone();
        swaps::blocking(move || {
            let mine = host.skill_files(&one.key, over.here).ok_or_else(|| failed(ANOTHER))?;
            let (goes, stays) = if over.stays == Stays::Here { (theirs, mine) } else { (mine, theirs) };
            let mut files: BTreeMap<String, [Option<Vec<u8>>; 2]> = BTreeMap::new();
            for (side, all) in [goes, stays].into_iter().enumerate() {
                for it in all {
                    files.entry(it.path).or_default()[side] = STANDARD.decode(it.body).ok();
                }
            }
            let text = |it: Option<Vec<u8>>| String::from_utf8(it.unwrap_or_default()).ok();
            let mut left = LINES;
            let differs = |(path, [old, new]): (String, [Option<Vec<u8>>; 2])| {
                let same = old == new;
                (!same).then(|| {
                    let on_both = old.is_some() && new.is_some();
                    let both = text(old).zip(text(new));
                    let lines = both.map(|(old, new)| nova_changes::compare(&old, &new));
                    // Not the same, and still no line is another one.
                    let none = lines.as_ref().is_some_and(Vec::is_empty);
                    let mut lines = lines.unwrap_or_default();
                    let cut = lines.len() > left;
                    lines.truncate(left);
                    left -= lines.len();
                    Words { path, lines, cut, ends: none && on_both, empty: none && !on_both }
                })
            };
            Ok(files.into_iter().filter_map(differs).collect())
        })
        .await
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
            return self.lands_service(&it, ServerId::new()).await.map(Some);
        }
        let files = fetches(pipe, one).await?;
        let host = self.clone();
        swaps::blocking(move || host.lands_files(&it, files, Uuid::new_v4())).await
    }

    /// A plugin is here by this id then.
    fn lands_files(self: &Arc<Self>, it: &Carried, files: Vec<CarriedFile>, new: Uuid) -> Came<Option<Uuid>> {
        let one = |it: CarriedFile| Some((it.path, STANDARD.decode(it.body).ok()?, it.runs));
        let files = files.into_iter().map(one).collect::<Option<Vec<_>>>().ok_or_else(|| failed(ANOTHER))?;
        match it.kind {
            Carries::Plugin => self.lands_plugin(it, files, new).map(Some),
            _ => self.lands_skill(it, files).map(|()| None),
        }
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
            let answer = match what {
                Carry::CarryList => {
                    let looks = move || {
                        let (computer, all, decided) = (host.me.name.clone(), host.carried()?, host.decided()?);
                        Ok(FromCarry::List { computer, all, puts: true, decided })
                    };
                    spawn_blocking(looks).await
                }
                Carry::CarryFiles(it) => {
                    let looks = move || {
                        let changed = || failed(format!("It changed on {} since you looked", host.me.name));
                        host.carried_files(it.kind, &it.key, it.stamp)?.map(FromCarry::Files).ok_or_else(changed)
                    };
                    spawn_blocking(looks).await
                }
                Carry::CarryPut { computer, it, over, files } => {
                    Ok(self.put_here(computer, *it, over, files).await.map(FromCarry::Put))
                }
                Carry::CarryUndo(ids) => Ok(Ok(FromCarry::Undone(self.undoes(ids).await))),
            };
            let answer = answer.unwrap_or_else(|_| Err(failed("Nova could not look there.")));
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

/// The files of one, as long as it is what the person saw.
async fn fetches(pipe: &mut Pipe, one: &Ticked) -> Came<Vec<CarriedFile>> {
    let what = Carry::CarryFiles(Ticked { over: None, ..one.clone() });
    match timeout(FETCHES, pipe.asks::<FromCarry>(&what, SILENT)).await.map_err(|_| failed(SILENT))?? {
        FromCarry::Files(files) => Ok(files),
        _ => Err(failed(ANOTHER)),
    }
}

struct Listed {
    computer: String,
    all: Vec<Carried>,
    puts: bool,
    decided: Vec<Uuid>,
}

/// Of the other computer, and its name. What it says is looked at as anything else from outside.
async fn lists(pipe: &mut Pipe) -> Came<Listed> {
    let asks = pipe.asks::<FromCarry>(&Carry::CarryList, SILENT);
    match timeout(LOOKS, asks).await.map_err(|_| failed(SILENT))?? {
        FromCarry::List { computer, all, puts, decided } => {
            Ok(Listed { computer, all: all.into_iter().take(MOST).map(clean).collect(), puts, decided })
        }
        _ => Err(failed(ANOTHER)),
    }
}
