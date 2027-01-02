//! Helpers on another computer of the person. Two engines have a line between them: the one whose session wants a helper, and
//! the one on whose computer it works. Each keeps what it owes the other until that one says that it has it, so a line that
//! breaks, a computer that sleeps and a Nova that begins anew lose nothing and do nothing twice.
//!
//! Where it works it is a session like any other. Where it was started stands a copy of its row and its talk, which nobody
//! writes in but what comes over the line, and what is done with it here goes there as an order.

use super::{repo::Bundle, *};
use crate::{drafts, jobs, load, loops, servers::across::tag};
use nova_link::{Computer, Ear, Line, Out};
use nova_model::{
    ActId, Do, DoDraft, DraftId, HostId, Outcome, Place, Rev, Since, StartId,
    afar::{
        Between, FarCame, FarNews, FarStep, Files, FromWorker, HasRoom, Helps, Looked, On, Order as Wish,
        Piece as Part, Repo, Says, Start, There, ToDo, ToWorker,
    },
    computer::apart,
    of_account,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    io::Write as _,
    pin::pin,
    sync::atomic::{AtomicBool, Ordering},
};
use tokio::{sync::mpsc, task::JoinSet, time::timeout};

/// Of a session here that works elsewhere, under its id.
const FAR: &str = "afar";
/// What that computer still has to do, under the id of the order. They go in this order.
const ORDERS: &str = "afar order";
/// How far this one has heard another computer, and what is known of it, under the id of that computer.
const SEEN: &str = "afar seen";
const HOSTS: &str = "afar host";
/// Of a session here that works for one elsewhere, under its id.
const OWNER: &str = "afar owner";
/// The device from which such a computer comes in, by its public id, under the id of that computer.
const COMES: &str = "afar comes";
/// What a session here says to whoever started it elsewhere, until it is there.
const OUT: &str = "afar out";
/// A step of a plan for which Nova looks whether that computer can do it, under the id of the step.
const LOOKS_FOR: &str = "afar step";
/// The same for one that is to go on with the work of another there, under its id. Until then no order for it goes out.
const GOES_TO: &str = "afar goes on";

/// With which words one began there, under its id, until its talk is here.
const FIRST: &str = "afar first";

/// Of a project that another computer brought here, under its id.
pub(super) const BROUGHT: &str = "afar brought";

/// Whether what is kept of this kind can give something to do for those that keep the lines.
pub fn looks_at(kind: &str) -> bool {
    [FAR, ORDERS, LOOKS_FOR, GOES_TO, COMES].contains(&kind) || health::is_of_rights(kind)
}

/// Why something that waited is not done.
const STOPPED: &str = "It was stopped before.";

/// How long one is asked whether it is there.
const ASK: Duration = Duration::from_secs(3);
/// And so long the one that is wanted, as long as nobody knows whether it is away.
const WANTED: Duration = Duration::from_secs(45);
/// So long one that hangs up each time is asked again.
const HANGS_UP: Duration = Duration::from_millis(1500);
const DIAL: Duration = Duration::from_secs(10);
/// After so many lines in a row on which not a word came the rows say so.
const MUTE: usize = 3;
/// Rest between two tries to reach one, the last again and again.
const RESTS: [u64; 6] = [200, 500, 1_000, 2_000, 5_000, 15_000];
/// Changes that come together go together.
const SOON: Duration = Duration::from_millis(40);
/// So often a way that may lead to one that was taken away is asked, until it answers.
const TRIES: u32 = 5;
/// So long what was brought waits for its first helper.
const UNUSED: Ms = 60 * 60 * 1000;
/// Seconds after which it is looked again whether what was brought can go: a program can still end in it.
const CLEARS: [u64; 3] = [0, 2, 10];
/// So often each side looks whether they still belong together.
const LOOKS: Duration = Duration::from_secs(5);
/// An answer under way goes to another computer at most so often.
const STREAMS: Duration = Duration::from_secs(1);
/// Bytes of words in one part of the news.
const PART: usize = 1 << 20;
/// Bytes of a branch in one frame.
const PIECE_OF: usize = 1 << 20;

/// One here that works elsewhere.
#[derive(Clone, Serialize, Deserialize)]
struct Far {
    on: On,
    /// That computer said that it is there.
    begun: bool,
    /// Its row as it came last.
    #[serde(default)]
    row: Option<Thing>,
    /// What whoever started it may do, as that computer knows it.
    rights: Rights,
    /// It is away there with whoever started it, and stands here as it did.
    #[serde(default)]
    along: bool,
    /// That computer refused it, so there is nothing of it anywhere.
    #[serde(default)]
    never: bool,
    /// That computer knows nothing of it any more, and nobody deleted it. What stands here is all that is left.
    #[serde(default)]
    unknown: bool,
    /// Why it did not get the model that was asked for last.
    #[serde(default)]
    same: Option<String>,
    /// It was stopped while it worked there, and another one goes on. That computer is heard until it says that it ended.
    #[serde(default)]
    ends: bool,
    /// That computer takes each call and says nothing, as an older Nova does. So it is awake, and nobody calls it away.
    #[serde(default)]
    mute: bool,
    /// A message came from there, and the row that belongs to it did not yet: that is in the last part of the same news.
    #[serde(default)]
    row_due: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    host: HostId,
    thing: ThingId,
    is: ToDo,
    /// Of a press on Stop: orders that it takes back and that were perhaps there already.
    #[serde(default)]
    perhaps: Vec<Uuid>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Known {
    host: nova_model::Host,
    nick: Option<String>,
    /// The way to it: a part of what the road calls it.
    route: String,
    /// When it was there last.
    at: Ms,
    /// It is not paired any more.
    #[serde(default)]
    gone: bool,
}

/// One that works here for somebody elsewhere.
#[derive(Clone, Serialize, Deserialize)]
struct Owner {
    host: HostId,
    computer: String,
    by: ThingId,
    rights: Rights,
    /// Who spoke to it from there, by id.
    names: BTreeMap<ThingId, String>,
    /// Messages of which all counts that it did since.
    #[serde(default)]
    sums: Vec<ItemId>,
    /// What its agent is told in the place of a message.
    #[serde(default)]
    tells: BTreeMap<ItemId, String>,
    /// It does a step of a plan there.
    #[serde(default)]
    step: bool,
    /// What its agent said last of that step.
    #[serde(default)]
    went: Option<FarStep>,
}

/// A project that another computer brought here.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Brought {
    folder: String,
    commit: String,
    /// When it was asked for last.
    at: Ms,
    /// A helper began in it since.
    used: bool,
}

impl Brought {
    pub fn new(folder: String, commit: String, at: Ms) -> Self {
        Self { folder, commit, at, used: false }
    }
}

#[derive(Clone, Serialize, Deserialize)]
enum Goes {
    Says(Says),
    Step(FarStep),
}

/// Whose word this is, and what: for the other computer.
pub(super) fn no_of(e: Error) -> No {
    match e {
        Error::No(no) => no,
        e => crate::failed(e),
    }
}

fn called(on: &On) -> String {
    plain(on.nick.as_deref().unwrap_or(&on.host.name))
}

/// The same for its files, as a line under what it said.
fn lies_on(on: &On, it: &Files) -> String {
    let (name, folder) = (called(on), plain(&it.folder));
    if it.copy {
        format!("\nWhat it changed lies on {name}, in its own copy: {folder}")
    } else {
        format!("\nThese files lie on {name}, in {folder}")
    }
}

/// What Nova tells a session of one that works elsewhere, without the name of that computer and where its files lie there.
pub fn unplaced(text: &str) -> String {
    let lies = |line: &str| {
        ["What it changed lies on ", "These files lie on "].iter().any(|it| line.starts_with(it))
            && line.contains(", in ")
    };
    // Only of a line of Nova's, which begins as `title` does. What the session itself says stays.
    let is_title = |line: &str| {
        line.split_once(" \"").is_some_and(|(id, _)| !id.is_empty() && id.bytes().all(|it| it.is_ascii_hexdigit()))
    };
    let line = |line: &str| {
        let ends = |mark: &str, says: &str| {
            line.split_once(mark).filter(|_| is_title(line)).map(|(who, _)| format!("{who}{says}"))
        };
        let nobody = line.contains(". Nobody can say what came of it.")
            || line.contains(" is not paired with this one any more.");
        ends("\" did not begin on ", "\" did not begin.")
            .or_else(|| ends("\" never got your message: ", "\" never got this message."))
            .or_else(|| ends("\": ", "\": nobody knows what came of it.").filter(|_| nobody))
            .unwrap_or_else(|| line.into())
    };
    text.split('\n').filter(|it| !lies(it)).map(line).collect::<Vec<_>>().join("\n")
}

/// Its files are looked for on this disk only when it works here.
pub fn lies_here(it: &Thing) -> Result<()> {
    match &it.on {
        Some(on) => refuse(NoCode::Missing, format!("Its files lie on {}.", called(on))),
        None => Ok(()),
    }
}

/// Why nothing more goes there. Nothing: it goes.
fn shut(it: &Far) -> Option<String> {
    let name = called(&it.on);
    match () {
        () if it.never => Some(format!("It never began on {name}. Start another one.")),
        () if it.on.lost => Some(format!("{name} is no longer paired with this computer.")),
        () if it.unknown => Some(format!("{name} knows nothing of it any more. Start another one.")),
        () => None,
    }
}

/// Why nothing more comes of one that works elsewhere, for the step that it does. Nothing: it is there.
pub fn is_over(w: &Write, thing: ThingId) -> Result<Option<String>> {
    let Some(it) = far(w, thing)? else { return Ok(None) };
    // Its row has the words of that computer.
    let said = if it.never { w.thing(thing)?.map(|it| it.line) } else { None };
    Ok(said.or_else(|| shut(&it)))
}

/// What each computer of the person is called, this one among them: as they see it, two of one name have a number. Those that
/// are not paired any more come after the others.
fn names(w: &Write, me: &nova_model::Host) -> Result<HashMap<HostId, String>> {
    let mut all = vec![(false, me.id, plain(&me.name))];
    let known = w.all_kept::<Known>(HOSTS)?.into_iter().filter(|it| it.0 != me.id.0);
    all.extend(known.map(|(_, it)| (it.gone, it.host.id, plain(&it.host.name))));
    all.sort_by_key(|it| (it.0, it.1));
    let called = apart(&all.iter().map(|it| (None, it.2.trim())).collect::<Vec<_>>());
    Ok(all.into_iter().map(|it| it.1).zip(called).collect())
}

/// Rows and steps say these names.
fn says_names(w: &mut Write, me: &nova_model::Host) -> Result<()> {
    let names = names(w, me)?;
    for (id, mut it) in w.all_kept::<Far>(FAR)? {
        if let Some(name) = names.get(&it.on.host.id).filter(|name| **name != it.on.host.name) {
            it.on.host.name.clone_from(name);
            keeps(w, ThingId(id), &it)?;
        }
    }
    for mut plan in w.plans()? {
        let mut is_new = false;
        for on in plan.steps.iter_mut().filter_map(|it| it.on.as_mut()) {
            let Some(known) = w.kept::<Known>(HOSTS, on.host.0)? else { continue };
            let name = known.nick.or_else(|| names.get(&on.host).cloned()).unwrap_or_default();
            if on.name != name {
                (on.name, is_new) = (name, true);
            }
        }
        if is_new {
            w.put_plan(plan)?;
        }
    }
    Ok(())
}

/// Which of the known ones have one of these ways. Where Nova was set up anew, the old one had the same way as the new one.
fn are_paired(w: &mut Write, routes: &HashSet<String>) -> Result<()> {
    let mut all = w.all_kept::<Known>(HOSTS)?;
    all.sort_by_key(|it| std::cmp::Reverse(it.1.at));
    let mut taken = HashSet::new();
    for (id, known) in all {
        let gone = !routes.contains(&known.route) || !taken.insert(known.route.clone());
        if gone != known.gone {
            w.keep(HOSTS, id, Some(&Known { gone, ..known }))?;
        }
    }
    Ok(())
}

/// A computer that was taken away is paired again. All of its helpers comes anew.
fn found_again(w: &mut Write, host: HostId) -> Result<()> {
    let mut any = false;
    each(w, host, |it| {
        it.on.lost.then(|| {
            (it.on.lost, it.on.away, any) = (false, None, true);
            // Whether it began was not known when the line ended. When it did, that computer says so now.
            it.never |= !it.begun;
        })
    })?;
    if any {
        w.keep::<Since>(SEEN, host.0, None)?;
    }
    Ok(())
}

fn far(w: &Write, thing: ThingId) -> Result<Option<Far>> {
    w.kept(FAR, thing.0)
}

/// It works on another computer, and what stands here is a copy.
pub fn is_far(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(far(w, thing)?.is_some())
}

/// All of them, for the engine to leave alone.
pub fn all(w: &Write) -> Result<HashSet<ThingId>> {
    Ok(w.all_kept::<Far>(FAR)?.into_iter().map(|it| ThingId(it.0)).collect())
}

/// It works here for a session on another computer.
pub fn is_owned(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(owner(w, thing)?.is_some())
}

fn owner(w: &Write, thing: ThingId) -> Result<Option<Owner>> {
    w.kept(OWNER, thing.0)
}

/// The other computers that this one can still ask for.
pub fn paired(w: &Write) -> Result<HashSet<HostId>> {
    Ok(w.all_kept::<Known>(HOSTS)?.into_iter().filter(|it| !it.1.gone).map(|it| it.1.host.id).collect())
}

/// Where it works, for a line of `find`, when that is not this computer. And what it only watches.
pub fn stands_on(thing: &Thing, here: HostId, paired: &HashSet<HostId>) -> String {
    let follows = thing.follows.as_ref().map(|it| format!(" | follows {}", plain(it))).unwrap_or_default();
    let Some(on) = &thing.on else {
        return match thing.ran.last() {
            _ if thing.cloud => " | in the cloud".into(),
            Some(ran) if ran.host.id != here => {
                let gone = if paired.contains(&ran.host.id) { "" } else { ", which is not paired any more" };
                format!(" | on {}{gone}{follows}", plain(&ran.host.name))
            }
            _ => follows,
        };
    };
    let away = match on.away {
        _ if on.lost => ", which is not paired any more".into(),
        Some(at) => format!(", away since {}", ago(at)),
        None => String::new(),
    };
    format!(" | on {}{away}{follows}", called(on))
}

/// The least that whoever started it may there: it never may more here.
pub fn rights(w: &Write, thing: ThingId) -> Result<Rights> {
    Ok(owner(w, thing)?.map_or(Rights::All, |it| it.rights))
}

/// The one elsewhere that spoke to this session, as its agent hears it.
pub fn who_spoke(w: &Write, thing: ThingId, by: ThingId) -> Result<Option<String>> {
    Ok(owner(w, thing)?.and_then(|it| {
        let name = it.names.get(&by)?;
        Some(format!("session {} \"{}\" on the computer {}", short(by.0), plain(name), plain(&it.computer)))
    }))
}

pub fn tells(w: &Write, thing: ThingId, item: ItemId) -> Result<Option<String>> {
    Ok(owner(w, thing)?.and_then(|mut it| it.tells.remove(&item)))
}

/// Whoever waits elsewhere for this message wants all that came of it, as for a helper here.
pub fn sums(w: &Write, wait: &Wait) -> Result<bool> {
    let Some(upon) = wait.upon else { return Ok(false) };
    Ok(owner(w, upon)?.is_some_and(|it| it.sums.contains(&wait.id)))
}

fn orders_for(w: &Write, thing: ThingId) -> Result<Vec<(Uuid, Kept)>> {
    let mut all = w.all_kept::<Kept>(ORDERS)?;
    all.retain(|it| it.1.thing == thing);
    Ok(all)
}

fn wants(w: &mut Write, host: HostId, thing: ThingId, is: ToDo) -> Result<()> {
    goes_out(w, &Kept { host, thing, is, perhaps: vec![] })
}

/// Keeps an order for that computer. They sort by the time they were made, also when the clock went back.
fn goes_out(w: &mut Write, order: &Kept) -> Result<()> {
    let (mut id, last) = (Uuid::now_v7(), w.all_kept::<Kept>(ORDERS)?.pop());
    if let Some((last, _)) = last.filter(|it| it.0 >= id) {
        id = Uuid::from_u128(last.as_u128() + 1);
    }
    w.keep(ORDERS, id, Some(order))
}

/// When that was, by the clock of this computer.
fn made(order: Uuid) -> Option<Ms> {
    let (seconds, nanos) = order.get_timestamp()?.to_unix();
    Some(seconds as Ms * 1_000 + Ms::from(nanos / 1_000_000))
}

/// What waits there and makes it work. A stop leaves these behind.
fn works_on(is: &ToDo) -> bool {
    match is {
        ToDo::Start(_) | ToDo::Say(_) => true,
        ToDo::Act(act) => matches!(
            **act,
            Act::Say { .. }
                | Act::Answer { .. }
                | Act::SendAgain { .. }
                | Act::SendAgainWith { .. }
                | Act::SendNow { .. }
                | Act::Shorten { .. }
                | Act::Switch { .. }
        ),
        _ => false,
    }
}

/// The message that it brings there.
fn brings_words(is: &ToDo) -> Option<ItemId> {
    match is {
        ToDo::Say(says) => Some(says.item),
        ToDo::Act(act) if let Act::Say { item, .. } = &**act => Some(*item),
        _ => None,
    }
}

/// The work that this one was at when its computer said so last. Nothing: that one does not count.
fn task(it: &Far) -> Option<u32> {
    it.row.as_ref().map(|it| it.task).filter(|it| *it > 0)
}

/// It is stopped there before anything that waits is done. `turn`: only a turn, and nothing that it left. `task`: what stood
/// there for whoever pressed it. `with`: what the same press takes back.
fn wants_stop(w: &mut Write, it: &Far, thing: ThingId, turn: bool, task: Option<u32>, with: &[ItemId]) -> Result<()> {
    let waits: Vec<_> = orders_for(w, thing)?.into_iter().filter(|(_, it)| works_on(&it.is)).collect();
    // One of these can be at work there already, and the Stop is for that too. Not one that was written when nobody got there.
    let stayed = |id: &Uuid| it.on.away.zip(made(*id)).is_some_and(|(since, at)| at > since);
    let perhaps = waits.iter().map(|it| it.0).filter(|id| !stayed(id)).collect();
    let task = task.filter(|_| waits.iter().all(|it| brings_words(&it.1.is).is_some()));
    let with = with.iter().copied().chain(waits.iter().filter_map(|it| brings_words(&it.1.is))).collect();
    let instead = waits.into_iter().map(|it| it.0).collect();
    let is = ToDo::Stop { thing, instead, all: false, turn, task, with };
    goes_out(w, &Kept { host: it.on.host.id, thing, is, perhaps })
}

/// It stops there with all that it started there, also when it rests itself. False: it works here.
pub fn stops_all(w: &mut Write, thing: ThingId) -> Result<bool> {
    let Some(it) = far(w, thing)? else { return Ok(false) };
    if goes_nowhere(w, thing)? {
        return Ok(true);
    }
    if shut(&it).is_none() {
        let waits = orders_for(w, thing)?.into_iter().filter(|(_, it)| works_on(&it.is)).map(|it| it.0).collect();
        wants(
            w,
            it.on.host.id,
            thing,
            ToDo::Stop { thing, instead: waits, all: true, turn: false, task: None, with: vec![] },
        )?;
        keeps(w, thing, &it)?;
    }
    Ok(true)
}

/// In which order they go out: narrower rights, a stop, then the rest as it was asked for. Rights of one that has not begun
/// come right after its start, which is before its first words.
fn ranks(all: &mut [(Uuid, Kept)]) {
    let starts: HashSet<_> =
        all.iter().filter(|(_, it)| matches!(it.is, ToDo::Start(_))).map(|(_, it)| it.thing).collect();
    all.sort_by_key(|(id, it)| {
        let rank = match it.is {
            ToDo::Rights { .. } if !starts.contains(&it.thing) => 0,
            ToDo::Stop { .. } => 1,
            ToDo::Start(_) => 2,
            ToDo::Rights { .. } => 3,
            _ => 4,
        };
        (rank, *id)
    });
}

/// Its row as it stands here: as it came, with what the person chose here, and what is still on its way there.
fn shows(w: &mut Write, thing: ThingId, far: &Far) -> Result<()> {
    let Some(mine) = w.thing(thing)? else { return Ok(()) };
    let mut row = match &far.row {
        Some(row) => Thing {
            rev: mine.rev,
            workspace: mine.workspace,
            from: mine.from,
            made: mine.made,
            part: mine.part.clone(),
            batch: mine.batch,
            follows: mine.follows.clone(),
            group: mine.group.clone(),
            pinned: mine.pinned,
            relay: mine.relay.clone(),
            // These are about programs and folders of the other computer.
            background: None,
            works: None,
            copy: None,
            with: None,
            times: nova_model::Times { later: mine.times.later, ..row.times.clone() },
            ..row.clone()
        },
        // Its own computer counts, and has not said anything yet.
        None => Thing { task: 0, ..mine.clone() },
    };
    // Nobody will say any more that what it waited for is over.
    if shut(far).is_some() {
        row.commands.clear();
    }
    let (mut goes, mut old) = (false, false);
    let waits = orders_for(w, thing)?;
    let (mut left, mut perhaps) = (HashSet::new(), HashSet::new());
    for (_, it) in &waits {
        if let ToDo::Stop { instead, .. } = &it.is {
            left.extend(instead.iter().copied());
            perhaps.extend(it.perhaps.iter().copied());
        }
    }
    // Until these words are here with its row, they are perhaps being worked on there, and the Stop is for that.
    for (_, it) in waits.iter().filter(|it| perhaps.contains(&it.0)) {
        let came = brings_words(&it.is).map_or(Ok(true), |it| Ok::<_, Error>(w.item(it)?.is_some()))?;
        if (!came || far.row_due) && !row.busy() && shut(far).is_none() {
            (row.mark, row.settled) = (Mark::Working { work: Work::Think }, false);
        }
    }
    for (id, it) in waits {
        match it.is {
            ToDo::Start(_) | ToDo::Say(_) => goes |= !left.contains(&id),
            ToDo::Stop { .. } if row.busy() => {
                row.line = match far.on.away {
                    Some(_) => format!("Stops as soon as {} is back", called(&far.on)),
                    None => "Stopping".into(),
                }
            }
            ToDo::Rights { rights, .. } => old = rights > far.rights,
            ToDo::Act(act) => match *act {
                Act::Say { .. } => goes |= !left.contains(&id),
                Act::Settle { settled, at, .. } => row.pressed(settled, Thing::pressed_at(at, w.now)),
                Act::Seen { .. } => row.read(true),
                Act::Unseen { .. } => row.read(false),
                _ => {}
            },
            _ => {}
        }
    }
    // Nobody there hears any more that it was put away here.
    if far.along || shut(far).is_some() {
        (row.settled, row.settled_at) = (mine.settled, mine.settled_at);
    }
    if goes {
        if !row.busy() {
            row.mark = Mark::Working { work: Work::Think };
            row.line = format!("On its way to {}", called(&far.on));
        }
        row.settled = false;
    }
    if far.mute && far.on.away.is_none() && row.busy() {
        row.line = format!("{} says nothing of it. Its Nova may be older", called(&far.on));
    }
    // It goes on as it was allowed to before, and the person should know that.
    if old && far.on.away.is_some() {
        row.line = format!("{} could not be reached. It still has the old rights", called(&far.on));
    }
    row.on = Some(Box::new(far.on.clone()));
    w.put_thing(row)
}

fn keeps(w: &mut Write, thing: ThingId, far: &Far) -> Result<()> {
    w.keep(FAR, thing.0, Some(far))?;
    shows(w, thing, far)
}

/// The session that an act is about, as far as it can be one elsewhere.
fn about(w: &Write, act: &Act) -> Result<Option<ThingId>> {
    let of = |item: &ItemId| Ok::<_, Error>(w.item(*item)?.map(|it| it.thing));
    Ok(match act {
        Act::Rename { id, .. }
        | Act::NameAnew { id }
        | Act::Pick { id, .. }
        | Act::Settle { id, .. }
        | Act::Delete { id }
        | Act::Seen { id }
        | Act::Unseen { id } => Some(*id),
        Act::Later { thing, .. }
        | Act::Say { thing, .. }
        | Act::Stop { thing }
        | Act::StopCall { thing, .. }
        | Act::StartNow { thing, .. }
        | Act::Job { thing, .. }
        | Act::KeepJob { thing, .. }
        | Act::End { thing }
        | Act::Halt { thing, .. }
        | Act::Shorten { thing }
        | Act::Switch { thing, .. }
        | Act::Copy { thing, .. }
        | Act::Waiting { thing, .. }
        | Act::RightsHere { thing, .. }
        | Act::Disallow { thing } => Some(*thing),
        Act::TakeBack { item } | Act::SendAgain { item } | Act::SendAgainWith { item, .. } | Act::SendNow { item } => {
            of(item)?
        }
        Act::Answer { ask, .. } => of(&ItemId(ask.0))?,
        Act::Goal { ask, .. } => of(&ItemId(ask.0))?,
        _ => None,
    })
}

type Then = Option<(ThingId, Order)>;

/// What is done here with one that works elsewhere is done there. Nothing: it is none, or this counts here as well.
pub fn perform(w: &mut Write, act: &Act, by: &Who) -> Result<Option<Then>> {
    let Some(thing) = about(w, act)? else { return Ok(None) };
    let Some(it) = far(w, thing)? else { return Ok(None) };
    let name = called(&it.on);
    // What the person saw there. A window of before says only whom it stops, and then it is what stands here.
    let (pressed, with) =
        if let Act::Halt { task, with, .. } = act { (Some(*task), &**with) } else { (task(&it), &[][..]) };
    let there = |w: &mut Write| wants(w, it.on.host.id, thing, ToDo::Act(Box::new(act.clone())));
    match act {
        Act::Later { .. } => return Ok(None),
        Act::Delete { .. } => {
            w.keep::<GoesTo>(GOES_TO, thing.0, None)?;
            // What was still to be done there with it has no sense any more.
            for (id, _) in orders_for(w, thing)?.into_iter().filter(|(_, it)| !matches!(it.is, ToDo::Start(_))) {
                w.keep::<Kept>(ORDERS, id, None)?;
            }
            if shut(&it).is_none() {
                there(w)?;
            }
            return Ok(None);
        }
        Act::Settle { .. } | Act::Seen { .. } | Act::Unseen { .. } => {
            if shut(&it).is_none() {
                there(w)?;
            }
            return Ok(None);
        }
        _ => {}
    }
    if let Some(why) = shut(&it) {
        return refuse(NoCode::Failed, why);
    }
    let stops = act.halts().is_some_and(|(_, now)| !now);
    if stops && goes_nowhere(w, thing)? {
        return Ok(Some(None));
    }
    given_there(w, act, &name)?;
    // A stop waits for it, and goes there before all else.
    if it.on.away.is_some() && *by == Who::Me && !stops {
        return refuse(NoCode::Failed, format!("{name} is offline. Try again when it's back online."));
    }
    match act {
        Act::Copy { .. } => {
            return refuse(NoCode::Invalid, format!("What it changed lies on {name}. Take it over there."));
        }
        Act::Say { files, .. } if !files.is_empty() => {
            return refuse(NoCode::Invalid, format!("These files lie on this computer, and it works on {name}."));
        }
        Act::Say { text, .. } => {
            there(w)?;
            drafts::sent(w, thing, text)?;
            for id in jobs::whom_it_helps(w, thing)? {
                w.change_thing(id, |it| it.settled = false)?;
            }
        }
        Act::Stop { .. } | Act::Halt { now: false, .. } => {
            let (busy, left) = w.thing(thing)?.map_or((false, false), |it| (it.busy(), !it.commands.is_empty()));
            let guest = matches!(by, Who::Person(_));
            if !busy && !left {
                return refuse(NoCode::Late, "Nothing is running here.");
            }
            if !busy && guest {
                return refuse(NoCode::Forbidden, crate::rooms::NOT_THEIRS);
            }
            wants_stop(w, &it, thing, guest, pressed, with)?;
        }
        Act::End { .. } if let Some(task) = pressed => {
            wants(
                w,
                it.on.host.id,
                thing,
                ToDo::Act(Box::new(Act::Halt { thing, task, now: true, with: with.to_vec() })),
            )?;
        }
        _ => there(w)?,
    }
    keeps(w, thing, &it)?;
    Ok(Some(None))
}

/// Only who sits there can say yes to this, and nobody goes round it: neither from here, nor with a no from here.
fn given_there(w: &Write, act: &Act, name: &str) -> Result<()> {
    let Act::Answer { ask, .. } = act else { return Ok(()) };
    let asked = w.item(ItemId(ask.0))?.is_some_and(|it| matches!(&it.body, Body::Ask(ask) if ask.is_given_there()));
    if asked { refuse(NoCode::Forbidden, format!("This yes is given on {name}.")) } else { Ok(()) }
}

/// The same for a device of the person that is not this computer, when one elsewhere sent whoever asks here.
pub fn is_given_here(w: &Write, me: &nova_model::Host, act: &Act) -> Result<()> {
    match about(w, act)? {
        Some(thing) if owner(w, thing)?.is_some() => given_there(w, act, &plain(&me.name)),
        _ => Ok(()),
    }
}

pub const NO_GUESTS: &str = "Guests write only to sessions of this computer.";

/// Words of an agent, or of Nova in the name of the person, to one that works elsewhere. False: it works here.
pub fn say(w: &mut Write, to: &Thing, item: ItemId, text: &str, files: &[String], by: &Who, how: How) -> Result<bool> {
    let Some(it) = far(w, to.id)? else { return Ok(false) };
    let name = called(&it.on);
    if let Some(why) = shut(&it) {
        return refuse(NoCode::Failed, why);
    }
    if files.iter().any(|it| !it.starts_with(nova_model::tools::BY_NOVA)) {
        return refuse(NoCode::Invalid, format!("These files lie on this computer, and it works on {name}."));
    }
    let (by, mine) = match by {
        Who::Agent(by) => (*by, false),
        Who::Me => (to.from.unwrap_or(to.id), true),
        _ => return refuse(NoCode::Forbidden, NO_GUESTS),
    };
    let told = if mine {
        let said = Said {
            by: Who::Me,
            text: text.into(),
            files: vec![],
            pick: None,
            sent: Sent::Waiting,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        };
        plans::told(w, to.id, item, &said)?.map(|it| relay::more(w, to.id, item).map(|more| it + &more)).transpose()?
    } else {
        relay::told(w, to.id, item, by, text)?
    };
    let by_name = w.thing(by)?.map(|it| it.name).unwrap_or_default();
    let says = Says {
        thing: to.id,
        item,
        text: text.into(),
        by,
        by_name,
        how,
        tells: told,
        mine,
        by_nova: nova_model::tools::by_nova(files),
        waits: false,
        sums: false,
        hops: w.chain(by)?.hops + 1,
        // Also what the one before it had read, when it is told of that.
        outside: foreign::first(w, by)?.or(foreign::first(w, to.id)?.filter(|_| to.relay.from.is_some())),
    };
    wants(w, it.on.host.id, to.id, ToDo::Say(Box::new(says)))?;
    keeps(w, to.id, &it)?;
    if first_words(w, to.id)?.is_none() && w.oldest(to.id, 1)?.is_empty() {
        w.keep(FIRST, to.id.0, Some(&text))?;
    }
    Ok(true)
}

/// What it was told to do, while nothing of its talk is here.
pub fn first_words(w: &Write, thing: ThingId) -> Result<Option<String>> {
    w.kept(FIRST, thing.0)
}

/// Somebody here waits for what comes of these words. That computer hears of it with them.
pub fn waits(w: &mut Write, wait: &Wait, sums_up: bool) -> Result<()> {
    let Some(upon) = wait.upon.filter(|_| wait.answer.is_none()) else { return Ok(()) };
    for (id, mut kept) in orders_for(w, upon)? {
        if let ToDo::Say(says) = &mut kept.is
            && says.item == wait.id
        {
            (says.waits, says.sums) = (true, sums_up);
            w.keep(ORDERS, id, Some(&kept))?;
        }
    }
    Ok(())
}

/// Whether a message is still on its way there, or being worked on, with nothing here that says so yet.
pub fn at_it(w: &Write, thing: ThingId, item: ItemId) -> Result<bool> {
    let Some(it) = far(w, thing)? else { return Ok(false) };
    if shut(&it).is_some() {
        return Ok(false);
    }
    let goes = orders_for(w, thing)?.iter().any(|(_, it)| matches!(&it.is, ToDo::Say(says) if says.item == item));
    Ok(goes || it.row.as_ref().map_or(w.item(item)?.is_none(), Thing::busy))
}

/// The step of a plan that it does is to stop.
pub fn stops(w: &mut Write, thing: ThingId) -> Result<()> {
    let Some(it) = far(w, thing)?.filter(|it| shut(it).is_none()) else { return Ok(()) };
    wants_stop(w, &it, thing, false, task(&it), &[])?;
    keeps(w, thing, &it)
}

/// What came for a session that waits. True: more may come soon, so it is brought a moment later.
fn brings(w: &mut Write, to: ThingId, orders: &mut Vec<(ThingId, Order)>, soon: &mut Vec<ThingId>) -> Result<()> {
    if awaits(w, to)? {
        soon.push(to);
    } else {
        orders.extend(come(w, to)?.into_iter().map(|item| (to, Order::Steer(item))));
    }
    Ok(())
}

/// The answer to a message here, once.
fn answers(
    w: &mut Write,
    upon: ThingId,
    item: ItemId,
    text: String,
    orders: &mut Vec<(ThingId, Order)>,
    soon: &mut Vec<ThingId>,
) -> Result<()> {
    let Some(wait) = w.wait(item)?.filter(|it| it.upon == Some(upon) && it.answer.is_none()) else { return Ok(()) };
    foreign::sees(w, wait.thing, upon)?;
    let (to, held) = (wait.thing, wait.held);
    let text = relay::answer(w, upon, to, text)?;
    w.put_wait(&Wait { answer: Some(text), ..wait })?;
    if held { Ok(()) } else { brings(w, to, orders, soon) }
}

/// One more answer to a message here that has had one. `more`: and it is not the last.
fn answers_later(w: &mut Write, came: FarCame, item: ItemId, took: &mut Took) -> Result<()> {
    let Some(it) = w.kept::<Owed>(OWED, came.item.0)?.filter(|it| it.from == came.thing) else { return Ok(()) };
    // The line broke before that computer heard that it had come.
    if it.heard == Some(item) {
        return Ok(());
    }
    gives(w, came.item, &it, came.run, came.text)?;
    let to = it.to;
    w.keep(OWED, came.item.0, came.more.then_some(Owed { heard: Some(item), ..it }).as_ref())?;
    if w.wait(came.item)?.is_some_and(|it| it.held) { Ok(()) } else { brings(w, to, &mut took.orders, &mut took.soon) }
}

/// Nothing more comes from there, also not for those who were told that it waits.
fn says_why(w: &mut Write, thing: ThingId, text: &str, took: &mut Took) -> Result<()> {
    for wait in w.waits_upon(thing)? {
        answers(w, thing, wait.id, text.into(), &mut took.orders, &mut took.soon)?;
    }
    for (id, it) in owed(w, |it| it.from == thing)? {
        gives(w, id, &it, None, text.into())?;
        w.keep::<Owed>(OWED, id.0, None)?;
        brings(w, it.to, &mut took.orders, &mut took.soon)?;
    }
    Ok(())
}

/// Whether this is the one elsewhere that started it.
pub(super) fn is_home(w: &Write, me: &Me, to: &str) -> Result<bool> {
    let called = |it: &Owner| it.names.get(&it.by).is_some_and(|name| name.eq_ignore_ascii_case(to.trim()));
    Ok(owner(w, me.thing.id)?.is_some_and(|it| is(it.by.0, to) || called(&it)))
}

/// What a session here says to the one that started it from elsewhere. Nothing: somebody else is meant.
pub(super) fn says_home(
    w: &mut Write,
    me: &Me,
    item: ItemId,
    (to, text): (&str, &str),
    (when, wait): (Hurry, bool),
) -> Result<Option<String>> {
    if !is_home(w, me, to)? {
        return Ok(None);
    }
    let Some(it) = owner(w, me.thing.id)? else { return Ok(None) };
    let name = it.names.get(&it.by).cloned().unwrap_or_default();
    let there = format!("{} \"{}\" on {}", short(it.by.0), plain(&name), plain(&it.computer));
    if when == Hurry::Instead || text.trim().is_empty() {
        return refuse(NoCode::Invalid, "It started you. You can tell it something, but not stop it.");
    }
    let text = &*crate::sources::carried(w, me.thing.id, it.by, text)?;
    if text.len() > crate::turn::LONG {
        return refuse(NoCode::Invalid, "This is too long to send. Put it in a file and name that.");
    }
    if w.item(step_of(item))?.is_some() {
        return Ok(Some(format!("Told {there}.")));
    }
    let hops = w.chain(me.thing.id)?.hops + 1;
    if hops > HOPS {
        return refuse(NoCode::Forbidden, OFTEN);
    }
    did_say(w, me, What::Told, Some(it.by), &name, sending(item, text, false), None)?;
    let says = Says {
        thing: it.by,
        item,
        text: text.into(),
        by: me.thing.id,
        by_name: me.thing.name.clone(),
        how: if when == Hurry::Now { How::Now } else { How::Next },
        tells: None,
        mine: false,
        by_nova: None,
        waits: false,
        sums: false,
        hops,
        outside: foreign::first(w, me.thing.id)?,
    };
    w.keep(OUT, item.0, Some(&(it.host, Goes::Says(says))))?;
    let more = if wait { " It waits for you itself, so do not wait for it: finish what it asked for." } else { "" };
    Ok(Some(format!("Told {there}.{more}")))
}

/// Its agent says how the step went that it does for a plan elsewhere. Nothing: it does none.
pub fn step_went(w: &mut Write, me: &Me, call: Uuid, done: bool, came: Option<&str>) -> Result<Option<String>> {
    let Some(it) = owner(w, me.thing.id)?.filter(|it| it.step) else { return Ok(None) };
    let Some(came) = came else { return refuse(NoCode::Invalid, plans::WHY) };
    did_as(w, me, ItemId(call), What::Plan, Some(it.by), "")?;
    let step = FarStep { item: ItemId(call), thing: me.thing.id, done, came: came.into() };
    w.keep(OUT, call, Some(&(it.host, Goes::Step(step.clone()))))?;
    w.keep(OWNER, me.thing.id.0, Some(&Owner { went: Some(step), ..it }))?;
    Ok(Some("The person sees this beside the step when your turn ends.".into()))
}

/// What another computer said, as it is kept here.
#[derive(Default)]
struct Took {
    ids: Vec<ItemId>,
    orders: Vec<(ThingId, Order)>,
    soon: Vec<ThingId>,
}

/// It has these words. Until its row comes, it is not to look as if it rests. Of one that another goes on for none is heard.
fn is_told(w: &Write, thing: ThingId, item: ItemId, it: &mut Far) -> Result<()> {
    if w.item(item)?.is_none()
        && w.thing(thing)?.is_some_and(|it| it.relay.to.is_none())
        && let Some(row) = it.row.as_mut().filter(|it| !it.busy())
    {
        (row.mark, row.line) = (Mark::Working { work: Work::Think }, words::STARTING.into());
        // That computer counts the same way, and a Stop that is pressed before it says so is for this work.
        if row.task > 0 {
            row.next_task();
        }
    }
    Ok(())
}

/// Nothing of it is there, so nothing more is wanted from there, and whoever waits for it hears why.
fn never_began(w: &mut Write, thing: ThingId, mut it: Far, why: &str, took: &mut Took) -> Result<()> {
    let name = called(&it.on);
    for (id, _) in orders_for(w, thing)? {
        w.keep::<Kept>(ORDERS, id, None)?;
    }
    it.never = true;
    if let Some(mut row) = w.thing(thing)? {
        row.fails(words::line(&format!("Couldn't start on {name}: {why}")));
        if why == STOPPED {
            (row.mark, row.line) = (Mark::Seen, nova_model::STOPPED.into());
        }
        it.row = Some(row);
    }
    keeps(w, thing, &it)?;
    let title = w.thing(thing)?.as_ref().map(title).unwrap_or_default();
    for wait in w.waits_upon(thing)? {
        let text = format!("{title} did not begin on {name}: {why}");
        answers(w, thing, wait.id, text, &mut took.orders, &mut took.soon)?;
    }
    Ok(())
}

/// Stopped while Nova still looked whether that computer can do it. False: it is on its way there or was there.
fn goes_nowhere(w: &mut Write, thing: ThingId) -> Result<bool> {
    let (Some(_), Some(it)) = (w.kept::<GoesTo>(GOES_TO, thing.0)?, far(w, thing)?) else { return Ok(false) };
    w.keep::<GoesTo>(GOES_TO, thing.0, None)?;
    let mut took = Took::default();
    never_began(w, thing, it, STOPPED, &mut took)?;
    for to in took.soon.into_iter().chain(took.orders.into_iter().map(|it| it.0)) {
        come(w, to)?;
    }
    Ok(true)
}

/// An order was done there, or that computer refused it.
fn done(w: &mut Write, id: Uuid, outcome: Outcome) -> Result<Took> {
    let mut took = Took::default();
    let Some(Kept { thing, is, .. }) = w.kept::<Kept>(ORDERS, id)? else { return Ok(took) };
    w.keep::<Kept>(ORDERS, id, None)?;
    let Some(mut it) = far(w, thing)? else { return Ok(took) };
    let name = called(&it.on);
    let stopped = matches!(&outcome, Outcome::No(no) if no.words == STOPPED);
    let why = if let Outcome::No(no) = &outcome { Some(no.words.clone()) } else { None };
    let goes_on = why.as_deref() == Some(nova_model::HAD_ENDED_GOES_ON);
    match (&is, why) {
        (ToDo::Start(_), None) => it.begun = true,
        (ToDo::Start(_), Some(why)) => {
            never_began(w, thing, it, &why, &mut took)?;
            return Ok(took);
        }
        (ToDo::Say(says), Some(why)) => {
            let title = w.thing(thing)?.as_ref().map(title).unwrap_or_default();
            let text = format!("{title} never got your message: {why}");
            answers(w, thing, says.item, text, &mut took.orders, &mut took.soon)?;
        }
        (ToDo::Act(act), Some(why)) => {
            if let (Act::Pick { .. } | Act::Switch { .. }, Some(row)) = (&**act, &mut it.row) {
                // What the person stopped says only that.
                if !stopped {
                    row.line = words::line(&format!("It keeps its model: {why}"));
                }
                it.same = Some(why);
            }
            if act.halts().is_some() && goes_on {
                w.add(thing, ItemId::new(), None, Body::Note(nova_model::HAD_ENDED_GOES_ON.into()))?;
            }
            // The words of the person are not lost: they stand in the box of the talk again.
            if let Act::Say { item, text, .. } = &**act {
                let back = DoDraft {
                    thing,
                    draft: DraftId(item.0),
                    on: name.clone(),
                    text: text.clone(),
                    again: false,
                    over: vec![],
                    last: None,
                };
                match drafts::perform(w, &back) {
                    Ok(()) | Err(Error::No(_)) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        (ToDo::Rights { rights, .. }, _) => it.rights = *rights,
        // Whoever pressed Stop here read that it stops as soon as that computer is back.
        (ToDo::Stop { .. }, Some(why)) if goes_on => {
            w.add(thing, ItemId::new(), None, Body::Note(why))?;
        }
        // It works from now on, and its row says that in a moment.
        (ToDo::Say(says), None) => is_told(w, thing, says.item, &mut it)?,
        (ToDo::Act(act), None) => match &**act {
            Act::Say { item, .. } => is_told(w, thing, *item, &mut it)?,
            Act::Pick { pick, .. } | Act::Switch { pick, .. } if pick.agent.is_empty() => {
                has_changed(w, thing, id, pick)?;
            }
            _ => {}
        },
        _ => {}
    }
    keeps(w, thing, &it)?;
    Ok(took)
}

/// An agent asked for another model for its helper there, and that computer has it: now its talk says so.
fn has_changed(w: &mut Write, thing: ThingId, id: Uuid, to: &Pick) -> Result<()> {
    let Some(helper) = w.thing(thing)? else { return Ok(()) };
    let Some(by) = helper.from.map(|it| w.thing(it)).transpose()?.flatten() else { return Ok(()) };
    let name = format!("{} to {}", helper.name, plain(to.model.as_deref().unwrap_or_default()));
    did_by(w, by.id, ItemId(id), step(What::Changed, Some(thing), words::line(&name)))
}

/// What is new there stands here from now on, all in one write with how far that is.
fn takes(w: &mut Write, from: HostId, start: StartId, news: FarNews) -> Result<Took> {
    let mut took = Took::default();
    // It speaks only of what this computer has there.
    let there = |w: &Write, thing: ThingId| Ok::<_, Error>(far(w, thing)?.filter(|it| it.on.host.id == from));
    // Another one goes on with the work of this one. What still comes of it is heard and changes nothing.
    let mine = |w: &Write, thing: ThingId| {
        let over = w.thing(thing)?.is_some_and(|it| it.relay.to.is_some());
        if over { Ok(None) } else { there(w, thing) }
    };
    for thing in news.anew {
        if mine(w, thing)?.is_some() {
            w.forget_items(thing)?;
        }
    }
    for (thing, what) in news.outside {
        if mine(w, thing)?.is_some() {
            foreign::comes(w, thing, &what)?;
        }
    }
    for step in news.steps {
        took.ids.push(step.item);
        if mine(w, step.thing)?.is_some() {
            plans::says_from(w, step.thing, step.done, step.came)?;
        }
    }
    for says in news.said {
        took.ids.push(says.item);
        let to = w.thing(says.by)?.and_then(|it| it.from).filter(|to| *to == says.thing);
        let Some(to) = to.filter(|_| mine(w, says.by).is_ok_and(|it| it.is_some())) else { continue };
        if w.item(says.item)?.is_some() || w.thing(to)?.is_none() {
            continue;
        }
        if let Some(what) = &says.outside {
            foreign::comes(w, says.by, what)?;
        }
        took.orders
            .extend(acts::say(w, to, says.item, &says.text, &[], None, Who::Agent(says.by), says.how, |_| true)?);
        w.set_chain(to, Chain { hops: says.hops, ..w.chain(to)? })?;
    }
    let mut talks = BTreeSet::new();
    for mut item in news.items {
        let own = w.item(item.id)?.is_none_or(|old| old.thing == item.thing);
        if let Body::Ended(end) = &mut item.body
            && let Some(read) = &mut end.read
            && let Some(it) = there(w, item.thing)?
        {
            relay::had_read(w, item.thing, read, &called(&it.on))?;
        }
        if own && let Some(it) = mine(w, item.thing)? {
            if matches!(item.body, Body::Plan(_) | Body::Ended(_)) {
                talks.insert(item.thing);
            }
            if let Body::Ended(end) = &mut item.body
                && let Some(read) = &mut end.read
            {
                crate::sources::comes(w, item.thing, read, &called(&it.on))?;
            }
            if matches!(item.body, Body::Said(_)) {
                w.keep::<String>(FIRST, item.thing.0, None)?;
                if !it.row_due {
                    w.keep(FAR, item.thing.0, Some(&Far { row_due: true, ..it }))?;
                }
            }
            w.put_item(item)?;
        }
    }
    // Its items came before its row.
    let ended = news.things.iter().filter(|it| !it.busy()).map(|it| it.id).chain(news.unknown.iter().copied());
    for thing in ended {
        if let Some(it) = there(w, thing)?.filter(|it| it.ends) {
            keeps(w, thing, &Far { ends: false, ..it })?;
        }
    }
    for row in news.things {
        if let Some(it) = mine(w, row.id)? {
            let far = Far { row: Some(row.clone()), begun: true, never: false, unknown: false, row_due: false, ..it };
            keeps(w, row.id, &far)?;
        }
    }
    talks.into_iter().try_for_each(|thing| relay::counts(w, thing))?;
    for came in news.came {
        took.ids.push(came.later.unwrap_or(came.item));
        let Some(it) = mine(w, came.thing)? else { continue };
        if let Some(what) = &came.outside {
            foreign::comes(w, came.thing, what)?;
        }
        if w.wait(came.item)?.is_some_and(|it| it.answer.is_none()) {
            w.keep(CONTINUED, came.item.0, came.now.as_ref())?;
        }
        let lies = came.lies.as_ref().map(|files| lies_on(&it.on, files)).unwrap_or_default();
        let came = FarCame { text: came.text.clone() + &lies, ..came };
        if let Some(item) = came.later {
            answers_later(w, came, item, &mut took)?;
            continue;
        }
        let to = w.wait(came.item)?.filter(|it| it.upon == Some(came.thing) && it.answer.is_none()).map(|it| it.thing);
        if let Some(to) = to.filter(|_| came.alone) {
            for (id, _) in owed(w, |it| it.from == came.thing && it.to == to)? {
                w.keep::<Owed>(OWED, id.0, None)?;
            }
        }
        if let Some(to) = to.filter(|_| came.more) {
            let it = Owed { to, from: came.thing, unknown: false, still: vec![], heard: None };
            w.keep(OWED, came.item.0, Some(&it))?;
        }
        answers(w, came.thing, came.item, came.text, &mut took.orders, &mut took.soon)?;
    }
    for thing in news.unknown {
        // Nobody deleted it. What still waits for that computer goes there, and it says itself that it cannot.
        let (Some(mut it), Some(row)) = (mine(w, thing)?.filter(|it| !it.unknown), w.thing(thing)?) else { continue };
        it.unknown = true;
        let why = format!("{} knows nothing of it any more", called(&it.on));
        if row.busy() {
            let mut last = it.row.take().unwrap_or(row.clone());
            last.fails(why.clone());
            it.row = Some(last);
        }
        keeps(w, thing, &it)?;
        let text = format!("{}: {why}. Nobody can say what came of it. Its talk stays here as it was.", title(&row));
        says_why(w, thing, &text, &mut took)?;
    }
    for thing in news.gone {
        if there(w, thing)?.is_some() {
            for (id, _) in orders_for(w, thing)? {
                w.keep::<Kept>(ORDERS, id, None)?;
            }
            // From here on it is like one of this computer that somebody deletes: whoever waits for it hears that.
            w.keep::<Far>(FAR, thing.0, None)?;
            took.orders.extend(acts::perform(
                w,
                &Act::Delete { id: thing },
                Who::Me,
                ThingId::default(),
                true,
                |_| true,
            )?);
        }
    }
    // Those of one that is not there at all have their answer by now.
    for item in news.unheard {
        let Some(upon) = w.wait(item)?.and_then(|it| it.upon) else { continue };
        let Some(it) = mine(w, upon)? else { continue };
        let title = w.thing(upon)?.as_ref().map(title).unwrap_or_default();
        let text = format!(
            "{title}: {} does not know your message any more, as after it went back to an older copy. Say it again if it still counts.",
            called(&it.on)
        );
        answers(w, upon, item, text, &mut took.orders, &mut took.soon)?;
    }
    if let Some(rev) = news.rev {
        w.keep(SEEN, from.0, Some(&Since { start, rev, half: None, tail: None }))?;
        if let Some(mut known) = w.kept::<Known>(HOSTS, from.0)?
            && known.nick != news.nick
        {
            known.nick = news.nick.clone();
            w.keep(HOSTS, from.0, Some(&known))?;
            for thing in all(w)? {
                if let Some(mut it) = mine(w, thing)? {
                    it.on.nick = news.nick.clone();
                    keeps(w, thing, &it)?;
                }
            }
        }
    }
    Ok(took)
}

/// How one line ended.
enum Over {
    /// Nothing is wanted from there.
    Done,
    /// The person took that computer away.
    Lost,
    /// `true`: they had spoken with each other.
    Broke(bool),
}

/// What this computer wants from others: a line to each of those.
pub(crate) async fn keep(host: Arc<Host>) {
    let (mut lines, mut on) = (JoinSet::new(), HashSet::new());
    let (mut steps, mut looked) = (JoinSet::new(), HashSet::new());
    // What was put away can have changed while nobody listened.
    let mut first = true;
    // How often each way was asked whether one of the lost ones is there now.
    let (mut lost, mut asked, mut again) = (BTreeSet::new(), HashMap::new(), Instant::now() + host.limits.paired);
    let mut next_look = Instant::now();
    loop {
        #[cfg(feature = "pretend")]
        crate::ROUNDS[0].fetch_add(1, Ordering::Relaxed);
        let news = host.afar.notified();
        let all = host.write(Keep::Disk, |w| {
            goes_along(w)?;
            let mut all: HashSet<HostId> = w.all_kept::<Kept>(ORDERS)?.into_iter().map(|it| it.1.host).collect();
            let far = w.all_kept::<Far>(FAR)?;
            host.has_afar.store(!far.is_empty(), Ordering::Relaxed);
            let mut lost = BTreeSet::new();
            for (id, it) in far {
                let to = it.on.host.id;
                if it.on.lost {
                    let thing = ThingId(id);
                    let away =
                        w.thing(thing)?.is_none_or(|it| it.settled) || !jobs::whom_it_helps(w, thing)?.is_empty();
                    // Whoever looks at one that is put away finds it when they do something with it.
                    if !away {
                        lost.insert(to);
                    }
                }
                // One that is paired again has everything to say.
                let anew = !it.on.lost && w.kept::<Since>(SEEN, to.0)?.is_none();
                if first && !it.never || anew || shut(&it).is_none() && listens(w, ThingId(id), &it)? {
                    all.insert(to);
                }
            }
            Ok((all, lost))
        });
        first &= all.is_err();
        let serves = host.write(Keep::Soon, |w| {
            let serves = !serves(w)?.is_empty();
            // Under the lock, so nothing begins between this look and the word that it has to wake.
            host.may_serve.store(!serves && !w.all_kept::<String>(COMES)?.is_empty(), Ordering::Relaxed);
            Ok(serves)
        });
        let serves = serves.unwrap_or_default();
        let (all, lost_now) = all.unwrap_or_default();
        if lost != lost_now {
            (lost, again) = (lost_now, Instant::now() + host.limits.paired);
            asked.clear();
        }
        for (step, it) in host.write(Keep::Soon, |w| w.all_kept::<Looks>(LOOKS_FOR)).unwrap_or_default() {
            if looked.insert(step) {
                let looks = host.clone().step_begins(step, it);
                steps.spawn(async move {
                    looks.await;
                    step
                });
            }
        }
        for (thing, it) in host.write(Keep::Soon, |w| w.all_kept::<GoesTo>(GOES_TO)).unwrap_or_default() {
            if looked.insert(thing) {
                let looks = host.clone().goes_there(ThingId(thing), it);
                steps.spawn(async move {
                    looks.await;
                    thing
                });
            }
        }
        for to in all {
            if on.insert(to) {
                lines.spawn(host.clone().line(to));
            }
        }
        tokio::select! {
            () = news => sleep(SOON).await,
            Some(over) = steps.join_next() => {
                if let Some(step) = loops::joined(over) {
                    looked.remove(&step);
                }
            }
            Some(over) = lines.join_next() => {
                if let Some(to) = loops::joined(over) {
                    on.remove(&to);
                }
            }
            // While something works here for another computer, the person can take that one away, also while it is away.
            () = tokio::time::sleep_until(next_look), if serves => {
                next_look = Instant::now() + LOOKS;
                for id in host.shut_out() {
                    let _ = host.change(|w| taken_back(w, &host, id));
                }
            }
            () = tokio::time::sleep_until(again), if !lost.is_empty() => {
                host.looks_for(&lost, &mut asked).await;
                again = Instant::now() + host.limits.paired;
            }
        }
    }
}

type Proof = Option<(Ms, nova_link::Later<'static, ()>)>;

/// Once: since when it is away.
async fn certain(gone: &mut Proof) -> Ms {
    let Some((since, is)) = gone else { return std::future::pending().await };
    is.await;
    let since = *since;
    // Until somebody gets there nothing more is to be said.
    *gone = Some((since, Box::pin(std::future::pending())));
    since
}

impl Host {
    /// Whether one of the computers that were taken away is paired again. Only ways that are new are asked, and each a few
    /// times, as one can be just about to wake.
    async fn looks_for(self: &Arc<Self>, lost: &BTreeSet<HostId>, asked: &mut HashMap<String, u32>) {
        let Ok(peers) = self.paired().await else { return };
        let Ok(known) = self.write(Keep::Soon, |w| w.all_kept::<Known>(HOSTS)) else { return };
        let known: HashSet<String> = known
            .into_iter()
            .filter(|(_, it)| !it.gone && !lost.contains(&it.host.id))
            .map(|(_, it)| it.route)
            .collect();
        asked.retain(|route, _| peers.iter().any(|it| tag(it) == *route));
        let routes = peers.iter().map(tag).filter(|it| !known.contains(it));
        let new: HashSet<String> = routes.filter(|it| asked.get(it).is_none_or(|n| *n < TRIES)).collect();
        if new.is_empty() {
            return;
        }
        for route in &new {
            *asked.entry(route.clone()).or_default() += 1;
        }
        for it in self.asks_them(peers, Look::default(), ASK, |it| new.contains(it)).await.unwrap_or_default() {
            if it.there.is_ok() {
                asked.insert(it.route, TRIES);
            }
        }
    }

    async fn paired(&self) -> std::result::Result<Vec<Computer>, ()> {
        let Some(outside) = &self.outside else { return Ok(vec![]) };
        timeout(ASK, outside.paired()).await.map_err(drop)?.map_err(drop)
    }

    /// Keeps a line to that computer for as long as something is wanted from there.
    async fn line(self: Arc<Self>, to: HostId) -> HostId {
        let (mut tries, mut mute) = (0, 0);
        // Since when nobody got there, and what ends once it is certain that it is away.
        let mut gone: Proof = None;
        loop {
            match self.one_line(to, &mut gone).await {
                Over::Done => return to,
                Over::Lost => {
                    let _ = self.change(|w| {
                        let took = lost(w, to)?;
                        says_names(w, &self.me)?;
                        Ok(took)
                    });
                    return to;
                }
                Over::Broke(true) => (tries, mute) = (0, 0),
                Over::Broke(false) if gone.is_some() => mute = 0,
                Over::Broke(false) => {
                    mute += 1;
                    if mute == MUTE {
                        let _ = self.write(Keep::Soon, |w| {
                            let known = |it: &Far| it.mute && it.on.away.is_none();
                            each(w, to, |it| (!known(it)).then(|| (it.mute, it.on.away) = (true, None)))
                        });
                    }
                }
            }
            let until = Instant::now() + Duration::from_millis(RESTS[tries.min(RESTS.len() - 1)]);
            loop {
                let news = self.afar.notified();
                // Rights that got narrower wait as the first that goes out, and the row says that they do.
                let _ = self.write(Keep::Disk, |w| says_rights(w, to));
                tokio::select! {
                    biased;
                    since = certain(&mut gone) => self.is_away(to, since),
                    () = tokio::time::sleep_until(until) => break,
                    () = news => sleep(SOON).await,
                }
            }
            tries += 1;
        }
    }

    /// Every session that works there says so from now on.
    fn is_away(self: &Arc<Self>, to: HostId, since: Ms) {
        let _ = self.write(Keep::Soon, |w| each(w, to, |it| it.on.away.is_none().then(|| it.on.away = Some(since))));
    }

    /// Ends once it is certain that this one is away.
    fn gone_from(self: Arc<Self>, to: HostId) -> nova_link::Later<'static, ()> {
        Box::pin(async move {
            loop {
                let known = self.write(Keep::Soon, |w| w.kept::<Known>(HOSTS, to.0)).ok().flatten();
                let route = known.map(|it| it.route);
                let peers = self.paired().await.unwrap_or_default();
                if let Some(peer) = peers.into_iter().find(|it| Some(tag(it)) == route) {
                    return peer.road.gone().await;
                }
                sleep(SOON).await;
            }
        })
    }

    async fn one_line(self: &Arc<Self>, to: HostId, gone: &mut Proof) -> Over {
        let not_there = |gone: &mut Proof| {
            gone.get_or_insert_with(|| (now(), self.clone().gone_from(to)));
            Over::Broke(false)
        };
        let Ok(known) = self.write(Keep::Soon, |w| w.kept::<Known>(HOSTS, to.0)) else { return not_there(gone) };
        let (Some(known), Ok(peers)) = (known, self.paired().await) else { return not_there(gone) };
        let Some(peer) = peers.into_iter().find(|it| tag(it) == known.route) else { return Over::Lost };
        let mut dial = pin!(timeout(DIAL, peer.road.dial()));
        let came = loop {
            tokio::select! {
                came = &mut dial => break came,
                since = certain(gone) => self.is_away(to, since),
            }
        };
        let Ok(Ok(stream)) = came else { return not_there(gone) };
        *gone = None;
        let (mut ear, line, send) = nova_link::open(stream);
        let spoke = AtomicBool::new(false);
        let talk = self.talks((to, &known.route), &mut ear, &line, &spoke);
        tokio::select! {
            _ = send => Over::Broke(spoke.load(Ordering::Relaxed)),
            over = talk => over.unwrap_or(Over::Broke(spoke.load(Ordering::Relaxed))),
        }
    }

    /// Nothing: the line broke, or what came could not be kept, and then it comes again on the next one.
    async fn talks(
        self: &Arc<Self>,
        (to, route): (HostId, &str),
        ear: &mut Ear,
        line: &Line,
        spoke: &AtomicBool,
    ) -> Option<Over> {
        let hello = self.write(Keep::Soon, |w| {
            let orders: Vec<_> = w.all_kept::<Kept>(ORDERS)?.into_iter().filter(|it| it.1.host == to).collect();
            let goes = |item| orders.iter().any(|(_, it)| matches!(&it.is, ToDo::Say(says) if says.item == item));
            let (mut things, mut waits, mut rights, mut steps) = (vec![], vec![], vec![], vec![]);
            for (id, it) in w.all_kept::<Far>(FAR)? {
                if it.on.host.id != to || !it.begun || it.unknown {
                    continue;
                }
                things.push(ThingId(id));
                if let Some(row) = w.thing(ThingId(id))? {
                    rights.push((row.id, may_now(w, &row)?));
                }
                if plans::is_at_step(w, ThingId(id))? && !orders.iter().any(|it| it.1.thing.0 == id) {
                    steps.push(ThingId(id));
                }
                for wait in w.waits_upon(ThingId(id))?.into_iter().filter(|it| it.answer.is_none() && !goes(it.id)) {
                    waits.push((wait.id, aggregate(w, &wait)?));
                }
            }
            let open = orders.first().map(|it| it.0);
            Ok(Helps::Follow { host: self.me.clone(), since: w.kept(SEEN, to.0)?, things, open, waits, rights, steps })
        });
        line.send(Out::words(&Between::Helpers(hello.ok()?)).ok()?);
        let Ok(Ok(FromWorker::Hello { host, nick, start })) = timeout(DIAL, ear.next()).await else { return None };
        if host.id != to {
            // Another engine answers there now, for example one with an empty folder. What was there is not any more.
            return Some(Over::Lost);
        }
        self.write(Keep::Soon, |w| {
            let known = Known { host: host.clone(), nick: nick.clone(), route: route.into(), at: w.now, gone: false };
            w.keep(HOSTS, to.0, Some(&known))?;
            let name = names(w, &self.me)?.remove(&to).unwrap_or_default();
            let on =
                On { host: nova_model::Host { name, ..host.clone() }, nick: nick.clone(), away: None, lost: false };
            each(w, to, |it| (it.mute || it.on != on).then(|| (it.on, it.mute) = (on.clone(), false)))?;
            says_names(w, &self.me)
        })
        .ok()?;
        spoke.store(true, Ordering::Relaxed);
        // A frame that is read halfway may not be dropped, so reading is one work of its own.
        let (give, mut came) = mpsc::channel(8);
        let reads = async {
            while let Ok(it) = ear.next::<FromWorker>().await {
                if give.send(it).await.is_err() {
                    break;
                }
            }
        };
        let works = async {
            let (mut sent, mut whole, mut looks) = (HashSet::new(), false, Instant::now() + LOOKS);
            loop {
                #[cfg(feature = "pretend")]
                crate::ROUNDS[1].fetch_add(1, Ordering::Relaxed);
                let news = self.afar.notified();
                let (orders, wanted) = self
                    .change(|w| {
                        says_rights(w, to)?;
                        let all = w.all_kept::<Kept>(ORDERS)?.into_iter().filter(|it| it.1.host == to);
                        let mut all: Vec<_> = all.collect();
                        let mut wanted = !all.is_empty();
                        // Nova still looks whether it can work there.
                        let looks: HashSet<Uuid> = w.all_kept::<GoesTo>(GOES_TO)?.into_iter().map(|it| it.0).collect();
                        all.retain(|(_, it)| !looks.contains(&it.thing.0));
                        ranks(&mut all);
                        for (id, it) in w.all_kept::<Far>(FAR)? {
                            wanted |= it.on.host.id == to && listens(w, ThingId(id), &it)?;
                        }
                        Ok(((all, wanted), vec![]))
                    })
                    .ok()?;
                if whole && !wanted {
                    return Some(Over::Done);
                }
                for (id, it) in orders {
                    if sent.insert(id) {
                        line.send(Out::words(&ToWorker::Do(Wish { id, is: it.is })).ok()?);
                    }
                }
                tokio::select! {
                    it = came.recv() => match it? {
                        FromWorker::Hello { .. } => return None,
                        FromWorker::Done { id, outcome } => drop(self.took(|w| done(w, id, outcome)).ok()?),
                        FromWorker::News(news) => {
                            whole |= news.rev.is_some();
                            let ids = self.took(|w| takes(w, to, start, *news)).ok()?;
                            if !ids.is_empty() {
                                line.send(Out::words(&ToWorker::Took(ids)).ok()?);
                            }
                        }
                    },
                    () = news => sleep(SOON).await,
                    () = tokio::time::sleep_until(looks) => {
                        looks = Instant::now() + LOOKS;
                        if let Ok(all) = self.paired().await
                            && !all.iter().any(|it| tag(it) == route)
                        {
                            return Some(Over::Lost);
                        }
                    }
                }
            }
        };
        tokio::select! {
            over = works => over,
            () = reads => None,
        }
    }

    /// Keeps it, and gives what follows from it here.
    fn took(self: &Arc<Self>, change: impl FnOnce(&mut Write) -> Result<Took>) -> Result<Vec<ItemId>> {
        let (ids, soon) = self.change(|w| {
            let took = change(w)?;
            Ok(((took.ids, took.soon), took.orders))
        })?;
        for thing in soon {
            self.brings_soon(thing);
        }
        // What came of a message has no row and no item of its own.
        self.answers.notify_waiters();
        Ok(ids)
    }
}

/// Something can come of it without being asked for.
fn listens(w: &Write, thing: ThingId, far: &Far) -> Result<bool> {
    let ends = far.ends && shut(far).is_none();
    Ok(ends || w.thing(thing)?.is_some_and(|it| !(it.settled || far.along) || it.busy()))
}

/// Changes what is kept of all that work there. `change` gives nothing where nothing is different.
fn each(w: &mut Write, host: HostId, mut change: impl FnMut(&mut Far) -> Option<()>) -> Result<()> {
    for (id, mut it) in w.all_kept::<Far>(FAR)? {
        if it.on.host.id == host && change(&mut it).is_some() {
            keeps(w, ThingId(id), &it)?;
        }
    }
    Ok(())
}

/// The person took that computer away from here. Nobody says that a helper there is done: nobody knows it.
fn lost(w: &mut Write, host: HostId) -> Result<((), Vec<(ThingId, Order)>)> {
    let mut took = Took::default();
    if let Some(known) = w.kept::<Known>(HOSTS, host.0)? {
        w.keep(HOSTS, host.0, Some(&Known { gone: true, ..known }))?;
    }
    for (id, _) in w.all_kept::<Kept>(ORDERS)?.into_iter().filter(|it| it.1.host == host) {
        w.keep::<Kept>(ORDERS, id, None)?;
    }
    for (id, mut it) in w.all_kept::<Far>(FAR)?.into_iter().filter(|it| it.1.on.host.id == host) {
        let (thing, name) = (ThingId(id), called(&it.on));
        if it.on.lost {
            continue;
        }
        it.on.lost = true;
        let Some(row) = w.thing(thing)? else { continue };
        if row.busy() {
            let mut last = it.row.take().unwrap_or(row.clone());
            last.fails(format!("{name} is not paired any more"));
            it.row = Some(last);
        }
        keeps(w, thing, &it)?;
        let text = format!(
            "{}: the computer {name} is not paired with this one any more. Nobody here knows what became of it, and it may still work there.",
            title(&row)
        );
        says_why(w, thing, &text, &mut took)?;
    }
    // Whoever else waits with these hears it with the next that comes, or now.
    for to in took.soon {
        took.orders.extend(come(w, to)?.into_iter().map(|item| (to, Order::Steer(item))));
    }
    Ok(((), took.orders))
}

/// So many helpers of helpers belong to one that is stopped.
const DEEP: u32 = 8;

/// The computers for which something works here now, each with the device from which it comes in.
fn serves(w: &mut Write) -> Result<Vec<(HostId, String)>> {
    let mut all = vec![];
    let known = w.all_kept::<String>(COMES)?;
    let under = if known.is_empty() { vec![] } else { runs_for(w)? };
    for (id, who) in known {
        let mut works = false;
        let under = under.iter().filter(|it| it.0 == HostId(id)).map(|it| it.1);
        for thing in owned(w, HostId(id))?.into_iter().chain(under) {
            works |= w.thing(thing)?.is_some_and(|it| it.busy() || !it.commands.is_empty());
        }
        if works {
            all.push((HostId(id), who));
        }
    }
    Ok(all)
}

/// Who has something open here for another computer, and for which: also whoever was started by one that works for it.
fn runs_for(w: &Write) -> Result<Vec<(HostId, ThingId)>> {
    let mut open: Vec<_> = w.busy()?.into_iter().chain(crate::commands::owners(w)?).collect();
    open.sort();
    open.dedup();
    let mut all = vec![];
    for thing in open {
        let mut up = Some(thing);
        for _ in 0..=DEEP {
            let Some(it) = up else { break };
            if let Some(owner) = owner(w, it)? {
                all.push((owner.host, thing));
                break;
            }
            up = w.thing(it)?.and_then(|it| it.from);
        }
    }
    Ok(all)
}

/// The pairing with that computer was taken back. What works here for it stops, with all that it started, and nothing of it
/// goes there any more. When they are paired again each of them stands here as it does now.
fn taken_back(w: &mut Write, me: &Host, host: HostId) -> Result<((), Vec<(ThingId, Order)>)> {
    // Stop is about a turn, and forgets what that left running. Here it ends too, and wakes nobody any more.
    let mut left = vec![];
    for (_, thing) in runs_for(w)?.into_iter().filter(|it| it.0 == host) {
        if !is_far(w, thing)? {
            left.push((thing, crate::commands::left(w, thing)?));
        }
    }
    let mut orders = vec![];
    for thing in owned(w, host)? {
        orders.extend(crate::door::stops(w, me, thing, DEEP)?);
    }
    for (thing, left) in left.into_iter().filter(|it| !it.1.is_empty()) {
        left.iter().try_for_each(|id| crate::commands::stop(w, *id, true))?;
        orders.push((thing, Order::Ends(left)));
    }
    for (id, _) in w.all_kept::<(HostId, Goes)>(OUT)?.into_iter().filter(|(_, it)| it.0 == host) {
        w.keep::<(HostId, Goes)>(OUT, id, None)?;
    }
    w.keep::<String>(COMES, host.0, None)?;
    Ok(((), orders))
}

/// Those that are put away with whoever started them are away there too, and come back with them.
fn goes_along(w: &mut Write) -> Result<()> {
    for (id, mut it) in w.all_kept::<Far>(FAR)? {
        let thing = ThingId(id);
        let Some(row) = w.thing(thing)?.filter(|_| shut(&it).is_none()) else { continue };
        let away = !jobs::whom_it_helps(w, thing)?.is_empty();
        if away == it.along || row.settled {
            continue;
        }
        it.along = away;
        w.keep(FAR, id, Some(&it))?;
        wants(w, it.on.host.id, thing, ToDo::Act(Box::new(Act::Settle { id: thing, settled: away, at: None })))?;
    }
    Ok(())
}

/// What whoever started it may do. When that one is gone, what counts on this computer is left, as for a helper here.
fn may_now(w: &Write, row: &Thing) -> Result<Rights> {
    let from = row.from.map_or(Ok(None), |from| w.thing(from))?.map_or(row.id, |it| it.id);
    health::rights_of(w, from)
}

/// Whoever started them may do more or less than when that computer heard it last.
fn says_rights(w: &mut Write, host: HostId) -> Result<()> {
    for (id, it) in w.all_kept::<Far>(FAR)?.into_iter().filter(|it| it.1.on.host.id == host) {
        let thing = ThingId(id);
        let Some(row) = w.thing(thing)? else { continue };
        let now = may_now(w, &row)?;
        let mut said = it.rights;
        let waits = orders_for(w, thing)?;
        for (_, kept) in &waits {
            if let ToDo::Rights { rights, .. } = kept.is {
                said = rights;
            }
        }
        if now == said || shut(&it).is_some() {
            continue;
        }
        for (id, _) in waits.iter().filter(|(_, it)| matches!(it.is, ToDo::Rights { .. })) {
            w.keep::<Kept>(ORDERS, *id, None)?;
        }
        wants(w, host, thing, ToDo::Rights { thing, rights: now })?;
        keeps(w, thing, &it)?;
    }
    Ok(())
}

// From here on it is the other side: this computer works for somebody elsewhere.

/// Those that work here for that computer.
fn owned(w: &Write, host: HostId) -> Result<Vec<ThingId>> {
    let all = w.all_kept::<Owner>(OWNER)?.into_iter();
    Ok(all.filter(|it| it.1.host == host).map(|it| ThingId(it.0)).collect())
}

fn receipts(host: HostId) -> String {
    format!("afar done {host}")
}

/// Where it left what it changed: nobody there could look for it. How this computer is called is known only there.
fn where_it_lies(w: &Write, thing: &Thing, text: &str) -> Result<Option<Files>> {
    if let Some(copy) = thing.copy.as_ref().filter(|it| it.is == Copying::There && it.changed > 0) {
        return Ok(Some(Files { folder: copy.folder.clone(), copy: true }));
    }
    let folder = w.workspace(thing.workspace)?.and_then(|it| it.folder).filter(|_| text.contains("\nFiles: "));
    Ok(folder.map(|folder| Files { folder, copy: false }))
}

/// Where a repository lies here.
pub(super) struct Lies {
    pub space: WorkspaceId,
    branch: String,
    commit: Option<String>,
}

/// Two states of a branch, as far as both are known.
fn differs(a: &Option<String>, b: &Option<String>) -> bool {
    a.as_ref().zip(b.as_ref()).is_some_and(|(a, b)| a != b)
}

/// Somebody elsewhere still waits for what comes of this message. When one of the two went back to an older copy, this one can
/// have said it long ago, and says it again. False: this message is not known here.
fn waits_again(w: &mut Write, host: HostId, item: ItemId, sums: bool) -> Result<bool> {
    if w.wait(item)?.is_some() {
        return Ok(true);
    }
    let Some(upon) = w.item(item)?.map(|it| it.thing) else { return Ok(false) };
    let Some(mut it) = owner(w, upon)?.filter(|it| it.host == host) else { return Ok(false) };
    let wait = Wait { id: item, thing: it.by, upon: Some(upon), held: false, answer: None };
    if sums && !it.sums.contains(&item) {
        it.sums.push(item);
        w.keep(OWNER, upon.0, Some(&it))?;
    }
    let answer = came_of(w, upon, &wait, &mut History::of(upon), false)?;
    let is_known = answer.is_some() || w.thing(upon)?.is_some_and(|it| it.busy());
    if is_known {
        w.put_wait(&Wait { answer, ..wait })?;
    }
    Ok(is_known)
}

/// So many bytes come in pieces, into this file. False: not all of them did.
pub(super) async fn takes_in(
    ear: &mut Ear,
    into: &Path,
    size: u64,
    active: &(dyn Fn() -> bool + Send + Sync),
) -> Result<bool> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (mut file, mut got) = (std::fs::File::create(into)?, 0);
    while got < size {
        let next = timeout(DIAL, ear.next());
        let Some(Ok(Ok(Part { part }))) = (if active() { Some(next.await) } else { None }) else { return Ok(false) };
        let Ok(bytes) = STANDARD.decode(part) else { return Ok(false) };
        got += bytes.len() as u64;
        if bytes.is_empty() || got > size {
            return Ok(false);
        }
        file.write_all(&bytes)?;
    }
    Ok(true)
}

impl Host {
    /// Another computer of the person asks what there is here, brings a branch, or has helpers here.
    pub(crate) async fn serve_helpers(
        self: &Arc<Self>,
        what: Helps,
        ear: &mut Ear,
        line: &Line,
        (who, active): (&str, &(dyn Fn() -> bool + Send + Sync)),
    ) {
        let answer = match what {
            Helps::Look { arrives: Some(step), .. } => match self.hears_of_one(step, who, ear, active).await {
                Ok(()) => Looked::Is(Box::new(There { came: true, ..self.offers(Look::default()).await })),
                Err(e) => Looked::No(no_of(e)),
            },
            Helps::Look { repo, stands, room_for, takes, arrives: None } => {
                Looked::Is(Box::new(self.offers(Look { repo, stands, room_for, takes }).await))
            }
            Helps::Bring { repo, size } => {
                self.gets(repo, size, ear, active).await.unwrap_or_else(|e| Looked::No(no_of(e)))
            }
            Helps::Follow { host, since, things, open, waits, rights, steps } => {
                let id = host.id;
                let _ = self.write(Keep::Disk, |w| w.keep(COMES, id.0, Some(&who.to_owned())));
                let _ = self.works_for((host, since, things, open), (&waits, &rights, &steps), ear, line, active).await;
                if !active() {
                    let _ = self.change(|w| taken_back(w, self, id));
                }
                return;
            }
        };
        if active()
            && let Ok(out) = Out::words(&answer)
        {
            // Its last words must survive the close.
            line.end(Some(out));
            std::future::pending::<()>().await;
        }
    }

    pub(crate) fn nick(&self, w: &Write) -> Result<Option<String>> {
        Ok(w.thing(self.nova)?.and_then(|it| it.nick))
    }

    async fn works_for(
        self: &Arc<Self>,
        (host, since, things, open): (nova_model::Host, Option<Since>, Vec<ThingId>, Option<Uuid>),
        (waits, rights, steps): (&[(ItemId, bool)], &[(ThingId, Rights)], &[ThingId]),
        ear: &mut Ear,
        line: &Line,
        active: &(dyn Fn() -> bool + Send + Sync),
    ) -> Option<()> {
        let mut at = self.core().store.from(since).ok()?;
        // It heard this computer before, but not as it is now.
        let anew = since.is_some() && at == 0;
        let (nick, here, mut unheard) = self
            .write(Keep::Soon, |w| {
                // That computer asks for nothing any more that was done before this.
                w.forget_before(&receipts(host.id), open.unwrap_or(Uuid::max()))?;
                for (id, mut it) in w.all_kept::<Owner>(OWNER)? {
                    if it.host == host.id && it.computer != host.name {
                        it.computer.clone_from(&host.name);
                        w.keep(OWNER, id, Some(&it))?;
                    }
                }
                for (thing, now) in rights {
                    if let Some(mut it) = owner(w, *thing)?.filter(|it| it.host == host.id && it.rights != *now) {
                        it.rights = *now;
                        w.keep(OWNER, thing.0, Some(&it))?;
                    }
                }
                // When that computer went back to an older copy, it would take a step that stopped for one that is done.
                for thing in steps {
                    if let Some(step) = owner(w, *thing)?.filter(|it| it.host == host.id).and_then(|it| it.went) {
                        w.keep(OUT, step.item.0, Some(&(host.id, Goes::Step(step))))?;
                    }
                }
                let mut unheard = vec![];
                for (item, sums) in waits {
                    if !waits_again(w, host.id, *item, *sums)? {
                        unheard.push(*item);
                    }
                }
                Ok((self.nick(w)?, owned(w, host.id)?, unheard))
            })
            .ok()?;
        line.send(Out::words(&FromWorker::Hello { host: self.me.clone(), nick, start: self.start }).ok()?);
        let mut there: HashSet<ThingId> = things.into_iter().chain(here).collect();
        let (give, mut came) = mpsc::channel(8);
        let reads = async {
            while let Ok(it) = ear.next::<ToWorker>().await {
                if give.send(it).await.is_err() {
                    break;
                }
            }
        };
        let works = async {
            let (mut said, mut marked) = (HashSet::new(), HashSet::new());
            let (mut first, mut done, mut streams) = (Some(anew), None, Instant::now());
            loop {
                let news = self.answers.notified();
                if !active() {
                    return None;
                }
                let is_first = first.is_some();
                let mut clears = is_first;
                let grown = Instant::now() >= streams;
                if grown {
                    streams = Instant::now() + STREAMS;
                }
                let new = self.news_for(host.id, &mut at, &mut there, (&mut said, &mut marked), first.take(), grown);
                for mut part in new.ok()? {
                    clears |= !part.gone.is_empty();
                    if part.rev.is_some() {
                        part.unheard = std::mem::take(&mut unheard);
                    }
                    line.room().await;
                    line.send(Out::words(&FromWorker::News(Box::new(part))).ok()?);
                }
                // Not before what it changed is on its way: until then the row of before would stand there again.
                if let Some(it) = done.take() {
                    line.send(Out::words(&it).ok()?);
                }
                if clears {
                    tokio::spawn(self.clone().clears_brought());
                }
                tokio::select! {
                    it = came.recv() => match it? {
                        ToWorker::Took(ids) => self.write(Keep::Soon, |w| they_have(w, host.id, &ids)).ok()?,
                        ToWorker::Do(it) => {
                            let id = it.id;
                            // What could not be kept is not answered either, so it comes again.
                            let outcome = self.does_for(&host, it).await.ok()?;
                            done = Some(FromWorker::Done { id, outcome });
                        }
                    },
                    () = news => sleep(SOON).await,
                    () = sleep(LOOKS) => {}
                }
            }
        };
        tokio::select! {
            over = works => over,
            () = reads => None,
        }
    }

    /// All that is new since `at`, in parts of which the last says how far it is. `first`: these are the first on this line,
    /// and whether what is known there of the talks is not from the past of this computer. `streams`: with the words that are in no
    /// row yet. Each time all that was said so far goes out with them.
    fn news_for(
        self: &Arc<Self>,
        host: HostId,
        at: &mut Rev,
        there: &mut HashSet<ThingId>,
        (sent, marked): (&mut HashSet<ItemId>, &mut HashSet<ThingId>),
        first: Option<bool>,
        streams: bool,
    ) -> Result<Vec<FarNews>> {
        let (parts, rev) = self.write(Keep::Soon, |w| {
            let (mut last, mut items) = (FarNews { nick: self.nick(w)?, ..FarNews::default() }, vec![]);
            let here = owned(w, host)?;
            there.extend(&here);
            let mut out = FarNews::default();
            if first == Some(true) {
                out.anew.clone_from(&here);
            }
            for id in here {
                let Some(thing) = w.thing(id)? else { continue };
                if !marked.contains(&id) {
                    out.outside.extend(foreign::first(w, id)?.map(|what| (id, what)));
                }
                let is_new = thing.rev > *at;
                if is_new || !thing.settled || thing.busy() {
                    let new = w.changed(id, *at)?;
                    let grows = w.ahead(id).filter(|it| streams && new.iter().all(|new| new.id != it.id)).cloned();
                    let grows: Vec<_> = grows.collect();
                    items.extend(new.into_iter().rev().chain(grows));
                }
                if is_new {
                    last.things.push(thing.clone());
                }
                let all = w.waits_upon(id)?;
                // Which message each of them answers. One can have a second answer before the first went.
                let to = |it: &Wait| Ok::<_, Error>(w.kept::<ItemId>(ANSWERS, it.id.0)?.unwrap_or(it.id));
                let to: Vec<_> = all.iter().map(to).collect::<Result<_>>()?;
                let by: Vec<_> = all.iter().map(|it| it.thing).collect();
                let owes = owed(w, |it| it.from == id)?;
                for (at, wait) in all.into_iter().enumerate().filter(|(_, it)| !it.held && !sent.contains(&it.id)) {
                    let item = to[at];
                    let Some(text) = wait.answer.filter(|_| w.thing(wait.thing).is_ok_and(|it| it.is_none())) else {
                        continue;
                    };
                    let lies = where_it_lies(w, &thing, &text)?;
                    let (now, outside) = (w.kept(CONTINUED, item.0)?, foreign::first(w, id)?);
                    let more = to[at + 1..].contains(&item) || w.kept::<Owed>(OWED, item.0)?.is_some();
                    let others =
                        owes.iter().map(|(id, it)| (*id, it.to)).chain(to.iter().copied().zip(by.iter().copied()));
                    let alone = !others.into_iter().any(|(id, to)| id != item && to == wait.thing);
                    let run = w.kept::<Option<nova_model::RunId>>(GAVE, wait.id.0)?.flatten();
                    let later = Some(wait.id).filter(|it| *it != item);
                    last.came.push(FarCame { item, thing: id, text, more, alone, later, run, now, outside, lies });
                }
            }
            for id in there.iter() {
                match w.row(id.0)? {
                    Some(Row::Gone(_)) => last.gone.push(*id),
                    Some(_) if owner(w, *id)?.is_some_and(|it| it.host == host) => {}
                    _ => last.unknown.push(*id),
                }
            }
            for (id, (to, goes)) in w.all_kept::<(HostId, Goes)>(OUT)? {
                if to != host || sent.contains(&ItemId(id)) {
                    continue;
                }
                match goes {
                    Goes::Says(it) => out.said.push(it),
                    Goes::Step(it) => out.steps.push(it),
                }
            }
            // What its agent said comes before the end of its turn, and that before what came of it.
            let mut parts = vec![out];
            let mut size = 0;
            for item in items {
                size += serde_json::to_string(&item).map_or(0, |it| it.len());
                if size > PART {
                    parts.push(FarNews::default());
                    size = 0;
                }
                if let Some(part) = parts.last_mut() {
                    part.items.push(item);
                }
            }
            let rev = w.rev();
            last.rev = Some(rev);
            parts.retain(|it| {
                !(it.items.is_empty()
                    && it.said.is_empty()
                    && it.steps.is_empty()
                    && it.outside.is_empty()
                    && it.anew.is_empty())
            });
            let empty =
                last.things.is_empty() && last.gone.is_empty() && last.unknown.is_empty() && last.came.is_empty();
            if first.is_some() || !parts.is_empty() || !empty {
                parts.push(last);
            }
            Ok((parts, rev))
        })?;
        *at = rev;
        for part in &parts {
            sent.extend(part.came.iter().map(|it| it.later.unwrap_or(it.item)));
            sent.extend(part.said.iter().map(|it| it.item));
            sent.extend(part.steps.iter().map(|it| it.item));
            marked.extend(part.outside.iter().map(|it| it.0));
            there.retain(|it| !part.gone.contains(it) && !part.unknown.contains(it));
        }
        Ok(parts)
    }

    /// The computers that may not come in any more, though something here still works for them.
    fn shut_out(self: &Arc<Self>) -> Vec<HostId> {
        let Some(outside) = &self.outside else { return vec![] };
        let all = self.write(Keep::Soon, |w| serves(w)).unwrap_or_default();
        all.into_iter().filter(|(_, who)| !outside.lets_in(who)).map(|it| it.0).collect()
    }

    /// Does what that computer wants, once.
    async fn does_for(self: &Arc<Self>, from: &nova_model::Host, it: Wish) -> Result<Outcome> {
        let (id, kind) = (it.id, receipts(from.id));
        if let Some(before) = self.write(Keep::Soon, |w| w.kept::<Outcome>(&kind, id))? {
            return Ok(before);
        }
        let place = match &it.is {
            ToDo::Start(start) => {
                // Without its models "sonnet high" would be the name of one.
                self.knows_models().await;
                match start.repo.clone() {
                    Some(repo) => self.lies_in(repo).await?.map(|it| it.space),
                    None => None,
                }
            }
            _ => None,
        };
        let done = match it.is {
            ToDo::Stop { thing, instead, all, turn, task, with } => {
                let (runs, rests) = self.write(Keep::Disk, |w| {
                    // What came on another line can still stand behind this one. It is not done any more.
                    for id in instead {
                        if w.kept::<Outcome>(&kind, id)?.is_none() {
                            w.keep(&kind, id, Some(&Outcome::No(no(NoCode::Late, STOPPED))))?;
                        }
                    }
                    let mine = owner(w, thing)?.is_some_and(|it| it.host == from.id);
                    let row = w.thing(thing)?.filter(|_| mine);
                    let works = row.filter(|it| it.busy() || !turn && !it.commands.is_empty());
                    let is_at = acts::is_at(w, thing, &with)?;
                    let same = |it: &Thing| it.task == 0 || is_at || task.is_none_or(|task| it.task == task);
                    let runs = works.as_ref().is_some_and(same);
                    // It rests already, which is what was wanted, or something else is at work here by now.
                    let rests = match works {
                        Some(_) if !runs => Outcome::No(no(NoCode::Late, nova_model::HAD_ENDED_GOES_ON)),
                        _ => Outcome::Ok,
                    };
                    if !runs && !all {
                        // When this comes again it is not about what came after.
                        w.keep(&kind, id, Some(&rests))?;
                    }
                    Ok((runs, rests))
                })?;
                if all || turn && runs {
                    // Only turns: what one left running stays.
                    let deep = if all { DEEP } else { 0 };
                    self.change(|w| {
                        let mine = owner(w, thing)?.is_some_and(|it| it.host == from.id);
                        let orders = if mine { crate::door::stops(w, self, thing, deep)? } else { vec![] };
                        w.keep(&kind, id, Some(&Outcome::Ok))?;
                        Ok((Outcome::Ok, orders))
                    })
                } else if runs {
                    let outcome = self.act(&Do { id: ActId(id), act: Act::Stop { thing } }, true, None);
                    self.write(Keep::Disk, |w| w.keep(&kind, id, Some(&outcome)))?;
                    Ok(outcome)
                } else {
                    Ok(rests)
                }
            }
            ToDo::Act(mut act) => {
                if let Act::Pick { id: thing, pick } | Act::Switch { thing, pick } = &mut *act {
                    self.knows_models().await;
                    match self.picks_here(*thing, pick) {
                        Ok(is) => *pick = is,
                        Err(e) => {
                            let outcome = Outcome::No(no_of(e));
                            self.write(Keep::Disk, |w| w.keep(&kind, id, Some(&outcome)))?;
                            return Ok(outcome);
                        }
                    }
                }
                let mine = self.write(Keep::Soon, |w| {
                    let thing = about(w, &act)?;
                    Ok(thing.map_or(Ok(None), |it| owner(w, it))?.is_some_and(|it| it.host == from.id))
                })?;
                if let Err(e) = self.write(Keep::Soon, |w| is_given_here(w, &self.me, &act)) {
                    Ok(Outcome::No(no_of(e)))
                } else if mine {
                    // It keeps for itself that it was done.
                    Ok(self.act(&Do { id: ActId(id), act: *act }, true, None))
                } else {
                    Ok(Outcome::No(no(NoCode::Missing, "This is not there any more.")))
                }
            }
            is => self.change(|w| {
                // Two lines can overlap for a moment, and a stop on one counts for the other.
                if let Some(before) = w.kept::<Outcome>(&kind, id)? {
                    return Ok((before, vec![]));
                }
                let orders = match is {
                    ToDo::Start(start) => self.begins_for(w, from, &start, place)?,
                    ToDo::Say(says) => self.hears_from(w, from, &says)?,
                    ToDo::Rights { thing, rights } => {
                        if let Some(mut it) = owner(w, thing)?.filter(|it| it.host == from.id) {
                            it.rights = rights;
                            w.keep(OWNER, thing.0, Some(&it))?;
                        }
                        vec![]
                    }
                    _ => return refuse(NoCode::Invalid, "Nova on that computer is older. Update it there."),
                };
                w.keep(&kind, id, Some(&Outcome::Ok))?;
                Ok((Outcome::Ok, orders))
            }),
        };
        match done {
            Ok(outcome) => Ok(outcome),
            Err(Error::No(no)) => {
                let outcome = Outcome::No(no);
                self.write(Keep::Disk, |w| w.keep(&kind, id, Some(&outcome)))?;
                Ok(outcome)
            }
            Err(e) => Err(e),
        }
    }

    /// Who is meant for one that works here. With no agent it is what somebody said there, by the names of here.
    fn picks_here(self: &Arc<Self>, thing: ThingId, pick: &Pick) -> Result<Pick> {
        if !pick.agent.is_empty() {
            return self.meant(pick.clone(), true);
        }
        match self.write(Keep::Soon, |w| w.thing(thing))?.map(|it| it.kind) {
            Some(Kind::Thread { pick: Some(now) }) => self.means(&now, pick.model.as_deref().unwrap_or_default()),
            _ => refuse(NoCode::Missing, "This is not there any more."),
        }
    }

    /// The project here that is the same repository: on the same branch before another, and at the same commit.
    pub(super) async fn lies_in(self: &Arc<Self>, repo: Repo) -> Result<Option<Lies>> {
        let all = self.write(Keep::Soon, |w| w.workspaces())?;
        let look = move || {
            let mut found = vec![];
            for space in all.into_iter().filter(|it| !it.closed) {
                let Some(folder) = space.folder.as_deref().map(Path::new) else { continue };
                if let Some(it) = repo::of(folder).filter(|it| it.is == repo.is) {
                    let far_off = (it.branch != repo.branch, it.commit != repo.commit, space.made);
                    let lies = Lies { space: space.id, branch: it.branch.unwrap_or_default(), commit: it.commit };
                    found.push((far_off, lies));
                }
            }
            found.sort_by_key(|it| it.0);
            found.into_iter().next().map(|it| it.1)
        };
        spawn_blocking(look).await.map_err(|_| Error::No(no(NoCode::Failed, "Nova could not look for the project.")))
    }

    fn begins_for(
        &self,
        w: &mut Write,
        from: &nova_model::Host,
        it: &Start,
        place: Option<WorkspaceId>,
    ) -> Result<Vec<(ThingId, Order)>> {
        if w.row(it.thing.0)?.is_some() {
            return Ok(vec![]);
        }
        // What was brought can have gone since it was found.
        let is_closed = place.map_or(Ok(None), |it| w.workspace(it))?.is_some_and(|it| it.closed);
        let workspace = match (&it.repo, place) {
            (None, _) => w.thing(self.nova)?.map(|it| it.workspace),
            (Some(_), place) => place,
        };
        let Some(workspace) = workspace.filter(|_| !is_closed) else {
            return refuse(NoCode::Missing, "That computer does not have this repository any more.");
        };
        let all: Vec<_> = self.agents.iter().map(|a| a.name()).collect();
        // The names count that agents and models have here.
        let said = (Some(it.pick.agent.clone()), it.pick.model.clone(), it.pick.effort.clone());
        let Ok((agent, model, effort)) = self.names(said) else {
            return refuse(
                NoCode::Invalid,
                format!("There is no agent {} there. There are: {}.", plain(&it.pick.agent), all.join(", ")),
            );
        };
        let named = it.named && agent.is_some();
        let agent = agent.or_else(|| all.first().map(|it| (*it).to_owned())).unwrap_or_default();
        let pick = self.meant(Pick { agent, model, effort }, named)?;
        if let Some(brought) = w.kept::<Brought>(BROUGHT, workspace.0)? {
            w.keep(BROUGHT, workspace.0, Some(&Brought { used: true, ..brought }))?;
        }
        let beside =
            |it: &Thing| it.busy() && it.is_thread() && !it.inside && it.workspace == workspace && it.copy.is_none();
        let no_copy = self.no_copy(w, workspace)?;
        if let Some(why) = no_copy.filter(|_| it.copy) {
            return refuse(NoCode::Invalid, format!("{why} Or start it without copy."));
        }
        if !it.copy && no_copy.is_none() && w.started_by(it.by)?.iter().any(beside) {
            w.keep(READS, it.thing.0, Some(&true))?;
        }
        let owner = Owner {
            host: from.id,
            computer: from.name.clone(),
            by: it.by,
            rights: it.rights,
            names: [(it.by, it.by_name.clone())].into(),
            sums: vec![],
            tells: BTreeMap::new(),
            step: false,
            went: None,
        };
        w.keep(OWNER, it.thing.0, Some(&owner))?;
        crate::door::comes_from(w, it.thing, it.program)?;
        w.put_thing(Thing {
            from: Some(it.by),
            part: it.part.clone(),
            batch: it.batch,
            follows: watches(it.follows.clone()),
            copy: it.copy.then(|| self.copied(w, it.thing, workspace)).transpose()?,
            ..Thing::new(it.thing, workspace, Kind::Thread { pick: Some(pick) }, it.name.clone(), w.now)
        })?;
        rooms::placed(w, it.thing, Some(workspace))?;
        w.set_chain(it.thing, Chain { by: Some(it.by), depth: it.depth, hops: 1 })?;
        Ok(vec![])
    }

    fn hears_from(&self, w: &mut Write, from: &nova_model::Host, it: &Says) -> Result<Vec<(ThingId, Order)>> {
        let Some(mut owner) = owner(w, it.thing)?.filter(|own| own.host == from.id) else {
            return refuse(NoCode::Missing, "It is not there any more.");
        };
        if w.item(it.item)?.is_some() {
            return Ok(vec![]);
        }
        owner.names.insert(it.by, it.by_name.clone());
        if let Some(text) = &it.tells {
            owner.tells.insert(it.item, text.clone());
        }
        if it.sums {
            owner.sums.push(it.item);
        }
        owner.step |= it.mine;
        owner.went = None;
        w.keep(OWNER, it.thing.0, Some(&owner))?;
        if let Some(what) = &it.outside {
            foreign::comes(w, it.thing, what)?;
        }
        let has = |name: &str| self.has(name);
        let order = if it.mine {
            foreign::wrote(w, it.thing, it.item)?;
            acts::passed_on(w, it.thing, it.item, &it.text, it.by_nova, it.how, has)?
        } else {
            acts::say(w, it.thing, it.item, &it.text, &[], None, Who::Agent(it.by), it.how, has)?
        };
        w.set_chain(it.thing, Chain { hops: it.hops, ..w.chain(it.thing)? })?;
        if it.waits {
            w.put_wait(&Wait { id: it.item, thing: it.by, upon: Some(it.thing), held: false, answer: None })?;
        }
        Ok(order.into_iter().collect())
    }

    /// A branch comes from another computer of the person.
    async fn gets(
        self: &Arc<Self>,
        repo: Repo,
        size: u64,
        ear: &mut Ear,
        active: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<Looked> {
        if size > repo::MOST || health::free(&self.folder).is_ok_and(|free| free < 3 * size + self.limits.room / 10) {
            return refuse(NoCode::Failed, "There is no room for this repository there.");
        }
        let bundle = Bundle::new(&self.folder)?;
        if !takes_in(ear, &bundle.0, size, active).await? {
            return refuse(NoCode::Failed, "The branch did not come whole. Try again.");
        }
        // Another branch of it, or another state of this one, stays as it is: this one gets a folder of its own.
        let is_it = |it: &Lies| Some(&it.branch) == repo.branch.as_ref() && !differs(&it.commit, &repo.commit);
        if let Some(lies) = self.lies_in(repo.clone()).await?.filter(is_it) {
            // Its next helper is on its way.
            self.write(Keep::Disk, |w| {
                let Some(it) = w.kept::<Brought>(BROUGHT, lies.space.0)? else { return Ok(()) };
                w.keep(BROUGHT, lies.space.0, Some(&Brought { at: w.now, used: false, ..it }))
            })?;
            return Ok(Looked::Brought(Some(lies.branch)));
        }
        let (home, name, branch) = (self.folder.clone(), repo.name.clone(), repo.branch.clone());
        let (folder, commit) = spawn_blocking(move || repo::unpacks(&home, &repo, &bundle))
            .await
            .map_err(|_| Error::No(no(NoCode::Failed, "The branch could not be put there.")))??;
        let folder = folder.display().to_string();
        self.write(Keep::Disk, |w| {
            let space = WorkspaceId::new();
            let brought = Brought::new(folder.clone(), commit, w.now);
            w.keep(BROUGHT, space.0, Some(&brought))?;
            w.put_workspace(Workspace::new(space, plain(&name), Some(folder), w.now))
        })?;
        Ok(Looked::Brought(branch))
    }

    /// What was brought here goes when its last helper is gone, unless something lies in it that is nowhere else.
    async fn clears_brought(self: Arc<Self>) {
        let home = self.folder.clone();
        for secs in CLEARS {
            sleep(Duration::from_secs(secs)).await;
            let free = |w: &Write, space: Uuid, it: &Brought| {
                Ok::<_, Error>((it.used || w.now - it.at > UNUSED) && !w.is_used(WorkspaceId(space))?)
            };
            let all = self.write(Keep::Soon, |w| {
                let mut all = vec![];
                for (space, it) in w.all_kept::<Brought>(BROUGHT)? {
                    if free(w, space, &it)? {
                        all.push((space, it));
                    }
                }
                Ok(all)
            });
            let all = all.unwrap_or_default();
            if all.is_empty() {
                return;
            }
            for (space, it) in all {
                let (home, folder, commit) = (home.clone(), PathBuf::from(&it.folder), it.commit.clone());
                let is_whole = move || {
                    repo::sweeps(&home);
                    (folder.exists(), repo::is_as_brought(&folder, &commit))
                };
                let looks = is_whole.clone();
                let Ok((exists, as_brought)) = spawn_blocking(looks).await else { continue };
                if exists && !as_brought {
                    continue;
                }
                // From here on nothing begins in it.
                let closes = self.write(Keep::Disk, |w| {
                    let Some(row) = w.workspace(WorkspaceId(space))?.filter(|_| free(w, space, &it).unwrap_or(false))
                    else {
                        return Ok(None);
                    };
                    w.put_workspace(Workspace { closed: true, ..row.clone() })?;
                    Ok(Some(row))
                });
                let Ok(Some(row)) = closes else { continue };
                let (home, folder) = (self.folder.clone(), PathBuf::from(&it.folder));
                let goes = move || {
                    let (exists, as_brought) = is_whole();
                    !exists || as_brought && repo::takes_away(&home, &folder) || !folder.exists()
                };
                let is_gone = spawn_blocking(goes).await.unwrap_or(false);
                let _ = self.write(Keep::Disk, |w| {
                    if is_gone { w.keep::<Brought>(BROUGHT, space, None) } else { w.put_workspace(row) }
                });
            }
        }
    }

    /// What there is on this computer, for an agent on another one.
    async fn offers(self: &Arc<Self>, Look { repo, stands, room_for, takes }: Look) -> There {
        let place = match repo {
            Some(repo) => self.lies_in(repo).await.ok().flatten(),
            None => None,
        };
        // On a project with only a part of its history nothing can build that comes.
        let space = place.as_ref().filter(|_| takes.is_some()).map(|it| it.space);
        let folder = space.and_then(|it| self.write(Keep::Soon, |w| w.workspace(it)).ok()??.folder);
        let shelf = self.changes.shelf.clone();
        let is_whole = move || folder.is_none_or(|it| shelf.is_whole(Path::new(&it)));
        let is_whole = spawn_blocking(is_whole).await.unwrap_or(false);
        let (branch, commit) = place.map(|it| (it.branch, it.commit.filter(|_| is_whole))).unzip();
        let nick = self.write(Keep::Soon, |w| self.nick(w)).ok().flatten();
        let says = if stands { self.how_it_is().await } else { String::new() };
        let room = self.has_room_for(room_for.as_deref()).await;
        let takes = takes.map(|it| self.takes_one(&it));
        There { host: self.me.clone(), nick, says, branch, commit: commit.flatten(), room, takes, came: false }
    }

    async fn has_room_for(self: &Arc<Self>, agent: Option<&str>) -> Option<HasRoom> {
        match agent {
            Some(agent) => Some(self.room_for(agent).await),
            None => None,
        }
    }

    /// How this computer stands, on one line: its agents with what is used of their plans, its memory, and what goes on.
    async fn how_it_is(self: &Arc<Self>) -> String {
        let mut clock = load::Clock::default();
        clock.since_last();
        sleep(load::FIRST).await;
        let load = clock.since_last();
        let plans = self.core().plans.clone();
        let mut agents = vec![];
        for key in self.sign_ins() {
            let (name, account) = of_account(&key);
            let label = self.label_of(&key);
            let label = if account.is_empty() { label } else { format!("{label} account {account}") };
            let known = crate::lock(&self.lately).get(name).map(|it| (it.signed_in, it.info.clone()));
            if known.as_ref().and_then(|it| it.1.as_ref()).is_some_and(|it| it.out) {
                continue;
            }
            let used =
                plans.iter().find(|it| it.agent == key).and_then(|it| it.spans.iter().max_by_key(|it| it.percent));
            let state = match (known, used) {
                (Some((Some(false), _)), _) if account.is_empty() => "signed out".into(),
                (_, Some(it)) if it.percent >= 100 && it.until.is_none_or(|until| until > now()) => {
                    "plan used up".into()
                }
                (_, Some(it)) => format!("plan {}% used", it.percent),
                (Some((Some(true), _)), None) => "signed in, plan use unknown".into(),
                _ => "not looked at yet".into(),
            };
            agents.push(format!("{label} {state}"));
        }
        let work = self.write(Keep::Soon, |w| {
            let mut n = 0;
            for id in w.busy()? {
                n += usize::from(w.thing(id)?.is_some_and(|it| it.is_thread() && !it.inside && it.on.is_none()));
            }
            Ok(n)
        });
        let memory = load.map_or_else(
            || "memory unknown".into(),
            |it| format!("{:.0} of {:.0} GB memory used, processor {:.0}%", it.used, it.all, it.busy * 100.0),
        );
        let work = match work {
            Ok(0) => "nothing at work".into(),
            Ok(n) => format!("{n} at work"),
            Err(_) => "work unknown".into(),
        };
        format!("{} | {memory} | {work}", agents.join(", "))
    }
}

/// That computer has these now.
fn they_have(w: &mut Write, host: HostId, ids: &[ItemId]) -> Result<()> {
    for id in ids {
        if w.kept::<(HostId, Goes)>(OUT, id.0)?.is_some_and(|it| it.0 == host) {
            w.keep::<(HostId, Goes)>(OUT, id.0, None)?;
        }
        let Some(wait) = w.wait(*id)?.filter(|it| it.answer.is_some()) else { continue };
        let Some(upon) = wait.upon else { continue };
        if let Some(mut it) = owner(w, upon)?.filter(|it| it.host == host) {
            it.sums.retain(|it| it != id);
            it.tells.remove(id);
            w.keep(OWNER, upon.0, Some(&it))?;
            w.keep::<ItemId>(ANSWERS, id.0, None)?;
            w.keep::<Option<nova_model::RunId>>(GAVE, id.0, None)?;
            w.end_wait(*id)?;
        }
    }
    Ok(())
}

// And again the side of whoever wants a helper: which computers there are, and to start one there.

/// One that was asked just now.
pub(super) struct Asked {
    route: String,
    pub there: std::result::Result<There, &'static str>,
    peer: Computer,
    /// It says that it is a computer that is known by another way, or this one. Then it is only named, and gets nothing.
    pub twin: bool,
}

/// Refuses where two computers say that they are this one: what is started must not be on the wrong one.
fn one_of(twins: &[HostId], id: HostId, name: &str) -> Result<()> {
    if !twins.contains(&id) {
        return Ok(());
    }
    refuse(
        NoCode::Invalid,
        format!(
            "Two computers say that they are {name}, as when the folder of Nova was copied from one to the other. Nothing was started. The person takes one of them away in the settings."
        ),
    )
}

pub(super) const AWAY: &str = "away";
pub(super) const UNKNOWN: &str = "not reached yet";
const OLDER: &str = "on an older version of Nova that can't run helpers yet";

/// The same in a sentence. `AWAY` goes over the wire, and older ones know it by that word.
fn said_of(why: &str) -> &str {
    if why == AWAY { "offline" } else { why }
}

/// What another computer is asked about itself: whether it has this repository, how it stands, and whether a helper with
/// this agent could begin there now.
#[derive(Clone, Default)]
pub(super) struct Look {
    pub repo: Option<Repo>,
    pub stands: bool,
    pub room_for: Option<String>,
    pub takes: Option<String>,
}

async fn looks(
    peer: &Computer,
    Look { repo, stands, room_for, takes }: Look,
) -> std::result::Result<There, &'static str> {
    let stream = peer.road.dial().await.map_err(|_| AWAY)?;
    let (mut ear, line, send) = nova_link::open(stream);
    line.send(
        Out::words(&Between::Helpers(Helps::Look { repo, stands, room_for, takes, arrives: None }))
            .map_err(|_| AWAY)?,
    );
    let reply = async {
        match ear.next::<Looked>().await {
            Ok(Looked::Is(it)) => Ok(*it),
            // It hung up on words that it does not know.
            _ => Err(OLDER),
        }
    };
    let mut send = pin!(send);
    tokio::select! {
        _ = &mut send => Err(AWAY),
        it = reply => it,
    }
}

impl Host {
    pub(super) async fn others(self: &Arc<Self>, look: Look) -> Result<Vec<Asked>> {
        let Ok(peers) = self.paired().await else {
            return refuse(NoCode::Failed, "Nova cannot look for your other computers now. Try again in a moment.");
        };
        self.asks_them(peers, look, ASK, |_| true).await
    }

    /// The one that is wanted did not answer yet, and nobody knows whether it is away: it gets the time that it needs. What
    /// answers then must still be this one.
    async fn waits_for(self: &Arc<Self>, it: Asked, is: HostId, look: Look) -> Result<Asked> {
        if it.there.as_ref().err() != Some(&UNKNOWN) {
            return Ok(it);
        }
        let Ok(peers) = self.paired().await else { return Ok(it) };
        let again = self.asks_them(peers, look, WANTED, |route| route == it.route).await?;
        match again.into_iter().next() {
            Some(new) if new.twin || new.there.as_ref().is_ok_and(|there| there.host.id != is) => refuse(
                NoCode::Invalid,
                "Another computer answered in its place. Nothing was started. Look which there are.",
            ),
            new => Ok(new.unwrap_or(it)),
        }
    }

    /// `peers` are all that are paired. Of these only some are asked, and at most for so long.
    async fn asks_them(
        self: &Arc<Self>,
        peers: Vec<Computer>,
        look: Look,
        most: Duration,
        whom: impl Fn(&str) -> bool,
    ) -> Result<Vec<Asked>> {
        let routes: HashSet<String> = peers.iter().map(tag).collect();
        let mut all = JoinSet::new();
        for peer in peers.into_iter().filter(|it| whom(&tag(it))) {
            let look = look.clone();
            all.spawn(async move {
                let begun = Instant::now();
                let asks = || async {
                    loop {
                        let there = looks(&peer, look.clone()).await;
                        // A line that breaks looks like one that hangs up, so only one that does it each time is an older Nova.
                        match there {
                            Ok(_) => return Some(there),
                            Err(OLDER) if begun.elapsed() > HANGS_UP => return Some(there),
                            Err(OLDER) => sleep(Duration::from_millis(100)).await,
                            Err(_) => return None,
                        }
                    }
                };
                let there = match nova_link::until_known(&*peer.road, ASK, most, asks).await {
                    Ok(there) => there,
                    Err(nova_link::Missed::Away) => Err(AWAY),
                    Err(nova_link::Missed::Unknown) => Err(UNKNOWN),
                };
                Asked { route: tag(&peer), there, peer, twin: false }
            });
        }
        let mut asked = all.join_all().await;
        asked.sort_by(|a, b| a.route.cmp(&b.route));
        self.write(Keep::Soon, |w| {
            are_paired(w, &routes)?;
            for it in &mut asked {
                let Ok(there) = &it.there else { continue };
                let (host, nick, route) = (there.host.clone(), there.nick.clone(), it.route.clone());
                let id = host.id;
                // As long as the way to the one that is known is paired, that one counts.
                let known = w.kept::<Known>(HOSTS, id.0)?.filter(|old| !old.gone && old.route != route);
                it.twin = id == self.me.id || known.is_some();
                if !it.twin {
                    w.keep(HOSTS, id.0, Some(&Known { host, nick, route, at: w.now, gone: false }))?;
                    found_again(w, id)?;
                }
            }
            are_paired(w, &routes)?;
            says_names(w, &self.me)
        })?;
        Ok(asked)
    }

    /// The computers of the person, a line each.
    pub(super) async fn computers_for(self: &Arc<Self>, thing: ThingId) -> Result<String> {
        let nick = self.write(Keep::Soon, |w| {
            let me = self.me(w, thing)?;
            if me.room {
                return refuse(NoCode::Forbidden, "In a shared room you see no other computers.");
            }
            did_as(w, &me, ItemId::new(), What::Looked, None, "your computers")?;
            self.nick(w)
        })?;
        let (own, others) = tokio::join!(self.how_it_is(), self.others(Look { stands: true, ..Look::default() }));
        let others = others?;
        let (known, names) = self.write(Keep::Soon, |w| Ok((w.all_kept::<Known>(HOSTS)?, names(w, &self.me)?)))?;
        let name = |host: &nova_model::Host, nick: &Option<String>| {
            let name = names.get(&host.id).cloned().unwrap_or_else(|| plain(&host.name));
            nick.as_ref().map_or(name.clone(), |nick| format!("{name} ({})", plain(nick)))
        };
        let mut all = vec![format!("{} | this one | {own}", name(&self.me, &nick))];
        for it in &others {
            all.push(match (&it.there, known.iter().find(|old| !old.1.gone && old.1.route == it.route)) {
                (Ok(there), _) if it.twin => {
                    let is = name(&there.host, &None);
                    format!("{} | awake, but it says that it is the same computer as {is}", plain(&there.host.name))
                }
                (Ok(there), _) => format!("{} | awake | {}", name(&there.host, &there.nick), there.says),
                (Err(why), Some((_, old))) => {
                    format!("{} | {why}, last heard {}", name(&old.host, &old.nick), ago(old.at))
                }
                (Err(why), None) => format!("one that was never heard | {why}"),
            });
        }
        let end = if others.is_empty() {
            "No other computer is paired with this one."
        } else {
            "start and a step of plan take one of these names as computer."
        };
        Ok(format!("{}\n{end}", data("the computers of the person", &all.join("\n"))))
    }

    /// The computer that is meant, and how it is now. Nothing: it is this one.
    async fn elsewhere_by(self: &Arc<Self>, name: &str, repo: Option<Repo>) -> Result<Option<(Asked, There)>> {
        let before = self.write(Keep::Soon, |w| names(w, &self.me))?;
        let look = Look { repo, ..Look::default() };
        let asked = self.others(look.clone()).await?;
        let (nick, known, names) =
            self.write(Keep::Soon, |w| Ok((self.nick(w)?, w.all_kept::<Known>(HOSTS)?, names(w, &self.me)?)))?;
        let name_of = |id: HostId| names.get(&id).cloned().unwrap_or_default();
        // Nothing asked: that is this one.
        let mut all = vec![(self.me.id, nick, None)];
        let (mut twins, mut unheard) = (vec![], false);
        for it in asked {
            let old = known.iter().map(|it| &it.1).find(|old| !old.gone && old.route == it.route);
            match (&it.there, old) {
                (Ok(there), _) if it.twin => twins.push(there.host.id),
                (Ok(there), _) => all.push((there.host.id, there.nick.clone(), Some(it))),
                (Err(_), Some(old)) => all.push((old.host.id, old.nick.clone(), Some(it))),
                (Err(_), None) => unheard = true,
            }
        }
        let mut listed: Vec<_> = all.iter().map(|it| name_of(it.0)).collect();
        listed.extend(unheard.then(|| "one that was never reached".into()));
        let is = |it: &str| plain(it).eq_ignore_ascii_case(name.trim());
        // A short name goes before a whole one, as the person sees only that.
        let by_nick = all.iter().any(|it| it.1.as_deref().is_some_and(is));
        all.retain(|(id, nick, _)| if by_nick { nick.as_deref().is_some_and(is) } else { is(&name_of(*id)) });
        if all.len() > 1 {
            return refuse(
                NoCode::Invalid,
                "Several computers are called that. The person can give one another short name in the settings.",
            );
        }
        let found = all.pop();
        if let Some((id, ..)) = &found
            && let Some((was, _)) = before.iter().find(|it| !by_nick && is(it.1) && it.0 != id)
            && !known.iter().any(|it| it.1.host.id == *was && it.1.gone)
        {
            // One of the same name was heard for the first time. Whoever says this name means the one that had it.
            return refuse(
                NoCode::Invalid,
                format!(
                    "{} is another computer now: there are two of that name, and the one that was called that is {} now. \
                     Nothing was started. Say which one.",
                    name_of(*id),
                    name_of(*was)
                ),
            );
        }
        if let Some((id, _, Some(_))) = &found {
            one_of(&twins, *id, &name_of(*id))?;
        }
        let found = match found {
            Some((_, _, None)) => return Ok(None),
            Some((id, _, Some(it))) => Some((id, it)),
            None => None,
        };
        let Some((id, it)) = found else {
            let (name, names) = (plain(name), listed.join(", "));
            let why = if unheard {
                format!(
                    "No computer {name} is known here. There are: {names}. It may be the one that was never \
                     reached: try again in a moment. Nothing was started."
                )
            } else {
                format!("There is no computer {name} here. There are: {names}.")
            };
            return refuse(NoCode::Missing, why);
        };
        let it = self.waits_for(it, id, look).await?;
        match it.there.clone() {
            Ok(there) => Ok(Some((it, there))),
            Err(OLDER) => refuse(
                NoCode::Failed,
                format!(
                    "Nova on {} is an older version that can't run helpers yet, or the connection was lost. Nothing was started. Try again, or the \
                     person updates it there.",
                    plain(name)
                ),
            ),
            Err(UNKNOWN) => refuse(
                NoCode::Failed,
                format!(
                    "Couldn't reach {} in {} seconds, so nothing was started. Try again, or start it here.",
                    plain(name),
                    WANTED.as_secs()
                ),
            ),
            Err(_) => refuse(
                NoCode::Failed,
                format!(
                    "{} is offline, so nothing was started. Start it here, or when that computer is back online.",
                    plain(name)
                ),
            ),
        }
    }

    /// How a row says that something is on this computer, by the name that the person sees.
    fn on_of(self: &Arc<Self>, there: There) -> Result<On> {
        let names = self.write(Keep::Soon, |w| names(w, &self.me))?;
        let name = names.get(&there.host.id).cloned().unwrap_or(there.host.name);
        Ok(On { host: nova_model::Host { name, ..there.host }, nick: there.nick, away: None, lost: false })
    }

    /// Which computer a step of a plan names.
    pub(crate) async fn names_computer(self: &Arc<Self>, name: &str) -> Result<Option<nova_model::plans::Elsewhere>> {
        let Some((_, there)) = self.elsewhere_by(name, None).await? else { return Ok(None) };
        let on = self.on_of(there)?;
        Ok(Some(nova_model::plans::Elsewhere { host: on.host.id, name: called(&on) }))
    }

    /// The repository of this project. Nothing: the session works in no project.
    async fn repo_of(self: &Arc<Self>, folder: Option<String>, name: &str) -> Result<Option<Repo>> {
        let Some(folder) = folder else { return Ok(None) };
        match spawn_blocking(move || repo::of(Path::new(&folder))).await {
            Ok(Some(it)) => Ok(Some(it)),
            _ => refuse(
                NoCode::Invalid,
                format!(
                    "{} is no git repository, so Nova cannot know which folder it is on another computer. Start it here.",
                    plain(name)
                ),
            ),
        }
    }

    /// The branch goes there, with all that led to it.
    async fn brings_there(
        self: &Arc<Self>,
        peer: &Computer,
        folder: String,
        repo: &Repo,
    ) -> Result<(Option<String>, bool)> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let bundle = Bundle::new(&self.folder)?;
        let pack = repo.clone();
        let (bundle, open) =
            spawn_blocking(move || repo::packs(Path::new(&folder), &pack, &bundle).map(|it| (bundle, it)))
                .await
                .map_err(|_| Error::No(no(NoCode::Failed, "The branch could not be packed.")))??;
        let mut file = std::fs::File::open(&bundle.0)?;
        let size = file.metadata()?.len();
        if size > repo::MOST {
            return refuse(NoCode::Invalid, "This repository is too large to be brought. Clone it on that computer.");
        }
        let broke = |_| Error::No(no(NoCode::Failed, "The line broke while the branch went there. Try again."));
        let stream = timeout(DIAL, peer.road.dial()).await.map_err(|_| broke(()))?.map_err(|_| broke(()))?;
        let (mut ear, line, send) = nova_link::open(stream);
        line.send(Out::words(&Between::Helpers(Helps::Bring { repo: repo.clone(), size }))?);
        let gives = async {
            let mut bytes = vec![0; PIECE_OF];
            loop {
                let n = std::io::Read::read(&mut file, &mut bytes)?;
                if n == 0 {
                    return Ok::<_, Error>(());
                }
                line.room().await;
                line.send(Out::words(&Part { part: STANDARD.encode(&bytes[..n]) })?);
            }
        };
        let talk = async {
            // It can refuse at once, and then nobody takes the rest.
            let mut reply = pin!(ear.next::<Looked>());
            let early = tokio::select! {
                biased;
                it = &mut reply => Some(it),
                it = gives => { it?; None }
            };
            let reply = match early {
                Some(it) => it,
                None => timeout(Duration::from_secs(300), reply).await.map_err(|_| broke(()))?,
            };
            match reply.map_err(|_| broke(()))? {
                Looked::Brought(branch) => Ok(branch),
                Looked::No(no) => Err(Error::No(no)),
                Looked::Is(_) => Err(broke(())),
            }
        };
        let mut send = pin!(send);
        tokio::select! {
            it = talk => it.map(|it| (it, open)),
            _ = &mut send => Err(broke(())),
        }
    }

    /// `start` with the name of another computer. Nothing: that is this one.
    pub(super) async fn start_there(self: &Arc<Self>, who: WindowCall<'_>, want: &Want) -> Result<Option<String>> {
        let Want::Start {
            words: text,
            name,
            agent,
            model,
            effort,
            project,
            folder,
            alone,
            copy,
            part,
            follows,
            computer,
            bring,
        } = want
        else {
            return refuse(NoCode::Invalid, "This is not a start.");
        };
        let Some(computer) = given(computer.clone()) else { return Ok(None) };
        let new = ThingId(who.call);
        let (space, there) = self.write(Keep::Disk, |w| {
            let me = self.sender(w, who)?;
            let there = w.thing(new)?;
            if there.is_some() {
                return Ok((None, there));
            }
            if me.room {
                return refuse(NoCode::Forbidden, "A session in a shared room starts helpers only on this computer.");
            }
            if me.alone {
                return refuse(NoCode::Forbidden, ONLY_HERE);
            }
            if *alone {
                return refuse(NoCode::Invalid, "On another computer you start only helpers. Leave alone out.");
            }
            self.may_start(w, &me, text)?;
            let space = match given(project.clone()) {
                None => me.thing.workspace,
                Some(project) => self.project(w, &me, &project)?,
            };
            Ok((w.workspace(space)?.or_else(|| Some(Workspace::new(space, String::new(), None, 0))), None))
        })?;
        if let Some(there) = there {
            return self.began(&there).map(Some);
        }
        let Some(space) = space else { return refuse(NoCode::Missing, "There is no such project.") };
        let repo = self.repo_of(space.folder.clone(), &space.name).await?;
        let Some((asked, there)) = self.elsewhere_by(&computer, repo.clone()).await? else { return Ok(None) };
        let (lies, commit) = (there.branch.clone(), there.commit.clone());
        let on = self.on_of(there)?;
        let at = called(&on);
        if folder.is_some() {
            return refuse(
                NoCode::Invalid,
                format!("This folder lies on this computer. For {at} leave folder out and use copy."),
            );
        }
        let mut more = String::new();
        if let Some(repo) = &repo {
            let ours = repo.branch.clone().unwrap_or_default();
            let (mut lies, mut other) = (lies, differs(&commit, &repo.commit));
            if lies.is_none() || *bring && (other || lies.as_ref() != Some(&ours)) {
                if !bring {
                    let address = if repo.address.is_empty() { &space.name } else { &repo.address };
                    return refuse(
                        NoCode::Missing,
                        format!(
                            "{at} does not have this repository ({}). Nothing was started. With bring: true the branch {} goes there first, or the person clones it there.",
                            plain(address),
                            plain(&ours)
                        ),
                    );
                }
                let folder = space.folder.clone().unwrap_or_default();
                let (branch, open) = self.brings_there(&asked.peer, folder, repo).await?;
                more += " The branch went there.";
                if open {
                    more += " What is in no commit here did not.";
                }
                (lies, other) = (Some(branch.unwrap_or_default()), false);
            }
            if other && lies.as_ref() == Some(&ours) {
                let what = if ours.is_empty() { "its project".into() } else { format!("the branch {}", plain(&ours)) };
                more += &format!(
                    " There {what} is at another commit than here. With bring: true the state of here goes there, into a folder of its own."
                );
            }
            if let Some(lies) = lies.filter(|it| *it != ours) {
                let lies = if lies.is_empty() { "no branch".into() } else { format!("the branch {}", plain(&lies)) };
                more += &format!(" There it is on {lies}, here on {}.", plain(&ours));
            }
        }
        let said = (given(agent.clone()), given(model.clone()), given(effort.clone()));
        // That computer can have an agent that this one does not know.
        let (agent, model, effort) = self.names(said.clone()).unwrap_or(said);
        let effort = effort.map(|it| it.to_lowercase());
        self.change(|w| {
            let me = self.sender(w, who)?;
            // The same call came once more while that computer was asked, and the other one was quicker.
            if w.thing(new)?.is_some() {
                return Ok(((), vec![]));
            }
            self.may_start(w, &me, text)?;
            let Kind::Thread { pick: usual } = &me.thing.kind else {
                return refuse(NoCode::Invalid, "Only a session can start one.");
            };
            // An account is one of this computer.
            let usual = usual.as_ref().map(crate::accounts::plain);
            let named = agent.is_some();
            let pick = match (agent.clone(), usual) {
                (Some(agent), usual) if usual.as_ref().is_none_or(|u| u.agent != agent) => {
                    Pick { agent, model: model.clone(), effort: effort.clone() }
                }
                (_, Some(usual)) => Pick {
                    model: model.clone().or(usual.model),
                    effort: effort.clone().or(usual.effort),
                    agent: usual.agent,
                },
                (_, None) => return refuse(NoCode::Invalid, "Say which agent."),
            };
            let name = words::helper(w, me.thing.id, name.as_deref(), text)?;
            let part = given(part.clone()).map(|it| words::clip(&it, 60));
            let home = Home { me: &me.thing, space: space.id, on: on.clone(), repo: repo.clone() };
            let follows = watches(follows.clone());
            let batch = crate::batches::joins(w, &me.thing)?;
            let start = Begin { new, name, pick, named, part, batch, follows, copy: *copy };
            begins_there(w, &home, start)?;
            let item = ItemId::new();
            let there = w.thing(new)?.unwrap_or_else(|| me.thing.clone());
            did_say(w, &me, What::Helper, Some(new), &there.name, sending(item, text, true), None)?;
            say(w, &there, item, text, &[], &Who::Agent(me.thing.id), How::Next)?;
            // Held until that computer says whether it began: a refusal is the answer to this call.
            let wait = Wait { id: item, thing: me.thing.id, upon: Some(new), held: true, answer: None };
            w.put_wait(&wait)?;
            waits(w, &wait, true)?;
            if self.is_nova(me.thing.id) {
                errands::works(w, me.thing.id, &there, text)?;
            }
            Ok(((), vec![]))
        })?;
        // It is asked for on the line that `keep` has or makes now.
        let until = Instant::now() + self.limits.hold.min(DIAL);
        let began = loop {
            let news = self.answers.notified();
            let it = self.write(Keep::Soon, |w| Ok((far(w, new)?, w.waits_upon(new)?.pop())))?;
            match it {
                (Some(it), _) if it.begun => break true,
                (it, wait) if it.as_ref().is_none_or(|it| it.never || it.on.lost) => {
                    let why = wait.and_then(|it| it.answer).unwrap_or_else(|| format!("It did not begin on {at}."));
                    // Nothing is there, so nothing stays here.
                    self.change(|w| {
                        for wait in w.waits_upon(new)? {
                            w.end_wait(wait.id)?;
                        }
                        let then = acts::perform(w, &Act::Delete { id: new }, Who::Me, self.nova, true, |_| true)?;
                        Ok(((), then.into_iter().collect()))
                    })?;
                    return refuse(NoCode::Failed, why);
                }
                _ if Instant::now() >= until || self.gave_up(who.thing, who.call) => break false,
                _ => {}
            }
            let _ = timeout_at(until, news).await;
        };
        let there = self.change(|w| {
            let mut orders = vec![];
            for wait in w.waits_upon(new)?.into_iter().filter(|it| it.held) {
                let (to, came) = (wait.thing, wait.answer.is_some());
                w.put_wait(&Wait { held: false, ..wait })?;
                if came {
                    orders.extend(come(w, to)?.into_iter().map(|item| (to, Order::Steer(item))));
                }
            }
            Ok((w.thing(new)?, orders))
        })?;
        let Some(there) = there else { return refuse(NoCode::Missing, "The person deleted it.") };
        let late =
            if began { "" } else { " That computer did not answer yet: it begins as soon as it does, and once." };
        Ok(Some(format!("{}{more}{late}", self.began(&there)?)))
    }

    fn began(&self, there: &Thing) -> Result<String> {
        let at = there.on.as_ref().map(|it| called(it)).unwrap_or_default();
        Ok(format!(
            "Started {} on {at} as your helper. What comes of it arrives by itself, with whatever else is done by then: do not check on them.",
            title(there)
        ))
    }

    /// Another model for a helper of this session that works elsewhere: which there are is known only there. Gives its name and
    /// what became of it, or nothing when it works here.
    pub(super) async fn switches_there(
        self: &Arc<Self>,
        who: WindowCall<'_>,
        to: &str,
        model: &str,
        at_once: bool,
    ) -> Result<Option<(String, String)>> {
        let asked = self.change(|w| {
            let me = self.sender(w, who)?;
            // Whoever is not there is said by the words themselves.
            let Some(to) = self.hears(w, &me, to, at_once).ok().filter(|it| it.on.is_some()) else {
                return Ok((None, vec![]));
            };
            if to.from != Some(me.thing.id) {
                return refuse(NoCode::Forbidden, format!("{} is no helper of yours, so its model stays.", title(&to)));
            }
            if let Some(mut it) = far(w, to.id)?.filter(|it| it.same.is_some()) {
                it.same = None;
                keeps(w, to.id, &it)?;
            }
            let pick = Pick { agent: String::new(), model: Some(model.into()), effort: None };
            let act = if at_once { Act::Switch { thing: to.id, pick } } else { Act::Pick { id: to.id, pick } };
            let then = acts::perform(w, &act, Who::Agent(me.thing.id), self.nova, true, |_| true)?;
            let order = orders_for(w, to.id)?.pop().map(|it| it.0);
            let on = to.on.as_ref().map(|it| called(it)).unwrap_or_default();
            Ok((Some((to.id, title(&to), on, at_once && to.busy(), order)), then.into_iter().collect()))
        })?;
        let Some((thing, name, on, goes_on, Some(order))) = asked else { return Ok(None) };
        let until = Instant::now() + self.limits.hold.min(DIAL);
        loop {
            let news = self.answers.notified();
            let (waits, it) =
                self.write(Keep::Soon, |w| Ok((w.kept::<Kept>(ORDERS, order)?.is_some(), far(w, thing)?)))?;
            let shut = it.as_ref().map_or(Some(format!("{on} deleted it.")), shut);
            let is = plain(model);
            if let Some(why) = it.and_then(|it| it.same).or(shut) {
                return refuse(NoCode::Invalid, format!("{name} on {on} keeps its model: {why} It was told nothing."));
            }
            if !waits {
                let how = if goes_on {
                    format!("goes on with {is}.")
                } else {
                    format!("works with {is} from its next turn.")
                };
                return Ok(Some((name, how)));
            }
            if Instant::now() >= until || self.gave_up(who.thing, who.call) {
                let how = format!(
                    "is to work with {is}, but {on} has not answered yet. If it cannot, its row in find says why."
                );
                return Ok(Some((name, how)));
            }
            let _ = timeout_at(until, news).await;
        }
    }

    /// Whether work of this project can go on at that computer, and how it is there. `needs`: not without its files.
    async fn is_ready(
        self: &Arc<Self>,
        on: &nova_model::plans::Elsewhere,
        space: Option<Workspace>,
        needs: bool,
    ) -> Result<(On, Option<Repo>)> {
        let name = plain(&on.name);
        let space = space.ok_or_else(|| Error::No(no(NoCode::Missing, "Its helper has no project to work in.")))?;
        let repo = match self.repo_of(space.folder.clone(), &space.name).await {
            Err(_) if !needs => None,
            it => it?,
        };
        let known = self.write(Keep::Soon, |w| w.kept::<Known>(HOSTS, on.host.0))?;
        let look = Look { repo: repo.clone(), ..Look::default() };
        let asked = self.others(look.clone()).await?;
        let route = known.map(|it| it.route);
        let is_twin = |it: &Asked| it.twin && it.there.as_ref().is_ok_and(|it| it.host.id == on.host);
        let twins: Vec<_> = asked.iter().filter(|it| is_twin(it)).map(|_| on.host).collect();
        one_of(&twins, on.host, &name)?;
        let Some(it) = asked.into_iter().find(|it| Some(&it.route) == route.as_ref()) else {
            return refuse(NoCode::Missing, format!("{name} is no longer paired with this computer."));
        };
        let it = self.waits_for(it, on.host, look).await?;
        let there = match it.there {
            Ok(it) => it,
            Err(why) => return refuse(NoCode::Failed, format!("{name} is {}.", said_of(why))),
        };
        let repo = match repo.as_ref().map_or(Ok(()), |repo| lies_there(&name, &there, repo)) {
            Err(_) if !needs => None,
            it => it.map(|()| repo)?,
        };
        Ok((self.on_of(there)?, repo))
    }

    /// The same for the step of a plan. What stands in the way is why the step stops.
    async fn step_begins(self: Arc<Self>, step: Uuid, Looks { plan, on, space }: Looks) {
        let ready = self.is_ready(&on, space, true).await.map_err(no_of);
        let _ = self.change(|w| {
            if w.kept::<Looks>(LOOKS_FOR, step)?.is_none() {
                return Ok(((), vec![]));
            }
            w.keep::<Looks>(LOOKS_FOR, step, None)?;
            Ok(((), plans::begins_there(w, plan, nova_model::StepId(step), ready)?))
        });
    }

    /// One goes on there with the work of another. It stands here already, and what it is told waits.
    async fn goes_there(self: Arc<Self>, thing: ThingId, it: GoesTo) {
        let ready = self.is_ready(&it.on, it.space.clone(), it.needs).await.map_err(no_of);
        let _ = self.took(|w| {
            let mut took = Took::default();
            if w.kept::<GoesTo>(GOES_TO, thing.0)?.is_none() {
                return Ok(took);
            }
            w.keep::<GoesTo>(GOES_TO, thing.0, None)?;
            let Some(far) = far(w, thing)? else { return Ok(took) };
            match (ready, w.thing(it.by)?) {
                (Ok((on, repo)), Some(me)) => {
                    let home = Home { me: &me, space: me.workspace, on: on.clone(), repo };
                    wants_start(w, &home, it.begin)?;
                    keeps(w, thing, &Far { on, ..far })?;
                }
                (Err(why), _) => never_began(w, thing, far, &why.words, &mut took)?,
                (_, None) => {}
            }
            Ok(took)
        });
    }
}

/// How this project lies on another computer, when that is not as it lies here.
enum Differs {
    NotThere,
    Branch(String),
    Commit,
}

fn differs_there(there: &There, repo: &Repo) -> Option<Differs> {
    match &there.branch {
        None => Some(Differs::NotThere),
        Some(it) if *it != repo.branch.clone().unwrap_or_default() => Some(Differs::Branch(it.clone())),
        Some(_) => differs(&there.commit, &repo.commit).then_some(Differs::Commit),
    }
}

fn lies_there(name: &str, there: &There, repo: &Repo) -> Result<()> {
    let of = |it: &str| if it.is_empty() { "no branch".into() } else { format!("the branch {}", plain(it)) };
    let ours = repo.branch.clone().unwrap_or_default();
    match differs_there(there, repo) {
        None => Ok(()),
        Some(Differs::NotThere) => refuse(NoCode::Missing, format!("{name} does not have this repository.")),
        Some(Differs::Branch(lies)) => {
            refuse(NoCode::Invalid, format!("On {name} the project is on {}, here on {}.", of(&lies), of(&ours)))
        }
        Some(Differs::Commit) => refuse(
            NoCode::Invalid,
            format!("On {name} {} is at another commit than here. Push it here and pull it there.", of(&ours)),
        ),
    }
}

/// Nothing: nobody knows what it is called.
fn is_who(it: &Asked, known: &[(Uuid, Known)]) -> Option<(HostId, Option<String>)> {
    let old = || known.iter().map(|it| &it.1).find(|old| !old.gone && old.route == it.route);
    match &it.there {
        Ok(there) => Some((there.host.id, there.nick.clone())),
        Err(_) => old().map(|it| (it.host.id, it.nick.clone())),
    }
}

impl Host {
    /// These computers, each with what a person calls it.
    pub(super) fn called_here(self: &Arc<Self>, all: Vec<Asked>) -> Result<Vec<(HostId, String, Asked)>> {
        let (known, names) = self.write(Keep::Soon, |w| Ok((w.all_kept::<Known>(HOSTS)?, names(w, &self.me)?)))?;
        let one = |it: Asked| {
            let (id, nick) = is_who(&it, &known)?;
            Some((id, nick.or(names.get(&id).cloned()).unwrap_or_default(), it))
        };
        Ok(all.into_iter().filter(|it| !it.twin).filter_map(one).collect())
    }

    /// The way to that computer, as long as it is paired.
    pub(super) async fn peer_of(self: &Arc<Self>, id: HostId) -> Result<Computer> {
        let known = self.write(Keep::Soon, |w| Ok(w.kept::<Known>(HOSTS, id.0)?.filter(|it| !it.gone)))?;
        let peers = self.paired().await.unwrap_or_default();
        let is_it = |it: &Computer| known.as_ref().is_some_and(|known| known.route == tag(it));
        match peers.into_iter().find(is_it) {
            Some(it) => Ok(it),
            None => refuse(NoCode::Failed, "That computer is not paired with this one any more."),
        }
    }

    /// Whether the person took that computer away from here. Then it is written down, for nobody else may look.
    pub(super) async fn is_lost(self: &Arc<Self>, id: HostId) -> bool {
        let Ok(peers) = self.paired().await else { return false };
        let known = self.write(Keep::Soon, |w| w.kept::<Known>(HOSTS, id.0)).ok().flatten();
        let lost = known.is_none_or(|it| it.gone || !peers.iter().any(|peer| tag(peer) == it.route));
        if lost {
            let _ = self.change(|w| self::lost(w, id));
        }
        lost
    }

    /// The same, and how it is there now. It has to be the one that is meant.
    pub(super) async fn is_there(self: &Arc<Self>, to: &On, look: Look) -> Result<(Computer, There)> {
        let (id, name) = (to.host.id, called(to));
        let peer = self.peer_of(id).await?;
        let asked = self.others(look).await?;
        let is_twin = |it: &Asked| it.twin && it.there.as_ref().is_ok_and(|it| it.host.id == id);
        one_of(&asked.iter().filter(|it| is_twin(it)).map(|_| id).collect::<Vec<_>>(), id, &name)?;
        match asked.into_iter().find(|it| it.route == tag(&peer)).map(|it| it.there) {
            Some(Ok(there)) if there.host.id == id => Ok((peer, there)),
            Some(Err(why)) => refuse(NoCode::Failed, format!("{name} is {}.", said_of(why))),
            _ => refuse(NoCode::Failed, format!("{name} is another computer now.")),
        }
    }

    /// Where the work of this helper can go on. What stands in the way is known before anybody presses.
    pub(crate) async fn places_for(self: &Arc<Self>, thing: ThingId) -> Result<Vec<Place>> {
        let (space, needs, room_for) = self.write(Keep::Soon, |w| {
            let Some(it) = w.thing(thing)? else { return refuse(NoCode::Missing, "This is not there any more.") };
            // One that waits begins where there is room, and any other one goes on where the person wants it.
            let agent = if let Kind::Thread { pick: Some(pick) } = &it.kind { Some(&pick.agent) } else { None };
            let agent = agent.filter(|_| it.waits).map(|it| of_account(it).0.to_owned());
            let needs = relay::needs_files(&w.oldest(thing, u32::MAX)?) || it.waits && relay::has_folder(w, &it)?;
            Ok((w.workspace(it.workspace)?, needs, agent))
        })?;
        let (folder, name) = space.map_or((None, String::new()), |it| (it.folder, it.name));
        let has_folder = folder.is_some();
        let repo = self.repo_of(folder, &name).await.ok().flatten();
        let full = |room: Option<HasRoom>| match (room_for.as_deref(), room) {
            (None, _) | (_, Some(HasRoom::Yes)) => None,
            (_, Some(HasRoom::Busy)) => Some("busy too".to_owned()),
            (Some(agent), Some(HasRoom::NoAgent)) => Some(format!("{} cannot begin there", self.label_of(agent))),
            (_, None) => Some("needs a newer Nova".into()),
        };
        let look = Look { repo: repo.clone(), room_for: room_for.clone(), ..Look::default() };
        let (asked, here) = tokio::join!(self.others(look), self.has_room_for(room_for.as_deref()));
        let asked = asked?;
        let (known, names) = self.write(Keep::Soon, |w| Ok((w.all_kept::<Known>(HOSTS)?, names(w, &self.me)?)))?;
        let called = |id: HostId, nick: &Option<String>| nick.clone().or(names.get(&id).cloned()).unwrap_or_default();
        let nick = self.write(Keep::Soon, |w| self.nick(w))?;
        let mut all = vec![Place::new(self.me.id, called(self.me.id, &nick), full(here))];
        for it in asked.into_iter().filter(|it| !it.twin) {
            let Some((id, nick)) = is_who(&it, &known) else { continue };
            let why = match (&it.there, &repo) {
                (Err(why @ (AWAY | UNKNOWN)), _) => Some((*why).into()),
                (Err(_), _) => Some("needs a newer Nova".into()),
                (Ok(_), _) if !needs => None,
                (Ok(_), None) => has_folder.then(|| "its project is no git repository".into()),
                (Ok(there), Some(repo)) => differs_there(there, repo).map(|it| match it {
                    Differs::NotThere => "does not have this project".into(),
                    Differs::Branch(it) if it.is_empty() => "the project is on no branch there".into(),
                    Differs::Branch(it) => format!("the project is on the branch {} there", plain(&it)),
                    Differs::Commit => "the project is at another commit there".into(),
                }),
            };
            let room = it.there.as_ref().ok().and_then(|it| it.room);
            let why = why.or_else(|| full(room));
            all.push(Place::new(id, called(id, &nick), why));
        }
        Ok(all)
    }
}

/// One that is to go on there with the work of another, until it is known whether that computer can do it.
#[derive(Clone, Serialize, Deserialize)]
struct GoesTo {
    on: nova_model::plans::Elsewhere,
    by: ThingId,
    space: Option<Workspace>,
    /// Whoever did it before worked with files, so it is nothing without them.
    needs: bool,
    begin: Begin,
}

/// It stands here from now on. `keep` looks whether that computer can do it.
pub(super) fn goes_on(w: &mut Write, me: &Thing, space: WorkspaceId, to: &On, needs: bool, begin: Begin) -> Result<()> {
    let on = nova_model::plans::Elsewhere { host: to.host.id, name: called(to) };
    let home = Home { me, space, on: to.clone(), repo: None };
    stands_there(w, &home, &begin)?;
    let space = w.workspace(space)?;
    w.keep(GOES_TO, begin.new.0, Some(&GoesTo { on, by: me.id, space, needs, begin }))
}

/// What is known of a computer of the person, for a row. Nothing: it is not paired.
pub(super) fn known(w: &Write, me: &nova_model::Host, host: HostId) -> Result<Option<On>> {
    let Some(it) = w.kept::<Known>(HOSTS, host.0)?.filter(|it| !it.gone) else { return Ok(None) };
    let name = names(w, me)?.remove(&host).unwrap_or(it.host.name);
    Ok(Some(On { host: nova_model::Host { name, ..it.host }, nick: it.nick, away: None, lost: false }))
}

/// The same under its name alone, for a sentence.
pub fn place(on: Option<&On>) -> Option<String> {
    on.map(called)
}

/// It was stopped, and another one goes on. Its row stays as it stands now, and its own copy there is where that says.
/// `busy`: it worked until now.
pub(super) fn stays_as(w: &mut Write, thing: ThingId, busy: bool) -> Result<()> {
    let (Some(it), Some(row)) = (far(w, thing)?, w.thing(thing)?) else { return Ok(()) };
    // Also where Stop was pressed on it before.
    for (id, order) in orders_for(w, thing)?.into_iter().filter(|it| !it.1.perhaps.is_empty()) {
        w.keep(ORDERS, id, Some(&Kept { perhaps: vec![], ..order }))?;
    }
    let copy = it.row.as_ref().and_then(|it| it.copy.clone());
    keeps(w, thing, &Far { row: Some(Thing { copy, ..row }), ends: busy && it.begun, ..it })
}

/// Its own copy of the project, on that computer.
pub(super) fn copy_there(w: &Write, thing: ThingId) -> Result<Option<String>> {
    Ok(far(w, thing)?.and_then(|it| it.row?.copy).map(|it| it.folder))
}

#[derive(Clone, Serialize, Deserialize)]
struct Looks {
    plan: nova_model::PlanId,
    on: nova_model::plans::Elsewhere,
    space: Option<Workspace>,
}

/// A step of a plan is to begin on that computer. `keep` looks whether it can.
pub fn step_wants(
    w: &mut Write,
    plan: nova_model::PlanId,
    step: nova_model::StepId,
    on: nova_model::plans::Elsewhere,
    space: WorkspaceId,
) -> Result<()> {
    let space = w.workspace(space)?;
    w.keep(LOOKS_FOR, step.0, Some(&Looks { plan, on, space }))
}

pub fn step_looks(w: &Write, step: nova_model::StepId) -> Result<bool> {
    Ok(w.kept::<Looks>(LOOKS_FOR, step.0)?.is_some())
}

pub fn step_leaves(w: &mut Write, step: nova_model::StepId) -> Result<()> {
    w.keep::<Looks>(LOOKS_FOR, step.0, None)
}

/// Where one is started from.
pub struct Home<'a> {
    pub me: &'a Thing,
    pub space: WorkspaceId,
    pub on: On,
    pub repo: Option<Repo>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Begin {
    pub new: ThingId,
    pub name: String,
    pub pick: Pick,
    pub named: bool,
    pub part: Option<String>,
    pub batch: Option<nova_model::BatchId>,
    pub follows: Option<String>,
    pub copy: bool,
}

/// Nobody sits at a run of a routine, and only the engine that runs it knows that.
pub const ONLY_HERE: &str = "Helpers of a routine work only on the computer where it runs.";

/// It stands here from now on, and that computer hears of it.
pub fn begins_there(w: &mut Write, home: &Home, it: Begin) -> Result<()> {
    if routines::alone(w, home.me.id)? {
        return refuse(NoCode::Forbidden, ONLY_HERE);
    }
    stands_there(w, home, &it)?;
    wants_start(w, home, it)
}

fn stands_there(w: &mut Write, home: &Home, it: &Begin) -> Result<()> {
    let by = home.me.id;
    let (rights, depth) = (health::rights_of(w, by)?, w.chain(by)?.depth + 1);
    let there = Thing {
        from: Some(by),
        part: it.part.clone(),
        batch: it.batch,
        follows: it.follows.clone(),
        on: Some(Box::new(home.on.clone())),
        ..Thing::new(it.new, home.space, Kind::Thread { pick: Some(it.pick.clone()) }, it.name.clone(), w.now)
    };
    let far = Far {
        on: home.on.clone(),
        begun: false,
        row: None,
        rights,
        along: false,
        never: false,
        unknown: false,
        same: None,
        ends: false,
        mute: false,
        row_due: false,
    };
    w.keep(FAR, it.new.0, Some(&far))?;
    w.put_thing(there)?;
    w.set_chain(it.new, Chain { by: Some(by), depth, hops: w.chain(by)?.hops + 1 })
}

fn wants_start(w: &mut Write, home: &Home, it: Begin) -> Result<()> {
    let by = home.me.id;
    let (rights, depth) = (health::rights_of(w, by)?, w.chain(by)?.depth + 1);
    let start = Start {
        thing: it.new,
        name: it.name,
        by,
        by_name: home.me.name.clone(),
        repo: home.repo.clone(),
        pick: it.pick,
        named: it.named,
        part: it.part,
        batch: it.batch,
        follows: it.follows,
        copy: it.copy,
        rights,
        depth,
        program: crate::door::behind(w, by)?,
    };
    wants(w, home.on.host.id, it.new, ToDo::Start(Box::new(start)))
}

#[test]
fn a_row_of_find_says_which_computer_it_is_when_that_is_another_one() {
    use nova_model::{HostId, Kind, Pick, Ran};
    let of = |name: &str| nova_model::Host {
        id: HostId::new(),
        name: name.into(),
        system: "macos".into(),
        laptop: false,
        made: None,
        version: String::new(),
    };
    let (here, there) = (of("Desk"), of("Studio"));
    let paired = HashSet::from([here.id, there.id]);
    let ran = |host: &nova_model::Host| Ran {
        at: 1,
        host: host.clone(),
        pick: Pick { agent: "a".into(), model: None, effort: None },
        model: None,
        folder: String::new(),
        lies: None,
        rights: None,
        account: None,
    };
    let mut row = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, "Till".into(), 1);
    assert_eq!(stands_on(&row, here.id, &paired), "");
    row.ran = vec![ran(&there), ran(&here)];
    assert_eq!(stands_on(&row, here.id, &paired), "", "it went on here");
    // It went on elsewhere and nobody here follows it any more.
    row.ran = vec![ran(&here), ran(&there)];
    assert_eq!(stands_on(&row, here.id, &paired), " | on Studio");
    assert_eq!(stands_on(&row, here.id, &HashSet::new()), " | on Studio, which is not paired any more");
    row.on = Some(Box::new(On { host: there, nick: Some("Mini".into()), away: None, lost: false }));
    assert_eq!(stands_on(&row, here.id, &paired), " | on Mini");
    (row.on, row.ran, row.cloud) = (None, vec![], true);
    assert_eq!(stands_on(&row, here.id, &paired), " | in the cloud");
}

/// A helper on that computer that has begun there, with words for it on their way. Gives it, and the order with the words.
#[cfg(test)]
fn on_its_way(w: &mut Write, desk: &nova_model::Host) -> Result<(ThingId, Uuid)> {
    use nova_model::{How, Kind};
    let (space, boss, id) = (WorkspaceId::new(), ThingId::new(), ThingId::new());
    let pick = Pick { agent: "a".into(), model: None, effort: None };
    let row = |id, name: &str| Thing::new(id, space, Kind::Thread { pick: Some(pick.clone()) }, name.into(), 1);
    w.put_thing(row(boss, "Till"))?;
    let on = On { host: desk.clone(), nick: None, away: None, lost: false };
    let home = Home { me: &w.thing(boss)?.unwrap(), space, on, repo: None };
    let begin = Begin {
        new: id,
        name: "Count".into(),
        pick: pick.clone(),
        named: false,
        part: None,
        batch: None,
        follows: None,
        copy: false,
    };
    begins_there(w, &home, begin)?;
    let helper = w.thing(id)?.unwrap();
    assert!(say(w, &helper, ItemId::new(), "Count them.", &[], &Who::Agent(boss), How::Next)?);
    let (start, words) = (orders_for(w, id)?[0].0, orders_for(w, id)?[1].0);
    done(w, start, Outcome::Ok)?;
    // It was put away there, as one is that has done its work, and comes back with new words.
    let rests = Thing { settled: true, ..row(id, "Count") };
    takes(w, desk.id, StartId::new(), FarNews { things: vec![rests], ..FarNews::default() })?;
    let now = w.thing(id)?.unwrap();
    assert_eq!((&*now.line, now.settled), ("On its way to Desk", false));
    Ok((id, words))
}

/// A computer of the person, and a place for what is kept of it.
#[cfg(test)]
fn with_desk(does: impl FnOnce(&mut Write, &nova_model::Host) -> Result<()>) -> Result<()> {
    let folder = tempfile::tempdir()?;
    let mut store = nova_store::Store::open(&folder.path().join("nova.db"))?;
    let desk = nova_model::Host {
        id: HostId::new(),
        name: "Desk".into(),
        system: "windows".into(),
        laptop: false,
        made: None,
        version: String::new(),
    };
    store.write(Keep::Soon, |w| does(w, &desk)).map(drop)
}

/// Since when that computer is away, as it is known here.
#[cfg(test)]
fn is_away(w: &mut Write, desk: &nova_model::Host, since: Option<Ms>) -> Result<()> {
    each(w, desk.id, |it| (it.on.away != since).then(|| it.on.away = since))
}

/// A press on Stop while its words are on their way there. They have perhaps begun there, so its row says what comes of the
/// press. Until 1 January it said that the helper rests, and when that computer went away right then it stood so for hours.
/// Words that were written when nobody got there any more are only taken back, also when that computer is there again.
#[test]
fn a_stop_for_words_that_are_on_their_way_is_said() -> Result<()> {
    with_desk(|w, desk| {
        // Since when that computer is away as Stop is pressed: not at all, since after the words, and since long before them.
        for (away, line, then) in [
            (None, "Stopping", "Stopping"),
            (Some(Ms::MAX), "Stops as soon as Desk is back", "Stopping"),
            (Some(1), "", ""),
        ] {
            let (id, words) = on_its_way(w, desk)?;
            is_away(w, desk, away)?;
            perform(w, &Act::Stop { thing: id }, &Who::Me)?;
            // As long as it is perhaps at work, it stands where whoever pressed sees what comes of it.
            for (back, line) in [(false, line), (true, then)] {
                let (now, works) = (w.thing(id)?.unwrap(), !line.is_empty());
                let is = (&*now.line, now.busy(), now.settled);
                assert_eq!(is, (line, works, !works), "away since {away:?}, and back: {back}");
                is_away(w, desk, None)?;
            }

            // That computer never began with them, and says so.
            let stop = orders_for(w, id)?.into_iter().find(|it| matches!(it.1.is, ToDo::Stop { .. })).unwrap().0;
            done(w, stop, Outcome::Ok)?;
            done(w, words, Outcome::No(no(NoCode::Late, STOPPED)))?;
            assert!(!w.thing(id)?.unwrap().busy(), "away since {away:?}: nothing waits any more");
        }
        Ok(())
    })
}

/// What is new there comes in parts, its words before its row. When the line breaks between the two, the words are here and the row
/// is the one from before them. They are at work there all the same, and a press on Stop says what comes of it: it said that the
/// helper rests until that computer was back. With its row here that counts, also when it is through with the words already.
#[test]
fn a_stop_is_said_when_its_words_came_back_and_its_row_did_not() -> Result<()> {
    use nova_model::Sent;
    with_desk(|w, desk| {
        for (sent, row_came) in [(Sent::Starting, false), (Sent::Taken, false), (Sent::Taken, true)] {
            let (id, words) = on_its_way(w, desk)?;
            let item = brings_words(&w.kept::<Kept>(ORDERS, words)?.unwrap().is).unwrap();
            let said =
                serde_json::json!({"by": {"agent": ThingId::new()}, "text": "Count.", "files": [], "sent": sent});
            let body = Body::Said(serde_json::from_value(said).unwrap());
            let said = Item { id: item, thing: id, n: 1, rev: 1, at: 1, run: None, stands: None, body };
            let rests = Thing { mark: Mark::Seen, line: "Seven.".into(), on: None, ..w.thing(id)?.unwrap() };
            takes(w, desk.id, StartId::new(), FarNews { items: vec![said], ..FarNews::default() })?;
            if row_came {
                takes(w, desk.id, StartId::new(), FarNews { things: vec![rests], rev: Some(2), ..FarNews::default() })?;
            }
            is_away(w, desk, Some(Ms::MAX))?;
            assert_eq!(w.thing(id)?.unwrap().line, "On its way to Desk");
            perform(w, &Act::Stop { thing: id }, &Who::Me)?;
            let now = w.thing(id)?.unwrap();
            let line = if row_came { "Seven." } else { "Stops as soon as Desk is back" };
            assert_eq!((&*now.line, now.busy()), (line, !row_came), "{sent:?}, and its row came: {row_came}");
        }
        Ok(())
    })
}

/// The same press, and that computer knows nothing of it any more. Nobody works there then, and the row says why.
#[test]
fn a_stop_makes_nobody_work_whom_that_computer_does_not_know() -> Result<()> {
    with_desk(|w, desk| {
        let (id, _) = on_its_way(w, desk)?;
        perform(w, &Act::Stop { thing: id }, &Who::Me)?;
        takes(w, desk.id, StartId::new(), FarNews { unknown: vec![id], ..FarNews::default() })?;
        let now = w.thing(id)?.unwrap();
        assert_eq!((&*now.line, now.busy()), ("Desk knows nothing of it any more", false));
        Ok(())
    })
}

/// Another one goes on here with its work, as `relay::ends` has it. Its row stays as that left it, whether Stop was pressed before
/// or not: two at the same work would take two places, and nobody could put its session away for as long as Desk is gone. Also when
/// Desk is back and says that it had those words: until 1 January it was at work then without end, for no row of it is heard.
#[test]
fn one_that_another_goes_on_for_stays_stopped() -> Result<()> {
    with_desk(|w, desk| {
        for pressed in [false, true] {
            let (id, words) = on_its_way(w, desk)?;
            is_away(w, desk, Some(Ms::MAX))?;
            if pressed {
                perform(w, &Act::Stop { thing: id }, &Who::Me)?;
            }
            assert!(stops_all(w, id)?);
            w.change_thing(id, |it| (it.mark, it.line) = (Mark::Seen, nova_model::STOPPED.into()))?;
            stays_as(w, id, true)?;
            w.change_thing(id, |it| it.relay.to = Some(ThingId::new()))?;
            let stays = |w: &Write, when: &str| -> Result<()> {
                let now = w.thing(id)?.unwrap();
                assert_eq!((&*now.line, now.busy()), (nova_model::STOPPED, false), "{when}, pressed: {pressed}");
                Ok(())
            };
            stays(w, "Desk is away")?;
            is_away(w, desk, None)?;
            stays(w, "Desk is back")?;
            done(w, words, Outcome::Ok)?;
            stays(w, "Desk had its words")?;
            for (order, _) in orders_for(w, id)? {
                done(w, order, Outcome::Ok)?;
            }
            stays(w, "Desk has stopped it")?;
        }
        Ok(())
    })
}
