//! One thread owns the score and the finished copy. Its helpers own nothing on each other's disk.
use crate::{
    Host, accounts, acts, goals, health, rooms,
    tools::{self, refuse},
    turn,
    windows::WindowCall,
};
use nova_model::{
    Act, Body, Call, CallState, Copied, Copying, How, ItemId, Kind, Mark, Ms, NoCode, Rights, Sent, Thing, ThingId,
    Tool, Who, Work,
    swarm::{Attempt, Claim, Entry, Lane, Reason, State, Swarm, SwarmGoal},
};
use nova_store::{Chain, Keep, Result, Write, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io, path::Path, sync::Arc, time::Duration};
use tokio::{sync::Notify, task::spawn_blocking, time::sleep};
use uuid::Uuid;

#[cfg(test)]
mod tests;

const RULES: &str = "swarm";
const ENDED: &str = "This swarm is no longer at work.";
const CHANGED: &str = "The check changed. This attempt has no score.";
const LEASE: Ms = 5 * 60_000;
pub const SEAT: &str = "Swarm seat ";
pub const UPDATE: &str = "Swarm update";
pub const RESUME: &str = "Swarm resumed";
const ROUND: &str = "swarm-round";

#[derive(Default, Serialize, Deserialize)]
struct Round {
    progress: bool,
    empty: bool,
    // Item numbers on the parent order simultaneous findings without comparing clocks.
    found: u64,
    seen: u64,
    // Restoring the tree and recording the new base cannot share a transaction.
    #[serde(default)]
    taking: Option<(ItemId, u32)>,
}

pub fn taking(w: &Write, who: ThingId) -> Result<bool> {
    Ok(round(w, who)?.taking.is_some())
}

fn round(w: &Write, id: ThingId) -> Result<Round> {
    Ok(w.kept(ROUND, id.0)?.unwrap_or_default())
}

#[derive(Serialize, Deserialize)]
struct Rules {
    goal: SwarmGoal,
    #[serde(default)]
    started: bool,
    base: String,
    check: String,
    plans: BTreeMap<String, goals::Meter>,
    #[serde(default)]
    limited: bool,
    calls: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Action {
    Read { after: Option<u64> },
    Part { part: String, how: String },
    Claim { claim: String },
    Finding { finding: String },
    Attempt { attempt: bool },
    Take { take: u32 },
}

fn action(value: Value) -> Result<Action> {
    let line = |s: &str, limit| !s.trim().is_empty() && s.len() <= limit && !s.contains(char::is_control);
    let Ok(mut action) = serde_json::from_value::<Action>(value) else {
        return refuse(NoCode::Invalid, "Use one board action at a time. Only Nova gives a score.");
    };
    match &mut action {
        Action::Part { part, how } if line(part, 60) && line(how, 160) => {
            *part = part.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        Action::Claim { claim } if line(claim, 160) => {
            *claim = claim.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        Action::Finding { finding } if line(finding, 200) && finding.contains(|c: char| c.is_ascii_digit()) => {
            *finding = finding.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        Action::Read { .. } | Action::Take { .. } | Action::Attempt { attempt: true } => {}
        _ => {
            return refuse(NoCode::Invalid, "Use short lines and a number in each finding. Attempt 0 is the start.");
        }
    }
    Ok(action)
}

fn record(w: &mut Write, root: ThingId, id: ItemId, entry: Entry, result: &str) -> Result<()> {
    let progress = match &entry {
        Entry::Finding { who, .. } => Some((*who, true)),
        Entry::Attempt(a) if a.number != 0 && a.score.is_some() => Some((a.who, false)),
        _ => None,
    };
    let failed = matches!(&entry, Entry::Attempt(a) if a.score.is_none());
    let call = Call {
        tool: Tool::Other("board".into()),
        target: "Swarm".into(),
        result: result.into(),
        state: if failed { CallState::Failed } else { CallState::Done },
        board: Some(Box::new(entry)),
        ..Call::default()
    };
    let item = w.add(root, id, None, Body::Call(call))?;
    if let Some((who, finding)) = progress {
        let mut state = round(w, who)?;
        state.progress = true;
        if finding {
            state.found = item.n;
        }
        w.keep(ROUND, who.0, Some(&state))?;
    }
    Ok(())
}

fn post(w: &mut Write, root: ThingId, who: ThingId, mut id: ItemId, action: Action) -> Result<String> {
    if let Some(item) = w.item(id)? {
        if item.thing == root
            && let Body::Call(c) = item.body
        {
            return Ok(c.result);
        }
        return refuse(NoCode::Clash, "This call was already made.");
    }
    let Some(mut it) = w.thing(who)? else { return refuse(NoCode::Late, ENDED) };
    let Some(lane) = it.lane.as_mut() else { return refuse(NoCode::Forbidden, ENDED) };
    let others = || {
        Ok::<_, nova_store::Error>(
            w.started_by(root)?.into_iter().filter(|t| t.id != who && t.lane.is_some() && t.busy()),
        )
    };
    let (entry, text) = match action {
        Action::Part { part, how } => {
            let key = part.to_lowercase();
            if others()?.any(|t| t.part.is_some_and(|p| p.to_lowercase() == key)) {
                return refuse(NoCode::Clash, "Somebody has that part. Pick another.");
            }
            it.part = Some(part.clone());
            lane.how = how.clone();
            let text = format!("{part}: {how}");
            (Entry::Part { who, part, how }, text)
        }
        Action::Claim { claim: idea } => {
            let key = idea.to_lowercase();
            for mut other in others()? {
                let Some(held) = other.lane.as_mut().map(|l| &mut l.claim) else { continue };
                let Some(claim) = held else { continue };
                if claim.until <= w.now {
                    *held = None;
                    w.put_thing(other)?;
                } else if claim.idea.to_lowercase() == key {
                    return refuse(NoCode::Clash, "Somebody is trying that. Pick another idea.");
                }
            }
            let claim = Claim { idea: idea.clone(), until: w.now + LEASE };
            lane.claim = Some(claim.clone());
            (Entry::Claim { who, claim }, idea)
        }
        Action::Finding { finding: text } => {
            // The history itself indexes earlier observations, even across turns and restarts.
            id = ItemId(Uuid::new_v5(&who.0, format!("finding {}", text.to_lowercase()).as_bytes()));
            let held = lane.claim.take();
            if lane.finding.as_ref().is_some_and(|last| last.eq_ignore_ascii_case(&text))
                || w.item_in(root, id)?.is_some()
            {
                if held.is_some() {
                    w.put_thing(it)?;
                }
                return Ok("That finding is already on the board.".into());
            }
            lane.finding = Some(text.clone());
            (Entry::Finding { who, text: text.clone() }, text)
        }
        Action::Take { take: number } => {
            let mut state = round(w, who)?;
            if state.taking.take() != Some((id, number)) {
                return refuse(NoCode::Late, "That copy is no longer wanted.");
            }
            w.keep(ROUND, who.0, Some(&state))?;
            lane.base = number;
            (Entry::Took { who, number }, format!("Took attempt {number}."))
        }
        _ => return refuse(NoCode::Invalid, "Nothing to post."),
    };
    w.put_thing(it)?;
    record(w, root, id, entry, &text)?;
    Ok(text)
}

struct Findings {
    lines: Vec<(String, String)>,
    through: u64,
    more: bool,
}

// A fast worker can post several results while a neighbour waits. Page by place, never by clock.
fn findings(w: &Write, root: ThingId, board: &Swarm, who: ThingId, after: u64) -> Result<Findings> {
    let mut latest = after;
    let mut names = Vec::new();
    for other in board.neighbours(who) {
        let n = round(w, other)?.found;
        if n > after
            && let Some(it) = w.thing(other)?
        {
            names.push((other, it.part.unwrap_or(it.name)));
            latest = latest.max(n);
        }
    }
    let mut lines = Vec::new();
    let mut through = after;
    if latest > after {
        for item in w.oldest_after(root, after, 64)? {
            through = item.n;
            if let Body::Call(call) = item.body
                && let Some(Entry::Finding { who, text }) = call.board.as_deref()
                && let Some((_, name)) = names.iter().find(|(id, _)| id == who)
            {
                lines.push((name.clone(), text.clone()));
            }
            if through >= latest || lines.len() == 12 {
                break;
            }
        }
    }
    let more = through > after && through < latest;
    if !more {
        through = w.last(root)?;
    }
    Ok(Findings { lines, through, more })
}

fn view(w: &Write, root: ThingId, board: &Swarm, who: ThingId, after: Option<u64>) -> Result<String> {
    let mut rows = vec![];
    for id in std::iter::once(who).chain(board.neighbours(who)) {
        let Some(it) = w.thing(id)? else { continue };
        let active = it.busy();
        let Some(lane) = it.lane else { continue };
        let claim = lane.claim.filter(|c| active && c.until > w.now);
        rows.push(json!({"who":id,"active":active,"part":it.part,"how":lane.how,
            "claim":claim,"finding":lane.finding,"base":lane.base,"last":lane.last.map(|a|(a.number,a.score))}));
    }
    let best = board.best.as_ref().map(|a| json!({"who":a.who,"number":a.number,"score":a.score}));
    let after = match after {
        Some(n) => n,
        None => round(w, who)?.seen,
    };
    let page = findings(w, root, board, who, after)?;
    let value = json!({"best":best,"left":board.attempts.saturating_sub(board.tried),"members":rows,
        "findings":page.lines,"next":page.more.then_some(page.through),
        "target":board.target,"lower":board.lower,"stale":board.stale,"patience":board.patience});
    Ok(tools::data("swarm board", &value.to_string()))
}

fn number_id(root: ThingId, n: u32) -> ItemId {
    ItemId(Uuid::new_v5(&root.0, format!("attempt {n}").as_bytes()))
}

fn attempt(w: &Write, root: ThingId, n: u32) -> Result<Attempt> {
    if let Some(item) = w.item_in(root, number_id(root, n))?
        && let Body::Call(c) = item.body
        && let Some(Entry::Attempt(a)) = c.board.as_deref()
        && a.score.is_some()
    {
        return Ok(a.clone());
    }
    refuse(NoCode::Invalid, "No such scored attempt.")
}

fn owner(w: &Write, root: ThingId) -> Result<(Thing, Box<Swarm>)> {
    if let Some(mut it) = w.thing(root)?
        && let Some(board) = it.swarm.take()
    {
        return Ok((it, board));
    }
    refuse(NoCode::Late, ENDED)
}

fn rules(w: &Write, root: ThingId) -> Result<Rules> {
    w.kept(RULES, root.0)?.ok_or(nova_store::Error::Newer)
}

fn save(w: &mut Write, mut it: Thing, board: Box<Swarm>) -> Result<()> {
    it.swarm = Some(board);
    it.touched = w.now;
    w.put_thing(it)
}

fn finish(w: &mut Write, mut it: Thing, board: Box<Swarm>) -> Result<()> {
    if board.best.is_none() {
        it.copy = None;
    }
    for id in &board.members {
        w.keep::<Round>(ROUND, id.0, None)?;
    }
    w.keep::<Rules>(RULES, it.id.0, None)?;
    save(w, it, board)
}

fn folder(it: &Thing) -> Result<String> {
    let Some(c) = it.copy.as_deref().filter(|c| c.is == Copying::There) else {
        return refuse(NoCode::Failed, "The copy is missing.");
    };
    Ok(c.folder.clone())
}

fn charge(w: &Write, rules: &mut Rules, agent: &str) -> Result<bool> {
    let mut plan = w.kept::<nova_model::health::Used>(health::USED, health::key("plan", agent))?;
    if let Some(plan) = &mut plan {
        plan.spans.retain(|s| s.until.is_none_or(|end| end > w.now));
    }
    let reading = plan.as_ref().filter(|p| p.no.is_empty()).and_then(goals::longest);
    let missing = rules.goal.share < 100 && reading.is_none();
    if missing && !rules.started {
        return refuse(
            NoCode::Invalid,
            "This agent has no current plan usage. Choose 100% to use just the time and attempt limits.",
        );
    }
    let meter = rules.plans.entry(agent.into()).or_default();
    if let Some((span, plan)) = reading.zip(plan.as_ref()) {
        meter.sample(span, plan.at);
    }
    let full = plan.is_some_and(|p| p.spans.iter().any(|s| s.model.is_empty() && s.percent >= 100));
    let over = missing || full || meter.used >= rules.goal.share;
    rules.limited |= over;
    Ok(over)
}

fn open(board: &Swarm, now: Ms) -> bool {
    board.state == State::Working && now < board.until && board.tried < board.attempts
}

fn listening(w: &Write, to: &Thing) -> Result<bool> {
    if !to.busy() {
        return Ok(false);
    }
    match w.turn(to.id)? {
        Some(turn) => Ok(!turn::stopping(w, turn.run)?),
        None => Ok(true),
    }
}

pub fn accepts(w: &Write, to: &Thing) -> Result<bool> {
    if to.lane.is_none() {
        return Ok(true);
    }
    let Some(root) = to.from else { return Ok(false) };
    let Some(board) = w.thing(root)?.and_then(|it| it.swarm) else { return Ok(false) };
    Ok(open(&board, w.now) && board.members.contains(&to.id) && listening(w, to)?)
}

pub fn allows_service(w: &Write, to: &Thing) -> Result<bool> {
    if !accepts(w, to)? {
        return Ok(false);
    }
    // A service can finish opening after a new report but before the watcher saves the meter.
    let Some((root, turn)) = to.from.zip(w.turn(to.id)?) else { return Ok(true) };
    Ok(!charge(w, &mut rules(w, root)?, &turn.agent)?)
}

fn room(w: &mut Write, root: ThingId, who: ThingId, agent: &str) -> Result<Option<(Box<Swarm>, u32)>> {
    let Some(board) = w.thing(root)?.and_then(|it| it.swarm) else { return Ok(None) };
    if !open(&board, w.now) || !board.members.contains(&who) {
        return Ok(None);
    }
    let mut rules = rules(w, root)?;
    let before = (rules.plans.get(agent).copied(), rules.limited);
    let over = charge(w, &mut rules, agent)?;
    if before != (rules.plans.get(agent).copied(), rules.limited) {
        w.keep(RULES, root.0, Some(&rules))?;
    }
    if over {
        return Ok(None);
    }
    let left = board.share - rules.plans[agent].used;
    Ok(Some((board, left)))
}

pub struct Resume {
    root: ThingId,
    who: ThingId,
    waiting: Vec<ItemId>,
}

// Take the interrupted turns before recovery closes them. A queued turn already has its own message.
pub fn interrupted(w: &mut Write, root: ThingId, board: &Swarm, resume: &mut Vec<Resume>) -> Result<()> {
    if board.pending.is_some() {
        complete(w, root, refuse(NoCode::Late, "The engine stopped during the check."))?;
    }
    for &who in &board.members {
        if let Some(turn) = w.turn(who)?
            && !turn::stopping(w, turn.run)?
            && room(w, root, who, &turn.agent)?.is_some()
        {
            // Both private and broadcast corrections are in this queue. Starting is uncertain.
            let waiting = w
                .unfinished(who)?
                .into_iter()
                .filter_map(|it| {
                    matches!(&it.body, Body::Said(m) if m.by == Who::Me && m.sent == Sent::Waiting).then_some(it.id)
                })
                .collect();
            resume.push(Resume { root, who, waiting });
        }
    }
    Ok(())
}

pub fn resume(w: &mut Write, Resume { root, who, waiting }: Resume) -> Result<()> {
    if let Some(worker) = w.thing(who)?.filter(|it| it.from == Some(root) && it.lane.is_some()) {
        // A surviving question or answer keeps the worker busy, but its queue still needs restoring.
        for id in waiting {
            if let Some(mut item) = w.item_in(who, id)?
                && let Body::Said(said) = &mut item.body
                && said.sent == Sent::NotSent
            {
                said.sent = Sent::Waiting;
                w.put_item(item)?;
            }
        }
        if !worker.busy() {
            let state = Round { empty: true, progress: false, seen: 0, ..round(w, who)? };
            w.keep(ROUND, who.0, Some(&state))?;
            acts::next(w, who, ItemId::new(), RESUME, Who::Agent(root))?;
        }
    }
    Ok(())
}

// Commit the waiting message with the end. There is no idle member for the board to lose or revive twice.
pub fn again(w: &mut Write, root: ThingId, who: ThingId, agent: &str, busy: bool) -> Result<()> {
    if room(w, root, who, agent)?.is_none() {
        return Ok(());
    }
    let mut state = round(w, who)?;
    let stop = state.empty && !state.progress;
    state.empty = !state.progress;
    state.progress = false;
    w.keep(ROUND, who.0, Some(&state))?;
    if !busy && !stop {
        acts::next(w, who, ItemId::new(), UPDATE, Who::Agent(root))?;
    }
    Ok(())
}

// A member can spend a long time in the queue. Read the board when its program is ready.
pub fn update(w: &mut Write, root: ThingId, who: ThingId, agent: &str, said: &mut nova_model::Said) -> Result<bool> {
    let Some((board, share)) = room(w, root, who, agent)? else { return Ok(false) };
    // Corrections also spend a turn, but the person's words must arrive unchanged.
    if said.by != Who::Agent(root) {
        return Ok(true);
    }
    if said.text.starts_with(SEAT) {
        if let Some(base) = w.thing(who)?.and_then(|it| it.lane).map(|lane| lane.base).filter(|n| *n != 0) {
            said.text.push_str(&format!("\nYour copy starts at attempt #{base}."));
        }
        return Ok(true);
    }
    let order = said.text.as_str();
    if !matches!(order, UPDATE | RESUME) {
        return Ok(true);
    }
    let Some(best) = board.best.as_ref() else { return Ok(false) };
    let Some(score) = best.score else { return Ok(false) };
    let mut state = round(w, who)?;
    let news = findings(w, root, &board, who, state.seen)?;
    state.seen = news.through;
    w.keep(ROUND, who.0, Some(&state))?;
    let mut text = format!(
        "{order}. Best #{} scored {score}. {} left, {}s, up to {share}% of the plan. Go on.",
        best.number,
        board.attempts - board.tried,
        (board.until - w.now) / 1000
    );
    if order == RESUME {
        text.push_str(" Check the board and your files first. Do not repeat completed work. Goal: ");
        text.push_str(&board.words);
    }
    if !news.lines.is_empty() {
        text.push('\n');
        text.push_str(&tools::data("new findings", &json!(news.lines).to_string()));
    }
    if news.more {
        text.push_str(&format!("\nRead more findings with board after {}.", news.through));
    }
    said.text = text;
    Ok(true)
}

pub fn begin(host: &Host, w: &mut Write, root: ThingId, mut goal: SwarmGoal) -> Result<acts::Then> {
    let Some(mut parent) = w.thing(root)? else { return refuse(NoCode::Missing, "This session is gone.") };
    if goal.workspace.is_some_and(|space| space != parent.workspace) {
        return refuse(NoCode::Invalid, "The team needs its original project.");
    }
    if root == host.nova
        || parent.busy()
        || parent.from.is_some()
        || parent.routine.is_some()
        || !parent.is_thread()
        || parent.swarm.is_some()
        || parent.goal.is_some()
        || parent.copy.is_some()
        || w.last(root)? != 0
        || rooms::shared_sessions(w)?.contains(&root)
        || health::rights_of(w, root)? == Rights::Reads
    {
        return refuse(NoCode::Invalid, "Start a swarm in a new project session that may change files.");
    }
    // Resolve the duration once, so an engine restart keeps the same deadline.
    if let Some(ms) = goal.duration_ms.take() {
        let Some(until) = w.now.checked_add(ms) else {
            return refuse(NoCode::Invalid, "Choose a shorter time limit.");
        };
        goal.until = until;
    }
    if !(1..=tools::HELPERS).contains(&goal.picks.len())
        || !(1..=500).contains(&goal.attempts)
        || !(1..=500).contains(&goal.patience)
        || goal.target.is_some_and(|score| !score.is_finite())
        || !(1..=100).contains(&goal.share)
        || goal.until <= w.now
        || goal.words.trim().is_empty()
        || goal.words.len() > 4000
        || goal.files.len() > 100
    {
        return refuse(
            NoCode::Invalid,
            "Give a goal, 1 to 100 agents, 1 to 500 attempts and tries without improvement, a plan share and an end time.",
        );
    }
    goal.command = goals::one_line(&goal.command)?;
    goal.final_command = goal.final_command.as_deref().map(goals::one_line).transpose()?;
    for file in &mut goal.files {
        *file = file.replace('\\', "/");
        if file.len() > 1000
            || file.contains(':')
            || file.contains(char::is_control)
            || file.split('/').any(|s| s.is_empty() || s.ends_with([' ', '.']) || s.eq_ignore_ascii_case(".git"))
        {
            return refuse(NoCode::Invalid, "Name check files below the project folder.");
        }
    }
    for pick in &mut goal.picks {
        if health::rights_with(w, root, Some(&pick.agent))? == Rights::Reads {
            return refuse(NoCode::Invalid, "Choose agents that may change their own copies.");
        }
        if !host.has(&pick.agent) {
            return refuse(NoCode::Invalid, "This agent is not here.");
        }
        *pick = host.meant(pick.clone(), true)?;
    }
    if let Some(why) = host.no_copy(w, parent.workspace)? {
        return refuse(NoCode::Invalid, why);
    }
    parent.copy = Some(host.copied(w, root, parent.workspace)?);
    parent.mark = Mark::Working { work: Work::Run };
    parent.line = "Measuring the start".into();
    parent.called_after(&goal.words, &[]);
    parent.kind = Kind::Thread { pick: None };
    let board = Swarm {
        words: goal.words.clone(),
        target: goal.target,
        patience: goal.patience,
        stale: 0,
        reason: None,
        members: vec![],
        until: goal.until,
        attempts: goal.attempts,
        lower: goal.lower,
        tried: 0,
        share: goal.share,
        best: None,
        pending: None,
        final_requested: goal.final_command.is_some(),
        final_score: None,
        state: State::Starting,
    };
    let mut rules = Rules {
        goal,
        started: false,
        base: String::new(),
        check: String::new(),
        plans: BTreeMap::new(),
        limited: false,
        calls: vec![],
    };
    // Record the baseline before running even the first check. The first in-run report is already spending.
    for pick in rules.goal.picks.clone() {
        let agent = accounts::resolve(w, root, &pick)?.agent;
        if !rules.plans.contains_key(&agent) && charge(w, &mut rules, &agent)? {
            return refuse(NoCode::Invalid, "An agent has reached its plan limit.");
        }
    }
    w.keep(RULES, root.0, Some(&rules))?;
    save(w, parent, Box::new(board))?;
    Ok(None)
}

pub fn tell(
    w: &mut Write,
    act: &Act,
    board: &Swarm,
    nova: ThingId,
    there: bool,
    here: impl Fn(&str) -> bool,
) -> Result<Vec<(ThingId, turn::Order)>> {
    let Act::Say { thing, item, text, how, files, .. } = act else { return refuse(NoCode::Invalid, ENDED) };
    if !open(board, w.now) {
        return refuse(NoCode::Late, ENDED);
    }
    if !files.is_empty() || w.item(*item)?.is_some() {
        return refuse(NoCode::Invalid, "Send text to a swarm that is at work.");
    }
    let mut orders = vec![];
    let delivery = if how.is_next() { How::KeepDraftNext } else { How::KeepDraftNow };
    for &who in &board.members {
        if let Some(it) = w.thing(who)?
            && listening(w, &it)?
        {
            let say = Act::Say {
                thing: who,
                item: ItemId::new(),
                text: text.clone(),
                files: vec![],
                pick: None,
                how: delivery,
            };
            orders.extend(acts::perform(w, &say, Who::Me, nova, there, &here)?);
        }
    }
    if orders.is_empty() {
        return refuse(NoCode::Late, ENDED);
    }
    if how.uses_draft() {
        crate::drafts::sent(w, *thing, text)?;
    } else {
        w.keep_draft_for(*item)?;
    }
    let sent = nova_model::Said {
        by: Who::Me,
        text: text.clone(),
        files: vec![],
        pick: None,
        sent: nova_model::Sent::Taken,
        answers: vec![],
        left_out: false,
    };
    w.add(*thing, *item, None, Body::Said(sent))?;
    Ok(orders)
}

pub fn stop(w: &mut Write, mut parent: Thing) -> Result<acts::Then> {
    let Some(board) = parent.swarm.as_mut().filter(|b| b.active()) else { return refuse(NoCode::Late, ENDED) };
    board.state = State::Stopping;
    board.reason = Some(Reason::Stopped);
    parent.line = "Stopping the swarm".into();
    w.put_thing(parent)?;
    Ok(None)
}

// Each member has a useful first move even before it has heard from the others.
fn role(seat: usize) -> (String, String) {
    const ROLES: [(&str, &str); 5] = [
        ("Explore", "Try a different approach and measure it"),
        ("Improve", "Build on the best result and change one thing at a time"),
        ("Check", "Find where the current best falls short and fix it"),
        ("Simplify", "Remove work that the best solution does not need"),
        ("Combine", "Put promising findings together in one attempt"),
    ];
    let (part, how) = ROLES[seat % ROLES.len()];
    let group = seat / ROLES.len() + 1;
    (if group == 1 { part.into() } else { format!("{part} {group}") }, how.into())
}

// Decide while the score and its reservation are still in the same transaction.
fn scored(board: &mut Swarm, attempt: &Attempt) {
    let Some(score) = attempt.score else { return };
    let better = |than| if board.lower { score < than } else { score > than };
    if board.best.as_ref().and_then(|best| best.score).is_none_or(better) {
        board.best = Some(attempt.clone());
        board.stale = 0;
    } else {
        board.stale += 1;
    }
    if board.target.is_some_and(|target| score == target || better(target)) {
        board.reason = Some(Reason::Target);
    } else if board.stale >= board.patience {
        board.reason = Some(Reason::Plateau);
    }
    if board.reason.is_some() {
        board.state = State::Finishing;
    }
}

fn start_members(host: &Host, w: &mut Write, root: ThingId, tree: String, score: f64, check: String) -> Result<()> {
    let (mut parent, mut board) = owner(w, root)?;
    if board.state != State::Starting || w.now >= board.until {
        return Ok(());
    }
    let mut rules = rules(w, root)?;
    rules.base = tree.clone();
    rules.check = check;
    let first = Attempt { number: 0, who: root, base: 0, tree, score: Some(score) };
    record(w, root, number_id(root, 0), Entry::Attempt(first.clone()), &score.to_string())?;
    board.state = State::Working;
    scored(&mut board, &first);
    if board.state == State::Finishing {
        w.keep(RULES, root.0, Some(&rules))?;
        return save(w, parent, board);
    }
    let direction = if board.lower { "Lower" } else { "Higher" };
    for (seat, pick) in rules.goal.picks.clone().into_iter().enumerate() {
        let id = ThingId::new();
        let agent = accounts::resolve(w, root, &pick)?.agent;
        if charge(w, &mut rules, &agent)? {
            continue;
        }
        let kind = Kind::Thread { pick: Some(pick) };
        let mut member = Thing::new(id, parent.workspace, kind, format!("Agent {}", seat + 1), w.now);
        member.from = Some(root);
        member.copy = Some(host.copied(w, id, parent.workspace)?);
        let (part, how) = role(seat);
        member.part = Some(part.clone());
        member.lane = Some(Box::new(Lane { how: how.clone(), ..Lane::default() }));
        w.put_thing(member)?;
        let entry = Entry::Part { who: id, part: part.clone(), how: how.clone() };
        record(w, root, ItemId::new(), entry, &format!("{part}: {how}"))?;
        health::like(w, root, id)?;
        rooms::placed(w, id, Some(parent.workspace))?;
        w.set_chain(id, Chain { by: Some(root), depth: 1, hops: 1 })?;
        let keep = rules.goal.files.join(", ");
        let target = board.target.map_or(String::new(), |score| format!(" Target: {score}."));
        let text = format!(
            "{SEAT}{} of {}. {part}: {how}. {direction} than {score} is better.{target} \
             Read board before each step. Choose a more specific part and how, claim an idea, \
             take the best attempt by number to build on it, edit your copy and ask board to score. \
             Share measured findings, including failures. Leave these alone: {keep}\n{}",
            seat + 1,
            rules.goal.picks.len(),
            board.words
        );
        acts::next(w, id, ItemId::new(), &text, Who::Agent(root))?;
        board.members.push(id);
    }
    w.keep(RULES, root.0, Some(&rules))?;
    parent.line = format!("{} agents", board.members.len());
    parent.mark = Mark::Working { work: Work::Help };
    save(w, parent, board)
}

pub fn active(w: &Write, thing: ThingId) -> Result<bool> {
    let Some(root) = w.thing(thing)?.filter(|it| it.lane.is_some()).and_then(|it| it.from) else { return Ok(false) };
    Ok(w.thing(root)?.and_then(|it| it.swarm).is_some_and(|b| b.state == State::Working && b.members.contains(&thing)))
}

fn member(w: &Write, who: ThingId) -> Result<(Thing, Thing, Box<Swarm>)> {
    if let Some(it) = w.thing(who)?
        && it.lane.is_some()
        && it.busy()
        && let Some(root) = it.from
    {
        let (parent, board) = owner(w, root)?;
        if board.members.contains(&who) && board.state == State::Working && w.now < board.until {
            return Ok((it, parent, board));
        }
    }
    refuse(NoCode::Forbidden, "Only an active member of a swarm can use its board.")
}

/// Return the spent attempt number when the worker got no score.
fn complete(w: &mut Write, root: ThingId, result: Result<(String, f64)>) -> Result<(String, Option<u32>)> {
    let (parent, mut board) = owner(w, root)?;
    let Some(mut a) = board.pending.take() else { return refuse(NoCode::Late, ENDED) };
    let text = match result {
        Ok((tree, score)) if board.state == State::Working && w.now < board.until => {
            a.tree = tree;
            a.score = Some(score);
            scored(&mut board, &a);
            format!("Attempt {} scored {score}.", a.number)
        }
        Ok(_) => ENDED.into(),
        Err(e) => crate::words::line(&e.to_string()),
    };
    w.change_thing(a.who, |it| {
        if let Some(lane) = it.lane.as_mut() {
            if a.score.is_some() {
                lane.base = a.number
            }
            lane.last = Some(a.clone());
        }
    })?;
    let unscored = a.score.is_none().then_some(a.number);
    record(w, root, number_id(root, a.number), Entry::Attempt(a), &text)?;
    if board.state == State::Working && (w.now >= board.until || board.tried >= board.attempts) {
        board.reason = Some(if w.now >= board.until { Reason::Deadline } else { Reason::Attempts });
        board.state = State::Finishing;
    }
    save(w, parent, board)?;
    Ok((text, unscored))
}

// Git normalises line endings and leaves some files out. The command reads the bytes on disk.
fn protected(at: &Path, files: &[String]) -> Result<String> {
    use std::{fs, io::Read};
    fn visit(path: &Path, hash: &mut sha1_smol::Sha1) -> Result<()> {
        let meta = fs::symlink_metadata(path)?;
        let name = path.file_name().ok_or_else(|| io::Error::other(CHANGED))?.as_encoded_bytes();
        hash.update(&name.len().to_le_bytes());
        hash.update(name);
        if meta.is_dir() {
            let mut entries = fs::read_dir(path)?.map(|e| e.map(|e| e.path())).collect::<io::Result<Vec<_>>>()?;
            entries.sort_unstable();
            hash.update(b"d");
            hash.update(&entries.len().to_le_bytes());
            for entry in entries {
                visit(&entry, hash)?;
            }
        } else if meta.is_file() {
            hash.update(b"f");
            hash.update(&meta.len().to_le_bytes());
            let mut f = fs::File::open(path)?;
            let mut buf = [0; 8192];
            loop {
                let n = f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
            }
        } else {
            return refuse(NoCode::Invalid, CHANGED);
        }
        Ok(())
    }
    let mut hash = sha1_smol::Sha1::new();
    for file in files {
        let mut path = at.to_path_buf();
        for part in Path::new(file).components() {
            path.push(part);
            if fs::symlink_metadata(&path)?.is_symlink() {
                return refuse(NoCode::Invalid, CHANGED);
            }
        }
        visit(&path, &mut hash)?;
    }
    Ok(hash.digest().to_string())
}

impl Host {
    async fn snapshot(self: &Arc<Self>, folder: &str, rules: &Rules) -> Result<(String, String)> {
        let check = rules.check.clone();
        let (host, folder, base, files) =
            (self.clone(), folder.to_owned(), rules.base.clone(), rules.goal.files.clone());
        spawn_blocking(move || {
            let at = Path::new(&folder);
            let (tree, changed) = host.changes.shelf.since(at, (!base.is_empty()).then_some(base.as_str()), &files)?;
            if !changed.is_empty() {
                return refuse(NoCode::Invalid, CHANGED);
            }
            let digest = protected(at, &files)?;
            if !check.is_empty() && digest != check {
                return refuse(NoCode::Invalid, CHANGED);
            }
            Ok((tree, digest))
        })
        .await
        .map_err(io::Error::other)?
    }

    async fn score(
        self: &Arc<Self>,
        folder: &str,
        parent: &str,
        rules: &Rules,
        command: &str,
    ) -> Result<(String, f64, String)> {
        let tree = self.snapshot(folder, rules).await?;
        let (host, source, files, before) = (self.clone(), folder.to_owned(), rules.goal.files.clone(), tree.clone());
        let parent = parent.to_owned();
        let (scratch, at) = spawn_blocking(move || -> Result<_> {
            let scratch = tempfile::tempdir_in(&host.folder)?;
            let at =
                host.changes.shelf.clean_check(Path::new(&source), &before.0, Path::new(&parent), scratch.path())?;
            if protected(&at, &files)? != before.1 {
                return refuse(NoCode::Invalid, CHANGED);
            }
            Ok((scratch, at))
        })
        .await
        .map_err(io::Error::other)??;
        let (out, code) = turn::measure(command, &at).await;
        let (host, source, files, before) = (self.clone(), folder.to_owned(), rules.goal.files.clone(), tree.clone());
        let same = spawn_blocking(move || -> Result<bool> {
            Ok(protected(&at, &files)? == before.1
                && host.changes.shelf.checked_tree(Path::new(&source), &before.0, scratch.path())?)
        })
        .await
        .map_err(io::Error::other)??;
        if !same || tree != self.snapshot(folder, rules).await? {
            return refuse(NoCode::Invalid, "Files changed during the check. This attempt has no score.");
        }
        let Some(score) = goals::number(&out, code) else {
            return refuse(NoCode::Failed, "The check must succeed and print a number alone on its last line.");
        };
        Ok((tree.0, score, tree.1))
    }

    fn restore_tree(&self, at: &Path, tree: &str) -> Result<()> {
        self.changes.shelf.restore_check(at, tree)?;
        if self.changes.shelf.since(at, Some(tree), &[])?.0 != tree {
            return refuse(NoCode::Failed, "The copy could not be restored.");
        }
        Ok(())
    }

    async fn restore(self: &Arc<Self>, folder: String, tree: String) -> Result<()> {
        let host = self.clone();
        spawn_blocking(move || host.restore_tree(Path::new(&folder), &tree)).await.map_err(io::Error::other)?
    }

    // Only a fresh copy can follow the winner automatically. Never overwrite work between turns.
    pub fn start_copy(self: &Arc<Self>, who: ThingId, copy: Copied) -> Result<()> {
        let (best, receipt) = self.write(Keep::Soon, |w| {
            let (_, parent, board) = member(w, who)?;
            if let Some((id, n)) = round(w, who)?.taking {
                return Ok((attempt(w, parent.id, n)?, Some(id)));
            }
            Ok((board.best.ok_or(nova_store::Error::Newer)?, None))
        })?;
        let at = Path::new(&copy.folder);
        if self.changes.shelf.since(at, Some(&best.tree), &[])?.0 != best.tree {
            self.restore_tree(at, &best.tree)?;
        }
        self.write(Keep::Disk, |w| {
            let (mut it, parent, _) = member(w, who)?;
            if let Some(id) = receipt {
                it.copy = Some(copy.into());
                w.put_thing(it)?;
                return post(w, parent.id, who, id, Action::Take { take: best.number }).map(drop);
            }
            if best.number != 0
                && let Some(lane) = it.lane.as_mut()
            {
                lane.base = best.number;
                let took = Entry::Took { who, number: best.number };
                record(w, parent.id, ItemId::new(), took, &format!("Started from attempt {}.", best.number))?;
            }
            it.copy = Some(copy.into());
            w.put_thing(it)
        })
    }

    pub async fn board(self: &Arc<Self>, call: WindowCall<'_>, args: Value) -> Result<String> {
        let (who, id) = (call.thing, ItemId(call.call));
        let action = action(args)?;
        let active = |w: &Write| {
            let (it, parent, board) = member(w, who)?;
            self.who_waits(w, call)?;
            if health::rights_of(w, who)? == Rights::Reads {
                return refuse(NoCode::Forbidden, "This session may only read.");
            }
            Ok((it, parent, board))
        };
        match action {
            Action::Read { after } => {
                return self.write(Keep::Soon, |w| {
                    let (_, parent, board) = active(w)?;
                    view(w, parent.id, &board, who, after)
                });
            }
            Action::Take { .. } | Action::Attempt { .. } => {}
            _ => return self.write(Keep::Disk, |w| post(w, active(w)?.1.id, who, id, action)),
        }
        let cancelled = || self.once(|| self.write(Keep::Soon, |w| active(w).map(drop)).err());
        let _one = tokio::select! {
            biased;
            e=cancelled()=>return Err(e),
            one=turn::CHECKS.lock()=>one
        };
        if let Action::Take { take: n } = action {
            let (at, tree) = self.write(Keep::Disk, |w| {
                let (it, parent, board) = active(w)?;
                let a = attempt(w, parent.id, n)?;
                if n != 0
                    && a.who != who
                    && board.best.as_ref().is_none_or(|b| b.number != n)
                    && !board.neighbours(who).any(|id| id == a.who)
                {
                    return refuse(NoCode::Invalid, "No such scored attempt.");
                }
                if w.item(id)?.is_some() {
                    return refuse(NoCode::Late, "Already taken.");
                }
                let mut state = round(w, who)?;
                state.taking = Some((id, n));
                w.keep(ROUND, who.0, Some(&state))?;
                Ok((folder(&it)?, a.tree))
            })?;
            self.restore(at, tree).await?;
            #[cfg(feature = "pretend")]
            while std::fs::read_to_string(self.folder.join("holds")).is_ok_and(|v| v == "board take") {
                sleep(Duration::from_millis(10)).await;
            }
            return self.write(Keep::Disk, |w| post(w, active(w)?.1.id, who, id, action));
        }
        let (root, at, offered, rules) = self.write(Keep::Disk, |w| {
            let (mut it, parent, mut board) = active(w)?;
            let root = parent.id;
            if board.tried >= board.attempts || board.pending.is_some() {
                return refuse(NoCode::Late, ENDED);
            }
            let mut rules = rules(w, root)?;
            if taking(w, who)? {
                return refuse(NoCode::Late, "Finish taking an attempt before scoring.");
            }
            if rules.calls.contains(&call.call) {
                return refuse(NoCode::Late, "Already checked.");
            }
            if charge(w, &mut rules, &self.who_waits(w, call)?)? {
                return refuse(NoCode::Late, "Plan share used.");
            }
            rules.calls.push(call.call);
            w.keep(RULES, root.0, Some(&rules))?;
            board.tried += 1;
            board.pending = Some(Attempt {
                number: board.tried,
                who,
                base: it.lane.as_ref().map_or(0, |l| l.base),
                tree: String::new(),
                score: None,
            });
            let at = folder(&it)?;
            let offered = folder(&parent)?;
            // A later claim may arrive while this check runs.
            if it.lane.as_mut().and_then(|l| l.claim.take()).is_some() {
                w.put_thing(it)?;
            }
            save(w, parent, board)?;
            Ok((root, at, offered, rules))
        })?;
        let measured = tokio::select! {
            biased;
            e=cancelled()=>Err(e),
            result=self.score(&at,&offered,&rules,&rules.goal.command)=>result,
        };
        // Commit even a failed measurement before reporting the tool error.
        let (text, unscored) = self.write(Keep::Disk, |w| {
            let result = active(w).and(measured.map(|(tree, score, _)| (tree, score)));
            complete(w, root, result)
        })?;
        if let Some(n) = unscored {
            let why = text.trim_end_matches(" This attempt has no score.");
            return refuse(NoCode::Failed, format!("Attempt {n} used. No score. {why}"));
        }
        Ok(text)
    }
}

pub fn heard(core: &crate::Core, news: &nova_store::News) {
    use nova_model::{Gone, Row};
    for row in &news.rows {
        let root = match row {
            Row::Thing(it) if it.swarm.is_some() => Some(it.id),
            Row::Thing(it) if it.lane.is_some() && !it.busy() => it.from,
            Row::Gone(Gone::Thing(_)) => {
                for board in core.boards.values() {
                    board.notify_one();
                }
                None
            }
            _ => None,
        };
        if let Some(board) = root.and_then(|id| core.boards.get(&id)) {
            board.notify_one();
        }
    }
}

impl Host {
    /// One task only for the lifetime of a board. A restarted engine finds it with the other copies.
    pub fn watch_board(self: &Arc<Self>, root: ThingId) {
        let host = self.clone();
        self.spawn(async move {
            let wake = Arc::new(Notify::new());
            host.core().boards.insert(root, wake.clone());
            if let Err(e) = host.run_board(root, &wake).await {
                let _ = host.wait_for_members(root, &wake, true).await;
                let _ = host.write(Keep::Disk, |w| {
                    let (mut it, mut board) = owner(w, root)?;
                    board.state = State::Stopped;
                    board.reason = Some(Reason::Failed);
                    it.fails(crate::words::line(&e.to_string()));
                    finish(w, it, board)
                });
            }
            host.core().boards.remove(&root);
        });
    }

    async fn run_board(self: &Arc<Self>, root: ThingId, wake: &Notify) -> Result<()> {
        let (state, until) = self.write(Keep::Soon, |w| {
            let (_, board) = owner(w, root)?;
            Ok((board.state, board.until))
        })?;
        if state == State::Starting && until > now() {
            let host = self.clone();
            spawn_blocking(move || host.makes_copy(root)).await.map_err(io::Error::other)??;
            tokio::select! {
                biased;
                () = self.cancel_board(root, until) => {}
                result = self.first_check(root) => result?,
            }
        }
        self.wait_for_members(root, wake, false).await?;
        let (it, board, check) = self.write(Keep::Soon, |w| {
            let (it, board) = owner(w, root)?;
            Ok((it, board, rules(w, root)?.goal.final_command.is_some()))
        })?;
        if let Some(best) = board.best {
            let at = folder(&it)?;
            self.restore(at.clone(), best.tree.clone()).await?;
            if check && board.state == State::Finishing && now() < until {
                let result = tokio::select! {
                    biased;
                    () = self.cancel_board(root,until) => Ok(()),
                    result = self.final_check(root, &at) => result,
                };
                self.restore(at, best.tree).await?;
                result?;
            }
        }
        self.write(Keep::Disk, |w| {
            let (mut it, mut board) = owner(w, root)?;
            let stopped = board.state == State::Stopping;
            let failed = board.reason == Some(Reason::Failed);
            board.state = if stopped || failed { State::Stopped } else { State::Done };
            it.mark = if stopped {
                Mark::Seen
            } else if failed {
                Mark::Stopped
            } else {
                Mark::Fresh
            };
            it.line = if stopped {
                nova_model::STOPPED.into()
            } else if failed {
                "No agent could finish".into()
            } else {
                board.best.as_ref().and_then(|b| b.score).map_or("Time is up".into(), |s| format!("Best score: {s}"))
            };
            finish(w, it, board)
        })
    }

    async fn first_check(self: &Arc<Self>, root: ThingId) -> Result<()> {
        let _one = turn::CHECKS.lock().await;
        let check = self.write(Keep::Disk, |w| {
            let (it, board) = owner(w, root)?;
            if board.state != State::Starting || w.now >= board.until {
                return Ok(None);
            }
            let mut rules = rules(w, root)?;
            if rules.started {
                return refuse(NoCode::Failed, "The engine stopped during the first check. It was not run again.");
            }
            rules.started = true;
            w.keep(RULES, root.0, Some(&rules))?;
            Ok(Some((folder(&it)?, rules)))
        })?;
        let Some((at, rules)) = check else { return Ok(()) };
        let (tree, score, check) = self.score(&at, &at, &rules, &rules.goal.command).await?;
        self.write(Keep::Disk, |w| start_members(self, w, root, tree, score, check))
    }

    async fn final_check(self: &Arc<Self>, root: ThingId, at: &str) -> Result<()> {
        let _one = turn::CHECKS.lock().await;
        // Spend the single final check before starting it. A restart can still restore the measured winner.
        let check = self.write(Keep::Disk, |w| {
            let (_, board) = owner(w, root)?;
            if board.state != State::Finishing || w.now >= board.until {
                return Ok(None);
            }
            let mut rules = rules(w, root)?;
            let Some(command) = rules.goal.final_command.take() else { return Ok(None) };
            w.keep(RULES, root.0, Some(&rules))?;
            Ok(Some((rules, command)))
        })?;
        let Some((rules, command)) = check else { return Ok(()) };
        let (_, score, _) = self.score(at, at, &rules, &command).await?;
        self.write(Keep::Disk, |w| {
            let (it, mut board) = owner(w, root)?;
            if board.state == State::Finishing && w.now < board.until {
                board.final_score = Some(score);
                save(w, it, board)?;
            }
            Ok(())
        })
    }

    async fn cancel_board(self: &Arc<Self>, root: ThingId, until: Ms) {
        let stopped =
            || self.write(Keep::Soon, |w| owner(w, root).map(|(_, b)| b.state == State::Stopping)).unwrap_or(true);
        loop {
            let left = until.saturating_sub(now());
            if left <= 0 || stopped() {
                return;
            }
            tokio::select! {
                ()=self.once(||stopped().then_some(()))=>return,
                ()=sleep(Duration::from_millis(left.min(1000) as u64))=>{}
            }
        }
    }

    async fn wait_for_members(self: &Arc<Self>, root: ThingId, wake: &Notify, failed: bool) -> Result<()> {
        while let Some(next) = self.end_members(root, failed)? {
            // Remote windows cannot safely expire claims on their own clocks.
            let left = next.saturating_sub(now()).clamp(1, 30_000);
            tokio::select! {
                () = wake.notified() => {}
                () = sleep(Duration::from_millis(left as u64)) => {}
            }
        }
        Ok(())
    }

    fn end_members(self: &Arc<Self>, root: ThingId, failed: bool) -> Result<Option<Ms>> {
        self.change(|w| {
            let (mut it, mut board) = owner(w, root)?;
            let mut rules = rules(w, root)?;
            let mut orders = vec![];
            let mut busy = false;
            let mut stopping = false;
            let mut changed = false;
            let limited = rules.limited;
            let mut exhausted = false;
            let mut all_failed = !board.members.is_empty();
            let stop = failed
                || board.state != State::Working
                || w.now >= board.until
                || (board.tried >= board.attempts && board.pending.is_none());
            let mut next = if stop { w.now.saturating_add(30_000) } else { board.until };
            for id in &board.members {
                let Some(mut member) = w.thing(*id)? else { continue };
                all_failed &= member.mark == Mark::Stopped;
                let mut over = false;
                if !stop
                    && member.busy()
                    && let Kind::Thread { pick: Some(pick) } = &member.kind
                {
                    let agent = w
                        .turn(*id)?
                        .map_or_else(|| accounts::resolve(w, *id, pick).map(|p| p.agent), |t| Ok(t.agent))?;
                    let before = rules.plans.get(&agent).copied();
                    over = charge(w, &mut rules, &agent)?;
                    exhausted |= over;
                    changed |= before != rules.plans.get(&agent).copied();
                }
                let working = member.busy();
                if let Some(lane) = member.lane.as_mut()
                    && let Some(claim) = &lane.claim
                {
                    if stop || over || !working || claim.until <= w.now {
                        lane.claim = None;
                        w.put_thing(member.clone())?;
                    } else {
                        next = next.min(claim.until);
                    }
                }
                if !working {
                    if member.background.is_some() {
                        stopping = true;
                        orders.push((*id, turn::Order::End));
                    }
                    exhausted |= member.limit.is_some();
                    continue;
                }
                if stop || over {
                    stopping = true;
                    if let Some(t) = w.turn(*id)?
                        && turn::stopping(w, t.run)?
                    {
                        continue;
                    }
                    orders.extend(acts::perform(w, &Act::Stop { thing: *id }, Who::Me, self.nova, true, |_| true)?);
                } else {
                    busy = true
                }
            }
            if changed || rules.limited != limited {
                w.keep(RULES, root.0, Some(&rules))?
            }
            if busy {
                return Ok((Some(next), orders));
            }
            let before = (board.state, board.reason);
            if board.reason.is_none() {
                board.reason = Some(if failed {
                    Reason::Failed
                } else if w.now >= board.until {
                    Reason::Deadline
                } else if board.tried >= board.attempts {
                    Reason::Attempts
                } else if exhausted || rules.limited || rules.plans.values().any(|p| p.used >= board.share) {
                    Reason::Plan
                } else if all_failed {
                    Reason::Failed
                } else {
                    Reason::Finished
                });
            }
            if board.state != State::Stopping {
                board.state = State::Finishing
            }
            if stopping {
                if before != (board.state, board.reason) {
                    it.line = "Stopping the swarm".into();
                    save(w, it, board)?;
                }
                return Ok((Some(next), orders));
            }
            it.line = "Restoring the best copy".into();
            let pending = board.pending.is_some();
            save(w, it, board)?;
            if pending {
                complete(w, root, refuse(NoCode::Late, ENDED))?;
            }
            Ok((None, orders))
        })
    }
}
