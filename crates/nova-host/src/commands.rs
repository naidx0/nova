//! Commands whose completion belongs to a session.

use crate::{terminal, turn::Order};
use nova_model::{ItemId, RunId, ThingId};
use nova_store::{Result, Write};
use std::collections::HashMap;
use uuid::Uuid;

const OPEN: &str = "command-wait";
const HELD: &str = "command-results";
/// How a session stands when somebody ended what it waited for.
pub const STOPPED: &str = "is done: what it waited for was stopped";

/// Before the names of what is waited for.
pub const WAITS: &str = " still waits for: ";
const COMMAND: &str = "command";
/// So often a session is woken because nobody can see its command. Each time is a turn that the person pays for.
const WARNINGS: u8 = 2;

#[derive(serde::Serialize, serde::Deserialize)]
struct Wait {
    owner: ThingId,
    run: Option<RunId>,
    explicit: bool,
    server: bool,
    deferred: bool,
    #[serde(default)]
    unknown: bool,
    #[serde(default)]
    warned: bool,
    /// How often its session was woken because nobody could see it.
    #[serde(default)]
    warnings: u8,
    /// Its turn was stopped. It runs on, and nobody waits for it.
    #[serde(default)]
    quiet: bool,
    /// It was told to end, and its end wakes nobody.
    #[serde(default)]
    stopped: bool,
}

impl Wait {
    /// Its session goes on when it ends.
    fn is_open(&self) -> bool {
        !(self.unknown || self.server || self.deferred || self.quiet)
    }
}

pub fn begin(w: &mut Write, owner: ThingId, id: Uuid, run: Option<RunId>, explicit: bool) -> Result<()> {
    let quiet = run.map_or(Ok(false), |run| crate::turn::stopping(w, run))?;
    if quiet && explicit {
        return Ok(());
    }
    if w.thing(owner)?.is_none_or(|it| it.settled) || w.kept::<Wait>(OPEN, id)?.is_some() {
        return Ok(());
    }
    let (server, deferred, unknown, warned, warnings, stopped) = Default::default();
    let wait = Wait { owner, run, explicit, server, deferred, unknown, warned, warnings, quiet, stopped };
    w.keep(OPEN, id, Some(&wait))
}

/// So many commands are named in a row and to whoever waits, each with so many letters: the row goes to every window.
const NAMED: usize = 8;
const LETTERS: usize = 99;

/// The row is a view of the waits, never the authority for delivering an exit.
pub fn pending(w: &Write, owner: ThingId) -> Result<Vec<String>> {
    names(w, |it| it.owner == owner && it.is_open())
}

fn names(w: &Write, which: impl Fn(&Wait) -> bool) -> Result<Vec<String>> {
    let mut names = vec![];
    let mut more = 0;
    for (id, wait) in w.all_kept::<Wait>(OPEN)? {
        if !which(&wait) {
            continue;
        }
        if names.len() == NAMED {
            more += 1;
            continue;
        }
        let name = if wait.explicit {
            // The terminal's name is the original command, its shell includes a platform wrapper.
            w.thing(ThingId(id))?.map(|it| it.name)
        } else {
            w.item(ItemId(id))?.and_then(|it| match it.body {
                nova_model::Body::Call(call) => Some(call.target),
                _ => None,
            })
        };
        names.push(
            name.filter(|it| !it.is_empty()).map_or_else(
                || nova_model::tools::short(id),
                |it| crate::words::clip(&crate::tools::plain(&it), LETTERS),
            ),
        );
    }
    if more > 0 {
        names.push(format!("and {more} more"));
    }
    Ok(names)
}

fn refresh(w: &mut Write, owner: ThingId) -> Result<()> {
    if let Some(mut it) = w.thing(owner)?.filter(|it| !it.commands.is_empty()) {
        it.commands = pending(w, owner)?;
        w.put_thing(it)?;
    }
    Ok(())
}

/// For whoever may not see what the owner runs: that a session waits, and not for what.
pub fn hide(it: &mut nova_model::Thing) {
    it.commands = if it.waits() { vec!["a command".into()] } else { vec![] };
}

/// This command as what a session is told of it carries it.
pub fn named(target: &str) -> String {
    crate::tools::data(COMMAND, &crate::words::clip(target, 200))
}

/// What Nova tells a session of commands, without their lines.
pub fn unnamed(text: &str) -> String {
    let mark = format!(" from=\"{COMMAND}\">");
    let is_named = |rest: &str| rest.lines().next().is_some_and(|it| it.starts_with("<data ") && it.ends_with(&mark));
    if let Some((first, _)) = text.split_once('\n').filter(|(_, rest)| is_named(rest)) {
        return first.into();
    }
    let line = |line: &str| match line.split_once(WAITS) {
        Some((who, names)) => {
            let ends =
                [" It says:", " It said nothing."].into_iter().find(|it| names.ends_with(it)).unwrap_or_default();
            format!("{who} still waits for a command.{ends}")
        }
        None => line.into(),
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// The command is over. Its session may go on now by itself, and says then what came of it. After Stop nothing more comes.
pub fn ended(w: &mut Write, id: Uuid) -> Result<()> {
    let Some(wait) = w.kept::<Wait>(OPEN, id)? else { return Ok(()) };
    w.keep::<Wait>(OPEN, id, None)?;
    refresh(w, wait.owner)?;
    if wait.stopped {
        crate::tools::waits_no_more(w, wait.owner, STOPPED)?;
    }
    Ok(())
}

/// The person ends it. Whoever waits hears of that when it has ended.
pub fn stop(w: &mut Write, id: Uuid, stopped: bool) -> Result<()> {
    if let Some(mut wait) = w.kept::<Wait>(OPEN, id)?.filter(|it| it.stopped != stopped) {
        wait.stopped = stopped;
        w.keep(OPEN, id, Some(&wait))?;
    }
    Ok(())
}

/// Its session waits for it no more, and nothing comes of it.
pub fn cancel(w: &mut Write, id: Uuid) -> Result<()> {
    drops(w, id, "is done")
}

fn drops(w: &mut Write, id: Uuid, how: &str) -> Result<()> {
    // That a call is a server stays known as long as it runs.
    let Some(wait) = w.kept::<Wait>(OPEN, id)?.filter(|it| it.explicit || !it.server) else { return Ok(()) };
    ended(w, id)?;
    crate::tools::waits_no_more(w, wait.owner, how).map(drop)
}

pub fn visible(w: &mut Write, id: Uuid) -> Result<()> {
    if let Some(mut wait) =
        w.kept::<Wait>(OPEN, id)?.filter(|wait| wait.warned && !wait.unknown && wait.warnings < WARNINGS)
    {
        wait.warned = false;
        w.keep(OPEN, id, Some(&wait))?;
    }
    Ok(())
}

/// Its session waits for it no more. A call stays known as long as it runs: it may turn out to be a server.
fn leaves(w: &mut Write, id: Uuid, mut wait: Wait, how: &str) -> Result<()> {
    if wait.explicit {
        return drops(w, id, how);
    }
    if wait.server || wait.quiet {
        return Ok(());
    }
    wait.quiet = true;
    w.keep(OPEN, id, Some(&wait))?;
    refresh(w, wait.owner)?;
    crate::tools::waits_no_more(w, wait.owner, how).map(drop)
}

pub fn cancel_run(w: &mut Write, run: RunId) -> Result<()> {
    for (id, wait) in w.all_kept::<Wait>(OPEN)? {
        if wait.run == Some(run) {
            leaves(w, id, wait, "is done")?;
        }
    }
    Ok(())
}

/// `how` it stands with the session now, for whoever was told that it waits.
pub fn cancel_for(w: &mut Write, thing: ThingId, how: &str) -> Result<()> {
    for (id, wait) in w.all_kept::<Wait>(OPEN)? {
        if wait.owner == thing {
            leaves(w, id, wait, how)?;
        } else if id == thing.0 {
            cancel(w, id)?;
        }
    }
    Ok(())
}

/// This session is gone, and with it all that is known of its commands.
pub fn forget(w: &mut Write, thing: ThingId) -> Result<()> {
    for (id, _) in w.all_kept::<Wait>(OPEN)?.into_iter().filter(|(_, it)| it.owner == thing) {
        w.keep::<Wait>(OPEN, id, None)?;
    }
    Ok(())
}

/// Every session that waits for a command.
pub fn owners(w: &Write) -> Result<Vec<ThingId>> {
    Ok(w.all_kept::<Wait>(OPEN)?.into_iter().map(|it| it.1.owner).collect())
}

/// What this session left running and waits for, or is about to end: its calls, and terminals that are to wake it. No server.
pub fn left(w: &Write, owner: ThingId) -> Result<Vec<Uuid>> {
    let all = w.all_kept::<Wait>(OPEN)?;
    let calls = w.unfinished(owner)?.into_iter().filter(|it| match &it.body {
        nova_model::Body::Call(call) => call.behind && call.state == nova_model::CallState::Running,
        _ => false,
    });
    let calls = calls.map(|it| it.id.0).filter(|id| !all.iter().any(|(of, it)| of == id && it.server));
    let terminals = all.iter().filter(|(_, it)| it.owner == owner && it.explicit && !it.server).map(|(id, _)| *id);
    Ok(calls.chain(terminals).collect())
}

/// A terminal with an explicit wake still reports a natural exit, but never a server restart.
pub fn server(w: &mut Write, id: Uuid) -> Result<()> {
    let Some(mut wait) = w.kept::<Wait>(OPEN, id)? else { return Ok(()) };
    if !wait.unknown && !wait.server {
        wait.server = true;
        w.keep(OPEN, id, Some(&wait))?;
        refresh(w, wait.owner)?;
        crate::tools::waits_no_more(w, wait.owner, "is done")?;
    }
    Ok(())
}

pub fn defer(w: &mut Write, owner: ThingId, deferred: bool) -> Result<()> {
    for (id, mut wait) in w.all_kept::<Wait>(OPEN)? {
        if wait.owner == owner && wait.deferred != deferred {
            wait.deferred = deferred;
            w.keep(OPEN, id, Some(&wait))?;
        }
    }
    Ok(())
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Held {
    lines: Vec<String>,
    offered: Option<(ItemId, usize)>,
}

pub(crate) fn hold(w: &mut Write, owner: ThingId, text: &str) -> Result<()> {
    let mut held = w.kept::<Held>(HELD, owner.0)?.unwrap_or_default();
    held.lines.push(text.into());
    w.keep(HELD, owner.0, Some(&held))
}

/// Those that begin so are not to be said any more.
pub(crate) fn lets_go(w: &mut Write, owner: ThingId, begins: &str) -> Result<()> {
    let Some(mut held) = w.kept::<Held>(HELD, owner.0)? else { return Ok(()) };
    let gone = |it: &String| it.starts_with(begins);
    if let Some((_, count)) = &mut held.offered {
        *count -= held.lines.iter().take(*count).filter(|it| gone(it)).count();
    }
    held.lines.retain(|it| !gone(it));
    w.keep(HELD, owner.0, (!held.lines.is_empty()).then_some(&held))
}

/// Preparing a prompt is not a receipt. Stop may still get there first.
pub fn append(w: &mut Write, owner: ThingId, item: ItemId, text: &mut String) -> Result<()> {
    if let Some(mut held) = w.kept::<Held>(HELD, owner.0)? {
        text.push_str("\n\n");
        text.push_str(&held.lines.join("\n"));
        held.offered = Some((item, held.lines.len()));
        w.keep(HELD, owner.0, Some(&held))?;
    }
    Ok(())
}

pub fn received(w: &mut Write, owner: ThingId, item: ItemId) -> Result<()> {
    if let Some(mut held) = w.kept::<Held>(HELD, owner.0)?
        && let Some((id, count)) = held.offered.take()
        && id == item
    {
        held.lines.drain(..count);
        w.keep(HELD, owner.0, (!held.lines.is_empty()).then_some(&held))?;
    }
    Ok(())
}

pub fn finish(w: &mut Write, id: Uuid, text: &str) -> Result<crate::acts::Then> {
    let Some(wait) = w.kept::<Wait>(OPEN, id)? else { return Ok(None) };
    ended(w, id)?;
    if wait.quiet || wait.stopped || wait.server && !wait.explicit { Ok(None) } else { deliver(w, wait, text) }
}

/// Losing sight of a command leaves the wait open. Once it is gone, only a real exit can correct it.
pub fn notice(w: &mut Write, id: Uuid, text: &str, unknown: bool) -> Result<crate::acts::Then> {
    let Some(mut wait) = w.kept::<Wait>(OPEN, id)? else { return Ok(None) };
    if wait.quiet || wait.stopped {
        return if unknown { ended(w, id).map(|()| None) } else { Ok(None) };
    }
    if wait.unknown || (wait.warned && !unknown) || wait.server && !wait.explicit {
        return Ok(None);
    }
    wait.warned = true;
    wait.warnings += u8::from(!unknown);
    wait.unknown = unknown;
    w.keep(OPEN, id, Some(&wait))?;
    if unknown {
        refresh(w, wait.owner)?;
        crate::tools::unknown_exit(w, wait.owner)?;
    }
    deliver(w, wait, text)
}

fn deliver(w: &mut Write, wait: Wait, text: &str) -> Result<crate::acts::Then> {
    use nova_model::Who;
    let owner = wait.owner;
    if w.thing(owner)?.is_none_or(|it| it.settled) {
        return Ok(None);
    }
    if wait.deferred {
        hold(w, owner, text)?;
        return Ok(None);
    }
    crate::acts::by_itself(w, owner, |w| crate::acts::next(w, owner, ItemId::new(), text, Who::Agent(owner)))
}

fn is_helper(w: &Write, id: Uuid) -> Result<bool> {
    let is =
        |it: nova_model::Item| matches!(it.body, nova_model::Body::Call(call) if call.tool == nova_model::Tool::Agent);
    Ok(w.item(ItemId(id))?.is_some_and(is))
}

pub fn interrupted(w: &mut Write, id: Uuid) -> Result<()> {
    let Some(wait) = w.kept::<Wait>(OPEN, id)? else { return Ok(()) };
    let answered = w.thing(wait.owner)?.is_some_and(|it| !it.commands.is_empty());
    ended(w, id)?;
    if wait.quiet || wait.stopped {
        return Ok(());
    }
    // A helper within its program has no exit code.
    if is_helper(w, id)? {
        return crate::tools::waits_no_more(w, wait.owner, "is done, and its own helper was cut off").map(drop);
    }
    crate::tools::waits_no_more(w, wait.owner, "is done. Exit status unknown")?;
    if !wait.unknown && !wait.server && w.thing(wait.owner)?.is_some_and(|it| !it.settled) {
        if answered && w.turn(wait.owner)?.is_none() {
            let note = format!("Exit status unknown for command {}.", nova_model::tools::short(id));
            w.add(wait.owner, ItemId::new(), None, nova_model::Body::Note(note))?;
        }
        let name = nova_model::tools::short(id);
        hold(w, wait.owner, &format!("Command {name} was interrupted before its exit code arrived."))?;
    }
    Ok(())
}

/// What stood behind the turn of a session at rest as the last engine ended: what it waited for, and its servers, for which
/// nobody waits.
pub struct Lost {
    thing: ThingId,
    waited: Vec<String>,
    servers: Vec<String>,
}

/// The first line is what the person sees of it.
const LOST: &str = "Nova ended, and what you waited for ended with it.";
const HOW_FAR: &str = "Nobody knows how far it came.";
const GOES_ON: &str = "See what is done already, do nothing a second time, and go on.";

/// The line that the person sees of such a message, and what its session hears later, when nothing goes on by itself.
pub(crate) fn only_lost(text: &str) -> Option<(&'static str, String)> {
    let all = text.strip_suffix(GOES_ON)?.trim_end();
    all.starts_with(LOST).then(|| (LOST, all.into()))
}

/// By thread: how many timers its agent has set for itself.
const TIMERS: &str = "timers";

pub fn timers(w: &mut Write, thing: ThingId, count: usize) -> Result<()> {
    w.keep(TIMERS, thing.0, Some(&count).filter(|it| **it > 0))
}

/// Whether some session has something that ends with this engine and is waited for.
pub fn waits(w: &Write) -> Result<bool> {
    if !w.all_kept::<usize>(TIMERS)?.is_empty() || w.all_kept::<Wait>(OPEN)?.iter().any(|(_, it)| !it.stopped) {
        return Ok(true);
    }
    w.busy()?.into_iter().try_fold(false, |is, it| Ok(is || w.left(it)?))
}

/// The person wanted the end, and no timer is to be told of after a later one.
pub fn forgets_timers(w: &mut Write) -> Result<()> {
    w.all_kept::<usize>(TIMERS)?.into_iter().try_for_each(|(id, _)| timers(w, ThingId(id), 0))
}

/// After a start, before anything is cut off. `busy`: where something may be open. Those are not told of each by itself.
pub fn lost(w: &mut Write, busy: &[ThingId]) -> Result<Vec<Lost>> {
    let all = w.all_kept::<Wait>(OPEN)?;
    let timed: HashMap<_, _> = w.all_kept::<usize>(TIMERS)?.into_iter().map(|(id, n)| (ThingId(id), n)).collect();
    forgets_timers(w)?;
    let mut things: Vec<_> = all.iter().map(|it| it.1.owner).chain(busy.iter().chain(timed.keys()).copied()).collect();
    things.sort_unstable();
    things.dedup();
    let mut lost = vec![];
    for thing in things {
        let Some(row) = w.thing(thing)?.filter(|it| !it.settled) else { continue };
        if crate::tools::afar::is_far(w, thing)? {
            continue;
        }
        let timers = timed.get(&thing).map(|it| if *it == 1 { "a timer".into() } else { format!("{it} timers") });
        // What else ran behind a turn that was cut off is told with that.
        if w.turn(thing)?.is_some() {
            lost.extend(timers.map(|it| Lost { thing, waited: vec![it], servers: vec![] }));
            continue;
        }
        let open = |it: &Wait| it.owner == thing && it.is_open() && !it.stopped;
        // What runs in a terminal says there that it ended.
        let serves = |it: &Wait| it.owner == thing && it.server && !(it.explicit || it.quiet || it.stopped);
        let (mut waited, mut servers) = (names(w, open)?, names(w, serves)?);
        // Some programs say only that something runs on.
        if !all.iter().any(|it| it.1.owner == thing) && row.mark != nova_model::Mark::Stopped {
            match row.background {
                Some(it) if it.serves => servers = it.names,
                Some(it) => {
                    waited = if it.names.is_empty() { vec!["What you had left running".into()] } else { it.names }
                }
                None => {}
            }
        }
        waited.extend(timers);
        if waited.is_empty() && servers.is_empty() {
            continue;
        }
        for (id, _) in all.iter().filter(|(_, it)| open(it) || serves(it)) {
            w.keep::<Wait>(OPEN, *id, None)?;
        }
        refresh(w, thing)?;
        crate::jobs::put_away(w, thing)?;
        lost.push(Lost { thing, waited, servers });
    }
    Ok(lost)
}

/// And once all that was cut off has its end: each session hears it once. One that waited goes on by itself. One that goes on
/// anyway hears it with that, and one that only had a server with the next message, as do all when nobody was here for long.
pub fn tells_lost(w: &mut Write, lost: Vec<Lost>, soon: bool, orders: &mut Vec<(ThingId, Order)>) -> Result<()> {
    for Lost { thing, waited, servers } in lost {
        let mut note = servers.clone();
        note.extend(waited.iter().filter(|_| !soon).cloned());
        if !note.is_empty() {
            let note = format!("Ended with Nova: {}", crate::words::clip(&note.join(", "), LETTERS));
            w.add(thing, ItemId::new(), None, nova_model::Body::Note(note))?;
        }
        if !servers.is_empty() {
            let all = servers.join(", ");
            hold(w, thing, &format!("Nova ended, and these servers of yours ended with it.\n{}", named(&all)))?;
        }
        if waited.is_empty() {
            continue;
        }
        let text = format!("{LOST}\n{}\n{HOW_FAR}", named(&waited.join(", ")));
        if !soon || w.thing(thing)?.is_none_or(|it| it.busy()) {
            hold(w, thing, &text)?;
        } else {
            let (id, text) = (ItemId::new(), format!("{text} {GOES_ON}"));
            crate::again::hears_lost(w, thing, id)?;
            let goes = |w: &mut Write| crate::acts::next(w, thing, id, &text, nova_model::Who::Agent(thing));
            orders.extend(crate::acts::by_itself(w, thing, goes)?);
        }
    }
    Ok(())
}

pub fn restart(w: &mut Write, _orders: &mut Vec<(ThingId, Order)>) -> Result<()> {
    for (id, owner) in w.all_kept::<ThingId>(terminal::WAKE)? {
        w.keep::<ThingId>(terminal::WAKE, id, None)?;
        begin(w, owner, id, None, true)?;
    }
    for (id, _) in w.all_kept::<Wait>(OPEN)? {
        interrupted(w, id)?;
    }
    crate::tools::owes_from_before(w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{acts, terminal};
    use nova_model::*;
    use nova_store::{Keep, Store, Turn};

    fn at_the_press(case: &str) -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut store = Store::open(&folder.path().join("nova.db"))?;
        store.write(Keep::Disk, |w| {
            let (owner, old, new) = (ThingId::new(), ThingId::new(), ThingId::new());
            let space = WorkspaceId::new();
            w.put_workspace(Workspace::new(space, "Work".into(), None, w.now))?;
            let kind = Kind::Thread { pick: Some(Pick { agent: "a".into(), model: None, effort: None }) };
            let mut thread = Thing::new(owner, space, kind.clone(), "Work".into(), w.now);
            thread.mark = Mark::Working { work: Work::Run };
            w.put_thing(thread)?;
            let run = RunId::new();
            w.set_turn(owner, Some(&Turn { run, agent: "a".into(), at: w.now }))?;
            let act = |w: &mut Write, a| acts::perform(w, &a, Who::Me, ThingId::new(), true, |_| true).map(drop);
            for id in [old, new] {
                if case == "call" {
                    let call = Call { tool: Tool::Run, state: CallState::Running, behind: true, ..Call::default() };
                    w.add(owner, ItemId(id.0), Some(run), Body::Call(call))?;
                } else {
                    let kind = Kind::Terminal { shell: Some("check".into()) };
                    w.put_thing(Thing::new(id, space, kind, "check".into(), w.now))?;
                }
            }
            begin(w, owner, old.0, Some(RunId::new()), case != "call")?;
            if case == "call" {
                begin(w, owner, new.0, Some(run), false)?;
            }
            match case {
                "stop" => act(w, Act::Stop { thing: owner })?,
                "call" => act(w, Act::StopCall { thing: owner, call: ItemId(old.0) })?,
                "delete" => act(w, Act::Delete { id: owner })?,
                "restart" => {
                    w.set_turn(owner, None)?;
                    w.change_thing(owner, |it| it.mark = Mark::Idle)?;
                    let mut orders = vec![];
                    restart(w, &mut orders)?;
                    assert!(orders.is_empty());
                    assert!(w.newest(owner, 0, 10)?.is_empty());
                }
                _ => {
                    let id = if case == "owner" { owner } else { old };
                    for settled in [true, false] {
                        act(w, Act::Settle { id, settled, at: None })?;
                    }
                }
            }
            let owner = if case == "delete" {
                let other = ThingId::new();
                w.put_thing(Thing::new(other, space, kind, "Again".into(), w.now))?;
                other
            } else {
                owner
            };
            if case != "call" {
                begin(w, owner, new.0, Some(RunId::new()), true)?;
            }
            assert!(terminal::report(w, new, Some("new"))?.is_some(), "{case}");
            assert!(terminal::report(w, old, Some("old"))?.is_none(), "{case}");
            assert!(terminal::report(w, new, Some("twice"))?.is_none(), "{case}");
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn a_late_exit_at_the_press_stop() -> Result<()> {
        at_the_press("stop")
    }

    #[test]
    fn a_late_exit_at_the_press_call() -> Result<()> {
        at_the_press("call")
    }

    #[test]
    fn a_late_exit_at_the_press_owner() -> Result<()> {
        at_the_press("owner")
    }

    #[test]
    fn a_late_exit_at_the_press_terminal() -> Result<()> {
        at_the_press("terminal")
    }

    #[test]
    fn a_late_exit_at_the_press_delete() -> Result<()> {
        at_the_press("delete")
    }

    #[test]
    fn a_late_exit_at_the_press_restart() -> Result<()> {
        at_the_press("restart")
    }

    #[test]
    fn a_late_exit_of_an_explicit_server_reports_only_a_natural_end() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut store = Store::open(&folder.path().join("nova.db"))?;
        store.write(Keep::Disk, |w| {
            let owner = ThingId::new();
            let space = WorkspaceId::new();
            let kind = Kind::Thread { pick: Some(Pick { agent: "a".into(), model: None, effort: None }) };
            w.put_workspace(Workspace::new(space, "Work".into(), None, w.now))?;
            w.put_thing(Thing::new(owner, space, kind, "Work".into(), w.now))?;
            let [natural, lost, ordinary] = [ThingId::new(), ThingId::new(), ThingId::new()];
            for id in [natural, lost, ordinary] {
                begin(w, owner, id.0, None, true)?;
                if id != ordinary {
                    server(w, id.0)?;
                }
            }
            assert!(terminal::report(w, natural, Some("ended with exit code 0"))?.is_some());
            assert!(terminal::report(w, natural, Some("again"))?.is_none());
            let mut orders = vec![];
            restart(w, &mut orders)?;
            assert!(orders.is_empty());
            let mut text = String::new();
            let item = ItemId::new();
            append(w, owner, item, &mut text)?;
            assert!(text.contains(&nova_model::tools::short(ordinary.0)));
            assert!(!text.contains(&nova_model::tools::short(lost.0)));
            received(w, owner, item)?;
            let mut next = String::new();
            append(w, owner, ItemId::new(), &mut next)?;
            assert!(next.is_empty());
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn command_storm() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("nova.db");
        let mut store = Store::open(&path)?;
        let mut seed = 73u32;
        for round in 0..128 {
            let (owner, term, space, run) = (ThingId::new(), ThingId::new(), WorkspaceId::new(), RunId::new());
            let mut order = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
            for at in 1..order.len() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                order.swap(at, seed as usize % (at + 1));
            }
            let pick = |agent: &str| Pick { agent: agent.into(), model: None, effort: None };
            store.write(Keep::Disk, |w| {
                w.put_workspace(Workspace::new(space, "Work".into(), None, w.now))?;
                w.put_thing(Thing::new(owner, space, Kind::Thread { pick: Some(pick("a")) }, "Work".into(), w.now))?;
                Ok(())
            })?;
            let (mut pending, mut told, mut began) = (false, false, false);
            for action in order {
                if action == 7 {
                    drop(store);
                    store = Store::open(&path)?;
                }
                store.write(Keep::Disk, |w| {
                    let act =
                        |w: &mut Write, a| acts::perform(w, &a, Who::Me, ThingId::new(), true, |_| true).map(drop);
                    match action {
                        0 => {
                            let mut it = Thing::new(
                                term,
                                space,
                                Kind::Terminal { shell: Some("check".into()) },
                                "check".into(),
                                w.now,
                            );
                            it.from = Some(owner);
                            w.put_thing(it)?;
                            w.set_turn(owner, Some(&Turn { run, agent: "a".into(), at: w.now }))?;
                            begin(w, owner, term.0, Some(run), true)?;
                            pending = true;
                            began = true;
                        }
                        1 | 2 if began => {
                            terminal::report(w, term, Some("ended with exit code 3"))?;
                            told |= pending;
                            pending = false;
                        }
                        3 if began => {
                            crate::turn::stops(w, owner)?;
                            pending = false;
                        }
                        4 if began => {
                            terminal::report(w, term, None)?;
                            pending = false;
                        }
                        5 if began && w.thing(term)?.is_some() => {
                            act(w, Act::Settle { id: term, settled: true, at: None })?;
                            pending = false;
                        }
                        6 if began && w.thing(term)?.is_some() => {
                            act(w, Act::Delete { id: term })?;
                            pending = false;
                        }
                        7 => {
                            let mut orders = vec![];
                            restart(w, &mut orders)?;
                            assert!(orders.is_empty(), "restart began work: {order:?}");
                            pending = false;
                        }
                        8 => w.change_thing(owner, |it| it.kind = Kind::Thread { pick: Some(pick("b")) })?,
                        9 => {
                            acts::next(w, owner, ItemId::new(), "continue", Who::Me)?;
                        }
                        _ => {}
                    }
                    let reports = w
                        .newest(owner, 0, 20)?
                        .into_iter()
                        .filter(|i| matches!(&i.body, Body::Said(s) if s.text.contains("exit code 3")))
                        .count();
                    assert_eq!(reports, usize::from(told), "round {round}, {order:?}, at {action}");
                    Ok(())
                })?;
            }
        }
        Ok(())
    }
}
