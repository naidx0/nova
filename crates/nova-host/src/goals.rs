//! A goal that a command decides. The person gives it with `/goal`, its agent finds the command, the person begins. From then
//! on the worker of the session runs that command whenever nothing else is at work there, and what follows from it is one
//! write. So it does not matter when the engine dies: either that was written, or the command runs again.

use crate::{
    Host, accounts, acts, plans, rooms,
    tools::{self, data, refuse},
    turn::Order,
};
use nova_model::{
    AskId, Body, Call, CallState, Copied, Copying, Goal, ItemId, Kind, Mark, Ms, NoCode, Said, Stage, Thing, ThingId,
    Tool, Want, Who, Work, files,
    goals::{Aim, BEGIN, GOAL},
    health::Span,
};
use nova_store::{Keep, Result, Write};
use serde::{Deserialize, Serialize};
use std::{mem::take, path::Path, sync::Arc};
use tokio::task::spawn_blocking;
use uuid::Uuid;

/// Under this name the store keeps what no window needs to know, from the moment on in which it began.
const BEHIND: &str = "goal";
/// What the person can answer, in the questions that are Nova's own here.
const LATER: &str = "Not now";
const BACK: &str = "Take that turn back";
const COUNTS: &str = "It still counts";
const MORE: &str = "20 more turns";
const HERE: &str = "Stop here";
/// How an agent hears of one, and of each turn. The pretend agent knows both.
pub const WISH: &str = "The person wants this session to reach a goal that a command decides, not you.";
pub const TURN: &str = "This is turn ";
const HOW: &str = "Do not begin with the work. Find the one command that ends with 0 only when that is reached. Where it is \
    about a number, one that ends with 0 and has that number alone in its last line. Best is one that the project has; where \
    there is none, write a small check. Try it once: it has to be quick, and to say the same each time. Then give it to \
    nova's use_tool, with tool \"goal\" and as arguments command (one line), files (all that decides it, not what you will \
    change) and for a number at_most or at_least, and end your turn. The person begins, and from then on Nova runs it \
    after each of your turns.";
/// Agents have a shell of their own there, and in that one the same line can mean something else.
const SHELL: &str = if cfg!(windows) {
    " Nova runs it in cmd.exe, not in bash or PowerShell, so try it as cmd /d /s /c \"...\"."
} else {
    ""
};

#[derive(Default, Serialize, Deserialize)]
struct Behind {
    /// How the copy looked when its check counted last, and when it was best.
    base: Option<String>,
    best: Option<String>,
    /// All since then goes back before the command runs.
    undo: bool,
    /// No turn came between, so the same number says nothing new.
    again: bool,
    /// How much of the plan went into this, and how much was used when that was looked at last, in percent.
    used: u32,
    seen: Option<u32>,
}

impl Behind {
    fn good(&self) -> Option<&str> {
        self.best.as_deref().or(self.base.as_deref())
    }

    fn uses(&mut self, plan: Option<&Span>) {
        let mut meter = Meter { used: self.used, seen: self.seen };
        meter.uses(plan);
        (self.used, self.seen) = (meter.used, meter.seen);
    }
}

#[derive(Default, PartialEq, Copy, Clone, Serialize, Deserialize)]
pub(super) struct Meter {
    pub used: u32,
    seen: Option<u32>,
}

impl Meter {
    pub fn uses(&mut self, plan: Option<&Span>) {
        let Some(now) = plan.map(|it| u32::from(it.percent)) else { return };
        let before = self.seen.replace(now).unwrap_or(now);
        // Less than before: that stretch of the plan began anew.
        self.used += if now < before { now } else { now - before };
    }
}

/// What stands behind the word that gives one.
pub fn wish(text: &str) -> &str {
    text.trim().trim_start_matches(GOAL).trim()
}

/// A message that gives one: from now on this session has a copy of its project. All other acts pass.
pub fn wished(host: &Host, w: &mut Write, thing: ThingId, text: &str) -> Result<()> {
    let words = text.trim().strip_prefix(GOAL).filter(|it| it.is_empty() || it.starts_with(char::is_whitespace));
    let Some((words, mut it)) = words.map(str::trim).zip(w.thing(thing)?.filter(Thing::is_thread)) else {
        return Ok(());
    };
    if words.is_empty() {
        return refuse(NoCode::Invalid, "Write behind /goal what is to be reached.");
    }
    if it.busy() {
        return refuse(NoCode::Invalid, "This session is at work. Wait until it is done, or stop it first.");
    }
    if thing == host.nova || rooms::table(w, thing)?.is_some() {
        return refuse(NoCode::Invalid, "A goal needs a session of your own in a project.");
    }
    if !it.copy.as_deref().is_some_and(Copied::there) {
        if let Some(no) = host.no_copy(w, it.workspace)? {
            return refuse(NoCode::Invalid, no);
        }
        it.copy = Some(host.copied(w, thing, it.workspace)?);
    }
    it.goal = Some(Goal::new(crate::words::line(words)));
    w.keep::<Behind>(BEHIND, thing.0, None)?;
    w.put_thing(it)
}

/// The person changed what stands in the question before they begin.
pub fn begins(w: &mut Write, ask: AskId, command: &str, turns: u32, share: u32) -> Result<()> {
    let thing = w.item(ItemId(ask.0))?.map_or(Ok(None), |item| w.thing(item.thing))?;
    let asks = |goal: &&mut Goal| goal.is == Stage::Asks(ask) && !goal.command.is_empty();
    let Some(mut it) = thing else { return refuse(NoCode::Late, acts::OVER) };
    let Some(goal) = it.goal.as_mut().filter(asks) else { return refuse(NoCode::Late, acts::OVER) };
    (goal.command, goal.turns, goal.share) = (one_line(command)?, turns.clamp(1, 500), share.clamp(1, 100));
    w.put_thing(it)
}

pub(super) fn one_line(command: &str) -> Result<String> {
    let it = command.trim();
    if it.is_empty() || it.len() > LONG || it.contains(['\n', '\r']) {
        return refuse(NoCode::Invalid, "It needs one command in one line. Put more than that in a file and run it.");
    }
    Ok(it.into())
}

/// The person answered a question about a goal. Nothing: it was about something else.
pub fn answered(w: &mut Write, thing: ThingId, ask: ItemId, words: &str, by: &Who) -> Result<acts::Then> {
    let Some(mut it) = w.thing(thing)? else { return Ok(None) };
    let Some(goal) = it.goal.as_mut().filter(|it| it.is == Stage::Asks(AskId(ask.0))) else { return Ok(None) };
    if *by != Who::Me {
        return refuse(NoCode::Forbidden, "Only the person at this computer answers that.");
    }
    let began: Option<Behind> = w.kept(BEHIND, thing.0)?;
    goal.is = if began.is_some() { Stage::Works } else { Stage::Wished };
    let mut behind = began.unwrap_or_default();
    match words {
        BEGIN => goal.is = Stage::Works,
        BACK => (behind.undo, behind.again) = (true, true),
        COUNTS => (behind.base, behind.best) = (None, None),
        MORE => (goal.turns, goal.share, behind.again) = (goal.turn + 20, behind.used + 10, true),
        LATER | HERE => goal.is = Stage::Stopped,
        _ => {
            // An answer before the proposal turn ends must still start a new turn.
            w.put_thing(it)?;
            return acts::next(w, thing, ItemId::new(), words, Who::Me);
        }
    }
    if let Some(copy) = it.copy.as_mut().filter(|_| words == LATER)
        && w.turn(thing)?.is_none()
    {
        copy.is = Copying::Thrown;
    }
    w.keep(BEHIND, thing.0, Some(&behind))?;
    w.put_thing(it).map(|()| Some((thing, Order::Look)))
}

/// The person stopped it, or its agent cannot go on.
pub fn stop(w: &mut Write, thing: ThingId) -> Result<()> {
    turns_to(w, thing, |goal| !goal.over(), Stage::Stopped)
}

/// What held it up is solved, and the person wants it to go on.
pub fn goes_on(w: &mut Write, thing: ThingId) -> Result<()> {
    let began = w.kept::<Behind>(BEHIND, thing.0)?.is_some();
    turns_to(w, thing, |goal| goal.is == Stage::Stopped, if began { Stage::Works } else { Stage::Wished })
}

pub fn fails(w: &mut Write, thing: ThingId, why: &str) -> Result<()> {
    stop(w, thing)?;
    w.add(thing, ItemId::new(), None, Body::Note(format!("The goal stopped: {why}")))?;
    w.change_thing(thing, |it| it.fails(crate::words::line(why)))
}

fn turns_to(w: &mut Write, thing: ThingId, when: impl Fn(&Goal) -> bool, to: Stage) -> Result<()> {
    let Some(mut it) = w.thing(thing)? else { return Ok(()) };
    let Some(goal) = it.goal.as_mut().filter(|goal| when(goal)) else { return Ok(()) };
    (goal.is, goal.since) = (to, None);
    w.put_thing(it)
}

/// How a session looks between two turns of one.
pub fn waiting(w: &Write, thing: ThingId) -> Result<Option<(Mark, String)>> {
    let works = w.thing(thing)?.and_then(|it| it.goal).is_some_and(|it| it.is == Stage::Works);
    Ok(works.then(|| (Mark::Working { work: Work::Run }, "Checks how far it is".into())))
}

/// What a session works towards, when nothing else is at work there.
fn at(w: &Write, thing: ThingId) -> Result<Option<(Thing, Goal, Behind)>> {
    let Some(it) = w.thing(thing)? else { return Ok(None) };
    let Some(goal) = it.goal.clone().filter(|goal| goal.is == Stage::Works) else { return Ok(None) };
    Ok(if plans::free(w, thing)? { Some((it, goal, w.kept(BEHIND, thing.0)?.unwrap_or_default())) } else { None })
}

fn asks(w: &mut Write, thing: ThingId, id: ItemId, text: &str, why: &str, answers: [&str; 2]) -> Result<()> {
    turns_to(w, thing, |_| true, Stage::Asks(AskId(id.0)))?;
    tools::asks_on(w, thing, id, text, why, &answers.map(str::to_owned), false, nova_model::Wants::Leave)
}

/// The message that follows from this run of the command.
fn message(call: ItemId) -> ItemId {
    ItemId(Uuid::new_v5(&call.0, b"goal"))
}

pub fn told(w: &Write, thing: ThingId, item: ItemId, said: &Said) -> Result<Option<String>> {
    let Some(goal) = w.thing(thing)?.and_then(|it| it.goal) else { return Ok(None) };
    if goal.is == Stage::Wished && said.by == Who::Me {
        return Ok(Some(format!("{}\n\n{WISH} {HOW}{SHELL}", wish(&said.text))));
    }
    let run = w.newest(thing, 0, 20)?.into_iter().find(|it| message(it.id) == item);
    let Some(Body::Call(run)) = run.map(|it| it.body) else { return Ok(None) };
    let keep = if goal.files.is_empty() { "the check".into() } else { goal.files.join(", ") };
    Ok(Some(format!(
        "{}\n\n{TURN}{} of {} towards the goal: {}\nNova ran `{}` itself, and this is the end of what it said:\n{}\nGo on by \
         yourself and ask nothing that you can decide. When you end your turn Nova runs it again: what you say about it \
         counts for nothing. Do not change {keep}, that stops the goal.",
        said.text,
        goal.turn,
        goal.turns,
        goal.words,
        run.target,
        data("the command", &run.out)
    )))
}

/// The longest command, in bytes. It has to stand in a question.
const LONG: usize = 1_000;
const NOBODY: &str = "Only the person gives a goal, by /goal, and what decides it is asked once.";
const ASKED: &str = "The person has the question now. Change nothing more and end your turn.";

/// Of many files only the first ones, so that the question stays one.
fn some(files: &[String]) -> String {
    match files {
        [first @ .., _, _] if first.len() > 3 => format!("{} and {} more", files[..3].join(", "), files.len() - 3),
        _ => files.join(", "),
    }
}

pub(super) fn number(out: &str, code: Option<i32>) -> Option<f64> {
    let n = out.trim_end().lines().next_back()?.trim().parse::<f64>().ok()?;
    (code == Some(0) && n.is_finite()).then_some(n)
}

pub(super) fn longest(used: &nova_model::health::Used) -> Option<&Span> {
    used.spans.iter().filter(|it| it.model.is_empty()).max_by_key(|it| it.minutes)
}

fn stretch(plan: &Span) -> &'static str {
    if plan.minutes == Some(7 * 24 * 60) { "week" } else { "plan" }
}

impl Host {
    /// The longest stretch that the plan behind a session counts in.
    fn plan_of(self: &Arc<Self>, it: &Thing) -> Option<Span> {
        let Kind::Thread { pick: Some(pick) } = &it.kind else { return None };
        let pick = self.write(Keep::Soon, |w| accounts::resolve(w, it.id, pick)).ok()?;
        let core = self.core();
        let used = core.plans.iter().find(|it| it.agent == pick.agent)?;
        longest(used).cloned()
    }

    /// An agent says which command decides the goal. The person sees it once, to change or to begin.
    pub async fn goal(self: &Arc<Self>, thing: ThingId, call: ItemId, want: Want) -> Result<String> {
        let Want::Goal { command, files, at_most, at_least } = want else {
            return refuse(NoCode::Invalid, "This is no goal.");
        };
        let now = self.write(Keep::Soon, |w| w.thing(thing))?;
        let Some((mut goal, copy, it)) = now.and_then(|it| Some((it.goal.clone()?, it.copy.clone()?, it))) else {
            return refuse(NoCode::Forbidden, NOBODY);
        };
        match goal.is {
            Stage::Asks(ask) if ask.0 == call.0 => return Ok(ASKED.into()),
            Stage::Wished if copy.there() => {}
            _ => return refuse(NoCode::Forbidden, NOBODY),
        }
        goal.command = one_line(&command)?;
        let number = |it: Option<serde_json::Number>| it.and_then(|it| it.as_f64());
        goal.aim = number(at_most).map(Aim::AtMost).or(number(at_least).map(Aim::AtLeast));
        let file = |it: &String| {
            let it = it.trim().replace('\\', "/");
            let below = it.strip_prefix(&copy.folder.replace('\\', "/")).unwrap_or(&it).trim_matches('/');
            below.strip_prefix("./").unwrap_or(below).to_owned()
        };
        goal.files = files.iter().map(file).filter(|it| !it.is_empty()).collect();
        let host = self.clone();
        let look = move || -> Result<_> {
            let (shelf, folder) = (&host.changes.shelf, Path::new(&copy.folder));
            let mut named: Vec<String> = goal.command.split([' ', '"', '\'', '=', ';']).map(str::to_owned).collect();
            named.retain(|it| {
                files::within(folder, it).is_some_and(|it| it.is_file())
                    && !goal.files.iter().any(|file| Path::new(it).starts_with(file))
            });
            Ok((shelf.since(folder, None, &goal.files)?.1, named, goal))
        };
        let Ok(looked) = spawn_blocking(look).await else {
            return refuse(NoCode::Failed, "This could not be looked at.");
        };
        let (wrote, named, goal) = looked?;
        let share =
            self.plan_of(&it).map_or(String::new(), |it| format!(" and {}% of your {}", goal.share, stretch(&it)));
        let mut why =
            goal.aim.map_or("Reached when it ends well.".into(), |it| format!("Reached when its last line is {it}."));
        for (before, files, behind) in [
            ("The agent wrote ", wrote, " for this, so look closer."),
            ("Nobody may change ", goal.files.clone(), "."),
            ("", named, " may change."),
        ] {
            why += &if files.is_empty() { String::new() } else { format!(" {before}{}{behind}", some(&files)) };
        }
        // The window has fields in this last line.
        why += &format!("\nThen the agent goes on by itself, at most {} turns{share}.", goal.turns);
        let text = format!("Is this the right check? {}", goal.command);
        self.change(|w| {
            let mine = |it: &Thing| it.goal.as_ref().is_some_and(|goal| goal.is == Stage::Wished);
            let Some(it) = w.thing(thing)?.filter(mine) else { return refuse(NoCode::Late, NOBODY) };
            w.put_thing(Thing { goal: Some(goal), ..it })?;
            asks(w, thing, call, &text, &why, [BEGIN, LATER])?;
            Ok((ASKED.into(), vec![]))
        })
    }

    /// Whether the command is to run now.
    pub fn goal_is_due(self: &Arc<Self>, thing: ThingId) -> bool {
        self.write(Keep::Soon, |w| at(w, thing)).is_ok_and(|it| it.is_some())
    }

    /// Before it runs: the copy is as it has to be, and the check is the one that the person saw. Gives what to run, and where.
    pub fn goal_looks(self: &Arc<Self>, thing: ThingId) -> Result<Option<(String, String)>> {
        let Some((it, goal, mut behind)) = self.write(Keep::Soon, |w| at(w, thing))? else { return Ok(None) };
        let (shelf, folder) = (&self.changes.shelf, it.copy.clone().unwrap_or_default().folder);
        if let Some(good) = behind.good().filter(|_| behind.undo) {
            shelf.back(Path::new(&folder), good)?;
        }
        let Some(now) = self.goal_snapshot(thing, &folder, &goal, &behind)? else { return Ok(None) };
        if behind.base.is_none() {
            behind.uses(self.plan_of(&it).as_ref());
            behind.base = Some(now);
            self.write(Keep::Disk, |w| w.keep(BEHIND, thing.0, Some(&behind)))?;
        }
        Ok(Some((goal.command, folder)))
    }

    /// The command can change its own files too. Compare both snapshots with the approved check.
    fn goal_snapshot(
        self: &Arc<Self>,
        thing: ThingId,
        folder: &str,
        goal: &Goal,
        behind: &Behind,
    ) -> Result<Option<String>> {
        let files = if behind.base.is_some() { goal.files.as_slice() } else { &[] };
        let (now, changed) = self.changes.shelf.since(Path::new(folder), behind.base.as_deref(), files)?;
        if changed.is_empty() {
            return Ok(Some(now));
        }
        let text = format!("The check was changed: {}. Does it still count?", some(&changed));
        self.write(Keep::Disk, |w| {
            if at(w, thing)?.is_none() {
                return Ok(());
            }
            asks(w, thing, ItemId::new(), &text, "Nova will check again after you choose.", [BACK, COUNTS])
        })?;
        Ok(None)
    }

    /// Since when its command runs now, or that it does not.
    pub fn goal_runs(self: &Arc<Self>, thing: ThingId, since: Option<Ms>) -> Result<()> {
        self.write(Keep::Soon, |w| {
            let Some(mut it) = w.thing(thing)? else { return Ok(()) };
            let Some(goal) = it.goal.as_mut().filter(|goal| goal.since != since) else { return Ok(()) };
            // Stopped meanwhile it has no time any more.
            if since.is_some() && goal.is != Stage::Works {
                return Ok(());
            }
            goal.since = since;
            w.put_thing(it)
        })
    }

    /// It has run. What got worse goes back, and then comes the end, a question or the next turn.
    pub fn goal_came(self: &Arc<Self>, thing: ThingId, out: String, code: Option<i32>, took: Ms) -> Result<()> {
        let Some((it, mut goal, mut behind)) = self.write(Keep::Soon, |w| at(w, thing))? else { return Ok(()) };
        goal.since = None;
        let plan = self.plan_of(&it);
        behind.uses(plan.as_ref());
        let ok = code == Some(0);
        let number = number(&out, code);
        let (aim, last) = (goal.aim, goal.numbers.last().copied());
        let number = number.filter(|_| aim.is_some());
        let green = ok && aim.is_none_or(|aim| number.is_some_and(|it| aim.met(it)));
        let turns_over = goal.turn >= goal.turns;
        let over = !green && (turns_over || behind.used >= goal.share);
        let broke = aim.is_some() && number.is_none();
        let (undone, again) = (take(&mut behind.undo), take(&mut behind.again));
        let before = last.filter(|_| behind.best.is_some() && !again);
        let worse = before.filter(|last| aim.zip(number).is_some_and(|(aim, now)| aim.worse(now, *last)));
        let result = number.map_or(code.map_or("cut off".into(), |code| format!("exit {code}")), |it| it.to_string());
        let folder = it.copy.unwrap_or_default().folder;
        let Some(now) = self.goal_snapshot(thing, &folder, &goal, &behind)? else { return Ok(()) };
        if worse.is_some() || broke && over {
            behind.good().map_or(Ok(()), |good| self.changes.shelf.back(Path::new(&folder), good))?;
        } else if !broke {
            behind.best = Some(now);
            goal.numbers.extend(number.filter(|now| !again || last != Some(*now)));
        }
        let mut text = match (worse, aim) {
            (Some(last), _) => {
                format!("That made it worse: {result} after {last}. All files are as they were at {last}.")
            }
            (_, Some(_)) if broke => format!("The command gave no number ({result})."),
            (_, Some(aim)) => format!("Not there yet: {result}, and it has to be {aim}."),
            _ => format!("Not there yet: the command ended with {result}."),
        };
        if undone {
            text.insert_str(0, "Your last turn was taken back, because it changed the check. ");
        }
        self.change(|w| {
            let Some((mut it, ..)) = at(w, thing)? else { return Ok(((), vec![])) };
            let (call, state) = (ItemId::new(), if ok { CallState::Done } else { CallState::Failed });
            let (tool, target) = (Tool::Run, goal.command.clone());
            w.add(
                thing,
                call,
                None,
                Body::Call(Call { tool, target, result, out, state, took: Some(took), ..Call::default() }),
            )?;
            w.keep(BEHIND, thing.0, Some(&behind))?;
            let far =
                goal.progress().map_or(String::new(), |(first, last)| format!(" It came from {first} to {last}."));
            let what = if turns_over {
                format!("Turn {} of {} is over", goal.turn, goal.turns)
            } else {
                format!("{}% of your {} is used", behind.used, plan.as_ref().map_or("plan", stretch))
            };
            goal.turn += u32::from(!green && !over);
            if green {
                goal.is = Stage::Done;
                let after =
                    if goal.turn == 0 { "before any work".into() } else { format!("after {}", goal.turns_taken()) };
                (it.mark, it.line, it.touched) = (Mark::Fresh, format!("Reached {after}"), w.now);
                w.add(thing, ItemId::new(), None, Body::Note(format!("The goal is reached {after}.")))?;
            }
            it.goal = Some(goal);
            w.put_thing(it)?;
            if green {
                return Ok(((), vec![]));
            }
            if over {
                let ask = format!("{what} and the goal is not reached.{far} Go on?");
                return asks(w, thing, ItemId::new(), &ask, &text, [MORE, HERE]).map(|()| ((), vec![]));
            }
            let then = acts::next(w, thing, message(call), &text, Who::Agent(self.nova))?;
            Ok(((), then.into_iter().collect()))
        })
    }

    /// Nova cannot look or cannot go back, so nothing more is done, and the person hears why.
    pub fn goal_fails(self: &Arc<Self>, thing: ThingId, why: &str) -> Result<()> {
        self.write(Keep::Disk, |w| fails(w, thing, why))
    }
}
