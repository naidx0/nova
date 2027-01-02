//! What each act changes. All of it happens in one transaction with the act's own id, so it happens once.

use crate::{
    accounts, again, bring, copies, decisions, drafts, errands, foreign, fork, goals, health, jobs, memory, own, plans,
    rooms, routines, servers,
    tools::{self, refuse},
    turn::{self, Order},
    unused, waiting, windows, words,
};
use nova_model::{
    Act, Answer, AskKind, AskState, Body, CallState, Came, Does, Goal, How, Item, ItemId, Kind, Mark, Memory, NoCode,
    Pick, ROLE, Row, RunId, STOPPED, Said, Sent, Sorted, Stage, Thing, ThingId, Tool, WANTS, Who, Work, Workspace,
    tools::{BY_NOVA, NAMED},
};
use nova_store::{Result, Write};
use std::path::Path;
use tokio::task::spawn_blocking;

/// The longest message, in bytes. Longer things belong in a file.
pub const LONG: usize = 1 << 20;
const NAME: usize = 200;
/// More projects than anybody has: the names of so many panels have an order.
const PANELS: usize = 2_000;
/// The longest address, or program for a terminal. Each window gets it with every change of the row.
const ADDRESS: usize = 8 << 10;
const NEWER: &str = "This was made with a newer version of Nova. Update Nova on this computer to use it.";
/// To a newer window, maybe on another computer.
pub const OLD: &str = "That computer has an older version of Nova. Update it there first.";
/// Says nothing about the question: it may not be this window's to know.
pub const OVER: &str = "This question is no longer open, so your answer wasn't sent.";

/// What is left to do once the change is kept.
pub type Then = Option<(ThingId, Order)>;

/// Whether the files or the folder that an act names are there. A disk can take long to say so, one that is away takes
/// very long, so this is asked before the lock and beside everything else.
pub async fn there(act: &Act) -> bool {
    let (paths, is): (_, fn(&Path) -> bool) = match act {
        Act::MakeWorkspace { folder: Some(folder), .. } => (vec![folder.clone()], Path::is_dir),
        Act::Say { files, .. } => (files.iter().filter(|it| !it.starts_with(NAMED)).cloned().collect(), Path::exists),
        Act::Program { file: Some(file), .. } if !file.is_empty() => (vec![file.clone()], Path::is_file),
        _ => return true,
    };
    if paths.is_empty() {
        return true;
    }
    let look = move || paths.iter().map(Path::new).all(|p| p.is_absolute() && is(p));
    spawn_blocking(look).await.unwrap_or(false)
}

pub fn perform(
    w: &mut Write,
    act: &Act,
    by: Who,
    nova: ThingId,
    there: bool,
    agent_is_here: impl Fn(&str) -> bool,
) -> Result<Then> {
    if let Act::Halt { thing, task, now, with } = act {
        meant(w, *thing, *task, *now, with)?;
        if let Some(then) = tools::afar::perform(w, act, &by)? {
            return Ok(then);
        }
        let act = if *now { Act::End { thing: *thing } } else { Act::Stop { thing: *thing } };
        return perform(w, &act, by, nova, there, agent_is_here);
    }
    if let Some(then) = tools::afar::perform(w, act, &by)? {
        return Ok(then);
    }
    match act {
        Act::Rename { id, .. }
        | Act::Move { id, .. }
        | Act::Group { id, .. }
        | Act::Pin { id, .. }
        | Act::Settle { id, .. }
        | Act::Delete { id }
            if *id == nova =>
        {
            return refuse(NoCode::Invalid, "Nova can't be moved or changed here.");
        }
        Act::MakeWorkspace { id, name, folder } => {
            free(w.row(id.0)?)?;
            if !there {
                return refuse(NoCode::Invalid, "Can't find this folder. Choose another one.");
            }
            w.put_workspace(Workspace::new(*id, named(name)?, folder.clone(), w.now))?;
        }
        Act::Program { agent, file } => {
            if !agent_is_here(agent) {
                return refuse(NoCode::Missing, "Nova doesn't know this agent.");
            }
            if !there {
                return refuse(NoCode::Invalid, "Can't find this file. Choose another one.");
            }
            health::chose(w, agent, file.as_ref())?;
        }
        // What it does is not in the store.
        Act::Clear => {}
        Act::Rights(rights) => {
            health::let_agents(w, *rights)?;
            health::may_is_known(w, nova)?;
        }
        Act::DropLasting(it) => w.change_thing(nova, |row| row.lasting.retain(|one| one != it))?,
        Act::RightsHere { thing, rights } => {
            let it = thing_of(w, *thing)?;
            if !it.is_thread() || it.inside {
                return refuse(NoCode::Invalid, "This only works for a session with its own agent.");
            }
            health::let_here(w, *thing, *rights)?;
        }
        Act::Account(it) => {
            if !agent_is_here(it.agent()) {
                return refuse(NoCode::Missing, "Nova doesn't know this agent.");
            }
            return accounts::perform(w, it);
        }
        Act::RenameWorkspace { id, name } => {
            w.put_workspace(Workspace { name: named(name)?, ..found(w.workspace(*id)?)? })?;
        }
        Act::CloseWorkspace { id, closed } => {
            w.put_workspace(Workspace { closed: *closed, ..found(w.workspace(*id)?)? })?;
        }
        Act::Make { id, workspace, kind, name } => {
            free(w.row(id.0)?)?;
            found(w.workspace(*workspace)?)?;
            match kind {
                Kind::Thread { pick: Some(pick) } => here(&agent_is_here, pick)?,
                Kind::Page { url: long, .. } | Kind::Terminal { shell: Some(long) } if long.len() > ADDRESS => {
                    return refuse(NoCode::Invalid, "This address is too long.");
                }
                Kind::Unknown(_) => return refuse(NoCode::Failed, NEWER),
                _ => {}
            }
            let name = match (name, kind) {
                (Some(name), _) => named(name)?,
                (None, Kind::Thread { .. }) => words::NEW.into(),
                (None, Kind::Page { url, .. }) if !url.is_empty() => words::clip(url, NAME),
                (None, Kind::Page { .. }) => "New page".into(),
                (None, Kind::Terminal { .. }) => "Terminal".into(),
                (None, Kind::Room) => "Room".into(),
                (None, Kind::Unknown(_)) => "Unknown".into(),
            };
            w.put_thing(Thing::new(*id, *workspace, kind.clone(), name, w.now))?;
            if matches!(kind, Kind::Thread { .. }) {
                rooms::placed(w, *id, Some(*workspace))?;
            }
        }
        Act::Rename { id, name } => {
            w.put_thing(Thing { name: named(name)?, ..thing_of(w, *id)? })?;
            w.set_renamed(*id)?;
            rooms::renamed(w, *id)?;
        }
        Act::NameAnew { id } => {
            let it = thing_of(w, *id)?;
            if !it.is_thread() || *id == nova {
                return refuse(NoCode::Invalid, "Only a session can be named automatically.");
            }
            if turn::first(w, *id)?.is_none() {
                return refuse(NoCode::Late, "There are no messages yet.");
            }
            return Ok(Some((*id, Order::Name)));
        }
        Act::Names { id, on } => {
            if *id != nova {
                return refuse(NoCode::Invalid, "This is a computer setting.");
            }
            w.put_thing(Thing { unnamed: !on, ..thing_of(w, *id)? })?;
        }
        Act::Renews { id, on } => {
            if *id != nova {
                return refuse(NoCode::Invalid, "This is a computer setting.");
            }
            w.put_thing(Thing { renews: *on, ..thing_of(w, *id)? })?;
        }
        Act::Resumes { id, on } => {
            if *id != nova {
                return refuse(NoCode::Invalid, "This is a computer setting.");
            }
            w.put_thing(Thing { stays: !on, ..thing_of(w, *id)? })?;
            if !on {
                decisions::all_stay(w)?;
            }
        }
        Act::Browses { id, by } => {
            if *id != nova {
                return refuse(NoCode::Invalid, "This is a computer setting.");
            }
            w.put_thing(Thing { browser: *by, ..thing_of(w, *id)? })?;
        }
        Act::AgentMay { id, agent, rights } => {
            if *id != nova {
                return refuse(NoCode::Invalid, "This is a computer setting.");
            }
            if !agent_is_here(agent) {
                return refuse(NoCode::Missing, "Nova doesn't know this agent.");
            }
            health::let_agent(w, nova, agent, *rights)?;
        }
        Act::Group { id, group } => {
            let group = group.as_deref().map(named).transpose()?;
            w.put_thing(Thing { group, ..thing_of(w, *id)? })?;
        }
        Act::Nick { id, nick } => {
            if *id != nova {
                return refuse(NoCode::Invalid, "Only a computer has a short name.");
            }
            let nick: String =
                nick.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(nova_model::NICK).collect();
            let nick = nick.trim_end().to_owned();
            w.put_thing(Thing { nick: (!nick.is_empty()).then_some(nick), ..thing_of(w, *id)? })?;
        }
        Act::Face { id, face } => {
            if *id != nova {
                return refuse(NoCode::Invalid, "Only Nova has a face.");
            }
            if face.as_ref().is_some_and(|it| [&it.color, &it.shape].iter().any(|name| name.len() > 20)) {
                return refuse(NoCode::Invalid, "Nova doesn't have this icon.");
            }
            let thing = thing_of(w, *id)?;
            // One that was chosen earlier can come later, from a window that was away.
            if face.as_ref().is_none_or(|new| thing.face.as_ref().is_none_or(|old| old.at <= new.at)) {
                w.put_thing(Thing { face: face.clone(), ..thing })?;
            }
        }
        Act::Tidy { id, tidy } => {
            if *id != nova {
                return refuse(NoCode::Invalid, "This is a computer setting.");
            }
            if !tidy.is_a_choice() {
                return refuse(NoCode::Invalid, "This option doesn't exist.");
            }
            let thing = thing_of(w, *id)?;
            // One that was chosen earlier can come later, from a window that was away.
            if thing.tidy.is_none_or(|old| old.at <= tidy.at) {
                w.put_thing(Thing { tidy: Some(*tidy), ..thing })?;
            }
        }
        Act::Panels { id, panels } => {
            if *id != nova {
                return refuse(NoCode::Invalid, "Only Nova has these panels.");
            }
            if panels.hand.len() > PANELS || panels.hand.iter().any(|name| name.len() > 1_000) {
                return refuse(NoCode::Invalid, "That's too many.");
            }
            let thing = thing_of(w, *id)?;
            // As with the face: one that was put earlier can come later.
            if thing.panels.as_ref().is_none_or(|old| old.at <= panels.at) {
                w.put_thing(Thing { panels: Some(panels.clone()), ..thing })?;
            }
        }
        Act::Heads { id, heads } => {
            if *id != nova {
                return refuse(NoCode::Invalid, "Only Nova has this order.");
            }
            if heads.hand.len() > PANELS || heads.hand.iter().any(|name| name.len() > 1_000) {
                return refuse(NoCode::Invalid, "That is more than there can be.");
            }
            if heads.rank().is_none() {
                return refuse(NoCode::Invalid, "There is no such time.");
            }
            let thing = thing_of(w, *id)?;
            // As with the panels: one that was put earlier can come later.
            if thing.heads.as_ref().and_then(Sorted::rank) <= heads.rank() {
                w.put_thing(Thing { heads: Some(heads.clone()), ..thing })?;
            }
        }
        Act::Board { id, board } => {
            if *id != nova {
                return refuse(NoCode::Invalid, "Only Nova has this choice.");
            }
            let thing = thing_of(w, *id)?;
            // As with the face: one that was chosen earlier can come later.
            if thing.board.is_none_or(|old| old.at <= board.at) {
                w.put_thing(Thing { board: Some(*board), ..thing })?;
            }
        }
        Act::Pin { id, pinned } => w.put_thing(Thing { pinned: *pinned, ..thing_of(w, *id)? })?,
        Act::Pick { id, pick } => {
            here(&agent_is_here, pick)?;
            let mut thing = thing_of(w, *id)?;
            let Kind::Thread { pick: usual } = &mut thing.kind else {
                return refuse(NoCode::Invalid, "You can't send messages here.");
            };
            let other = usual.as_ref().is_none_or(|was| (&was.agent, &was.model) != (&pick.agent, &pick.model));
            *usual = Some(pick.clone());
            // The one at work is chosen again: then it goes on, and nobody else gets what waits.
            let stays = thing.at_it.as_ref() == Some(pick);
            // Another one may have something left of its plan.
            let held = thing.waits && thing.limit.is_some();
            // What a program called itself is of the one before. Who is at work keeps that until its end.
            if other && thing.at_it.is_none() {
                thing.answers = None;
            }
            w.put_thing(thing)?;
            if other {
                decisions::chose(w, *id, &Does::Model)?;
            }
            // A switch that still waits for a tool goes to the last one that is chosen.
            if (stays || held || turn::is_handed_over(w, *id)?) && turn::waits_for(w, *id, pick)? {
                return Ok(Some((*id, Order::Look)));
            }
        }
        Act::Went { id, url, title } => {
            let mut thing = thing_of(w, *id)?;
            let Kind::Page { url: at, .. } = &mut thing.kind else {
                return refuse(NoCode::Invalid, "This isn't a page.");
            };
            if url.is_empty() || url.len() > ADDRESS {
                return refuse(NoCode::Invalid, "This address is too long.");
            }
            at.clone_from(url);
            if !w.renamed(*id)? {
                let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
                thing.name = words::clip(if title.is_empty() { url } else { &title }, NAME);
            }
            w.put_thing(thing)?;
        }
        Act::Move { id, workspace } => {
            let workspace = found(w.workspace(*workspace)?)?.id;
            let t = thing_of(w, *id)?;
            if t.is_thread() && !t.inside && t.routine.is_none() && t.workspace != workspace {
                rooms::placed(w, *id, Some(workspace))?;
            }
            let other = t.workspace != workspace;
            w.put_thing(Thing { workspace, ..t })?;
            if other {
                decisions::chose(w, *id, &Does::Folder)?;
            }
        }
        Act::Settle { id, settled, at } => {
            let mut row = thing_of(w, *id)?;
            if row.settled && !*settled {
                // Whoever brings it back wants it. Else it would go again with the next look.
                crate::uses::used_now(w, *id)?;
            }
            row.pressed(*settled, Thing::pressed_at(*at, w.now));
            row.shut = *settled && row.from.is_some() && !row.is_thread();
            w.put_thing(row)?;
            if *settled {
                // Its helpers are away with it, so nothing of them is asked any more either.
                let all = jobs::with_helpers(w, *id)?;
                all.iter().try_for_each(|it| tools::owed_no_more(w, *it))?;
                for it in all.iter().copied() {
                    again::rests(w, it)?;
                    crate::commands::cancel_for(w, it, "is done")?;
                    decisions::helped(w, it)?;
                    decisions::learn::settles(w, it)?;
                }
                // Who is not away with it and was told that it waits hears that this is over.
                all.iter().try_for_each(|it| tools::says_no_more(w, *it, "is done"))?;
            }
            if thing_of(w, *id)?.is_thread() {
                jobs::settled(w, *id, *settled)?;
            }
        }
        Act::Delete { id } => {
            thing_of(w, *id)?;
            decisions::helped(w, *id)?;
            rooms::deleted(w, *id)?;
            plans::deleted(w, *id)?;
            drafts::deleted(w, *id)?;
            crate::batches::deleted(w, *id)?;
            decisions::copy_waits(w, &Thing { copy: None, ..thing_of(w, *id)? })?;
            // What its helpers said goes with it, and what helpers of theirs did.
            let mut all = vec![*id];
            while let Some(id) = all.pop() {
                turn::disallow(w, id)?;
                foreign::forget(w, id)?;
                all.extend(w.started_by(id)?.into_iter().filter(|it| it.inside).map(|it| it.id));
                tools::owes_no_more(w, id)?;
                crate::commands::cancel_for(w, id, "is done")?;
                crate::commands::forget(w, id)?;
                w.delete_thing(id)?;
            }
            return Ok(Some((*id, Order::Leave)));
        }
        Act::Seen { id } | Act::Unseen { id } => {
            let mut thing = thing_of(w, *id)?;
            thing.read(matches!(act, Act::Seen { .. }));
            w.put_thing(thing)?;
        }
        Act::With { id, to } => {
            let mut thing = thing_of(w, *id)?;
            let owner = to.filter(|to| to != id).map(|to| thing_of(w, to)).transpose()?;
            let tool = |t: &Thing| matches!(t.kind, Kind::Page { .. } | Kind::Terminal { .. });
            if !tool(&thing) || owner.as_ref().is_some_and(|it| !it.is_thread()) {
                return refuse(NoCode::Invalid, "Only pages and terminals belong to a session.");
            }
            thing.with = *to;
            w.put_thing(thing)?;
        }
        Act::Later { thing, until } => {
            let mut thing = thing_of(w, *thing)?;
            if thing.mark != Mark::Asks {
                return refuse(NoCode::Late, "Nothing here is waiting for you anymore.");
            }
            thing.times.later = *until;
            w.put_thing(thing)?;
        }
        Act::Say { thing, item, text, files, pick, how, chosen, by_hand } => {
            if !there {
                return refuse(NoCode::Invalid, "One of the files no longer exists.");
            }
            if *thing == nova && by == Who::Me {
                errands::answered(w)?;
            }
            if by == Who::Me {
                again::written(w, *thing)?;
                health::may_is_known(w, nova)?;
                tools::typed(w, *item, text)?;
                tools::meant::said(w, *thing, *item, text, by_hand)?;
                if how.uses_draft() {
                    drafts::sent(w, *thing, text)?;
                } else {
                    w.keep_draft_for(*item)?;
                }
                // Who speaks to a helper of a settled session goes on with that session.
                for id in jobs::whom_it_helps(w, *thing)? {
                    w.change_thing(id, |it| it.settled = false)?;
                }
            }
            return rooms::say(w, *thing, *item, text, files, pick.clone(), by, *how, chosen, None, agent_is_here);
        }
        Act::TakeBack { item } => {
            let mut item = found(w.item(*item)?)?;
            let now = waiting::now(w, item.thing, item.id)?;
            if now != item.id {
                item = found(w.item(now)?)?;
            }
            let Body::Said(said) = &mut item.body else { return refuse(NoCode::Invalid, "This isn't a message.") };
            if said.by == Who::Me {
                waiting::keeps_places(w, item.thing)?;
            }
            // Whoever takes it back while it is being changed wants neither the old words sent nor the new ones.
            let held = w.thing(item.thing)?.is_some_and(|it| it.waiting.holds(item.id));
            if held {
                w.change_thing(item.thing, |it| it.waiting.held = None)?;
            }
            // The agent has it and may not have read it. What becomes of that stands at the message.
            if said.sent == Sent::Starting && item.stands.is_some() && !matches!(said.by, Who::Agent(_)) {
                return Ok(Some((item.thing, Order::TakeBack(item.id))));
            }
            if said.sent != Sent::Waiting {
                return refuse(NoCode::Late, "It's too late to undo this.");
            }
            said.sent = Sent::TakenBack;
            let from = if let Who::Agent(from) = said.by { Some((from, said.text.clone())) } else { None };
            let thing = item.thing;
            w.put_item(item.clone())?;
            rooms::asks(w, thing, true)?;
            // Before that one rests: whoever waits for it hears why, and not only that it is over.
            let then = from
                .filter(|it| it.0 != thing)
                .map_or(Ok(None), |(from, text)| tools::cancelled(w, thing, item.id, from, &text))?;
            if w.turn(thing)?.is_none() && w.unfinished(thing)?.is_empty() {
                rests(w, thing)?;
            } else if held {
                // Those behind it waited for this one.
                goes_on(w, thing)?;
                return Ok(Some((thing, Order::Look)));
            }
            return Ok(then);
        }
        Act::SendAgain { item } | Act::SendAgainWith { item, .. } => {
            let mut item = found(w.item(*item)?)?;
            let Body::Said(said) = &mut item.body else { return refuse(NoCode::Invalid, "This isn't a message.") };
            if !matches!(said.sent, Sent::Unsure | Sent::NotSent) {
                return refuse(NoCode::Late, "This message was already sent.");
            }
            if again::goes_along(w, item.thing, item.id)? {
                return refuse(NoCode::Late, "Nova is already sending this.");
            }
            if by == Who::Me {
                again::written(w, item.thing)?;
            }
            if let Act::SendAgainWith { pick, .. } = act {
                here(&agent_is_here, pick)?;
                let mut thread = thing_of(w, item.thing)?;
                let Kind::Thread { pick: usual } = &mut thread.kind else {
                    return refuse(NoCode::Invalid, "You can't send messages here.");
                };
                *usual = Some(pick.clone());
                said.pick = Some(pick.clone());
                w.put_thing(thread)?;
            } else {
                if let Some(called) = rooms::called_in(w, item.thing, said, &agent_is_here)? {
                    said.pick = Some(called);
                } else if let Some(Kind::Thread { pick: Some(chosen) }) = w.thing(item.thing)?.map(|it| it.kind) {
                    said.pick = Some(chosen);
                }
                here(&agent_is_here, &found(said.pick.clone())?)?;
            }
            return send_again(w, item);
        }
        Act::SendNow { item } => {
            let item = found(w.item(*item)?)?;
            let Body::Said(said) = &item.body else { return refuse(NoCode::Invalid, "This isn't a message.") };
            // Its program may have it and not have read it: a command runs that takes long.
            let there = said.sent == Sent::Starting && item.stands.is_some() && !matches!(said.by, Who::Agent(_));
            if said.sent != Sent::Waiting && !there {
                return refuse(NoCode::Late, "This message is no longer queued.");
            }
            decisions::sent_by_hand(w, item.id)?;
            waiting::sent_now(w, &item)?;
            return Ok(Some((item.thing, Order::Now(turn::Attempt::of(&item)))));
        }
        Act::Switch { thing, pick } => {
            here(&agent_is_here, pick)?;
            return turn::hands_over(w, *thing, pick);
        }
        Act::Stop { thing } => {
            let mut row = thing_of(w, *thing)?;
            if !row.busy() {
                if row.waits() && matches!(by, Who::Person(_)) {
                    return refuse(NoCode::Forbidden, crate::rooms::NOT_THEIRS);
                }
                // Its turn is over, and what it waits for ends.
                let all = crate::commands::left(w, *thing)?;
                // What it does not wait for any more is not a guest's to end either.
                if all.is_empty() || matches!(by, Who::Person(_)) {
                    let still = "Nova can't stop what's still running here.";
                    return refuse(NoCode::Late, if row.waits() { still } else { "Nothing is running here." });
                }
                all.iter().try_for_each(|id| crate::commands::stop(w, *id, true))?;
                return Ok(Some((*thing, Order::Ends(all))));
            }
            again::stopped(w, *thing)?;
            turn::nobody_goes_on(w, *thing)?;
            if row.waits || w.turn(*thing)?.is_none() {
                crate::commands::cancel_for(w, *thing, crate::commands::STOPPED)?;
            }
            // Nobody has begun, and nobody will.
            if row.waits {
                crate::turn::never_sent(w, *thing, &nova_model::Why::Stopped)?;
                return Ok(None);
            }
            if w.turn(*thing)?.is_none() {
                if row.from.is_some() {
                    tools::stop_recovery(w, *thing)?;
                }
                tools::let_go(w, *thing)?;
                plans::stop(w, *thing)?;
                // It never had a turn, its program only starts. That it was stopped is its end, as of one that waits its turn.
                if row.from.is_some() && tools::latest_end(w, *thing)?.is_none() {
                    turn::never_sent(w, *thing, &nova_model::Why::Stopped)?;
                }
                // No turn will end to withdraw the queue. A later message gets its own chance.
                let open = w.unfinished(*thing)?;
                // A command that it left ends by itself, with or without it.
                let mut rest = open.iter().all(|it| matches!(&it.body, Body::Call(call) if call.behind));
                for item in open {
                    if matches!(&item.body, Body::Said(said) if said.sent == Sent::Waiting) {
                        // A retry can still point at the previous attempt's end.
                        withdraw(w, &row, item, None)?;
                        rest = true;
                    }
                }
                if rest {
                    rests(w, *thing)?;
                    tools::says_no_more(w, *thing, "was stopped by the person")?;
                }
                return Ok(Some((*thing, Order::Stop)));
            }
            turn::stops(w, *thing)?;
            // A late answer would otherwise look like a new message after Stop.
            for wait in w.waits_of(*thing)? {
                if wait.upon.is_some() {
                    w.end_wait(wait.id)?;
                }
            }
            row.line = "Stopping".into();
            w.put_thing(row)?;
            return Ok(Some((*thing, Order::Stop)));
        }
        Act::StopCall { thing, call } => {
            let item = found(w.item_in(*thing, *call)?)?;
            let Body::Call(it) = &item.body else { return refuse(NoCode::Invalid, "This isn't a command.") };
            if it.state != CallState::Running {
                return refuse(NoCode::Late, "It has already ended.");
            }
            if !it.behind && !matches!(it.tool, Tool::Run | Tool::Agent) {
                return refuse(NoCode::Invalid, "This isn't a command.");
            }
            if thing_of(w, *thing)?.inside {
                return refuse(NoCode::Invalid, "A helper is running this command. Stop the helper instead.");
            }
            crate::commands::stop(w, call.0, true)?;
            return Ok(Some((*thing, Order::StopCall(*call))));
        }
        Act::Job { thing, .. } | Act::KeepJob { thing, .. } => {
            thing_of(w, *thing)?;
        }
        Act::End { thing } => {
            if !thing_of(w, *thing)?.busy() {
                return refuse(NoCode::Late, "Nothing is running here.");
            }
            crate::commands::cancel_for(w, *thing, crate::commands::STOPPED)?;
            return Ok(Some((*thing, Order::End)));
        }
        // It is one of these two by now.
        Act::Halt { .. } => return refuse(NoCode::Invalid, "Nova can't tell what to stop."),
        Act::Shorten { thing } => {
            let it = thing_of(w, *thing)?;
            if it.busy() {
                return refuse(NoCode::Late, "You can compact memory when the agent is done.");
            }
            if it.fill.is_none() {
                return refuse(NoCode::Late, "There's no memory to compact yet.");
            }
            turn::shortens(w, *thing)?;
            return Ok(Some((*thing, Order::Shorten)));
        }
        Act::Copy { thing, take } => copies::wants(w, *thing, take.then_some(Who::Me))?,
        Act::Goal { ask, command, turns, share } => {
            goals::begins(w, *ask, command, *turns, *share)?;
            let begin = Act::Answer { ask: *ask, answer: Answer::Picked(vec![0]) };
            return perform(w, &begin, by, nova, there, agent_is_here);
        }
        Act::Disallow { thing } => {
            thing_of(w, *thing)?;
            turn::disallow(w, *thing)?;
            return Ok(Some((*thing, Order::Disallow)));
        }
        Act::Answer { ask, answer } => {
            // A question's item has the question's own id: an answer finds that one or none.
            let Some(mut item) = w.item(ItemId(ask.0))? else { return refuse(NoCode::Late, OVER) };
            // A run-scoped question cannot reach an agent whose turn has ended or is already stopping.
            if let Some(run) = item.run
                && (w.turn(item.thing)?.is_none_or(|t| t.run != run)
                    || turn::stop_boundary(w, run)?.is_some_and(|last| item.n <= last))
            {
                return refuse(NoCode::Late, OVER);
            }
            let Body::Ask(asked) = &mut item.body else { return refuse(NoCode::Late, OVER) };
            if asked.state != AskState::Open {
                return refuse(NoCode::Late, OVER);
            }
            let long = matches!(answer, Answer::Words(words) if words.len() > LONG);
            // Their own press at the page of that agent, which says less than any answer in the talk.
            let just_this = asked.text == nova_model::SIGN_INS
                && *answer == Answer::Words(nova_model::JUST_THIS.into())
                && by == Who::Me;
            if long || !just_this && !answer.fits(&asked.kind) {
                return refuse(NoCode::Invalid, "This doesn't answer the question.");
            }
            if asked.wants == nova_model::Wants::Sessions && matches!(answer, Answer::Picked(it) if it[..] == [0]) {
                bring::some_came(w, ItemId(ask.0))?;
            }
            // Where none for always was offered, it is one for once.
            let answer = match (&asked.kind, answer) {
                (AskKind::Permission { always: false, .. }, Answer::AllowAlways) => &Answer::Allow,
                _ => answer,
            };
            // It moves the owner's own mouse, or says what they did themselves.
            if (asked.needs.is_some() || asked.wants == nova_model::Wants::SignsIn) && by != Who::Me {
                return refuse(NoCode::Forbidden, "Only the person at this computer can answer that.");
            }
            asked.state = AskState::Answered(answer.clone());
            if asked.needs.is_some() {
                let thing = item.thing;
                w.put_item(item)?;
                windows::goes_on(w, thing)?;
                return Ok(None);
            }
            let refused = *answer == Answer::Deny && matches!(asked.kind, AskKind::Permission { .. });
            if let AskKind::Permission { tool, target, .. } = &asked.kind
                && refused
            {
                never_ran(w, item.thing, tool, target)?;
            }
            if let (Answer::AllowAlways, AskKind::Permission { tool, target, .. }) = (answer, &asked.kind) {
                turn::allow(w, item.thing, tool, target, asked.wants)?;
            }
            let own = item.run.is_none().then(|| asked.clone());
            let thing = item.thing;
            w.put_item(item)?;
            let said = match own {
                Some(own) => tools::answered(w, thing, ItemId(ask.0), &own, answer, by)?,
                None => None,
            };
            if !w.unfinished(thing)?.iter().any(|i| matches!(i.body, Body::Ask(_))) {
                w.change_thing(thing, |it| it.mark = Mark::Working { work: Work::Think })?;
            }
            // Nobody sits there who could think of something else with it, so a no is the end.
            if refused && routines::alone(w, thing)? {
                turn::stops(w, thing)?;
                return Ok(Some((thing, Order::Stop)));
            }
            return Ok(said.or(Some((thing, Order::Answer(*ask, answer.clone())))));
        }
        Act::Decide { decision, choice, asked } => {
            let choice = decisions::decide(w, *decision, choice, *asked)?;
            let goes_on = w.decision(*decision)?.and_then(|it| tools::go_on(&it, choice));
            if let Some(item) = goes_on.map_or(Ok(None), |item| w.item(item))?
                && matches!(&item.body, Body::Said(said) if said.sent == Sent::NotSent)
            {
                return send_again(w, item);
            }
        }
        Act::Undo { decision } => return decisions::undo(w, *decision),
        Act::Room(it) => rooms::perform(w, it, nova)?,
        Act::Control(it) => return decisions::control(w, it),
        Act::Routine(it) => return routines::perform(w, it, nova),
        Act::Server(it) => return servers::perform(w, it),
        Act::SwitchSkill { workspace, skill, on } => {
            if !crate::skills::valid(skill) {
                return refuse(NoCode::Invalid, "Choose a skill from the list.");
            }
            let mut project = found(w.workspace(*workspace)?)?;
            if project.switch_skill(skill, *on) {
                crate::skills::changed(w, *workspace)?;
                w.put_workspace(project)?;
            }
        }
        Act::Waiting { thing, does } => return waiting::perform(w, *thing, does),
        Act::Plan(it) => return plans::perform(w, it, agent_is_here),
        Act::Draft(it) => {
            drafts::perform(w, it)?;
            // Typed before that window heard that the session went.
            if !it.text.trim().is_empty() {
                unused::comes_back(w, nova, it.thing, None)?;
            }
        }
        Act::Remember { id, text, at, .. } if [ROLE, WANTS].contains(id) => own::write(w, *id, text, *at)?,
        Act::Remember { id, text, folder, at } => {
            let before = match w.row(id.0)? {
                None => None,
                Some(Row::Memory(memory)) => Some(memory),
                Some(_) => return refuse(NoCode::Clash, "This already exists."),
            };
            let (text, folder) = (memory::sentence(text)?, folder.as_deref().map(memory::folder));
            let it = match before {
                // Check before an approval can remove another sentence or start a comparison.
                Some(before) if !before.accepts(*at, &text) => return Ok(None),
                Some(before) => {
                    // It waited for this press, and so did what it does to another one.
                    let old =
                        if let Came::Outside { instead: Some(old), .. } = before.came { w.memory(old)? } else { None };
                    let it = Memory { text, folder, came: Came::Here, over: None, ..before };
                    if let Some(old) = old { decisions::over(w, it, &old)? } else { it }
                }
                None => Memory::new(*id, text, folder, None, at.unwrap_or(w.now)),
            };
            decisions::keeps_at(w, it, *at)?;
        }
        Act::Forget { id, at } => {
            let there = w.memory(*id)?.is_some();
            memory::leaves(w, *id)?;
            if there {
                w.delete_memory_at(*id, *at)?;
            }
            // One that is gone already can still stand in the moment in which it went.
            if w.memory(*id)?.is_none() && !w.unsays_memory(*id)? && !there {
                w.delete_memory_at(*id, *at)?;
            }
        }
        Act::TakeBackMoment { moment, line, again: false } => {
            // The person wants both, so nobody holds one against the other again.
            for (one, other) in w.take_back_moment(*moment, *line)? {
                decisions::stay(w, &one, &other)?;
            }
        }
        Act::TakeBackMoment { moment, line, again: true } => w.moment_again(*moment, *line)?,
        Act::Know(it) => decisions::knows(w, (**it).clone())?,
        Act::Recall(it) => {
            if w.memory(it.id)?.is_none() {
                decisions::both(w, it)?;
                // One for everything was never gone when only a project had it otherwise.
                let there = w.memories()?.into_iter().find(|one| one.text == it.text && one.folder == it.folder);
                decisions::back(w, it, there.as_ref().map_or(it.id, |one| one.id))?;
                if there.is_none() {
                    decisions::keeps(w, Memory { text: memory::sentence(&it.text)?, ..(**it).clone() })?;
                }
            }
        }
        // See `batches::press`, `Host::act`, `Host::do_door` and `Host::do_changes`.
        Act::Unknown(_)
        | Act::Batch { .. }
        | Act::Door(_)
        | Act::Changes(_)
        | Act::AddSkill { .. }
        | Act::RemoveSkill { .. }
        | Act::BringSkill { .. }
        | Act::Bring { .. }
        | Act::GoOn { .. }
        | Act::GoElsewhere { .. }
        | Act::SignOuts(_)
        | Act::Fork { .. }
        | Act::InCopy { .. }
        | Act::StartNow { .. } => return refuse(NoCode::Invalid, OLD),
    }
    Ok(None)
}

/// Where the words go, when they can be said there.
pub fn fits(w: &Write, thing: ThingId, item: ItemId, text: &str, files: &[String]) -> Result<Thing> {
    let to = thing_of(w, thing)?;
    if to.inside {
        let words = "You can't message this helper directly. Message the session that started it.";
        return refuse(NoCode::Invalid, words);
    }
    if w.item(item)?.is_some() {
        return refuse(NoCode::Clash, "This message was already sent.");
    }
    if let Some(why) = tools::relay::is_over(w, thing)?.or(bring::only_reads(w, thing)?) {
        return refuse(NoCode::Late, why);
    }
    if text.trim().is_empty() && files.is_empty() {
        return refuse(NoCode::Invalid, "Nothing to send.");
    }
    if text.len() + words::files_size(files) > LONG {
        return refuse(NoCode::Invalid, "This message is too long. Put it in a file and attach that.");
    }
    Ok(to)
}

/// Nova wrote these words in the person's name. They cannot settle a draft replayed later.
pub fn generated(
    w: &mut Write,
    thing: ThingId,
    item: ItemId,
    text: &str,
    how: How,
    agent_is_here: impl Fn(&str) -> bool,
) -> Result<Then> {
    passed_on(w, thing, item, text, Some(0), how, agent_is_here)
}

/// The same of a step of a plan that was tried so often before.
pub fn tried(
    w: &mut Write,
    thing: ThingId,
    item: ItemId,
    text: &str,
    times: usize,
    how: How,
    agent_is_here: impl Fn(&str) -> bool,
) -> Result<Then> {
    passed_on(w, thing, item, text, Some(times as u32), how, agent_is_here)
}

/// Nova brings these words in the person's name. Nothing in `by_nova`: they are the person's own, from somewhere else.
pub fn passed_on(
    w: &mut Write,
    thing: ThingId,
    item: ItemId,
    text: &str,
    by_nova: Option<u32>,
    how: How,
    agent_is_here: impl Fn(&str) -> bool,
) -> Result<Then> {
    w.keep_draft_for(item)?;
    let files: Vec<_> = by_nova.map(|times| format!("{BY_NOVA}{times}")).into_iter().collect();
    say(w, thing, item, text, &files, None, Who::Me, how, agent_is_here)
}

/// Queue a follow-up from work already running in this thread.
pub fn next(w: &mut Write, thing: ThingId, item: ItemId, text: &str, by: Who) -> Result<Then> {
    say(w, thing, item, text, &[], None, by, How::Next, |_| true)
}

/// Words to a thread, from a person or from an agent.
#[expect(clippy::too_many_arguments, reason = "it is what an `Act::Say` holds, and who says it")]
pub fn say(
    w: &mut Write,
    thing: ThingId,
    item: ItemId,
    text: &str,
    files: &[String],
    pick: Option<Pick>,
    by: Who,
    how: How,
    agent_is_here: impl Fn(&str) -> bool,
) -> Result<Then> {
    let text = &*crate::sources::said(w, &by, thing, text)?;
    let to = fits(w, thing, item, text, files)?;
    if tools::afar::say(w, &to, item, text, files, &by, how)? {
        return Ok(None);
    }
    say_to(w, to, item, text, files, pick, by, how, &[], agent_is_here)
}

#[expect(clippy::too_many_arguments, reason = "it is what an `Act::Say` holds, and who says it")]
pub fn say_to(
    w: &mut Write,
    mut to: Thing,
    item: ItemId,
    text: &str,
    files: &[String],
    pick: Option<Pick>,
    by: Who,
    how: How,
    chosen: &[nova_model::rooms::Chosen],
    agent_is_here: impl Fn(&str) -> bool,
) -> Result<Then> {
    let thing = to.id;
    let (pick, sent) = match &mut to.kind {
        Kind::Thread { pick: usual } => {
            let Some(pick) = pick.or_else(|| usual.clone()) else {
                return refuse(NoCode::Invalid, "Choose a model first.");
            };
            here(&agent_is_here, &pick)?;
            *usual = Some(pick.clone());
            (Some(pick), Sent::Waiting)
        }
        Kind::Room => (None, Sent::Taken),
        _ => return refuse(NoCode::Invalid, "You can't send messages here."),
    };
    if to.name == words::NEW || fork::is_fresh(&to) && !w.renamed(thing)? {
        to.called_after(text, files);
    }
    if let Some(it) = &mut to.forked {
        it.fresh = false;
    }
    to.settled = false;
    to.touched = w.now;
    let runs = sent == Sent::Waiting;
    let held = to.waits && to.limit.is_some() && matches!(by, Who::Me | Who::Person(_));
    if runs {
        if matches!(by, Who::Agent(_)) {
            tools::sharing(w, &to)?;
        }
        starting(&mut to);
        crate::commands::defer(w, thing, false)?;
    }
    w.put_thing(to)?;
    if by == Who::Me {
        tools::person(w, thing)?;
        tools::names_it(w, thing, files)?;
        decisions::learn::hears(w, thing, text)?;
    }
    // What came into the Inbox can lie beside the words, too.
    foreign::hears(w, thing, &by, &format!("{text}{}", tools::along(files)))?;
    let mut added = w.add(
        thing,
        item,
        None,
        Body::Said(Said {
            by,
            text: text.into(),
            files: files.into(),
            pick: pick.clone(),
            sent,
            answers: vec![],
            left_out: false,
            chosen: chosen.into(),
        }),
    )?;
    if !runs {
        return Ok(None);
    }
    // What waits for the plan of one goes with the one that is chosen now.
    if held && let Some(pick) = &pick {
        turn::waits_for(w, thing, pick)?;
    }
    if how.is_next() {
        added.stands = Some(added.n);
        w.put_item(added.clone())?;
    }
    rooms::asks(w, thing, false)?;
    decisions::helped(w, thing)?;
    let order = match how {
        How::Now | How::KeepDraftNow => Order::Steer(turn::Attempt::of(&added)),
        How::Next | How::KeepDraftNext => Order::Look,
    };
    Ok(Some((thing, order)))
}

fn found<T>(it: Option<T>) -> Result<T> {
    it.map_or_else(|| refuse(NoCode::Missing, "This no longer exists."), Ok)
}

fn free(row: Option<Row>) -> Result<()> {
    if row.is_some() { refuse(NoCode::Clash, "This already exists.") } else { Ok(()) }
}

fn named(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() { refuse(NoCode::Invalid, "Enter a name.") } else { Ok(words::clip(name, NAME)) }
}

fn here(is: &impl Fn(&str) -> bool, pick: &Pick) -> Result<()> {
    if !is(&pick.agent) {
        let words = nova_model::gone(&pick.agent).map(nova_model::no_longer);
        return refuse(NoCode::Invalid, words.unwrap_or_else(|| "This agent isn't installed on this computer.".into()));
    }
    if [&pick.model, &pick.effort].into_iter().flatten().any(|name| name.len() > NAME) {
        return refuse(NoCode::Invalid, "This model name is too long.");
    }
    Ok(())
}

fn thing_of(w: &Write, id: ThingId) -> Result<Thing> {
    match w.row(id.0)? {
        Some(Row::Thing(thing)) => Ok(thing),
        Some(Row::Unknown(_)) => refuse(NoCode::Failed, NEWER),
        _ => refuse(NoCode::Missing, "This no longer exists."),
    }
}

/// A message that waits goes to nobody. `run`: the last that had it.
pub fn withdraw(w: &mut Write, row: &Thing, mut item: Item, run: Option<RunId>) -> Result<()> {
    if let Body::Said(said) = &mut item.body {
        said.sent = Sent::NotSent;
        if matches!(said.by, Who::Agent(_)) {
            tools::withdrawn(w, row, item.id)?;
        }
    }
    item.run = run;
    w.put_item(item)?;
    rooms::asks(w, row.id, true)
}

/// The person sends a message again, also one between agents.
pub fn send_again(w: &mut Write, mut item: Item) -> Result<Then> {
    decisions::sent_by_hand(w, item.id)?;
    plans::resend(w, item.thing, item.id)?;
    if let Body::Said(said) = &mut item.body {
        said.sent = Sent::Waiting;
    }
    let (thing, n) = (item.thing, item.n);
    w.put_item(item)?;
    rooms::asks_again(w, thing, n)?;
    tools::person(w, thing)?;
    goes_on(w, thing)?;
    Ok(Some((thing, Order::Look)))
}

/// The step that asked whether it may stands there as one that runs.
fn never_ran(w: &mut Write, thing: ThingId, tool: &Tool, target: &str) -> Result<()> {
    for mut item in w.unfinished(thing)? {
        if let Body::Call(call) = &mut item.body
            && (&call.tool, &*call.target) == (tool, target)
        {
            call.state = CallState::Refused;
            w.put_item(item)?;
            break;
        }
    }
    Ok(())
}

/// A message waits. If nothing runs, it is about to.
pub fn goes_on(w: &mut Write, thing: ThingId) -> Result<()> {
    decisions::helped(w, thing)?;
    crate::commands::defer(w, thing, false)?;
    let mut thing = thing_of(w, thing)?;
    starting(&mut thing);
    thing.settled = false;
    thing.touched = w.now;
    w.put_thing(thing)
}

/// Says no when the work that whoever pressed Stop saw is over.
fn meant(w: &mut Write, thing: ThingId, task: u32, now: bool, with: &[ItemId]) -> Result<()> {
    let row = thing_of(w, thing)?;
    if row.busy() {
        // One that works elsewhere began with a message, and that computer has not said so yet. What became of those that were
        // taken back is known only there.
        let there = row.on.is_some() && (row.task.checked_add(1) == Some(task) || !with.is_empty());
        let its = row.task == task || there || is_at(w, thing, with)?;
        return if its { Ok(()) } else { refuse(NoCode::Late, nova_model::HAD_ENDED_GOES_ON) };
    }
    // Its turn is over, and a Stop is also for what it waits for.
    let waits = row.task == task && !now && !(row.commands.is_empty() && crate::commands::left(w, thing)?.is_empty());
    if waits { Ok(()) } else { refuse(NoCode::Late, nova_model::HAD_ENDED) }
}

/// Whether the turn that runs here has one of these messages.
pub fn is_at(w: &Write, thing: ThingId, with: &[ItemId]) -> Result<bool> {
    let Some(turn) = w.turn(thing)?.filter(|_| !with.is_empty()) else { return Ok(false) };
    for item in with {
        if w.item(waiting::now(w, thing, *item)?)?.is_some_and(|it| it.thing == thing && it.run == Some(turn.run)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What `goes` does here goes on with the same work by itself, so a Stop that was pressed before is for that too.
pub fn by_itself<T>(w: &mut Write, thing: ThingId, goes: impl FnOnce(&mut Write) -> Result<T>) -> Result<T> {
    let task = w.thing(thing)?.map(|it| it.task);
    let out = goes(w)?;
    w.change_thing(thing, |it| it.task = task.unwrap_or(it.task))?;
    Ok(out)
}

pub fn starting(thing: &mut Thing) {
    if !thing.busy() {
        thing.mark = Mark::Working { work: Work::Think };
        thing.line = words::STARTING.into();
    }
    // Its copy is gone, so it is back in the project.
    if thing.goal.as_ref().is_some_and(Goal::over) && thing.copy.as_ref().is_none_or(|copy| !copy.counts()) {
        (thing.goal, thing.copy) = (None, None);
    }
}

/// Nothing waits any more: back to what came of the last turn.
pub fn rests(w: &mut Write, id: ThingId) -> Result<()> {
    let mut thing = thing_of(w, id)?;
    thing.waits = false;
    let last = w.newest(id, 0, 100)?.into_iter().find_map(|i| match i.body {
        Body::Ended(ended) => Some((i.run, ended)),
        _ => None,
    });
    thing.limit = last.as_ref().and_then(|(_, ended)| words::limit(&ended.why));
    (thing.mark, thing.line) = match last {
        Some((run, ended)) => words::came_of(w, id, run, &ended)?,
        None => (Mark::Idle, String::new()),
    };
    if thing.mark == Mark::Fresh {
        thing.mark = Mark::Seen;
    }
    if thing.mark == Mark::Seen && thing.goal.as_ref().is_some_and(|goal| goal.is == Stage::Stopped) {
        thing.line = STOPPED.into();
    }
    if let Some(waits) = tools::waiting(w, id)? {
        (thing.mark, thing.line) = waits;
    }
    w.put_thing(thing)
}

#[test]
fn a_message_without_paths_does_not_queue_behind_disk_work() {
    let runtime = tokio::runtime::Builder::new_current_thread().max_blocking_threads(1).build().expect("runtime");
    runtime.block_on(async {
        let (release, wait) = tokio::sync::oneshot::channel::<()>();
        let busy = spawn_blocking(move || wait.blocking_recv());
        let message = |files| Act::Say {
            thing: ThingId::new(),
            item: ItemId::new(),
            text: "hello".into(),
            files,
            pick: None,
            how: How::Next,
            chosen: vec![],
            by_hand: vec![],
        };
        let immediate = async |act: Act| {
            tokio::select! {
                biased;
                there = there(&act) => Some(there),
                () = std::future::ready(()) => None,
            }
        };
        let dir = tempfile::tempdir().expect("folder");
        let missing = message(vec![dir.path().join("missing").display().to_string()]);
        assert_eq!(immediate(missing.clone()).await, None);
        let text = immediate(message(vec![])).await;
        let named = immediate(message(vec![format!("{NAMED}note")])).await;
        release.send(()).expect("release");
        busy.await.expect("worker").expect("released");
        assert!(!there(&missing).await);
        assert_eq!((text, named), (Some(true), Some(true)));
    });
}
