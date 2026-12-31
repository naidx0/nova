//! One thread owns the score and the finished copy. Its helpers own nothing on each other's disk.
use crate::{
    Host, accounts, acts, goals, health, rooms,
    tools::{self, refuse},
    turn,
    windows::WindowCall,
};
use nova_model::{
    Act, Body, Call, CallState, Copying, ItemId, Kind, Mark, Ms, NoCode, Rights, Thing, ThingId, Tool, Who, Work,
    swarm::{Attempt, Claim, Entry, State, Swarm, SwarmGoal},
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
const CHANGED: &str = "The check changed. This attempt does not count.";
const LEASE: Ms = 5 * 60_000;
pub const SEAT: &str = "Swarm seat ";
pub const UPDATE: &str = "Swarm update";
const ROUND: &str = "swarm-round";

#[derive(Default, Serialize, Deserialize)]
struct Round {
    progress: bool,
    empty: bool,
    // Item numbers on the parent order simultaneous findings without comparing clocks.
    found: u64,
    seen: u64,
}

fn round(w: &Write, id: ThingId) -> Result<Round> {
    Ok(w.kept(ROUND, id.0)?.unwrap_or_default())
}

#[derive(Serialize, Deserialize)]
struct Rules {
    goal: SwarmGoal,
    base: String,
    check: String,
    plans: BTreeMap<String, goals::Meter>,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Action {
    Read {},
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
        Action::Finding { finding } if line(finding, 200) && finding.contains(|c: char| c.is_ascii_digit()) => {}
        Action::Read {} | Action::Take { take: 1.. } | Action::Attempt { attempt: true } => {}
        _ => return refuse(NoCode::Invalid, "Use short lines, a number in a finding and a positive attempt number."),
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

fn post(w: &mut Write, root: ThingId, who: ThingId, id: ItemId, action: Action) -> Result<String> {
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
            if others()?
                .any(|t| t.lane.and_then(|l| l.claim).is_some_and(|c| c.until > w.now && c.idea.to_lowercase() == key))
            {
                return refuse(NoCode::Clash, "Somebody is trying that. Pick another idea.");
            }
            let claim = Claim { idea: idea.clone(), until: w.now + LEASE };
            lane.claim = Some(claim.clone());
            (Entry::Claim { who, claim }, idea)
        }
        Action::Finding { finding: text } => {
            lane.finding = Some(text.clone());
            lane.claim = None;
            (Entry::Finding { who, text: text.clone() }, text)
        }
        Action::Take { take: number } => {
            lane.base = number;
            (Entry::Took { who, number }, format!("Took attempt {number}."))
        }
        _ => return refuse(NoCode::Invalid, "Nothing to post."),
    };
    w.put_thing(it)?;
    record(w, root, id, entry, &text)?;
    Ok(text)
}

fn view(w: &Write, board: &Swarm, who: ThingId) -> Result<String> {
    let mut rows = vec![];
    for id in std::iter::once(who).chain(board.neighbours(who)) {
        let Some(it) = w.thing(id)? else { continue };
        let active = it.busy();
        let Some(lane) = it.lane else { continue };
        let claim = lane.claim.filter(|c| active && c.until > w.now);
        rows.push(json!({"who":id,"active":active,"part":it.part,"how":lane.how,
            "claim":claim,"finding":lane.finding,"last":lane.last.map(|a|(a.number,a.score))}));
    }
    let best = board.best.as_ref().map(|a| json!({"who":a.who,"number":a.number,"score":a.score}));
    let value = json!({"best":best,"left":board.attempts-board.tried,"members":rows});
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

fn folder(it: &Thing) -> Result<String> {
    let Some(c) = it.copy.as_deref().filter(|c| c.is == Copying::There) else {
        return refuse(NoCode::Failed, "The copy is missing.");
    };
    Ok(c.folder.clone())
}

fn charge(w: &Write, rules: &mut Rules, agent: &str) -> Result<bool> {
    let plan = w.kept::<nova_model::health::Used>(health::USED, health::key("plan", agent))?;
    let meter = rules.plans.entry(agent.into()).or_default();
    meter.uses(plan.as_ref().and_then(goals::longest));
    Ok(meter.used >= rules.goal.share)
}

fn room(w: &Write, root: ThingId, who: ThingId, agent: &str) -> Result<Option<(Box<Swarm>, u32)>> {
    let Some(board) = w.thing(root)?.and_then(|it| it.swarm) else { return Ok(None) };
    if board.state != State::Working
        || w.now >= board.until
        || board.tried >= board.attempts
        || !board.members.contains(&who)
    {
        return Ok(None);
    }
    let mut rules = rules(w, root)?;
    if charge(w, &mut rules, agent)? {
        return Ok(None);
    }
    let left = board.share - rules.plans[agent].used;
    Ok(Some((board, left)))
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
pub fn update(w: &mut Write, root: ThingId, who: ThingId, agent: &str) -> Result<Option<String>> {
    let Some((board, share)) = room(w, root, who, agent)? else { return Ok(None) };
    let Some(best) = board.best.as_ref() else { return Ok(None) };
    let Some(score) = best.score else { return Ok(None) };
    let mut state = round(w, who)?;
    let mut news = Vec::new();
    for other in board.neighbours(who) {
        if round(w, other)?.found > state.seen
            && let Some(it) = w.thing(other)?
            && let Some(text) = it.lane.and_then(|l| l.finding)
        {
            news.push((it.part.unwrap_or(it.name), text));
        }
    }
    state.seen = w.last(root)?;
    w.keep(ROUND, who.0, Some(&state))?;
    let mut text = format!(
        "{UPDATE}. Best #{} scored {score}. {} left, {}s, up to {share}% of the plan. Go on.",
        best.number,
        board.attempts - board.tried,
        (board.until - w.now) / 1000
    );
    if !news.is_empty() {
        text.push('\n');
        text.push_str(&tools::data("new findings", &json!(news).to_string()));
    }
    Ok(Some(text))
}

pub fn begin(host: &Host, w: &mut Write, root: ThingId, mut goal: SwarmGoal) -> Result<acts::Then> {
    let Some(mut parent) = w.thing(root)? else { return refuse(NoCode::Missing, "This session is gone.") };
    if root == host.nova
        || parent.busy()
        || parent.from.is_some()
        || parent.routine.is_some()
        || !parent.is_thread()
        || parent.swarm.is_some()
        || parent.goal.is_some()
        || parent.copy.is_some()
        || w.last(root)? != 0
        || rooms::table(w, root)?.is_some()
        || health::rights_of(w, root)? == Rights::Reads
    {
        return refuse(NoCode::Invalid, "Start a swarm in a new project session that may change files.");
    }
    if !(1..=tools::HELPERS).contains(&goal.picks.len())
        || !(1..=500).contains(&goal.attempts)
        || !(1..=100).contains(&goal.share)
        || goal.until <= w.now
        || goal.words.trim().is_empty()
        || goal.words.len() > 4000
        || goal.files.len() > 100
    {
        return refuse(
            NoCode::Invalid,
            "Give a goal, 1 to 100 agents, 1 to 500 attempts, a plan share and an end time.",
        );
    }
    goal.command = goals::one_line(&goal.command)?;
    goal.final_command = goal.final_command.as_deref().map(goals::one_line).transpose()?;
    for file in &mut goal.files {
        *file = file.replace('\\', "/");
        if file.len() > 1000 || file.contains(':') || file.split('/').any(|s| matches!(s, "" | ".." | "." | ".git")) {
            return refuse(NoCode::Invalid, "Name check files below the project folder.");
        }
    }
    for pick in &mut goal.picks {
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
        members: vec![],
        until: goal.until,
        attempts: goal.attempts,
        lower: goal.lower,
        tried: 0,
        share: goal.share,
        best: None,
        pending: None,
        final_score: None,
        state: State::Starting,
    };
    w.keep(RULES, root.0, Some(&Rules { goal, base: String::new(), check: String::new(), plans: BTreeMap::new() }))?;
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
    if board.state != State::Working || board.until <= w.now || !files.is_empty() || w.item(*item)?.is_some() {
        return refuse(NoCode::Invalid, "Send text to a swarm that is at work.");
    }
    let mut orders = vec![];
    for id in &board.members {
        if w.thing(*id)?.is_some_and(|it| it.busy()) {
            let say =
                Act::Say { thing: *id, item: ItemId::new(), text: text.clone(), files: vec![], pick: None, how: *how };
            orders.extend(acts::perform(w, &say, Who::Me, nova, there, &here)?);
        }
    }
    if orders.is_empty() {
        return refuse(NoCode::Late, ENDED);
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
    parent.line = "Stopping the swarm".into();
    w.put_thing(parent)?;
    Ok(None)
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
    board.best = Some(first);
    board.state = State::Working;
    let direction = if board.lower { "Lower" } else { "Higher" };
    for (seat, pick) in rules.goal.picks.clone().into_iter().enumerate() {
        let id = ThingId::new();
        let agent = accounts::resolve(w, root, &pick)?.agent;
        charge(w, &mut rules, &agent)?;
        let kind = Kind::Thread { pick: Some(pick) };
        let mut member = Thing::new(id, parent.workspace, kind, format!("Agent {}", seat + 1), w.now);
        member.from = Some(root);
        member.copy = Some(host.copied(w, id, parent.workspace)?);
        member.lane = Some(Box::default());
        w.put_thing(member)?;
        health::like(w, root, id)?;
        rooms::placed(w, id, Some(parent.workspace))?;
        w.set_chain(id, Chain { by: Some(root), depth: 1, hops: 1 })?;
        let keep = rules.goal.files.join(", ");
        let text = format!(
            "{SEAT}{} of {}. {direction} than {score} is better. Use board to choose your part, edit, score and repeat. Share failures too. Leave these alone: {keep}\n{}",
            seat + 1,
            rules.goal.picks.len(),
            rules.goal.words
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

fn complete(w: &mut Write, root: ThingId, result: Result<(String, f64)>) -> Result<String> {
    let (parent, mut board) = owner(w, root)?;
    let Some(mut a) = board.pending.take() else { return refuse(NoCode::Late, ENDED) };
    let text = match result {
        Ok((tree, score)) if board.state == State::Working && w.now < board.until => {
            a.tree = tree;
            a.score = Some(score);
            let improves = board
                .best
                .as_ref()
                .and_then(|best| best.score)
                .is_none_or(|best| if board.lower { score < best } else { score > best });
            if improves {
                board.best = Some(a.clone())
            }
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
            lane.claim = None;
        }
    })?;
    record(w, root, number_id(root, a.number), Entry::Attempt(a), &text)?;
    save(w, parent, board)?;
    Ok(text)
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

    async fn score(self: &Arc<Self>, folder: &str, rules: &Rules, command: &str) -> Result<(String, f64, String)> {
        let tree = self.snapshot(folder, rules).await?;
        let (out, code) = turn::measure(command, Path::new(folder)).await;
        if tree != self.snapshot(folder, rules).await? {
            return refuse(NoCode::Invalid, "Files changed during the check. This attempt does not count.");
        }
        let Some(score) = goals::number(&out, code) else {
            return refuse(NoCode::Failed, "The check must succeed and print a number alone on its last line.");
        };
        Ok((tree.0, score, tree.1))
    }

    async fn restore(self: &Arc<Self>, folder: String, tree: String) -> Result<()> {
        let host = self.clone();
        spawn_blocking(move || {
            let at = Path::new(&folder);
            host.changes.shelf.back(at, &tree)?;
            if host.changes.shelf.since(at, Some(&tree), &[])?.0 != tree {
                return refuse(NoCode::Failed, "The copy could not be restored.");
            }
            Ok(())
        })
        .await
        .map_err(io::Error::other)?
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
            Action::Read {} => return self.write(Keep::Soon, |w| view(w, &active(w)?.2, who)),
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
            let (at, tree) = self.write(Keep::Soon, |w| {
                let (it, parent, board) = active(w)?;
                let a = attempt(w, parent.id, n)?;
                if a.who != who
                    && board.best.as_ref().is_none_or(|b| b.number != n)
                    && !board.neighbours(who).any(|id| id == a.who)
                {
                    return refuse(NoCode::Invalid, "No such scored attempt.");
                }
                if w.item(id)?.is_some() {
                    return refuse(NoCode::Late, "Already taken.");
                }
                Ok((folder(&it)?, a.tree))
            })?;
            self.restore(at, tree).await?;
            return self.write(Keep::Disk, |w| post(w, active(w)?.1.id, who, id, action));
        }
        let (root, at, rules) = self.write(Keep::Disk, |w| {
            let (it, parent, mut board) = active(w)?;
            let root = parent.id;
            if board.tried >= board.attempts || board.pending.is_some() {
                return refuse(NoCode::Late, ENDED);
            }
            if w.kept::<bool>("swarm-call", call.call)?.is_some() {
                return refuse(NoCode::Late, "Already checked.");
            }
            let mut rules = rules(w, root)?;
            if charge(w, &mut rules, &self.who_waits(w, call)?)? {
                return refuse(NoCode::Late, "Plan share used.");
            }
            w.keep(RULES, root.0, Some(&rules))?;
            w.keep("swarm-call", call.call, Some(&true))?;
            board.tried += 1;
            board.pending = Some(Attempt {
                number: board.tried,
                who,
                base: it.lane.as_ref().map_or(0, |l| l.base),
                tree: String::new(),
                score: None,
            });
            save(w, parent, board)?;
            Ok((root, folder(&it)?, rules))
        })?;
        let measured = tokio::select! {
            biased;
            e=cancelled()=>Err(e),
            result=self.score(&at,&rules,&rules.goal.command)=>result,
        };
        self.write(Keep::Disk, |w| {
            let result = active(w).and(measured.map(|(tree, score, _)| (tree, score)));
            complete(w, root, result)
        })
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
                let _ = host.end_members(root, true);
                let _ = host.write(Keep::Disk, |w| {
                    let (mut it, mut board) = owner(w, root)?;
                    board.state = State::Stopped;
                    it.fails(crate::words::line(&e.to_string()));
                    save(w, it, board)
                });
            }
            host.core().boards.remove(&root);
        });
    }

    async fn run_board(self: &Arc<Self>, root: ThingId, wake: &Notify) -> Result<()> {
        let (state, until) = self.write(Keep::Disk, |w| {
            let (_, board) = owner(w, root)?;
            if board.pending.is_some() {
                complete(w, root, refuse(NoCode::Late, "The engine stopped during the check."))?;
            }
            Ok((board.state, board.until))
        })?;
        if state == State::Starting && until > now() {
            let host = self.clone();
            spawn_blocking(move || host.makes_copy(root)).await.map_err(io::Error::other)??;
            let (at, rules) = self.write(Keep::Soon, |w| Ok((folder(&owner(w, root)?.0)?, rules(w, root)?)))?;
            let first = async {
                let _one = turn::CHECKS.lock().await;
                self.score(&at, &rules, &rules.goal.command).await
            };
            tokio::select! {
                biased;
                ()=self.cancel_board(root,until)=>{}
                result=first=>{
                    let (tree,score,check)=result?;
                    self.write(Keep::Disk,|w|start_members(self,w,root,tree,score,check))?;
                }
            }
        }
        while !self.end_members(root, false)? {
            // A computer can sleep through the deadline.
            let left = until.saturating_sub(now()).clamp(0, 30_000) as u64;
            tokio::select! {
                () = wake.notified() => {}
                () = sleep(Duration::from_millis(left)) => {}
            }
        }
        let (it, board, rules) = self.write(Keep::Soon, |w| {
            let (it, board) = owner(w, root)?;
            Ok((it, board, rules(w, root)?))
        })?;
        let mut final_score = None;
        if let Some(best) = board.best {
            let at = folder(&it)?;
            self.restore(at.clone(), best.tree.clone()).await?;
            if let Some(command) = &rules.goal.final_command
                && board.state == State::Finishing
                && now() < until
            {
                let last = async {
                    let _one = turn::CHECKS.lock().await;
                    self.score(&at, &rules, command).await
                };
                let result = tokio::select! {
                    biased;
                    () = self.cancel_board(root,until) => None,
                    result = last => Some(result),
                };
                self.restore(at, best.tree).await?;
                final_score = result.transpose()?.map(|(_, number, _)| number);
            }
        }
        self.write(Keep::Disk, |w| {
            let (mut it, mut board) = owner(w, root)?;
            let stopped = board.state == State::Stopping;
            board.final_score = final_score;
            board.state = if stopped { State::Stopped } else { State::Done };
            it.mark = if stopped { Mark::Seen } else { Mark::Fresh };
            it.line = if stopped {
                nova_model::STOPPED.into()
            } else {
                board.best.as_ref().and_then(|b| b.score).map_or("Time is up".into(), |s| format!("Best score: {s}"))
            };
            if board.best.is_none() {
                it.copy = None
            }
            for id in &board.members {
                w.keep::<Round>(ROUND, id.0, None)?;
            }
            w.keep::<Rules>(RULES, root.0, None)?;
            save(w, it, board)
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

    fn end_members(self: &Arc<Self>, root: ThingId, failed: bool) -> Result<bool> {
        self.change(|w| {
            let (mut it, mut board) = owner(w, root)?;
            let mut rules = rules(w, root)?;
            let mut orders = vec![];
            let mut busy = false;
            let mut changed = false;
            let stop = failed
                || board.state != State::Working
                || w.now >= board.until
                || (board.tried >= board.attempts && board.pending.is_none());
            for id in &board.members {
                let Some(member) = w.thing(*id)?.filter(Thing::busy) else { continue };
                let mut over = false;
                if !stop && let Kind::Thread { pick: Some(pick) } = &member.kind {
                    let agent = w
                        .turn(*id)?
                        .map_or_else(|| accounts::resolve(w, *id, pick).map(|p| p.agent), |t| Ok(t.agent))?;
                    let before = rules.plans.get(&agent).copied();
                    over = charge(w, &mut rules, &agent)?;
                    changed |= before != rules.plans.get(&agent).copied();
                }
                if stop || over {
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
            if changed {
                w.keep(RULES, root.0, Some(&rules))?
            }
            if busy {
                return Ok((false, orders));
            }
            if board.state != State::Stopping {
                board.state = State::Finishing
            }
            it.line = "Restoring the best copy".into();
            let pending = board.pending.is_some();
            save(w, it, board)?;
            if pending {
                complete(w, root, refuse(NoCode::Late, ENDED))?;
            }
            Ok((true, orders))
        })
    }
}
