//! Start a measured team from a new draft. The check and limits are the person's, the roles are the team's.

use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{focus, opens, press, typing};
use crate::start::Icon;
use nova_desk::{Show, View};
use nova_model::{
    Ms, Pick, ThingId, WorkspaceId, of_account,
    swarm::{Reason, State, Swarm, SwarmGoal},
};
use stencil_ui::{Document, Event, NodeId, input::FieldIdentity, ui};

pub const NAME: &str = "Work as a team";

// Escape pauses this draft. Its chat can change independently of the team.
type Forms = std::collections::HashMap<ThingId, Form>;

#[derive(Default)]
struct Form {
    workspace: Option<WorkspaceId>,
    words: String,
    command: String,
    higher: bool,
    target: String,
    count: String,
    attempts: String,
    minutes: String,
    share: String,
    patience: String,
    files: String,
    final_command: String,
    more: bool,
    choosing: bool,
    others: Vec<Pick>,
    error: Option<&'static str>,
}

pub fn open(nova: &mut Nova, thing: ThingId) {
    if !nova.see::<Forms>().contains_key(&thing) {
        let form = match nova.desk.team_start(thing) {
            Some((goal, at, _)) => Form::restore(goal, at),
            None => Form {
                words: nova.desk.paper(thing).text.to_owned(),
                count: "3".into(),
                attempts: "12".into(),
                minutes: "30".into(),
                share: "100".into(),
                patience: "6".into(),
                ..Form::default()
            },
        };
        nova.my::<Forms>().insert(thing, form);
    }
    let first = nova.desk.pick_of(thing);
    edit(nova, thing, |form| {
        form.others.retain(|other| first.as_ref().is_none_or(|p| of_account(&p.agent).0 != other.agent));
        form.choosing = false;
        form.error = None;
    });
    nova.sheet(Under::Window, NAME, move |_, at, _| Box::new(Glass { at, thing, first: true }));
}

fn edit(nova: &mut Nova, thing: ThingId, change: impl FnOnce(&mut Form)) {
    if let Some(form) = nova.my::<Forms>().get_mut(&thing) {
        change(form);
    }
}

impl Form {
    fn restore(goal: &SwarmGoal, at: Ms) -> Self {
        Self {
            workspace: goal.workspace,
            words: goal.words.clone(),
            command: goal.command.clone(),
            higher: !goal.lower,
            target: goal.target.map(|n| n.to_string()).unwrap_or_default(),
            count: goal.picks.len().to_string(),
            others: goal.picks.iter().skip_while(|p| Some(*p) == goal.picks.first()).cloned().collect(),
            attempts: goal.attempts.to_string(),
            minutes: ((goal.duration_ms.unwrap_or_else(|| goal.until.saturating_sub(at)).max(1) - 1) / 60_000 + 1)
                .to_string(),
            share: goal.share.to_string(),
            patience: goal.patience.to_string(),
            files: goal.files.join(", "),
            final_command: goal.final_command.clone().unwrap_or_default(),
            more: true,
            ..Self::default()
        }
    }

    fn goal(&self, now: Ms, pick: Option<Pick>) -> Result<SwarmGoal, &'static str> {
        let pick = pick.ok_or("Press Escape to choose an available agent for this session.")?;
        let words = self.words.trim();
        if words.is_empty() || words.len() > 4000 {
            return Err("Write a short goal for the team.");
        }
        let command = self.command.trim();
        let again = self.final_command.trim();
        if command.is_empty() || [command, again].iter().any(|c| c.len() > 1000 || c.contains(['\r', '\n'])) {
            return Err("Use one line for each command.");
        }
        let target = match self.target.trim() {
            "" => None,
            value => Some(
                value
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .ok_or("Enter a target number or leave it empty.")?,
            ),
        };
        let number = |it: &str, limit: u32| it.trim().parse::<u32>().ok().filter(|n| (1..=limit).contains(n));
        let count = number(&self.count, 100).ok_or("Choose 1 to 100 agents.")?;
        let attempts = number(&self.attempts, 500).ok_or("Choose 1 to 500 attempts.")?;
        let minutes = number(&self.minutes, u32::MAX).ok_or("Give the team at least one minute.")?;
        let share = number(&self.share, 100).ok_or("Set the plan share between 1 and 100 percent.")?;
        let patience = number(&self.patience, 500).ok_or("Allow 1 to 500 attempts without improvement.")?;
        let files: Vec<_> =
            self.files.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| s.replace('\\', "/")).collect();
        if files.len() > 100
            || files.iter().any(|file| {
                file.len() > 1000
                    || file.contains(':')
                    || file.contains(char::is_control)
                    || file
                        .split('/')
                        .any(|part| part.is_empty() || part.ends_with([' ', '.']) || part.eq_ignore_ascii_case(".git"))
            })
        {
            return Err("Name files or folders relative to the project.");
        }
        if count as usize <= self.others.len() {
            return Err("Increase the agent count or remove an agent from the team.");
        }
        let mut picks = vec![pick; count as usize - self.others.len()];
        picks.extend_from_slice(&self.others);
        let duration = Ms::from(minutes) * 60_000;
        Ok(SwarmGoal {
            workspace: self.workspace,
            words: words.to_owned(),
            picks,
            command: command.to_owned(),
            lower: !self.higher,
            attempts,
            until: now.saturating_add(duration),
            duration_ms: Some(duration),
            share,
            patience,
            files,
            target,
            final_command: (!again.is_empty()).then(|| again.to_owned()),
        })
    }
}

/// Keep the session's model for every place the person did not fill explicitly.
fn available(nova: &Nova, thing: ThingId) -> impl Iterator<Item = &nova_model::AgentInfo> {
    let first = nova.desk.pick_of(thing);
    nova.desk.team_agents(thing).filter(move |it| first.as_ref().is_some_and(|p| of_account(&p.agent).0 != it.name))
}

fn edit_failed(nova: &mut Nova, thing: ThingId) {
    let Some((new, goal, at)) = nova.act(|d| d.edit_team(thing)) else { return };
    nova.my::<Forms>().insert(new, Form::restore(&goal, at));
    open(nova, new);
}

fn start(nova: &mut Nova, thing: ThingId) {
    let Some(form) = nova.see::<Forms>().get(&thing) else { return };
    let agents: std::collections::HashSet<_> = nova.desk.team_agents(thing).map(|it| it.name.as_str()).collect();
    let first = nova.desk.pick_of(thing).filter(|p| agents.contains(of_account(&p.agent).0));
    if form.others.iter().any(|p| {
        !agents.contains(p.agent.as_str()) || first.as_ref().is_some_and(|it| of_account(&it.agent).0 == p.agent)
    }) {
        edit(nova, thing, |form| form.error = Some("An agent is unavailable. Choose the team again."));
        return;
    }
    let goal = form.goal(nova.desk.now(), first);
    let goal = match goal {
        Ok(it) => it,
        Err(why) => {
            edit(nova, thing, |form| form.error = Some(why));
            return;
        }
    };
    if !nova.act(|desk| desk.begin_team(thing, goal)) {
        edit(nova, thing, |form| form.error = Some("Start in a new session with a project folder."));
        return;
    }
    nova.my::<Forms>().remove(&thing);
    nova.shut();
    nova.focus_box();
}

pub fn starting(doc: &mut Document, at: NodeId, thing: ThingId, why: Option<&str>) -> NodeId {
    ui!(retain doc, at =>
        <div class="box-above">
            if let Some(why)=why {
                <div class="team-refused">
                    <p>{why}</p>
                    <div class="team-line">
                        <button id="team-edit" class="act" on:click={press(move |n|open(n,thing))}>"Edit team"</button>
                        <button id="team-dismiss" class="act bare" on:click={press(move |n|{
                            n.my::<Forms>().remove(&thing);
                            n.act(|d|d.dismiss_team_start(thing));
                        })}>"Dismiss"</button>
                    </div>
                </div>
            } else {
                <div class="team-starting" role="status">"Starting team"</div>
            }
        </div>
    )
}

fn field(
    doc: &mut Document,
    at: NodeId,
    thing: ThingId,
    (id, label, hint): (&'static str, &'static str, &'static str),
    begins: &str,
    value: fn(&mut Form) -> &mut String,
) -> NodeId {
    let mut node = NodeId::default();
    let row = ui!(retain doc, at =>
        <div class="team-entry">
            <span>{label}</span>
            <input ref={&mut node} id={id} class="types" type="text" autocomplete="off" aria-label={label} placeholder={hint}
                on:click={|_: &mut Document, ev: &mut Event| ev.stop()}
                on:input={move |doc:&mut Document, ev:&mut Event| typing(doc,ev,move |n,text| edit(n,thing,|form| {
                    *value(form) = text;
                    form.error=None;
                }))}/>
        </div>
    );
    // The previous sheet can still be fading out with the same input ids.
    doc.sync_input_value(node, FieldIdentity::Stable, begins);
    row
}

struct Glass {
    at: NodeId,
    thing: ThingId,
    first: bool,
}

impl Area for Glass {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let thing = self.thing;
        if !self.first
            && !news.own::<Forms>()
            && !news.any(|it| matches!(it, Show::Models | Show::Control) || matches!(it, Show::Box(id) if *id == thing))
        {
            return;
        }
        let Some(form) = nova.see::<Forms>().get(&thing) else { return };
        let model = nova.desk.pick_words(thing).0;
        if form.choosing {
            let mut choices: Vec<_> = available(nova, thing).map(|it| (it.name.as_str(), it.label.as_str())).collect();
            for pick in &form.others {
                if !choices.iter().any(|(name, _)| *name == pick.agent) {
                    choices.push((&pick.agent, "Unavailable agent"));
                }
            }
            ui!(retain doc, self.at =>
                <div class="team-form">
                    <div class="team-bar">
                        <b>"Other agents"</b>
                        <button id="team-agents-done" class="act" on:click={press(move |n|{
                            edit(n,thing,|f| f.choosing=false);
                            n.focus_on("team-agents",None);
                        })}>"Done"</button>
                    </div>
                    <p class="team-hint">{format!("Each agent you add takes one place with its default model. The rest use {model}.")}</p>
                    <div class="team-choices">
                        for (name, label) in choices, key = name.to_owned() {
                            <button class="team-choice" aria-pressed={form.others.iter().any(|p| p.agent == name).to_string()}
                                on:click={press({
                                    let agent = name.to_owned();
                                    move |n| edit(n,thing,|form| {
                                        if let Some(i) = form.others.iter().position(|p| p.agent == agent) {
                                            form.others.remove(i);
                                        } else {
                                            form.others.push(Pick {agent: agent.clone(), model: None, effort: None});
                                        }
                                        form.error = None;
                                    })
                                })}>
                                <span class="fades">{label}</span>
                                if form.others.iter().any(|p|p.agent == name) { <i:{Icon::Check12} class="small"/> }
                            </button>
                        }
                    </div>
                </div>
            );
            return;
        }
        ui!(retain doc,self.at =>
            <div class="team-form">
                <div class="team-bar">
                    <b>{NAME}</b>
                    if !form.others.is_empty() || available(nova,thing).next().is_some() {
                        <button id="team-agents" title="Choose other agents" on:click={press(move |n|edit(n,thing,|f|f.choosing=true))}>
                            <span class="fades">{if form.others.is_empty() { model.clone() } else { format!("{model} +{}",form.others.len()) }}</span>
                            <i:{Icon::ChevronDown12} class="small"/>
                        </button>
                    } else { <span class="fades">{model}</span> }
                </div>
                <div class="team-field">{|doc: &mut Document, at| field(doc,at,thing,("team-goal","Goal","What should improve?"),&form.words,|f| &mut f.words)}</div>
                <div class="team-field">{|doc: &mut Document, at| field(doc,at,thing,("team-check","Measure with","python measure.py"),&form.command,|f| &mut f.command)}</div>
                <p class="team-hint">"Runs in a project copy. Print one number on the last line."</p>
                <div class="team-line">
                    <div class="team-field">
                        <span>"Better score"</span>
                        <div class="team-direction" role="group" aria-label="Better score">
                            <button id="team-lower" class:on={!form.higher} aria-pressed={(!form.higher).to_string()}
                                on:click={press(move |n|edit(n,thing,|f|f.higher=false))}>"Lower"</button>
                            <button id="team-higher" class:on={form.higher} aria-pressed={form.higher.to_string()}
                                on:click={press(move |n|edit(n,thing,|f|f.higher=true))}>"Higher"</button>
                        </div>
                    </div>
                    <div class="team-field">{|doc: &mut Document, at| field(doc,at,thing,("team-target","Target","Optional"),&form.target,|f|&mut f.target)}</div>
                    <div class="team-field">{|doc: &mut Document, at| field(doc,at,thing,("team-count","Agents",""),&form.count,|f| &mut f.count)}</div>
                    <div class="team-field">{|doc: &mut Document, at| field(doc,at,thing,("team-tries","Attempts",""),&form.attempts,|f| &mut f.attempts)}</div>
                </div>
                if form.more {
                    <div class="team-line">
                        <div class="team-field">{|doc: &mut Document, at| field(doc,at,thing,("team-minutes","Minutes",""),&form.minutes,|f|&mut f.minutes)}</div>
                        <div class="team-field">{|doc: &mut Document, at| field(doc,at,thing,("team-share","Plan share (%)",""),&form.share,|f|&mut f.share)}</div>
                        <div class="team-field">{|doc: &mut Document, at| field(doc,at,thing,("team-patience","Without improvement",""),&form.patience,|f|&mut f.patience)}</div>
                    </div>
                    <p class="team-hint">"Plan limits use reported usage. Time and attempt limits always apply."</p>
                    <div class="team-field">{|doc: &mut Document, at| field(doc,at,thing,("team-protect","Keep unchanged","File or folder names, separated by commas"),&form.files,|f|&mut f.files)}</div>
                    <div class="team-field">{|doc: &mut Document, at| field(doc,at,thing,("team-final","Check the winner","Optional command"),&form.final_command,|f|&mut f.final_command)}</div>
                }
                if let Some(why)=form.error { <p class="team-error" role="alert">{why}</p> }
                <div class="team-foot">
                    <button id="team-limits" class="act bare" aria-expanded={form.more.to_string()}
                        on:click={press(move |n|edit(n,thing,|f|f.more=!f.more))}>{if form.more { "Fewer options" } else { "More options" }}</button>
                    if !form.more { <span class="fades">{if form.share == "100" {
                        format!("{} min", form.minutes)
                    } else {
                        format!("{} min, {}% of plan",form.minutes,form.share)
                    }}</span> }
                    <button class="act bare" on:click={press(move |n| { n.my::<Forms>().remove(&thing); n.shut() })}>"Cancel"</button>
                    <button id="team-start" class="act main" on:click={press(move |n|start(n,thing))}>"Start team"</button>
                </div>
            </div>
        );
        if std::mem::take(&mut self.first) {
            focus(doc, if form.words.trim().is_empty() { "team-goal" } else { "team-check" });
        }
    }
}

fn status(board: &Swarm) -> &'static str {
    // The reason is known before the last check and before every worker has stopped.
    match board.state {
        State::Starting => "Measuring the start",
        State::Working if board.pending.is_some() => "Measuring",
        State::Working => "Working",
        State::Finishing => "Checking the winner",
        State::Stopping => "Stopping",
        State::Stopped if board.reason != Some(Reason::Failed) => "Stopped",
        State::Stopped | State::Done => match board.reason {
            Some(Reason::Target) => "Reached",
            Some(Reason::Plateau) => "No improvement",
            Some(Reason::Attempts) => "Attempt limit",
            Some(Reason::Deadline) => "Time limit",
            Some(Reason::Plan) => "Plan limit",
            Some(Reason::Stopped) => "Stopped",
            Some(Reason::Failed) => "Failed",
            Some(Reason::Finished) | None => "Finished",
        },
    }
}

fn number(score: f64) -> String {
    if score != 0.0 && !(1e-5..1e15).contains(&score.abs()) { format!("{score:e}") } else { score.to_string() }
}

fn worker(nova: &Nova, thing: ThingId, id: ThingId) -> Option<&nova_model::Thing> {
    nova.desk.thing(id).filter(|it| it.from == Some(thing) && it.lane.is_some())
}

fn visit(nova: &mut Nova, thing: ThingId, id: ThingId) {
    if worker(nova, thing, id).is_some() {
        nova.act_then_type(|d| d.go(View::Thing(id)));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Controls {
    Steer,
    Stop,
    Stopping,
    Closed,
}

/// A worker and its team have the same last chance to hear a message.
pub(super) fn controls(nova: &Nova, thing: ThingId) -> Option<Controls> {
    let desk = &nova.desk;
    let row = desk.thing(thing)?;
    let board = if row.lane.is_some() {
        row.from.and_then(|id| desk.thing(id)).and_then(|it| it.swarm.as_deref()).filter(|b| b.members.contains(&thing))
    } else {
        Some(row.swarm.as_deref()?)
    };
    let Some(board) = board.filter(|it| it.active() && row.busy()) else { return Some(Controls::Closed) };
    if desk.computer_for(thing).is_none_or(|it| it.reach != nova_desk::Reach::Here) {
        return Some(Controls::Closed);
    }
    if desk.stopping(thing) || board.state == State::Stopping {
        return Some(Controls::Stopping);
    }
    // Only the computer running the check knows when its own deadline passes.
    let in_time = desk.road_of(thing) != Some(nova_desk::HERE) || desk.now() < board.until;
    let hears = in_time
        && board.state == State::Working
        && board.tried < board.attempts
        && (row.lane.is_some() || board.members.iter().any(|&id| worker(nova, thing, id).is_some_and(|it| it.busy())));
    Some(if hears { Controls::Steer } else { Controls::Stop })
}

pub fn panel(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, board: &Swarm) -> NodeId {
    use nova_desk::Reach;
    let reach = nova.desk.computer_for(thing).map(|it| it.reach).unwrap_or_default();
    let here = reach == Reach::Here;
    let away = nova.desk.gone_from(thing);
    let best = board.best.as_ref().and_then(|it| Some((it, it.score?)));
    let author = best.and_then(|(it, _)| worker(nova, thing, it.who));
    let direction = if board.lower { "Lower" } else { "Higher" };
    let target = board.target.map_or_else(
        || format!("{direction} is better"),
        |t| format!("Target {} or {}", number(t), direction.to_lowercase()),
    );
    let finished = !board.active();
    let failed = finished && board.reason == Some(Reason::Failed);
    let incomplete =
        board.state == State::Done && best.is_some() && board.final_requested && board.final_score.is_none();
    let reached = here && !incomplete && board.state == State::Done && board.reason == Some(Reason::Target);
    ui!(retain doc,at =>
        <div class="box-above">
            <div class="team-board">
                <div class="team-bar">
                    <b class="fades" title={&board.words}>{&board.words}</b>
                    if reached { <span class="team-met" role="status">{status(board)}</span> }
                    else if here && incomplete { <span role="status" class="team-failed">"Final check incomplete"</span> }
                    else if here { <span role="status" class:team-failed={failed}>{status(board)}</span> }
                    else { <span role="status">{if reach == Reach::Coming { "Loading" } else { "Last known" }}</span> }
                </div>
                if let Some((says, since)) = &away {
                    <div class="team-away"><span class="fades" title={says}>{says}</span>{|doc: &mut Document, at| crate::clock::ago(doc, at, *since)}</div>
                } else if failed && let Some(row) = nova.desk.thing(thing) {
                    <div class="team-line">
                        <div class="team-failed fades" title={&row.line}>{&row.line}</div>
                        if nova.desk.can_edit_team(thing) {
                            <button id="team-edit" class="act" on:click={press(move |n|edit_failed(n,thing))}>"Edit team"</button>
                        }
                    </div>
                }
                <div class="team-results">
                    if let Some((best, score)) = best {
                        <b class="digits">{format!("Best {}", number(score))}</b>
                        if best.number == 0 {
                            <span>"Starting copy"</span>
                        } else if let Some(row) = author {
                            <button class="team-source fades" title={&row.name} on:click={{let id = row.id; opens(move |n|visit(n, thing, id))}}>
                                {format!("Attempt {} by {}",best.number,row.part.as_ref().unwrap_or(&row.name))}
                            </button>
                        } else {
                            <span>{format!("Attempt {}",best.number)}</span>
                        }
                    }
                    <span class="digits">{target}</span>
                    <span class="digits">{format!("{} of {} attempts",board.tried,board.attempts)}</span>
                    if finished && let Some(score) = board.final_score {
                        <span class="digits">{format!("Final {}",number(score))}</span>
                    }
                </div>
                <div class="team-members">
                    for (i,id) in board.members.iter().copied().enumerate(), key = id.0.to_string() {
                        <div>{|doc: &mut Document, at| member(doc, at, nova, thing, id, i, here.then_some(board.state))}</div>
                    }
                </div>
                if here && finished && !failed && best.is_some_and(|(it, _)| it.number > 0) {
                    {|doc: &mut Document, at| changes(doc, at, nova, thing)}
                }
            </div>
        </div>
    )
}

fn changes(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    use nova_model::Copying;
    let row = nova.desk.thing(thing);
    let copy = row.and_then(|it| it.copy.as_deref());
    let says = match copy {
        None => "Copy unavailable".into(),
        Some(it) if it.is == Copying::Thrown => "Copy discarded".into(),
        Some(it) if it.is == Copying::ToCome => "Copy unavailable".into(),
        Some(it) if it.is == Copying::Taken && it.taken.is_none() => "No changes".into(),
        Some(it) => nova_desk::words::copied(it, false, false),
    };
    let acts = copy.filter(|it| it.waits() || it.undoes()).filter(|_| row.is_some_and(|it| !it.busy() && !it.waits()));
    ui!(retain doc, at =>
        <div class="team-copy">
            <span class="fades" title={&says}>{&says}</span>
            if let Some(copy) = acts {
                {|doc: &mut Document, at| super::crew::take_over(doc, at, nova, thing, "the team", copy, "Review changes")}
            }
        </div>
    )
}

fn member(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    thing: ThingId,
    id: ThingId,
    i: usize,
    state: Option<State>,
) -> NodeId {
    use nova_model::Mark;
    let Some(row) = worker(nova, thing, id) else {
        let loading = nova.desk.computer_for(thing).is_some_and(|it| it.reach == nova_desk::Reach::Coming);
        let says = if loading { "Loading" } else { "Unavailable" };
        return ui!(retain doc, at =>
            <div class="team-member"><b class="fades">{format!("Agent {}", i + 1)}</b><span>{says}</span></div>
        );
    };
    let name = row.part.as_ref().unwrap_or(&row.name);
    let lane = row.lane.as_deref().expect("a team worker has a lane");
    let live = state == Some(State::Working) && row.busy();
    let failed = row.mark == Mark::Stopped;
    let stopping =
        row.busy() && matches!(state, Some(State::Finishing | State::Stopping)) || live && nova.desk.stopping(id);
    let needs = live && !stopping && row.mark == Mark::Asks && !nova.desk.is_answered(nova_desk::Need::Asks(id));
    let about = if failed {
        if row.limit.is_some() {
            "Plan limit"
        } else if row.line.is_empty() {
            "Failed"
        } else {
            &row.line
        }
    } else if stopping {
        "Stopping"
    } else if state == Some(State::Stopped) || !row.busy() && row.line == nova_model::STOPPED {
        "Stopped"
    } else if live && row.waits {
        if row.line.is_empty() { "Waiting" } else { &row.line }
    } else if live
        && let Some(claim) = &lane.claim
        && (nova.desk.road_of(thing) != Some(nova_desk::HERE) || claim.until > nova.desk.now())
    {
        &claim.idea
    } else if let Some(finding) = &lane.finding {
        finding
    } else if live {
        &lane.how
    } else if state.is_none() {
        ""
    } else if row.mark == Mark::Idle && state == Some(State::Working) {
        "Waiting"
    } else {
        "Done"
    };
    let last = lane.last.as_ref().filter(|it| it.who == id);
    ui!(retain doc,at =>
        <button class="team-member" title={format!("{name}\n{about}")} on:click={opens(move|n|visit(n,thing,id))}>
            <b class="fades">{name}</b>
            <span class="fades" class:team-failed={failed}>{about}</span>
            if needs { <span class="team-waits">"Needs you"</span> }
            if let Some(last) = last {
                <span class="digits" title={format!("Attempt {}",last.number)}>{last.score.map_or_else(|| "No score".into(), |it| format!("Last {}",number(it)))}</span>
            }
        </button>
    )
}
