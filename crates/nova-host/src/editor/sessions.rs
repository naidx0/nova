//! Only ordinary private sessions. An editor cannot take over Nova, helpers, teams, routines or shared rooms.
use super::{MAX_TEXT, MOVED, here};
use crate::{
    Host, acts, foreign, rooms,
    tools::{self, refuse},
    turn,
};
use nova_model::{Act, Body, How, Item, ItemId, Kind, NoCode, Rev, RunId, Sent, Thing, ThingId, Who, Why, WorkspaceId};
use nova_store::{Keep, Result, Write};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

const COUNT: usize = 100;

fn ordinary(host: &Host, it: &Thing) -> bool {
    it.id != host.nova
        && it.is_thread()
        && !it.inside
        && it.from.is_none()
        && it.routine.is_none()
        && it.swarm.is_none()
        && it.lane.is_none()
}

fn private(host: &Host, w: &Write, id: ThingId) -> Result<Option<Thing>> {
    let Some(it) = w.thing(id)?.filter(|it| ordinary(host, it)) else { return Ok(None) };
    Ok((!rooms::shared_sessions(w)?.contains(&id)).then_some(it))
}

pub(super) fn session(host: &Host, w: &Write, id: ThingId) -> Result<Thing> {
    match private(host, w, id)? {
        Some(it) => Ok(it),
        None => refuse(NoCode::Forbidden, "Choose a private session in Nova."),
    }
}

fn same(a: &str, b: &Path) -> bool {
    tools::key(Path::new(a)) == tools::key(b)
}

pub(super) fn folder(host: &Host, w: &Write, it: &Thing, cwd: Option<&str>) -> Result<PathBuf> {
    let folder = tools::works_in(host, w, it)?;
    if cwd.is_some_and(|dir| !same(dir, &folder)) {
        return refuse(NoCode::Forbidden, "This session is in another project. Load it again in the right folder.");
    }
    Ok(folder)
}

// The full list is sorted on a separate connection, outside the host's lock.
async fn recent(host: &Arc<Host>) -> Result<Vec<Thing>> {
    let host = host.clone();
    tokio::task::spawn_blocking(move || host.finds()?.things().map(|(things, _)| things))
        .await
        .unwrap_or_else(|_| refuse(NoCode::Failed, "Nova could not list the sessions."))
}

pub(super) async fn list(host: &Arc<Host>, cwd: Option<String>, cursor: Option<ThingId>) -> Result<Value> {
    // A cursor names a session. Touching it or one still to come cannot move it across a page.
    let reader = host.clone();
    let ids = tokio::task::spawn_blocking(move || reader.finds()?.thing_ids(cursor))
        .await
        .unwrap_or_else(|_| refuse(NoCode::Failed, "Nova could not list the sessions."))?;
    let (sessions, next) = host.write(Keep::Soon, |w| {
        let shared = rooms::shared_sessions(w)?;
        let mut sessions = vec![];
        let mut last = None;
        let mut after = cursor.is_none();
        for id in ids {
            if (!after && cursor != Some(id)) || shared.contains(&id) {
                continue;
            }
            // The list was read before we took the lock. A session may have moved or gone away.
            let Some(it) = w.thing(id)?.filter(|it| ordinary(host, it)) else { continue };
            let folder = tools::works_in(host, w, &it)?;
            if cwd.as_ref().is_some_and(|d| !same(d, &folder)) {
                continue;
            }
            if !after {
                after = true;
                continue;
            }
            if sessions.len() == COUNT {
                return Ok((sessions, last));
            }
            last = Some(it.id);
            sessions.push(json!({"sessionId":it.id,"cwd":folder,"title":it.name}));
        }
        if !after {
            return refuse(NoCode::Invalid, "This session list changed. List the sessions again.");
        }
        Ok((sessions, None))
    })?;
    let mut result = json!({"sessions":sessions});
    if let Some(id) = next {
        result["nextCursor"] = json!(id);
    }
    Ok(result)
}

pub(super) async fn create(host: &Arc<Host>, cwd: String) -> Result<Value> {
    let folder = Path::new(&cwd);
    let name = folder.file_name().and_then(|s| s.to_str()).unwrap_or("Project").to_owned();
    let make = Act::MakeWorkspace { id: WorkspaceId::new(), name, folder: Some(cwd.clone()) };
    if !acts::there(&make).await {
        return refuse(NoCode::Invalid, "This project folder is not there.");
    }
    let recent = recent(host).await?;
    here(host, |w| {
        let in_folder = |s: &nova_model::Workspace| s.folder.as_ref().is_some_and(|path| same(path, folder));
        let workspace = match w.workspaces()?.iter().find(|s| !s.closed && in_folder(s)) {
            Some(space) => space.id,
            None => {
                acts::perform(w, &make, Who::Me, host.nova, true, |name| host.has(name))?;
                let Act::MakeWorkspace { id, .. } = make else { unreachable!() };
                id
            }
        };
        // Use the project's last choice, then the person's choice for Nova. Never pick another account on a failure.
        let chosen = |it: Thing| if let Kind::Thread { pick } = it.kind { pick } else { None };
        let mut pick = None;
        let shared = rooms::shared_sessions(w)?;
        for it in recent.iter().filter(|it| ordinary(host, it) && it.workspace == workspace) {
            if !shared.contains(&it.id) {
                pick = w.thing(it.id)?.filter(|t| ordinary(host, t) && t.workspace == workspace).and_then(chosen);
                if pick.is_some() {
                    break;
                }
            }
        }
        if pick.is_none() {
            pick = w.thing(host.nova)?.and_then(chosen);
        }
        let id = ThingId::new();
        let thread = Act::Make { id, workspace, kind: Kind::Thread { pick }, name: None };
        acts::perform(w, &thread, Who::Me, host.nova, true, |name| host.has(name))?;
        session(host, w, id)?;
        Ok((json!({"sessionId":id}), None))
    })
}

pub(super) async fn read(host: &Arc<Host>, id: ThingId, cwd: Option<String>, rev: Option<Rev>) -> Result<Value> {
    let check = |w: &Write| {
        let it = session(host, w, id)?;
        folder(host, w, &it, cwd.as_deref())?;
        if Some(it.rev) != rev {
            return refuse(NoCode::Forbidden, MOVED);
        }
        Ok(())
    };
    let mut recent = vec![];
    let mut first = HashMap::new();
    let mut interrupted = HashSet::new();
    let mut before = u64::MAX;
    // A hundred private steps need not contain even one message. Release the host between pages.
    loop {
        let page = host.write(Keep::Soon, |w| {
            check(w)?;
            w.newest_before(id, 0, before, COUNT as u32)
        })?;
        let more = page.len() == COUNT;
        for item in page {
            before = item.n;
            if let Some(run) = item.run {
                if !matches!(item.body, Body::Said(_)) {
                    first.insert(run, item.n);
                }
                if matches!(&item.body, Body::Ended(end) if end.why == Why::CutOff) {
                    interrupted.insert(run);
                }
            }
            match &item.body {
                Body::Said(said) if said.by == Who::Me && said.sent == Sent::Taken && !said.left_out => {}
                Body::Words { done: true, .. } => {}
                _ => continue,
            }
            recent.push(item);
            if recent.len() == COUNT {
                break;
            }
        }
        if !more || recent.len() == COUNT {
            break;
        }
        tokio::task::yield_now().await;
    }
    // A paragraph can close after a receipt that belongs behind it. Read older sends by receipt,
    // independently of the paragraphs' last revisions, then check access again.
    if recent.len() == COUNT && before > 1 {
        let reader = host.clone();
        let older = tokio::task::spawn_blocking(move || reader.finds()?.accepted_before(id, before, COUNT as u32))
            .await
            .unwrap_or_else(|_| refuse(NoCode::Failed, "Nova could not read the session."))?;
        recent.extend(older);
    }
    host.write(Keep::Soon, |w| {
        check(w)?;
        if let Some(turn) = w.turn(id)? {
            first.entry(turn.run).or_insert(u64::MAX);
        }
        Ok(())
    })?;
    // First words stand before their turn's work. A steer stands behind what the agent had done at receipt.
    for item in &recent {
        // A late receipt can belong to an older turn whose work is entirely off this page.
        if let (Some(run), Some(place)) = (item.run, item.stands)
            && let Some(start) = first.get_mut(&run)
        {
            *start = (*start).min(place);
        }
    }
    recent.sort_unstable_by_key(|item| match (&item.body, item.stands) {
        (Body::Said(_), Some(place)) => (place, 2, item.n),
        (Body::Said(_), None) => (item.run.and_then(|r| first.get(&r).copied()).unwrap_or(item.n), 0, item.n),
        _ => (item.n, 1, item.n),
    });
    let mut messages = vec![];
    let mut room = MAX_TEXT;
    for item in recent.into_iter().rev().take(COUNT) {
        let (role, text) = match item.body {
            Body::Said(said) => ("user", said.text),
            Body::Words { .. } if item.run.is_some_and(|r| interrupted.contains(&r)) => {
                return refuse(NoCode::Failed, "A recent answer was interrupted. Read it in Nova.");
            }
            Body::Words { text, .. } => ("agent", text),
            _ => continue,
        };
        if text.len() > room {
            return refuse(NoCode::Failed, "The recent messages are too long for the editor. Read them in Nova.");
        }
        room -= text.len();
        messages.push(json!({"role":role,"text":text}));
    }
    messages.reverse();
    Ok(json!({"sessionId":id,"messages":messages}))
}

// A retry can predate our message in the log. Record who joined at handoff, in the same
// transaction as Starting. A queued or withdrawn message never joins a turn.
const PROMPT: &str = "editor-prompt";

#[derive(Serialize, Deserialize)]
struct Delivery {
    item: ItemId,
    workspace: WorkspaceId,
    folder: String,
    state: State,
    #[serde(default)]
    detached: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum State {
    Queued(Rev),
    Claimed { run: RunId, joined: u64 },
    Stopped,
}

impl Delivery {
    fn still_here(&self, host: &Host, w: &Write, thing: ThingId) -> Result<bool> {
        let Some(it) = private(host, w, thing)? else { return Ok(false) };
        Ok(it.workspace == self.workspace && tools::key(&tools::works_in(host, w, &it)?) == self.folder)
    }

    fn waiting(&self, w: &Write, thing: ThingId) -> Result<bool> {
        Ok(matches!(self.state, State::Queued(_))
            && w.item(self.item)?.is_some_and(|item| {
                item.thing == thing
                    && item.run.is_none()
                    && matches!(item.body, Body::Said(said) if said.sent == Sent::Waiting)
            }))
    }

    fn withdraw(&self, host: &Host, w: &mut Write, thing: ThingId) -> Result<()> {
        if self.waiting(w, thing)? {
            acts::perform(w, &Act::TakeBack { item: self.item }, Who::Me, host.nova, true, |name| host.has(name))?;
        }
        Ok(())
    }
}

pub(crate) fn claim(host: &Host, w: &mut Write, item: &Item, run: RunId, into: bool) -> Result<bool> {
    let Some(mut delivery) = w.kept::<Delivery>(PROMPT, item.thing.0)? else { return Ok(true) };
    delivery.state = match delivery.state {
        State::Queued(rev) if delivery.item == item.id && item.run.is_none() => {
            let cancelled = crate::lock(&host.withdrawing).contains(&item.id);
            if cancelled || item.rev != rev || into || !delivery.still_here(host, w, item.thing)? {
                if cancelled {
                    w.keep::<Delivery>(PROMPT, item.thing.0, None)?;
                }
                delivery.withdraw(host, w, item.thing)?;
                return Ok(false);
            }
            State::Claimed { run, joined: 0 }
        }
        State::Claimed { run: ours, joined } if into && run == ours => State::Claimed { run, joined: joined + 1 },
        _ => return Ok(true),
    };
    w.keep(PROMPT, item.thing.0, Some(&delivery))?;
    Ok(true)
}

// A manual retry reuses the item ID. Only the original handoff belongs to the departing caller.
pub(crate) fn cancelled(host: &Host, w: &Write, thing: ThingId, item: ItemId, run: RunId) -> Result<bool> {
    if !crate::lock(&host.withdrawing).contains(&item) {
        return Ok(false);
    }
    Ok(delivery(w, thing, item)?
        .is_some_and(|it| matches!(it.state, State::Claimed { run: ours, joined: 0 } if ours == run)))
}

// A personal answer goes straight to the agent. It has no separate delivery receipt.
pub(crate) fn answered(w: &mut Write, thing: ThingId, run: RunId) -> Result<()> {
    if let Some(mut delivery) = w.kept::<Delivery>(PROMPT, thing.0)?
        && let State::Claimed { run: ours, joined } = &mut delivery.state
        && *ours == run
    {
        *joined += 1;
        w.keep(PROMPT, thing.0, Some(&delivery))?;
    }
    Ok(())
}

// Only a definite refusal means that these words never reached the agent.
pub(crate) fn refused(w: &mut Write, thing: ThingId, run: RunId) -> Result<acts::Then> {
    if let Some(mut delivery) = w.kept::<Delivery>(PROMPT, thing.0)?
        && let State::Claimed { run: ours, joined } = &mut delivery.state
        && *ours == run
        && *joined > 0
    {
        *joined -= 1;
        if *joined == 0 && delivery.detached {
            w.keep::<Delivery>(PROMPT, thing.0, None)?;
            if w.turn(thing)?.is_some_and(|t| t.run == run) && !turn::stopping(w, run)? {
                turn::stop_prompt(w, thing, run)?;
                return Ok(Some((thing, turn::Order::Stop)));
            }
        } else {
            w.keep(PROMPT, thing.0, Some(&delivery))?;
        }
    }
    Ok(None)
}

// Once the turn is over, a late receipt cannot stop it or anybody who came after it.
pub(crate) fn ended(w: &mut Write, thing: ThingId, run: RunId) -> Result<()> {
    if let Some(delivery) = w.kept::<Delivery>(PROMPT, thing.0)?
        && delivery.detached
        && matches!(delivery.state, State::Claimed { run: ours, .. } if ours == run)
    {
        w.keep::<Delivery>(PROMPT, thing.0, None)?;
    }
    Ok(())
}

// A manual retry after Stop keeps the item ID but belongs to the person.
pub(crate) fn stop_queued(w: &mut Write, thing: ThingId) -> Result<()> {
    if let Some(mut delivery) = w.kept::<Delivery>(PROMPT, thing.0)?
        && delivery.waiting(w, thing)?
    {
        delivery.state = State::Stopped;
        w.keep(PROMPT, thing.0, Some(&delivery))?;
    }
    Ok(())
}

pub(super) fn pick_up(host: &Host, w: &mut Write) -> Result<()> {
    for (id, delivery) in w.all_kept::<Delivery>(PROMPT)? {
        delivery.withdraw(host, w, ThingId(id))?;
        w.keep::<Delivery>(PROMPT, id, None)?;
    }
    Ok(())
}

struct Waiting<'a> {
    host: &'a Arc<Host>,
    thing: ThingId,
    item: ItemId,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let (thing, item) = (self.thing, self.item);
        crate::lock(&self.host.withdrawing).insert(item);
        super::cleanup(self.host, move |host| {
            release(host, thing, item)?;
            crate::lock(&host.withdrawing).remove(&item);
            Ok(())
        });
    }
}

fn delivery(w: &Write, thing: ThingId, item: ItemId) -> Result<Option<Delivery>> {
    Ok(w.kept::<Delivery>(PROMPT, thing.0)?.filter(|it| it.item == item))
}

fn release(host: &Arc<Host>, thing: ThingId, item: ItemId) -> Result<()> {
    host.change(|w| {
        let Some(mut delivery) = delivery(w, thing, item)? else { return Ok(((), vec![])) };
        // A personal handoff may still be refused. Keep the cancellation until its receipts or the end.
        if let State::Claimed { run, joined } = delivery.state
            && joined != 0
            && w.turn(thing)?.is_some_and(|t| t.run == run)
        {
            delivery.detached = true;
            w.keep(PROMPT, thing.0, Some(&delivery))?;
            return Ok(((), vec![]));
        }
        w.keep::<Delivery>(PROMPT, thing.0, None)?;
        let run = match delivery.state {
            State::Queued(_) => {
                delivery.withdraw(host, w, thing)?;
                // Recheck the startup even when the next message already sent its wake.
                return Ok(((), vec![(thing, turn::Order::Look)]));
            }
            State::Claimed { run, joined: 0 } if !turn::stopping(w, run)? => run,
            _ => return Ok(((), vec![])),
        };
        // The program may have woken for work of its own while our message was on the way.
        let pending = w.item(item)?.is_some_and(|item| {
            item.run == Some(run) && matches!(item.body, Body::Said(said) if said.sent == Sent::Starting)
        });
        if !pending && w.turn(thing)?.is_none_or(|t| t.run != run) {
            return Ok(((), vec![]));
        }
        // Stop only our run. Every queued message belongs to somebody else.
        turn::stop_prompt(w, thing, run)?;
        Ok(((), vec![(thing, turn::Order::Stop)]))
    })
}

impl Waiting<'_> {
    fn answer(&self, w: &Write) -> Result<Option<Value>> {
        let Some(delivery) = delivery(w, self.thing, self.item)? else { return refuse(NoCode::Missing, MOVED) };
        if !delivery.still_here(self.host, w, self.thing)? {
            return refuse(NoCode::Forbidden, MOVED);
        }
        let Some(item) = w.item(self.item)? else { return refuse(NoCode::Missing, MOVED) };
        let Body::Said(said) = &item.body else { return refuse(NoCode::Invalid, MOVED) };
        let cancelled = || Some(json!({"stopReason":"cancelled"}));
        let unconfirmed = "Nova could not confirm delivery. Check the session before trying again.";
        let (run, joined) = match delivery.state {
            State::Stopped => return Ok(cancelled()),
            State::Queued(rev) if item.run.is_none() && said.sent == Sent::Waiting => {
                if item.rev != rev {
                    return refuse(NoCode::Forbidden, MOVED);
                }
                return Ok(None);
            }
            State::Claimed { run, joined } if item.run == Some(run) => (run, joined),
            _ => return refuse(NoCode::Failed, unconfirmed),
        };
        if said.sent == Sent::Starting || w.turn(self.thing)?.is_some_and(|turn| turn.run == run) {
            return Ok(None);
        }
        let mut ended = None;
        let mut words = vec![];
        let mut bytes = 0;
        let mut before = u64::MAX;
        loop {
            let page = w.newest_before(self.thing, item.n, before, COUNT as u32)?;
            let more = page.len() == COUNT;
            for step in page {
                before = step.n;
                if step.run != Some(run) {
                    continue;
                }
                match step.body {
                    Body::Ended(end) => ended = Some(end.why),
                    Body::Words { text, done: true } if joined == 0 && bytes <= MAX_TEXT && !text.is_empty() => {
                        bytes += text.len() + usize::from(!words.is_empty());
                        if bytes <= MAX_TEXT {
                            words.push(text);
                        }
                    }
                    _ => {}
                }
            }
            if !more {
                break;
            }
        }
        match ended {
            Some(Why::Stopped) => return Ok(cancelled()),
            _ if joined != 0 => return refuse(NoCode::Forbidden, MOVED),
            _ if said.sent != Sent::Taken => return refuse(NoCode::Failed, unconfirmed),
            Some(Why::Done) => {}
            _ => return refuse(NoCode::Failed, "This turn did not finish. Check the session in Nova."),
        }
        if bytes > MAX_TEXT {
            return refuse(NoCode::Failed, "The answer is too long for the editor. Read it in Nova.");
        }
        words.reverse();
        Ok(Some(json!({"text":words.join("\n")})))
    }
}

pub(super) async fn prompt(
    host: &Arc<Host>,
    thing: ThingId,
    text: &str,
    cwd: Option<&str>,
    rev: Option<Rev>,
) -> Result<Value> {
    let item = ItemId::new();
    here(host, |w| {
        let it = session(host, w, thing)?;
        let folder = tools::key(&folder(host, w, &it, cwd)?);
        if Some(it.rev) != rev
            || it.busy()
            || w.turn(thing)?.is_some()
            || w.kept::<Delivery>(PROMPT, thing.0)?.is_some()
        {
            return refuse(NoCode::Late, "This session changed or is already at work. Check it in Nova.");
        }
        // A press authorizes this prompt, not vendor slash commands or permission to speak as the person.
        foreign::comes(w, thing, "an editor")?;
        foreign::wrote(w, thing, item)?;
        let order = acts::generated(w, thing, item, text, How::Next, |name| host.has(name))?;
        let Some(message) = w.item(item)? else { return refuse(NoCode::Missing, MOVED) };
        let delivery =
            Delivery { item, workspace: it.workspace, folder, state: State::Queued(message.rev), detached: false };
        w.keep(PROMPT, thing.0, Some(&delivery))?;
        Ok(((), order))
    })?;
    let waiting = Waiting { host, thing, item };
    host.once(|| {
        if !host.core().has_window() {
            return Some(refuse(
                NoCode::Forbidden,
                "Nova closed during this request. Check the session before trying again.",
            ));
        }
        host.write(Keep::Soon, |w| waiting.answer(w)).transpose()
    })
    .await
}
