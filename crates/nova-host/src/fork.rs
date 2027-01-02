//! Another session begins with all that was said in one. Nothing ties the two together from then on.

use crate::{
    Host, accounts, bring, foreign, health, rooms, sources,
    tools::{self, afar, moves, refuse},
    turn, uses, words,
};
use nova_model::{
    Act, AskState, Body, CallState, Copying, Forked, Item, ItemId, Kind, NoCode, Rev, RunId, Said, Sent, Thing,
    ThingId, Who, tools::NAMED,
};
use nova_store::{Coming, Keep, Result, Write};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::Arc, time::Duration};

/// What a program kept of a long session can be hundreds of megabytes. Whoever waits longer than this gets what was said instead.
const COPIES: Duration = Duration::from_secs(30);
/// So many items are read or written before others have their turn.
const PART: u64 = 200;
/// So many letters of them are written at once.
const LETTERS: usize = 256 << 10;

/// Of a fork: what it began with.
const BEGAN: &str = "forked";
/// Of a session: where its last two turns ended, as its program calls that. Two, for one is known before its turn has ended.
const PLACES: &str = "places";

const LEFT: &str = "It gets what was said, as text. What was read and thought on the way is left out.";

const GONE: &str = "This is not there any more.";
const NOTHING: &str = "It has no finished answer yet.";

#[derive(Clone, Serialize, Deserialize)]
struct Place {
    agent: String,
    talk: String,
    run: RunId,
    at: String,
}

#[derive(Serialize, Deserialize)]
struct Began {
    from: ThingId,
    /// What it was called then.
    name: String,
    /// It was at work, so the fork ends at an earlier turn.
    works: bool,
    /// The place of the last of it there.
    until: u64,
    /// Its program copies no more than that, whatever was said there since.
    sure: bool,
    line: ItemId,
}

/// The talk of an agent's own program that the fork begins with.
struct Talk {
    resume: String,
    /// What was said up to here it knows.
    n: u64,
    sure: bool,
}

/// What was said in one, as it lies there for the other before that is there.
pub struct Laid {
    pub at: Coming,
    id: ThingId,
    from: ThingId,
    /// The place of the last of it.
    last: u64,
    /// The same there.
    until: u64,
    /// The first one was at work.
    works: bool,
    agent: String,
    /// Nothing: its agent is told what was said.
    talk: Option<Talk>,
    /// The messages among it whose words are not the person's, though they stand in their name.
    wrote: Vec<ItemId>,
    /// What the person named in it.
    named: Vec<String>,
}

/// Nobody has said anything in it since it began.
pub fn is_fresh(it: &Thing) -> bool {
    it.forked.as_ref().is_some_and(|it| it.fresh)
}

fn can_fork(w: &Write, nova: ThingId, it: &Thing) -> Result<()> {
    if !matches!(it.kind, Kind::Thread { pick: Some(_) }) || it.id == nova {
        return refuse(NoCode::Invalid, "Only a session with an agent can be forked.");
    }
    if it.inside {
        return refuse(
            NoCode::Invalid,
            "This helper works within another agent's program. Fork the one that asked it.",
        );
    }
    if afar::is_far(w, it.id)? || it.cloud || it.elsewhere.as_ref().is_some_and(|it| it.is_shut()) {
        return refuse(NoCode::Invalid, "It works at another computer. Fork it there.");
    }
    if turn::first(w, it.id)?.is_none() {
        return refuse(NoCode::Late, NOTHING);
    }
    Ok(())
}

/// Where its last turn ended.
fn last_end(w: &Write, thing: ThingId) -> Result<Option<(u64, Option<RunId>)>> {
    let mut before = w.last(thing)? + 1;
    while before > 1 {
        let all = w.newest_before(thing, before.saturating_sub(PART + 1), before, PART as u32)?;
        if let Some(it) = all.iter().find(|it| matches!(it.body, Body::Ended(_))) {
            return Ok(Some((it.n, it.run)));
        }
        before = before.saturating_sub(PART).max(1);
    }
    Ok(None)
}

/// What waits, what is asked and what the turn that runs has read stays with the first one.
fn comes_along(it: &Item, now: Option<RunId>) -> bool {
    let waits = match &it.body {
        Body::Said(said) => !matches!(said.sent, Sent::Taken | Sent::Unsure),
        Body::Ask(ask) => ask.state == AskState::Open,
        Body::Shared(_) => true,
        _ => false,
    };
    !waits && (now.is_none() || it.run != now)
}

/// The same for the other one. What was used counts once, and nothing of it goes on there.
fn copied(mut it: Item, own: &HashSet<uuid::Uuid>, which: (ThingId, ThingId)) -> Result<Item> {
    // The files stay where they are, also those whose names have one of these ids in them.
    let (mut files, mut picture) = (vec![], None);
    match &mut it.body {
        Body::Said(said) => files = std::mem::take(&mut said.files),
        Body::Call(call) => picture = call.picture.take(),
        Body::Did(did) => picture = did.picture.take(),
        _ => {}
    }
    let text = serde_json::to_string(&it).map_err(std::io::Error::from)?;
    let mut it: Item = serde_json::from_str(&moves::renamed(&text, own, which)).map_err(std::io::Error::from)?;
    match &mut it.body {
        Body::Said(said) => said.files = files,
        Body::Call(call) => {
            call.picture = picture;
            if call.state == CallState::Running {
                call.state = CallState::CutOff;
            }
            call.behind = false;
        }
        Body::Did(did) => did.picture = picture,
        Body::Words { done, .. } => *done = true,
        Body::Ended(ended) => (ended.spent, ended.offers) = (None, None),
        _ => {}
    }
    Ok(it)
}

impl Host {
    /// How the program of this agent can go on with what it knew there when that turn ended.
    fn talk_of(
        self: &Arc<Self>,
        w: &Write,
        from: ThingId,
        agent: &str,
        run: Option<&RunId>,
        works: bool,
    ) -> Result<Option<Talk>> {
        let (Some(talk), n) = w.talk(from, agent)? else { return Ok(None) };
        if !self.agent_of(agent).is_some_and(|it| it.forks()) {
            return Ok(None);
        }
        let all: Vec<Place> = w.kept(PLACES, from.0)?.unwrap_or_default();
        let place = all.into_iter().find(|it| it.agent == agent && it.talk == talk && Some(&it.run) == run);
        Ok(match place {
            Some(it) => Some(Talk { resume: nova_agents::copy_at(&talk, &it.at), n, sure: true }),
            // It can have read more than that already.
            None if works => None,
            // One that has not begun itself: both are copies of the same one.
            None if nova_agents::original(&talk).is_some() => {
                let sure = nova_agents::place(&talk).is_some();
                Some(Talk { resume: talk, n, sure })
            }
            None => Some(Talk { resume: nova_agents::copy_of(&talk), n, sure: false }),
        })
    }

    /// Writes it down part by part, where nobody sees it yet. Before the lock: it takes as long as the talk is long.
    pub fn lays_fork(self: &Arc<Self>, id: ThingId, from: ThingId) -> Result<Laid> {
        let (until, now, works, agent, talk) = self.write(Keep::Soon, |w| {
            let Some(row) = w.thing(from)? else { return refuse(NoCode::Missing, GONE) };
            can_fork(w, self.nova, &row)?;
            if w.row(id.0)?.is_some() {
                return refuse(NoCode::Clash, "This is already there.");
            }
            let now = w.turn(from)?.map(|it| it.run);
            let (works, end) = (now.is_some() || row.busy(), last_end(w, from)?);
            let until = if works { end.map(|it| it.0) } else { Some(w.last(from)?) };
            let Some(until) = until else { return refuse(NoCode::Late, NOTHING) };
            let Kind::Thread { pick: Some(pick) } = row.kind else { return refuse(NoCode::Invalid, NOTHING) };
            let run = end.and_then(|it| it.1);
            let talk = self.talk_of(w, from, &pick.agent, run.as_ref(), works)?;
            Ok((until, now, works, pick.agent, talk))
        })?;
        let mut all = vec![];
        let mut after = 0;
        while after < until {
            let to = (after + PART).min(until);
            let mut part = self.write(Keep::Soon, |w| w.newest_before(from, after, to + 1, PART as u32))?;
            part.reverse();
            all.extend(part);
            after = to;
        }
        let wrote = self.write(Keep::Soon, |w| {
            let theirs = |it: &Item| foreign::is_wrote(w, from, it.id);
            let all = all.iter().filter(|it| matches!(it.body, Body::Said(_)));
            all.filter_map(|it| theirs(it).map(|is| is.then_some(it.id.0)).transpose()).collect::<Result<HashSet<_>>>()
        })?;
        let mut own: HashSet<_> = all.iter().map(|it| it.id.0).collect();
        own.extend(all.iter().filter_map(|it| it.run).map(|it| it.0));
        all.retain(|it| comes_along(it, now));
        // Without those that stay they stand closer together.
        let places: Vec<u64> = all.iter().map(|it| it.n).collect();
        let place = |n: u64| places.partition_point(|it| *it <= n) as u64;
        let mut laid = Laid {
            at: self.write(Keep::Soon, |w| w.begin_old())?,
            id,
            from,
            last: all.len() as u64,
            until,
            works,
            agent,
            talk: talk.map(|it| Talk { n: place(it.n.min(until)), ..it }),
            wrote: vec![],
            named: vec![],
        };
        let done = (|| {
            let mut all = all.into_iter().peekable();
            while all.peek().is_some() {
                let (mut part, mut letters) = (vec![], 0);
                while letters < LETTERS
                    && (part.len() as u64) < PART
                    && let Some(it) = all.next()
                {
                    let theirs = wrote.contains(&it.id.0);
                    let mut it = copied(it, &own, (from, id))?;
                    (it.thing, it.n, it.stands, it.rev) = (id, place(it.n), it.stands.map(place), Rev::default());
                    match &it.body {
                        Body::Said(Said { text, by, files, .. }) => {
                            letters += text.len();
                            if *by == Who::Me {
                                laid.named.extend(files.iter().filter(|it| it.starts_with(NAMED)).cloned());
                            }
                            laid.wrote.extend(theirs.then_some(it.id));
                        }
                        Body::Words { text, .. } => letters += text.len(),
                        Body::Call(call) => letters += call.out.len(),
                        _ => {}
                    }
                    part.push(it);
                }
                let at = laid.at;
                self.write(Keep::Soon, move |w| part.into_iter().try_for_each(|it| w.copy_old(at, it)))?;
                // The lock goes to whoever asks first, and that may be this again.
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Ok(())
        })();
        match done {
            Ok(()) => Ok(laid),
            Err(e) => {
                drop(bring::Lies(self.clone(), laid.at));
                Err(e)
            }
        }
    }
}

/// All of it at once, or nothing.
pub fn begins(w: &mut Write, host: &Host, it: Laid) -> Result<()> {
    let Laid { at, id, from, last, until, works, agent, talk, wrote, named } = it;
    let Some(row) = w.thing(from)? else { return refuse(NoCode::Missing, GONE) };
    if w.row(id.0)?.is_some() {
        return refuse(NoCode::Clash, "This is already there.");
    }
    let name = words::clip(&format!("Fork of {}", row.name), 160);
    let beside = tools::in_worktree(w, from)?;
    let copy = if beside || host.no_copy(w, row.workspace)?.is_some() {
        None
    } else {
        Some(host.copied(w, id, row.workspace)?)
    };
    w.put_thing(Thing {
        copy,
        group: row.group.clone(),
        forked: Some(Box::new(Forked { from, n: last + 1, fresh: true, left: String::new() })),
        ..Thing::new(id, row.workspace, row.kind.clone(), name, w.now)
    })?;
    w.take_old(at, id)?;
    if beside {
        tools::worktree_too(w, from, id)?;
    }
    uses::used_now(w, id)?;
    // No more than there, and what was chosen for it stays chosen.
    let may = health::rights_of(w, from)?;
    if health::here(w, from)?.is_some() || may > health::rights_of(w, id)? {
        health::let_here(w, id, Some(may))?;
    }
    if let Some(what) = foreign::first(w, from)? {
        foreign::comes(w, id, &what)?;
    }
    if !wrote.is_empty() {
        foreign::came_over(w, id, &wrote)?;
    }
    let read = sources::kept(w, from)?;
    sources::puts(w, id, read)?;
    tools::names_it(w, id, &named)?;
    accounts::heard_too(w, from, id, &agent)?;
    let sure = talk.as_ref().is_some_and(|it| it.sure);
    if let Some(it) = talk {
        w.set_talk(id, &agent, Some(&it.resume), it.n)?;
    }
    let line = w.add(id, ItemId::new(), None, Body::Note(String::new()))?.id;
    w.keep(BEGAN, id.0, Some(&Began { from, name: rooms::bare(&row.name), works, until, sure, line }))?;
    says(w, host, id)
}

/// Its program says so right before the turn ends, and the place is the one of that turn alone.
pub fn stands(w: &mut Write, thing: ThingId, agent: &str, run: RunId, at: String) -> Result<()> {
    let Some(talk) = w.talk(thing, agent)?.0 else { return Ok(()) };
    let mut all: Vec<Place> = w.kept(PLACES, thing.0)?.unwrap_or_default();
    all.retain(|it| it.run != run);
    all.drain(..all.len().saturating_sub(1));
    all.push(Place { agent: agent.into(), talk, run, at });
    w.keep(PLACES, thing.0, Some(&all))
}

/// The person chooses where it works, as long as nothing was said in it.
pub fn works(w: &mut Write, host: &Host, thing: ThingId, on: bool) -> Result<()> {
    let Some(mut it) = w.thing(thing)? else { return refuse(NoCode::Missing, GONE) };
    if it.forked.is_none() {
        return refuse(NoCode::Invalid, "Only a fork can choose that.");
    }
    if !is_fresh(&it) {
        return refuse(NoCode::Late, "It has begun already.");
    }
    if on == it.copy.is_some() {
        return Ok(());
    }
    if on && tools::in_worktree(w, thing)? {
        return refuse(NoCode::Invalid, "It works in a checkout of its own already.");
    }
    if on && let Some(why) = host.no_copy(w, it.workspace)? {
        return refuse(NoCode::Invalid, why);
    }
    it.copy = if on { Some(host.copied(w, thing, it.workspace)?) } else { None };
    w.put_thing(it)?;
    says(w, host, thing)
}

/// The one in whose copy a fork begins, when its own is made for the first time.
pub fn begins_in(w: &Write, it: &Thing) -> Result<Option<ThingId>> {
    if it.copy.as_ref().is_none_or(|copy| copy.is != Copying::ToCome) {
        return Ok(None);
    }
    let Some(from) = w.kept::<Began>(BEGAN, it.id.0)?.map(|it| it.from) else { return Ok(None) };
    Ok(w.thing(from)?.filter(|it| it.copy.as_ref().is_some_and(|copy| copy.there())).map(|it| it.id))
}

/// Whether the person chooses with this who answers in a fork that has not begun.
pub fn chooses(w: &Write, act: &Act) -> Result<Option<ThingId>> {
    let (Act::Pick { id, .. } | Act::Say { thing: id, .. }) = act else { return Ok(None) };
    Ok(w.thing(*id)?.filter(is_fresh).map(|it| it.id))
}

/// Puts the line there as it is now: whose it was, and what its agent has of that.
pub fn says(w: &mut Write, host: &Host, thing: ThingId) -> Result<()> {
    let (Some(it), Some(mut row)) = (w.kept::<Began>(BEGAN, thing.0)?, w.thing(thing)?) else { return Ok(()) };
    let (Some(mut line), Some(mut forked)) = (w.item(it.line)?, row.forked.take()) else { return Ok(()) };
    let Kind::Thread { pick: Some(pick) } = &row.kind else { return Ok(()) };
    let told = w.talk(thing, &pick.agent)?.0.is_none().then(|| host.label_of(&pick.agent));
    let project = w.workspace(row.workspace)?.is_some_and(|it| it.folder.is_some());
    let same = project && row.copy.is_none();
    let text = Body::Note(words_of(&it, told.as_deref(), same));
    if line.body != text {
        line.body = text;
        w.put_item(line)?;
    }
    let why = if same && !tools::in_worktree(w, thing)? { host.no_copy(w, row.workspace)? } else { None };
    let left = [told.map(|_| LEFT), why].into_iter().flatten().collect::<Vec<_>>().join(" ");
    if forked.left != left {
        forked.left = left;
        row.forked = Some(forked);
        w.put_thing(row)?;
    }
    Ok(())
}

fn words_of(it: &Began, told: Option<&str>, same: bool) -> String {
    let until = if it.works { ", up to its last finished answer" } else { "" };
    let folder = if same { ", in the same folder" } else { "" };
    let first = format!("Forked from {}{until}{folder}", it.name);
    match told {
        Some(agent) => format!("{first}. {agent} gets a summary."),
        None => first,
    }
}

/// Right before its program starts for the first time: where that would copy all there is, something can have been said in the
/// first one since. Then the fork is told what was said until then.
pub fn looks(w: &mut Write, host: &Host, thing: ThingId, agent: &str) -> Result<()> {
    let Some(it) = w.kept::<Began>(BEGAN, thing.0)?.filter(|it| !it.sure) else { return Ok(()) };
    if w.talk(thing, agent)?.0.as_deref().and_then(nova_agents::original).is_none() {
        return Ok(());
    }
    // Of one that is gone nobody knows what was said in it.
    let same = w.thing(it.from)?.is_some_and(|it| !it.busy())
        && w.turn(it.from)?.is_none()
        && last_end(w, it.from)?.is_none_or(|end| end.0 <= it.until);
    if same { Ok(()) } else { tells(w, host, thing, agent) }
}

fn tells(w: &mut Write, host: &Host, thing: ThingId, agent: &str) -> Result<()> {
    w.set_talk(thing, agent, None, 0)?;
    says(w, host, thing)
}

/// So long its program may take to begin in the copy.
pub fn waits(host: &Arc<Host>, thing: ThingId, copies: bool) -> Duration {
    let is = |w: &mut Write| Ok(w.kept::<Began>(BEGAN, thing.0)?.is_some());
    let is = copies && host.write(Keep::Soon, is).unwrap_or(false);
    if is { host.limits.start.min(COPIES) } else { host.limits.start }
}

/// Its program could not open the copy. True: then it is told what was said instead.
pub fn is_told(host: &Arc<Host>, thing: ThingId, agent: &str) -> bool {
    let tells = |w: &mut Write| {
        let is = w.kept::<Began>(BEGAN, thing.0)?.is_some();
        if is {
            tells(w, host, thing, agent)?;
        }
        Ok(is)
    };
    host.write(Keep::Soon, tells).unwrap_or(false)
}
