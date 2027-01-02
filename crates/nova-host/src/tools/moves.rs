//! A whole session goes on at another computer of the person, with its talk, its folder and what waits in it. The two engines
//! have a line of their own for each step, and each keeps a step on disk before the next one begins: the session is held here,
//! all of it lies there where nobody sees it, it is closed here in one write, and only then it is that computer's. So it is
//! never at work at both, and whatever breaks in the middle leaves it here as it was.

use super::{
    afar::{self, Look},
    repo, *,
};
use crate::health;
use nova_changes::is_key;
use nova_link::{Computer, Ear, Out};
use nova_model::{
    Elsewhere, HostId, Leaving, Place, PlanId, Stage,
    afar::{Arrives, Between, Comes, HasAgent, Helps, Load, Looked, Moved, On, Piece, Project, Takes},
    of_account,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    io::Read as _,
    pin::pin,
};
use tokio::{sync::Notify, task::JoinSet, time::timeout};

/// Of one that goes on elsewhere, under its id here, until that computer has said that it has it.
const GOES: &str = "goes elsewhere";
/// Of one that came whole and is not yet of this computer, under the id that it has here.
const COMES: &str = "comes from elsewhere";
/// Nobody has asked for it any more. If somebody does all the same it goes on where it was.
const FORGOTTEN: Ms = 24 * 60 * 60 * 1_000;
/// A folder can be this large, for a small file can hold a large one.
const LARGEST: u64 = 16 << 30;
const PIECE: usize = 1 << 20;
/// How the folders begin in which one is packed.
const PACKED: &str = "goes-";
const DIAL: Duration = Duration::from_secs(10);
/// That computer puts a large folder where it belongs before it says that it has it.
const UNPACKS: Duration = Duration::from_secs(1_800);
/// Its talk can be another one while it is sent, say because a helper of it said something.
const TIMES: u32 = 3;
/// In thousandths of a second, while that computer does not say that it is its own now.
const RESTS: [u64; 6] = [200, 500, 1_000, 2_000, 5_000, 15_000];
/// So many names of what stays go to a window.
const NAMES: usize = 100;

#[derive(Clone, Serialize, Deserialize)]
struct Goes {
    to: On,
    /// What it is called there.
    new: ThingId,
    /// The person does not want to wait for the end of its work.
    now: bool,
    is: Leaving,
}

#[derive(Clone, Serialize, Deserialize)]
struct Came {
    from: nova_model::Host,
    at: Ms,
    /// The device that brought it. Nobody else says anything of it.
    who: String,
    /// All that came with it.
    room: PathBuf,
    /// Where its folder lies by now, when it has one. Only what this one put there.
    folder: Option<PathBuf>,
    /// Pictures and files of it that were not here before.
    files: Vec<PathBuf>,
}

fn goes(w: &Write, thing: ThingId) -> Result<Option<Goes>> {
    w.kept(GOES, thing.0)
}

/// Keeps how it stands, and its row says so.
fn stands(w: &mut Write, thing: ThingId, it: &Goes) -> Result<()> {
    w.keep(GOES, thing.0, Some(it).filter(|it| it.is != Leaving::Went))?;
    let shows = Elsewhere { host: it.to.host.clone(), nick: it.to.nick.clone(), thing: it.new, way: it.is };
    w.change_thing(thing, |row| row.elsewhere = Some(Box::new(shows)))
}

/// Nothing begins here any more, whatever waits: it goes along.
pub fn holds(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(goes(w, thing)?.is_some() || went(w, thing)?.is_some())
}

fn went(w: &Write, thing: ThingId) -> Result<Option<Box<Elsewhere>>> {
    Ok(w.thing(thing)?.and_then(|it| it.elsewhere).filter(|it| it.way == Leaving::Went))
}

/// Why nobody can say anything here any more.
pub fn is_over(w: &Write, thing: ThingId) -> Result<Option<String>> {
    let Some(row) = w.thing(thing)? else { return Ok(None) };
    // Whoever helped it works in the folder that it left, and so does who helped that one.
    let (mut of, mut elsewhere) = (row.from, row.elsewhere);
    for _ in 0..DEPTH {
        let Some(it) = of.filter(|_| elsewhere.is_none()).map_or(Ok(None), |it| w.thing(it))? else { break };
        (of, elsewhere) = (it.from, it.elsewhere);
    }
    let Some(it) = elsewhere.filter(|it| it.is_shut()) else { return Ok(None) };
    let name = plain(it.nick.as_deref().unwrap_or(&it.host.name));
    Ok(Some(match it.way {
        Leaving::Lost => format!("This was given to {name}, which is not paired any more."),
        Leaving::Closed => format!("This goes on at {name} as soon as it answers."),
        Leaving::Went => format!("This went on at {name}."),
        Leaving::Waits | Leaving::Goes => format!("This is on its way to {name}."),
    }))
}

/// Whether a person can take this one to another computer at all.
fn can_go(w: &Write, nova: ThingId, it: &Thing) -> Result<()> {
    let no = |why: &str| refuse(NoCode::Invalid, why);
    if !matches!(it.kind, Kind::Thread { pick: Some(_) }) || it.id == nova {
        return no("Only a session with an agent can go on elsewhere.");
    }
    if it.from.is_some() || it.inside {
        return no("This one helps another session. It goes with that one's work.");
    }
    if it.on.is_some() || it.cloud || it.caller.is_some() || it.routine.is_some() {
        return no("Nova did not start this for you on this computer, so it stays.");
    }
    if rooms::shared_room(w, it.id)?.is_some() {
        return no("Others are in this room, so it stays.");
    }
    Ok(())
}

/// The person takes it to another computer, or lets it stay after all.
pub fn wants(
    w: &mut Write,
    host: &Host,
    (thing, new, on): (ThingId, ThingId, Option<HostId>),
) -> Result<Vec<(ThingId, Order)>> {
    let Some(row) = w.thing(thing)? else { return refuse(NoCode::Missing, "This is not there any more.") };
    let now = goes(w, thing)?;
    let Some(on) = on else {
        return match now {
            Some(it) if matches!(it.is, Leaving::Waits | Leaving::Goes) => {
                stays(w, thing).map(|()| vec![(thing, Order::Look)])
            }
            // The person knows that it may have begun there, for that stood beside the press.
            Some(it) if it.is == Leaving::Lost => {
                stays(w, thing)?;
                let note = format!("It goes on here again. It may go on at {} too.", whose(&it.to));
                w.add(thing, ItemId::new(), None, Body::Note(note))?;
                Ok(vec![(thing, Order::Look)])
            }
            _ => refuse(NoCode::Late, "It is there already."),
        };
    };
    can_go(w, host.nova, &row)?;
    if now.is_some() || row.elsewhere.is_some() {
        return refuse(NoCode::Clash, "It goes on elsewhere already.");
    }
    if w.row(new.0)?.is_some() {
        return refuse(NoCode::Clash, "This is already there.");
    }
    let Some(to) = afar::known(w, &host.me, on)?.filter(|_| on != host.me.id) else {
        return refuse(NoCode::Missing, "This computer is not paired any more.");
    };
    stands(w, thing, &Goes { to, new, now: false, is: Leaving::Waits })?;
    host.moves.news.notify_one();
    Ok(vec![])
}

/// What waited here and what stands in its box waits there now.
fn empties(w: &mut Write, thing: ThingId) -> Result<()> {
    for mut it in w.unfinished(thing)?.into_iter().filter(crate::waiting::is_waiting) {
        if let Body::Said(said) = &mut it.body {
            said.sent = Sent::TakenBack;
            w.put_item(it)?;
        }
    }
    for it in w.drafts(thing)? {
        w.delete_draft(it.id)?;
    }
    // It asks for nobody here any more, and the one over there stands in its place.
    w.change_thing(thing, |it| {
        (it.waiting, it.pinned) = (Default::default(), false);
        if matches!(it.mark, Mark::Fresh | Mark::Asks) {
            it.mark = Mark::Seen;
        }
    })
}

/// It has a plan that is not done. Plans stay.
fn has_plan(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(w.plan(PlanId::of(thing))?.is_some_and(|it| !it.blank() && !it.over()))
}

/// It is here as it was.
fn stays(w: &mut Write, thing: ThingId) -> Result<()> {
    w.keep::<Goes>(GOES, thing.0, None)?;
    w.change_thing(thing, |it| it.elsewhere = None)
}

/// What stops it has it go now. True: it waited for that alone, so there is nothing else to stop.
pub fn hurries(w: &mut Write, host: &Host, thing: ThingId) -> Result<bool> {
    let Some(it) = goes(w, thing)?.filter(|it| it.is == Leaving::Waits) else { return Ok(false) };
    stands(w, thing, &Goes { now: true, ..it })?;
    host.moves.news.notify_one();
    Ok(w.thing(thing)?.is_none_or(|it| !it.busy() && !it.waits()))
}

/// Whoever helps it, and whoever helps those.
fn helpers(w: &Write, thing: ThingId, deep: u32) -> Result<Vec<Thing>> {
    let mut all = w.started_by(thing)?;
    if deep > 1 {
        for at in 0..all.len() {
            all.extend(helpers(w, all[at].id, deep - 1)?);
        }
    }
    Ok(all)
}

/// Its turn is over, and whatever it waits for has come.
fn rests(w: &Write, thing: ThingId, now: bool) -> Result<bool> {
    let Some(it) = w.thing(thing)? else { return Ok(true) };
    let help = helpers(w, thing, DEPTH)?;
    // One that helps it works in the folder that goes, also when nobody waits for it any more.
    let works = it.busy() || w.turn(thing)?.is_some() || help.iter().any(Thing::busy);
    let goal = it.goal.as_ref().is_some_and(|it| !it.over() && it.is != Stage::Stopped);
    let helped = w.awaits_helper(thing)? || help.iter().any(Thing::waits);
    Ok(!works && (now || !it.waits() && !goal && !helped))
}

/// Each id that this session has for itself is another one there, always the same for the same one. In the order of time.
pub fn renamed(text: &str, own: &HashSet<Uuid>, (old, new): (ThingId, ThingId)) -> String {
    let turned = |id: Uuid| {
        if id == old.0 {
            return Some(new.0);
        }
        let (mut bytes, with) = (*own.get(&id)?.as_bytes(), new.0.as_bytes());
        // Behind the time and what says which kind of id it is.
        (9..16).for_each(|at| bytes[at] ^= with[at]);
        Some(Uuid::from_bytes(bytes))
    };
    let (mut out, mut from) = (String::with_capacity(text.len()), 0);
    let bytes = text.as_bytes();
    while from < bytes.len() {
        // The first stroke of one, if it is one.
        let Some(at) = text[from..].find('-').map(|it| from + it) else { break };
        let begins = at.checked_sub(8).filter(|it| *it >= from);
        let id = begins.and_then(|it| text.get(it..it + 36)).and_then(|it| Uuid::try_parse(it).ok()).and_then(turned);
        match (begins, id) {
            (Some(begins), Some(id)) => {
                out.push_str(&text[from..begins]);
                out.push_str(&id.to_string());
                from = begins + 36;
            }
            _ => {
                out.push_str(&text[from..=at]);
                from = at + 1;
            }
        }
    }
    out.push_str(&text[from..]);
    out
}

/// All that goes, as it was at one moment. Two that are alike say that nothing has happened in between.
#[derive(PartialEq)]
struct Taken {
    thing: Thing,
    items: Vec<Item>,
    drafts: Vec<nova_model::Draft>,
}

fn taken(w: &Write, thing: ThingId) -> Result<Option<Taken>> {
    let Some(row) = w.thing(thing)? else { return Ok(None) };
    let row = Thing { rev: nova_model::Rev::default(), elsewhere: None, touched: 0, ..row };
    Ok(Some(Taken { thing: row, items: w.oldest(thing, u32::MAX)?, drafts: w.drafts(thing)? }))
}

fn away(name: &str) -> Error {
    Error::No(no(NoCode::Failed, format!("{name} went away while it was sent.")))
}

fn whose(it: &On) -> String {
    plain(it.nick.as_deref().unwrap_or(&it.host.name))
}

/// A file of this name directly in this folder.
fn beside(folder: &Path, name: &str) -> Option<PathBuf> {
    let fine = !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':', '\0']);
    fine.then(|| folder.join(name))
}

/// The same for a path below it.
fn below(folder: &Path, path: &str) -> Option<PathBuf> {
    path.split('/').try_fold(folder.to_path_buf(), |at, name| beside(&at, name))
}

/// What goes over the line, in this order.
struct Packs {
    peer: Computer,
    parts: Vec<(Load, PathBuf)>,
    /// Only for the time of this.
    _room: tempfile::TempDir,
}

/// Sends the first words and all that comes behind them, and hears what became of it.
async fn asks(peer: &Computer, name: &str, first: Arrives, parts: &[(Load, PathBuf)]) -> Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let broke = |_: ()| away(name);
    let stream = timeout(DIAL, peer.road.dial()).await.map_err(|_| broke(()))?.map_err(|_| broke(()))?;
    let (mut ear, line, send) = nova_link::open(stream);
    let first = Helps::Look { repo: None, stands: false, room_for: None, takes: None, arrives: Some(first) };
    line.send(Out::words(&Between::Helpers(first))?);
    let gives = async {
        let mut bytes = vec![0; PIECE];
        for (_, path) in parts {
            let mut file = std::fs::File::open(path)?;
            loop {
                let n = file.read(&mut bytes)?;
                if n == 0 {
                    break;
                }
                line.room().await;
                line.send(Out::words(&Piece { part: STANDARD.encode(&bytes[..n]) })?);
            }
        }
        Ok::<_, Error>(())
    };
    let talk = async {
        let mut reply = pin!(ear.next::<Looked>());
        // It can refuse at once, and then nobody takes the rest.
        let early = tokio::select! {
            biased;
            it = &mut reply => Some(it),
            it = gives => { it?; None }
        };
        let reply = match early {
            Some(it) => it,
            None => timeout(UNPACKS, reply).await.map_err(|_| broke(()))?,
        };
        reply.map_err(|_| broke(()))
    };
    let mut send = pin!(send);
    tokio::select! {
        it = talk => match it? {
            Looked::Is(it) if it.came => Ok(()),
            Looked::No(no) => Err(Error::No(no)),
            _ => refuse(NoCode::Failed, format!("{name} needs a newer Nova.")),
        },
        _ = &mut send => Err(broke(())),
    }
}

/// What the engine keeps in mind for both ways.
#[derive(Default)]
pub struct Moves {
    /// One came to rest, or somebody wants something.
    news: Notify,
    /// Here one after the other is put where it belongs, or thrown away.
    one: Arc<tokio::sync::Mutex<()>>,
}

/// Sends each one that is to go, as soon as it rests.
pub async fn keep(host: Arc<Host>) {
    // Nobody unpacks meanwhile.
    let (home, one) = (host.folder.clone(), host.moves.one.clone().lock_owned().await);
    let sweeps = move || {
        let _one = one;
        repo::sweeps_halves(&home);
        // What was packed here when Nova was ended.
        let all = std::fs::read_dir(&home).into_iter().flatten().flatten();
        for it in all.filter(|it| it.file_name().to_string_lossy().starts_with(PACKED)) {
            let _ = std::fs::remove_dir_all(it.path());
        }
    };
    let _ = spawn_blocking(sweeps).await;
    host.forgets_what_came().await;
    let (mut all, mut at_it) = (JoinSet::new(), HashMap::new());
    let (mut looks, mut missed) = (true, false);
    loop {
        if std::mem::take(&mut looks) {
            let known = host.write(Keep::Soon, |w| w.all_kept::<Goes>(GOES)).unwrap_or_default();
            for thing in known.into_iter().map(|it| ThingId(it.0)) {
                if at_it.values().any(|it| *it == thing) {
                    missed = true;
                    continue;
                }
                let host = host.clone();
                at_it.insert(all.spawn(async move { host.moves_one(thing).await }).id(), thing);
            }
        }
        tokio::select! {
            () = host.moves.news.notified() => looks = true,
            () = sleep(Duration::from_secs(60 * 60)) => host.forgets_what_came().await,
            Some(done) = all.join_next_with_id(), if !all.is_empty() => {
                at_it.remove(&done.map_or_else(|e| e.id(), |it| it.0));
                looks = std::mem::take(&mut missed);
            }
        }
    }
}

impl Host {
    /// Whatever a session does that is to go, it can have come to rest.
    pub(super) fn moves_on(&self, rows: &[Row]) {
        let is = |row: &Row| matches!(row, Row::Thing(it) if it.elsewhere.as_ref().is_some_and(|it| it.way != Leaving::Went));
        // One of its helpers has no such line.
        let ends = |row: &Row| matches!(row, Row::Thing(it) if it.from.is_some() && !it.busy());
        if rows.iter().any(|it| is(it) || ends(it)) {
            self.moves.news.notify_one();
        }
    }

    /// The next steps of this one, as far as they go now.
    async fn moves_one(self: &Arc<Self>, thing: ThingId) {
        let waits = |w: &mut Write| {
            let Some(it) = goes(w, thing)? else { return Ok(true) };
            Ok(w.thing(thing)?.is_some() && it.is == Leaving::Waits && !rests(w, thing, it.now)?)
        };
        if self.write(Keep::Soon, waits).unwrap_or(true) {
            return;
        }
        let next = |w: &mut Write| {
            let Some(mut it) = goes(w, thing)? else { return Ok(None) };
            if w.thing(thing)?.is_none() {
                w.keep::<Goes>(GOES, thing.0, None)?;
                return Ok(None);
            }
            if it.is == Leaving::Waits {
                if !rests(w, thing, it.now)? {
                    return Ok(None);
                }
                it.is = Leaving::Goes;
                stands(w, thing, &it)?;
            }
            Ok(Some(it))
        };
        let Ok(Some(it)) = self.write(Keep::Disk, next) else { return };
        if it.is == Leaving::Goes {
            let sent = self.sends(thing, &it).await;
            if !matches!(sent, Ok(true)) {
                // That computer can throw away what it has of it. If it does not hear this it does so by itself later.
                let _ = self.tells_there(&it, Arrives::Stays(it.new)).await;
                if let Err(e) = sent {
                    self.stays_here(thing, &afar::no_of(e).words);
                }
                return;
            }
        }
        // It is closed here. That computer hears it until it has said so, or until it was deleted here or goes on here again.
        let still = |w: &Write| {
            Ok(goes(w, thing)?.filter(|now| now.new == it.new && matches!(now.is, Leaving::Closed | Leaving::Lost)))
        };
        for tries in 0.. {
            let Ok(Some(now)) = self.write(Keep::Soon, |w| still(w)) else { return };
            match self.tells_there(&it, Arrives::Yours(it.new)).await {
                Ok(()) => {
                    let _ = self.write(Keep::Disk, |w| {
                        if still(w)?.is_none() {
                            return Ok(());
                        }
                        stands(w, thing, &Goes { is: Leaving::Went, ..it.clone() })?;
                        empties(w, thing)
                    });
                    return;
                }
                // It has nothing of it and never began, so nobody else writes: it goes on here.
                Err(Error::No(no)) if no.code == NoCode::Missing => {
                    return self.stays_here(thing, &format!("{} has lost it.", whose(&it.to)));
                }
                _ => {
                    let is = if self.is_lost(it.to.host.id).await { Leaving::Lost } else { Leaving::Closed };
                    if is != now.is {
                        let _ = self.write(Keep::Disk, |w| {
                            if still(w)?.is_some() { stands(w, thing, &Goes { is, ..it.clone() }) } else { Ok(()) }
                        });
                    }
                    sleep(Duration::from_millis(RESTS[tries.min(RESTS.len() - 1)])).await;
                }
            }
        }
    }

    fn stays_here(self: &Arc<Self>, thing: ThingId, why: &str) {
        let _ = self.change(|w| {
            if goes(w, thing)?.is_none() {
                return Ok(((), vec![]));
            }
            stays(w, thing)?;
            w.add(thing, ItemId::new(), None, Body::Note(format!("It stayed here. {}", sentence(why))))?;
            Ok(((), vec![(thing, Order::Look)]))
        });
    }

    async fn tells_there(self: &Arc<Self>, it: &Goes, what: Arrives) -> Result<()> {
        let peer = self.peer_of(it.to.host.id).await?;
        asks(&peer, &whose(&it.to), what, &[]).await
    }

    /// All of it lies there and it is closed here. False: it is to stay after all.
    async fn sends(self: &Arc<Self>, thing: ThingId, it: &Goes) -> Result<bool> {
        self.ends_program(thing).await?;
        let (name, held) =
            (whose(&it.to), |w: &Write| Ok::<_, Error>(goes(w, thing)?.is_some_and(|now| now.is == Leaving::Goes)));
        for _ in 0..TIMES {
            // Others can have come into it since the press.
            let may = |w: &Write| w.thing(thing)?.map_or(Ok(()), |it| can_go(w, self.nova, &it));
            let takes = |w: &mut Write| {
                if !held(w)? {
                    return Ok(None);
                }
                may(w)?;
                taken(w, thing)
            };
            let Some(taken) = self.write(Keep::Soon, takes)? else { return Ok(false) };
            let Kind::Thread { pick: Some(pick) } = &taken.thing.kind else {
                return refuse(NoCode::Invalid, "Nobody answers here.");
            };
            let agent = of_account(&pick.agent).0.to_owned();
            let (taken, packs) = self.packs(thing, it, taken).await?;
            let sizes = packs.parts.iter().map(|(is, at)| Ok((is.clone(), std::fs::metadata(at)?.len())));
            let parts = sizes.collect::<Result<Vec<_>>>()?;
            let first = Arrives::Comes(Box::new(Comes { thing: it.new, from: self.me.clone(), agent, parts }));
            asks(&packs.peer, &name, first, &packs.parts).await?;
            let closed = self.write(Keep::Disk, |w| {
                if !held(w)? {
                    return Ok(None);
                }
                may(w)?;
                let same =
                    !w.thing(thing)?.is_none_or(|it| it.busy()) && self::taken(w, thing)?.is_some_and(|it| it == taken);
                if same {
                    stands(w, thing, &Goes { is: Leaving::Closed, ..it.clone() })?;
                }
                Ok(Some(same))
            })?;
            match closed {
                None => return Ok(false),
                Some(true) => return Ok(true),
                Some(false) => {}
            }
        }
        refuse(NoCode::Failed, "It went on changing while it was sent.")
    }

    /// Its program could begin a turn by itself.
    async fn ends_program(self: &Arc<Self>, thing: ThingId) -> Result<()> {
        let worker = self.core().workers.get(&thing).cloned();
        let Some(worker) = worker else { return Ok(()) };
        let (done, wait) = tokio::sync::oneshot::channel();
        if worker.send(Order::Settles(done)).is_ok() && timeout(Duration::from_secs(5), wait).await.is_err() {
            return refuse(NoCode::Failed, "Its agent did not end.");
        }
        Ok(())
    }

    async fn packs(self: &Arc<Self>, thing: ThingId, it: &Goes, taken: Taken) -> Result<(Taken, Packs)> {
        let agent = old_agent(&taken.thing.kind).to_owned();
        let (more, folder, own) = self.write(Keep::Soon, |w| {
            let space = w.workspace(taken.thing.workspace)?;
            let name = space.as_ref().map(|it| it.name.clone()).unwrap_or_default();
            let project = space.filter(|it| it.folder.is_some());
            let at = works_in(self, w, &taken.thing)?;
            let own = project.is_none().then(|| at.clone());
            let more = Moved {
                thing: Thing { account: None, ..taken.thing.clone() },
                items: taken.items.clone(),
                drafts: taken.drafts.clone(),
                renamed: w.renamed(thing)?,
                rights: health::rights_of(w, thing)?,
                outside: foreign::first(w, thing)?,
                sources: Some(crate::sources::kept(w, thing)?),
                space: name,
                project: None,
                stays: vec![],
                plan: has_plan(w, thing)?,
            };
            Ok((more, project.map(|it| (it.name, at)), own))
        })?;
        let repo = match folder.clone() {
            Some((_, folder)) => spawn_blocking(move || repo::of(&folder)).await.unwrap_or_default(),
            None => None,
        };
        let (peer, there) =
            self.is_there(&it.to, Look { repo: repo.clone(), takes: Some(agent), ..Look::default() }).await?;
        let has = there.commit;
        let (shelf, home, new) = (self.changes.shelf.clone(), self.folder.clone(), it.new);
        spawn_blocking(move || {
            let room = tempfile::Builder::new().prefix(PACKED).tempdir_in(&home)?;
            let mut parts = vec![];
            let mut more = more;
            // Which of the person's sign-ins it ran with says nothing there.
            if let Kind::Thread { pick: Some(it) } = &mut more.thing.kind {
                *it = crate::accounts::plain(it);
            }
            (more.thing.ran, more.thing.answers) = (vec![], None);
            for item in &mut more.items {
                if let Body::Said(Said { pick: Some(it), .. }) | Body::Speaks(it) = &mut item.body {
                    *it = crate::accounts::plain(it);
                }
            }
            let given = home.join("pasted");
            more.stays = keeps_back(&given, folder.as_ref().map(|it| &*it.1), &mut more.items);
            more.stays = with(more.stays, own.map(|it| inside(&it)).unwrap_or_default());
            if let Some((name, folder)) = folder {
                let into = room.path().join("folder");
                let packed = shelf.packs(&folder, has.as_deref(), repo::MOST, &into)?;
                leaves_out(&folder, &packed, &mut more.items);
                parts.push((Load::Folder, into));
                more.project = Some(Project { name, repo, packed, folder: folder.display().to_string() });
            }
            let mut own: HashSet<Uuid> = more.items.iter().map(|it| it.id.0).collect();
            own.extend(more.items.iter().filter_map(|it| it.run).map(|it| it.0));
            own.extend(more.drafts.iter().map(|it| it.id.0));
            let seen = home.join("seen");
            let mut names = HashSet::new();
            for item in &more.items {
                let picture = match &item.body {
                    Body::Call(it) => it.picture.as_deref(),
                    Body::Did(it) => it.picture.as_deref(),
                    _ => None,
                };
                let name = picture.and_then(|it| Path::new(it).file_name()).and_then(|it| it.to_str());
                if let Some((name, at)) = name.and_then(|it| Some((it, beside(&seen, it)?)))
                    && at.is_file()
                    && names.insert(name.to_owned())
                {
                    parts.push((Load::Seen(renamed(name, &own, (thing, new))), at));
                }
                let Body::Said(said) = &item.body else { continue };
                for file in &said.files {
                    let Ok(name) = Path::new(file).strip_prefix(&given) else { continue };
                    let name = name.to_string_lossy().replace('\\', "/");
                    if let Some(at) = below(&given, &name).filter(|it| it.is_file() && !is_key(&given, &name))
                        && names.insert(name.clone())
                    {
                        parts.push((Load::Given(name), at));
                    }
                }
            }
            let talk = renamed(&serde_json::to_string(&more).map_err(std::io::Error::from)?, &own, (thing, new));
            let at = room.path().join("talk");
            std::fs::write(&at, talk)?;
            parts.insert(0, (Load::Talk, at));
            Ok::<_, Error>((taken, Packs { peer, parts, _room: room }))
        })
        .await
        .map_err(|_| Error::No(no(NoCode::Failed, "It could not be packed.")))?
    }

    /// The computers at which it can go on, with what stands in the way and what of its folder would stay here.
    pub(crate) async fn elsewhere_for(self: &Arc<Self>, thing: ThingId) -> Result<Vec<Place>> {
        let (agent, folder, own, mut items, plan) = self.write(Keep::Soon, |w| {
            let Some(it) = w.thing(thing)? else { return refuse(NoCode::Missing, "This is not there any more.") };
            can_go(w, self.nova, &it)?;
            let agent = if let Kind::Thread { pick: Some(it) } = &it.kind {
                of_account(&it.agent).0.to_owned()
            } else {
                String::new()
            };
            let has = w.workspace(it.workspace)?.is_some_and(|it| it.folder.is_some());
            let folder = works_in(self, w, &it)?;
            let items = w.oldest(thing, u32::MAX)?;
            let (folder, own) = if has { (Some(folder), None) } else { (None, Some(folder)) };
            Ok((agent, folder, own, items, has_plan(w, thing)?))
        })?;
        let (given, project) = (self.folder.join("pasted"), folder.clone());
        let back = spawn_blocking(move || keeps_back(&given, project.as_deref(), &mut items)).await.unwrap_or_default();
        let look = folder.clone();
        let repo = spawn_blocking(move || look.and_then(|it| repo::of(&it))).await.unwrap_or_default();
        let asked = self.others(Look { repo, takes: Some(agent.clone()), ..Look::default() }).await?;
        let mut all = vec![];
        let mut known: Vec<(Option<String>, Weighed)> = vec![];
        for (host, name, it) in self.called_here(asked)? {
            let there = it.there.as_ref();
            let why = match (there, there.ok().and_then(|it| it.takes)) {
                (Err(&why), _) if [afar::AWAY, afar::UNKNOWN].contains(&why) => Err(why.into()),
                (Err(_), _) | (_, None) => Err("needs a newer Nova".into()),
                (_, Some(Takes { agent: HasAgent::NotThere, .. })) => {
                    Err(format!("{} is not there", self.label_of(&agent)))
                }
                (_, Some(Takes { agent: HasAgent::SignedOut, .. })) => {
                    Err(format!("{} is not signed in there", self.label_of(&agent)))
                }
                (_, Some(takes)) => Ok(takes.free),
            };
            let has = there.ok().and_then(|it| it.commit.clone());
            let weighs = match &why {
                Err(_) => None,
                Ok(_) => match known.iter().find(|it| it.0 == has) {
                    Some(it) => Some(it.1.clone()),
                    None => {
                        let it = self.weighs_folder(folder.clone(), own.clone(), has.clone()).await;
                        known.push((has, it.clone()));
                        Some(it)
                    }
                },
            };
            let mut place = Place { plan, ..Place::new(host, name, None) };
            match (why, weighs) {
                (Err(why), _) | (_, Some(Err(why))) => place.why = Some(why),
                (Ok(free), Some(Ok((bytes, ..)))) if !fits(bytes, free, self.limits.room) => {
                    place.why = Some("no room".into());
                }
                (_, Some(Ok((_, stays, along)))) => {
                    let mut stays = with(stays, back.clone());
                    place.along = along;
                    place.along.truncate(NAMES);
                    place.more = stays.len().saturating_sub(NAMES) as u32;
                    stays.truncate(NAMES);
                    place.stays = stays;
                }
                (Ok(_), None) => {}
            }
            all.push(place);
        }
        Ok(all)
    }

    async fn weighs_folder(
        self: &Arc<Self>,
        folder: Option<PathBuf>,
        own: Option<PathBuf>,
        has: Option<String>,
    ) -> Weighed {
        let shelf = self.changes.shelf.clone();
        let weighs = move || match (folder, own) {
            (Some(folder), _) => match shelf.weighs(&folder, has.as_deref(), repo::MOST) {
                Ok(it) => Ok((it.bytes, it.stays, it.along)),
                Err(no) => Err(no.words),
            },
            // Files that lie in no project stay.
            (None, own) => Ok((0, own.map(|it| inside(&it)).unwrap_or_default(), vec![])),
        };
        spawn_blocking(weighs).await.unwrap_or_else(|_| Err("its folder cannot be read".into()))
    }

    /// Whether a session with this agent can come here.
    pub(super) fn takes_one(self: &Arc<Self>, agent: &str) -> Takes {
        let agent = match () {
            () if !self.has(agent) => HasAgent::NotThere,
            () if self.is_signed_out(agent) => HasAgent::SignedOut,
            () => HasAgent::Yes,
        };
        Takes { agent, free: health::free(&self.folder).unwrap_or(u64::MAX) }
    }

    /// Another computer says a step of one that comes here.
    pub(super) async fn hears_of_one(
        self: &Arc<Self>,
        what: Arrives,
        who: &str,
        ear: &mut Ear,
        active: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<()> {
        match what {
            Arrives::Comes(it) => self.comes_here(*it, who, ear, active).await,
            Arrives::Yours(thing) => self.is_ours(thing, who).await,
            Arrives::Stays(thing) => {
                let _one = self.moves.one.clone().lock_owned().await;
                if self.write(Keep::Soon, |w| w.kept::<Came>(COMES, thing.0))?.is_some_and(|it| it.who == who) {
                    self.throws(thing).await;
                }
                Ok(())
            }
        }
    }

    async fn comes_here(
        self: &Arc<Self>,
        it: Comes,
        who: &str,
        ear: &mut Ear,
        active: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<()> {
        self.forgets_what_came().await;
        let (thing, takes) = (it.thing, self.takes_one(&it.agent));
        let name = self.label_of(&it.agent);
        match takes.agent {
            HasAgent::Yes => {}
            HasAgent::NotThere => return refuse(NoCode::Invalid, format!("{name} is not there.")),
            HasAgent::SignedOut => return refuse(NoCode::Invalid, format!("{name} is not signed in there.")),
        }
        let size = it.parts.iter().try_fold(0_u64, |all, it| all.checked_add(it.1));
        let Some(size) = size.filter(|it| fits(*it, takes.free, self.limits.room)) else {
            return refuse(NoCode::Failed, "There is no room for it there.");
        };
        if size > 2 * repo::MOST {
            return refuse(NoCode::Invalid, "It is too large to go there.");
        }
        let one = self.moves.one.clone().lock_owned().await;
        if self.write(Keep::Soon, |w| w.kept::<Came>(COMES, thing.0))?.is_some_and(|it| it.who != who) {
            return refuse(NoCode::Clash, "It comes from another computer already.");
        }
        self.throws(thing).await;
        let room = self.folder.join("comes").join(Uuid::now_v7().simple().to_string());
        self.write(Keep::Disk, |w| {
            if w.row(thing.0)?.is_some() {
                return refuse(NoCode::Clash, "It is there already.");
            }
            let (from, who, room) = (it.from.clone(), who.to_owned(), room.clone());
            w.keep(COMES, thing.0, Some(&Came { from, at: w.now, who, room, folder: None, files: vec![] }))
        })?;
        drop(one);
        let done = self.receives(&it, &room, ear, active).await;
        if done.is_err() {
            let _one = self.moves.one.clone().lock_owned().await;
            if self.write(Keep::Soon, |w| came_into(w, thing, &room)).is_ok_and(|it| it.is_some()) {
                self.throws(thing).await;
            }
        }
        done
    }

    async fn receives(
        self: &Arc<Self>,
        it: &Comes,
        room: &Path,
        ear: &mut Ear,
        active: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<()> {
        let thing = it.thing;
        std::fs::create_dir_all(room)?;
        for (n, (_, size)) in it.parts.iter().enumerate() {
            let at = room.join(n.to_string());
            if !afar::takes_in(ear, &at, *size, active).await? {
                return refuse(NoCode::Failed, "It did not come whole.");
            }
        }
        std::fs::write(room.join("parts"), serde_json::to_vec(&it.parts).map_err(std::io::Error::from)?)?;
        // From here on it is done to the end also when the line breaks, so nothing lies here that nobody knows of.
        let one = self.moves.one.clone().lock_owned().await;
        let read = room.to_path_buf();
        let moved = spawn_blocking(move || moved(&read, thing)).await.unwrap_or_else(|_| odd())?;
        // Pictures and files first. Whatever cannot be written is known before it is closed there.
        let lands = self.place_files(&moved.parts);
        let new: HashSet<_> = lands.iter().map(|it| it.1.clone()).filter(|it| !it.exists()).collect();
        self.notes_files(thing, room, &lands, new)?;
        puts_files(room, &lands)?;
        let Some(project) = moved.moved.project else { return Ok(()) };
        let known = match project.repo.clone().filter(|_| project.packed.on.is_some()) {
            Some(it) => self.lies_in(it).await?,
            None => None,
        };
        let known = self.write(Keep::Soon, |w| {
            Ok(known.map_or(Ok(None), |it| w.workspace(it.space))?.and_then(|it| it.folder).map(PathBuf::from))
        })?;
        let all = self.folder.join("brought");
        let (shelf, most) = (self.changes.shelf.clone(), self.most());
        let from = room.join(it.parts.iter().position(|it| it.0 == Load::Folder).unwrap_or(0).to_string());
        let (host, room) = (self.clone(), room.to_path_buf());
        let unpacks = move || {
            let _one = one;
            std::fs::create_dir_all(&all)?;
            // Under a name that nobody else takes, and only when all of it is there under that of the project.
            let half = all.join(format!(".{}.half", Uuid::now_v7().simple()));
            let done = (|| {
                shelf.unpacks(&from, &project.packed, known.as_deref(), &half, most)?;
                project.repo.map_or(Ok(()), |it| repo::came_from(&half, &it))?;
                repo::settles(&half, &all, &project.name)
            })();
            let folder = done.inspect_err(|_| _ = std::fs::remove_dir_all(&half))?;
            host.notes_of(thing, &room, |it| it.folder = Some(folder.clone()))
                .inspect_err(|_| _ = std::fs::remove_dir_all(&folder))
        };
        spawn_blocking(unpacks).await.unwrap_or_else(|_| odd())
    }

    /// The files that came with this one and were not here go with it. One that came with another that did not begin yet is
    /// this one's from now on: that other one puts it here again when it begins.
    fn notes_files(
        self: &Arc<Self>,
        thing: ThingId,
        room: &Path,
        lands: &[(usize, PathBuf)],
        mut new: HashSet<PathBuf>,
    ) -> Result<()> {
        self.write(Keep::Disk, |w| {
            let Some(it) = came_into(w, thing, room)? else {
                return refuse(NoCode::Failed, "It is not wanted there any more.");
            };
            for (id, mut other) in w.all_kept::<Came>(COMES)?.into_iter().filter(|it| it.0 != thing.0) {
                let (both, own) = other.files.into_iter().partition(|at| lands.iter().any(|it| it.1 == *at));
                other.files = own;
                if !Vec::is_empty(&both) {
                    new.extend(both);
                    w.keep(COMES, id, Some(&other))?;
                }
            }
            w.keep(COMES, thing.0, Some(&Came { files: new.into_iter().collect(), ..it }))
        })
    }

    /// Something more of this try lies here now, and goes with it.
    fn notes_of(self: &Arc<Self>, thing: ThingId, room: &Path, more: impl FnOnce(&mut Came)) -> Result<()> {
        self.write(Keep::Disk, |w| {
            let Some(mut it) = came_into(w, thing, room)? else {
                return refuse(NoCode::Failed, "It is not wanted there any more.");
            };
            more(&mut it);
            w.keep(COMES, thing.0, Some(&it))
        })
    }

    /// It is closed there, so it begins here. Once, however often that computer says it.
    async fn is_ours(self: &Arc<Self>, thing: ThingId, who: &str) -> Result<()> {
        let _one = self.moves.one.clone().lock_owned().await;
        let came = self.write(Keep::Soon, |w| Ok((w.row(thing.0)?.is_some(), w.kept::<Came>(COMES, thing.0)?)))?;
        let it = match came {
            (true, _) => return Ok(()),
            (false, Some(it)) if it.who == who => it,
            (false, _) => return refuse(NoCode::Missing, "It is not there any more."),
        };
        let room = it.room.clone();
        let mut moved = spawn_blocking(move || moved(&room, thing)).await.unwrap_or_else(|_| odd())?;
        // They lie here since it came. What went since then comes again, before anything else is changed.
        puts_files(&it.room, &self.place_files(&moved.parts))?;
        // A project that lies here just so, and in which nothing is unsaved, takes it. Else it has a folder of its own.
        let (mut place, mut half) = (None, None);
        if let Some(project) = &moved.project
            && let Some(repo) = project.repo.clone()
            && let Some(lies) = self.lies_in(repo).await?
            && let Some(space) = self.write(Keep::Soon, |w| w.workspace(lies.space))?
            && let Some(at) = space.folder.clone()
        {
            let (shelf, packed) = (self.changes.shelf.clone(), project.packed.clone());
            let parts = moved.parts.iter().position(|it| it.0 == Load::Folder).unwrap_or(0);
            let from = it.room.join(parts.to_string());
            let most = self.most();
            // No turn begins in it meanwhile, and one that is at work there is left alone.
            if let Ok(_still) = self.reserve_folder(Path::new(&at)) {
                let laid = move || shelf.lays_in(&from, &packed, Path::new(&at), most);
                match spawn_blocking(laid).await {
                    Ok(Ok(true)) => place = Some(space),
                    // Then the person has to know of it.
                    Ok(Err(no)) => half = Some((space.name, no.words)),
                    _ => {}
                }
            }
        }
        self.leads_to_files(&mut moved);
        let (laid, folder) = (place.is_some(), it.folder.clone());
        self.change(|w| self.begins_here(w, thing, &it, moved, (place, half)))?;
        let gone = folder.filter(|_| laid);
        let room = it.room;
        let _ = spawn_blocking(move || {
            let _ = std::fs::remove_dir_all(room);
            gone.map(std::fs::remove_dir_all)
        })
        .await;
        Ok(())
    }

    /// Pictures and files that the person gave it lie where those of this computer do: which part, and where.
    fn place_files(&self, parts: &[(Load, u64)]) -> Vec<(usize, PathBuf)> {
        let (seen, given) = (self.folder.join("seen"), self.folder.join("pasted"));
        let to = |(n, (is, _)): (usize, &(Load, u64))| {
            let to = match is {
                Load::Seen(name) => beside(&seen, name),
                Load::Given(path) => below(&given, path),
                Load::Talk | Load::Folder => None,
            };
            to.map(|to| (n, to))
        };
        parts.iter().enumerate().filter_map(to).collect()
    }

    /// The talk names them where they lie here.
    fn leads_to_files(&self, it: &mut MovedHere) {
        let (seen, given) = (self.folder.join("seen"), self.folder.join("pasted"));
        let names: HashSet<PathBuf> = self.place_files(&it.parts).into_iter().map(|it| it.1).collect();
        for item in &mut it.moved.items {
            let picture = match &mut item.body {
                Body::Call(it) => &mut it.picture,
                Body::Did(it) => &mut it.picture,
                _ => continue,
            };
            *picture = picture.take().and_then(|it| {
                let name = it.rsplit(['/', '\\']).next().unwrap_or_default().to_owned();
                beside(&seen, &name).filter(|at| names.contains(at)).map(|at| at.to_string_lossy().into_owned())
            });
        }
        let project = it.moved.project.as_ref().map(|it| it.folder.clone());
        it.given = names.into_iter().filter(|it| it.starts_with(&given)).collect();
        it.old = project;
    }

    /// All of it in one write.
    fn begins_here(
        &self,
        w: &mut Write,
        thing: ThingId,
        came: &Came,
        it: MovedHere,
        (place, half): (Option<Workspace>, Option<(String, String)>),
    ) -> Result<((), Vec<(ThingId, Order)>)> {
        let MovedHere { moved, given, old, .. } = it;
        let old_row = moved.thing;
        let from = plain(&came.from.name);
        let mut note = format!("This came from {from}.");
        let mut stayed = moved.stays;
        let (space, folder) = match (moved.project, &came.folder) {
            (Some(project), Some(own)) => {
                stayed = with(project.packed.stays.clone(), stayed);
                match place {
                    Some(it) => {
                        note += &format!(" It goes on in the project {} here.", plain(&it.name));
                        (it.id, it.folder.map(PathBuf::from))
                    }
                    None => {
                        let space = WorkspaceId::new();
                        let at = own.join(&project.packed.below);
                        if let Some(commit) = project.repo.and_then(|it| it.commit) {
                            let brought = afar::Brought::new(own.display().to_string(), commit, w.now);
                            w.keep(afar::BROUGHT, space.0, Some(&brought))?;
                        }
                        let named = Some(at.display().to_string());
                        w.put_workspace(Workspace::new(space, plain(&project.name), named, w.now))?;
                        note += " Its project has a folder of its own here.";
                        (space, Some(at))
                    }
                }
            }
            _ => {
                let all = w.workspaces()?;
                let space = match all.iter().find(|it| it.folder.is_none() && it.name == moved.space) {
                    Some(it) => it.id,
                    None => {
                        let id = WorkspaceId::new();
                        w.put_workspace(Workspace::new(id, plain(&moved.space), None, w.now))?;
                        id
                    }
                };
                (space, None)
            }
        };
        if let Some((name, why)) = half {
            note += &format!(" Look at the project {} here. {why}", plain(&name));
        }
        if !stayed.is_empty() {
            note += &format!(" {} there: {}.", nova_model::afar::STAYED, nova_model::afar::some_of(&stayed, 0, 3));
        }
        if moved.plan {
            note += " Its plan stayed there.";
        }
        let Kind::Thread { pick: Some(pick) } = &old_row.kind else { return odd() };
        let pick = crate::accounts::plain(pick);
        let pick = self.meant(pick.clone(), true).unwrap_or_else(|_| {
            note +=
                &format!(" {} does not have its model here, so it takes the usual one.", self.label_of(&pick.agent));
            Pick { model: None, effort: None, ..pick }
        });
        w.put_thing(Thing {
            asked: old_row.asked,
            line: old_row.line,
            mark: old_row.mark,
            touched: old_row.touched,
            group: old_row.group,
            pinned: old_row.pinned,
            spoke: old_row.spoke,
            moment: old_row.moment,
            plan_off: old_row.plan_off,
            waiting: old_row.waiting,
            fill: None,
            ..Thing::new(thing, space, Kind::Thread { pick: Some(pick.clone()) }, old_row.name, old_row.made)
        })?;
        if moved.renamed {
            w.set_renamed(thing)?;
        }
        let here = |file: &str| {
            // What the person gave it, and what lay in its project.
            let name = file.replace('\\', "/");
            let end = |at: &PathBuf| {
                at.strip_prefix(self.folder.join("pasted")).ok().map(|it| it.to_string_lossy().replace('\\', "/"))
            };
            if let Some(at) = given.iter().find(|at| end(at).is_some_and(|it| name.ends_with(&format!("/{it}")))) {
                return at.to_string_lossy().into_owned();
            }
            let below_it = old.as_ref().and_then(|old| name.strip_prefix(&old.replace('\\', "/"))?.strip_prefix('/'));
            match (below_it, &folder) {
                (Some(path), Some(folder)) => folder.join(path).to_string_lossy().into_owned(),
                _ => file.to_owned(),
            }
        };
        let (mut waits, mut last) = (false, 0);
        for mut item in moved.items {
            (item.thing, last) = (thing, last.max(item.n));
            match &mut item.body {
                Body::Said(said) => {
                    waits |= said.sent == Sent::Waiting;
                    said.files.iter_mut().for_each(|it| *it = here(it));
                    if let Some(it) = &mut said.pick {
                        *it = if it.agent == old_agent(&old_row.kind) {
                            pick.clone()
                        } else {
                            crate::accounts::plain(it)
                        };
                    }
                }
                Body::Call(call) if call.state == CallState::Running => {
                    (call.state, call.behind) = (CallState::CutOff, false);
                }
                Body::Words { done, .. } => *done = true,
                _ => {}
            }
            w.put_item(item)?;
        }
        for it in moved.drafts {
            w.put_draft(nova_model::Draft { thing, ..it })?;
        }
        // Never more than there, and never more than is usual here. What was chosen for it stays chosen, whatever is usual.
        let usual = health::rights_of(w, thing)?;
        if moved.rights > usual || moved.rights == usual && old_row.rights.is_some() {
            health::let_here(w, thing, Some(moved.rights))?;
        }
        if let Some(what) = &moved.outside {
            foreign::comes(w, thing, what)?;
        }
        if let Some(it) = moved.sources {
            crate::sources::puts(w, thing, it)?;
        }
        rooms::placed(w, thing, Some(space))?;
        w.add(thing, ItemId::new(), None, Body::Note(note))?;
        if waits {
            w.change_thing(thing, crate::acts::starting)?;
        }
        w.keep::<Came>(COMES, thing.0, None)?;
        Ok(((), vec![(thing, Order::Look)]))
    }

    /// So large may lie here what comes.
    fn most(&self) -> u64 {
        let free = health::free(&self.folder).unwrap_or(u64::MAX);
        free.saturating_sub(self.limits.room / 10).min(LARGEST)
    }

    /// What came and is not of this computer goes again. Nobody else puts one here meanwhile.
    async fn throws(self: &Arc<Self>, thing: ThingId) {
        let Ok(Some(it)) = self.write(Keep::Soon, |w| w.kept::<Came>(COMES, thing.0)) else { return };
        let gone = move || {
            let files = it.files.iter().all(|at| std::fs::remove_file(at).is_ok() || !at.exists());
            // Each of those that the person gave lies in a folder of its own, which goes when nothing is left in it.
            for folder in it.files.iter().filter_map(|it| it.parent()) {
                let halves = std::fs::read_dir(folder).into_iter().flatten().flatten();
                for half in halves.filter(|it| it.file_name().to_string_lossy().ends_with(".half")) {
                    let _ = std::fs::remove_file(half.path());
                }
                let _ = std::fs::remove_dir(folder);
            }
            let all = [Some(it.room), it.folder];
            files & all.into_iter().flatten().all(|at| std::fs::remove_dir_all(&at).is_ok() || !at.exists())
        };
        if spawn_blocking(gone).await.unwrap_or(false) {
            let _ = self.write(Keep::Disk, |w| w.keep::<Came>(COMES, thing.0, None));
        }
    }

    async fn forgets_what_came(self: &Arc<Self>) {
        let old = |w: &mut Write| {
            let mut all = w.all_kept::<Came>(COMES)?;
            all.retain(|it| w.now - it.1.at > FORGOTTEN);
            Ok(all)
        };
        for (id, _) in self.write(Keep::Soon, old).unwrap_or_default() {
            let _one = self.moves.one.clone().lock_owned().await;
            self.throws(ThingId(id)).await;
        }
    }
}

/// How large it is, what stays, and keys that go along.
type Weighed = std::result::Result<(u64, Vec<String>, Vec<String>), String>;

struct MovedHere {
    moved: Moved,
    parts: Vec<(Load, u64)>,
    /// Files that the person gave it, where they lie now.
    given: Vec<PathBuf>,
    /// Where its project lay.
    old: Option<String>,
}

impl std::ops::Deref for MovedHere {
    type Target = Moved;
    fn deref(&self) -> &Moved {
        &self.moved
    }
}

/// It is still this try that lies here, and no later one.
fn came_into(w: &Write, thing: ThingId, room: &Path) -> Result<Option<Came>> {
    Ok(w.kept::<Came>(COMES, thing.0)?.filter(|it| it.room == room))
}

fn odd<T>() -> Result<T> {
    refuse(NoCode::Invalid, "That computer cannot read it.")
}

/// Reads what came, and whether it is this one.
fn moved(room: &Path, thing: ThingId) -> Result<MovedHere> {
    let Ok(parts) = serde_json::from_slice::<Vec<(Load, u64)>>(&std::fs::read(room.join("parts"))?) else {
        return odd();
    };
    let Some(at) = parts.iter().position(|it| it.0 == Load::Talk) else { return odd() };
    let Ok(moved) = serde_json::from_slice::<Moved>(&std::fs::read(room.join(at.to_string()))?) else { return odd() };
    let is_whole = moved.project.is_some() == parts.iter().any(|it| it.0 == Load::Folder);
    if !is_whole || moved.thing.id != thing || !matches!(moved.thing.kind, Kind::Thread { pick: Some(_) }) {
        return odd();
    }
    Ok(MovedHere { moved, parts, given: vec![], old: None })
}

/// Puts them there, each whole or not at all. One that lies there already is the same one.
fn puts_files(room: &Path, all: &[(usize, PathBuf)]) -> Result<()> {
    for (n, to) in all.iter().filter(|it| !it.1.exists()) {
        let Some(folder) = to.parent() else { continue };
        std::fs::create_dir_all(folder)?;
        let half = folder.join(format!(".{}.half", Uuid::now_v7().simple()));
        let put = std::fs::copy(room.join(n.to_string()), &half).and_then(|_| std::fs::rename(&half, to));
        put.inspect_err(|_| _ = std::fs::remove_file(&half))?;
    }
    Ok(())
}

/// What the messages name and does not go: a key that the person gave it, and in one that still waits what lies in neither its
/// project nor Nova's folder, for there the same place can hold another file. Such a message goes without it.
fn keeps_back(given: &Path, project: Option<&Path>, items: &mut [Item]) -> Vec<String> {
    let mut names = vec![];
    for item in items {
        let waits = crate::waiting::is_waiting(item);
        let Body::Said(said) = &mut item.body else { continue };
        said.files.retain(|file| {
            let at = Path::new(file);
            let own = at.strip_prefix(given).map(|it| it.to_string_lossy().replace('\\', "/"));
            let stays = match &own {
                Ok(name) => is_key(given, name),
                Err(_) => waits && at.is_absolute() && !project.is_some_and(|it| at.starts_with(it)),
            };
            if stays {
                let name = file.rsplit(['/', '\\']).next().unwrap_or(file).to_owned();
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            !(stays && waits)
        });
    }
    names
}

/// What of its project did not go is left out of a message that still waits: there the same path can hold another file.
fn leaves_out(folder: &Path, packed: &nova_model::afar::Packed, items: &mut [Item]) {
    let stayed = |file: &String| {
        let Ok(at) = Path::new(file).strip_prefix(folder) else { return false };
        let at = Path::new(&packed.below).join(at).to_string_lossy().replace('\\', "/");
        packed.stays.iter().any(|it| at.strip_prefix(&**it).is_some_and(|it| it.is_empty() || it.starts_with('/')))
    };
    for item in items.iter_mut().filter(|it| crate::waiting::is_waiting(it)) {
        if let Body::Said(said) = &mut item.body {
            said.files.retain(|it| !stayed(it));
        }
    }
}

/// Both lists, each name once.
fn with(mut all: Vec<String>, more: Vec<String>) -> Vec<String> {
    let more: Vec<_> = more.into_iter().filter(|it| !all.contains(it)).collect();
    all.extend(more);
    all
}

fn sentence(it: &str) -> String {
    let mut all = it.chars();
    let first = all.next().map(|it| it.to_uppercase().to_string()).unwrap_or_default();
    format!("{first}{}.", all.as_str().trim_end_matches('.'))
}

fn old_agent(kind: &Kind) -> &str {
    if let Kind::Thread { pick: Some(it) } = kind { &it.agent } else { "" }
}

/// There is room for the file, what it becomes, and what is written while that is done.
fn fits(bytes: u64, free: u64, room: u64) -> bool {
    bytes.saturating_mul(3).saturating_add(room / 10) <= free
}

/// What lies directly in it.
fn inside(folder: &Path) -> Vec<String> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut all: Vec<_> = all.map(|it| it.file_name().to_string_lossy().into_owned()).collect();
    all.sort_unstable();
    all
}
