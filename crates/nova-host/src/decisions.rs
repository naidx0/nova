//! What the command centre does: decisions and what follows from them, taking them back, and the person's rules.
//!
//! What a press changes here happens in its own transaction, so it counts once. What has to be done beside that is an
//! `Errand`: it is written down in the same transaction, so it is done even when the host dies in between.

pub mod calls;
mod check;
mod clash;
mod github;
pub mod learn;
mod letters;
pub use letters::{mailbox_goes, may_draft, sender_of};
mod mail;
mod outside;
mod pages;
#[cfg(feature = "pretend")]
mod pretend_gh;
mod services;
pub mod sort;
mod trouble;

use crate::{
    Host, acts, copies, foreign, goals, lock, loops, memory, plans, routines, tools::refuse, turn::Order, words::GO_ON,
};
pub use clash::{back, both, keeps, keeps_at, knows, over, stay};
pub use github::GitHub;
pub use mail::{Mailbox, offers_mail};
use nova_model::{
    Act, AskId, AskKind, AskState, Body, Decided, Decision, DecisionId, DoControl, Does, Gone, How, ItemId, Kind, Mark,
    MemoryId, Ms, NoCode, Pick, RoutineId, Row, Rule, RuleId, RunId, Sent, ServerId, Thing, ThingId, WITHOUT_NAME, Way,
    Who, WorkspaceId, servers::May,
};
use nova_store::{Error, Keep, News, Result, Wait, Write, now};
pub(crate) use outside::has_left;
use outside::{Going, Held, Out};
pub use outside::{Source, clean, nothing_goes, watch};
pub use pages::Pages;
#[cfg(feature = "pretend")]
pub use pretend_gh::PretendGh;
use serde::{Deserialize, Serialize};
pub use services::{ALL as SERVICES, Service, Which};
pub use sort::{What, comes, shared, stem, topics};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{Notify, watch as looks},
    time::timeout,
};
use uuid::Uuid;

/// Under these names the store keeps what no window sees.
const BEHIND: &str = "behind";
const ERRAND: &str = "errand";
/// Of a message: the choice that sent it again, and the run that had it before.
const AGAIN: &str = "sent-again";
type Retried = (DecisionId, Option<RunId>);
/// A computer that slept has another clock than its timers, so they are looked at this often.
pub(crate) const TIMER: Duration = Duration::from_secs(30);
/// The longest answer to somebody outside, in bytes.
const REPLY: usize = 20_000;

#[derive(Default)]
pub struct Control {
    wake: Notify,
    /// Errands that somebody is on.
    doing: Mutex<HashSet<Uuid>>,
    pub sources: Mutex<Vec<Arc<dyn Source>>>,
    /// Changes when it is worth looking outside now.
    looks: looks::Sender<u64>,
    /// How often a service was connected or tried again, or said that something is new, by its name: whoever did that waits
    /// for what it brings.
    tried: looks::Sender<HashMap<&'static str, u64>>,
    /// When rules were read for something, lately.
    sorted: Mutex<Vec<Ms>>,
    /// Held while an agent is asked something about what is remembered: many talks can be put away in one press.
    recalls: tokio::sync::Mutex<()>,
}

impl Control {
    pub fn look_again(&self) {
        self.looks.send_modify(|n| *n += 1);
    }

    /// Changes when somebody wants to see what is there now, or a window comes.
    pub fn looks(&self) -> looks::Receiver<u64> {
        self.looks.subscribe()
    }

    /// Whether this command signs in at GitHub. On Windows the program can stand there with its whole place, in quotes.
    pub(crate) fn signs_in(&self, command: &str) -> bool {
        let command = command.replace(".exe\"", "");
        lock(&self.sources).iter().filter_map(|it| it.sign_in()).any(|it| command.contains(it))
    }

    pub fn was_tried(&self, name: &'static str) {
        self.tried.send_modify(|all| *all.entry(name).or_default() += 1);
    }
}

/// What only the host knows about a decision.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Behind {
    /// The first choice brings the program of its agent up to date before the last message goes again. An older Nova, which
    /// does not know this, only sends it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    update: Option<trouble::Stopped>,
    /// The second choice tells the whole talk again, to whoever is signed in there now.
    #[serde(skip_serializing_if = "Option::is_none")]
    anew: Option<trouble::Anew>,
    /// Who is to begin without its memory of this session, when the person chose the second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fresh: Option<(ThingId, String)>,
    /// What each choice does, in their order.
    deeds: Vec<Deed>,
    /// The person took back what a rule decided, so no rule decides it again.
    hands_off: bool,
    /// What a rule chose.
    chose: Option<u32>,
    /// Nova chose this by itself, for a session that the limit of its plan cut off.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    alone: bool,
    /// Threads that stand still because of this, with their messages that did not get through.
    waits: Vec<(ThingId, Vec<ItemId>)>,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    targets: HashMap<ThingId, trouble::Target>,
    /// A fresh job for each press, even after Undo. Older schedules used the decision id.
    #[serde(skip_serializing_if = "Option::is_none")]
    timer: Option<Uuid>,
    /// What it looked like outside when it was asked.
    mark: String,
    /// The question of an agent that a rule answered.
    ask: Option<AskId>,
    /// Where the person's own words go, when that is not the address of the card.
    to: Option<String>,
    /// Who brings it there, when that is not who brought the card.
    via: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Deed {
    #[default]
    Nothing,
    /// The threads that wait go on.
    Resume,
    /// Not before this time.
    ResumeAt(Ms),
    /// It leaves this computer.
    Out(Out),
    /// An agent looks at it, in this workspace and with these words. `thing` is the thread, once there is one.
    Start { workspace: WorkspaceId, text: String, thing: Option<ThingId> },
    /// The same, once the person said in which project. `name`: what it is called where it came from.
    Where { name: String, text: String },
    /// A routine goes on, and tries at once.
    Again(RoutineId),
    /// What a helper changed in its own copy goes into the project, or away.
    Copy { thing: ThingId, take: bool },
}

/// Something to do beside the press that asked for it. It is gone from the store only when it is done.
#[derive(Clone, Debug, Serialize, Deserialize)]
enum Errand {
    /// A thread stopped. Why, and what helps?
    Look(trouble::Stopped),
    /// Is this agent signed in by now? And the terminal where somebody did that.
    SignedIn {
        agent: String,
        #[serde(default)]
        terminal: Option<ThingId>,
        #[serde(default)]
        asked: Option<Ms>,
    },
    /// A decision that goes on by itself at this time.
    At {
        decision: DecisionId,
        until: Ms,
    },
    /// The person may have said there how they want things: `after` this place, and last at this time.
    Learn {
        thing: ThingId,
        after: u64,
        since: Ms,
    },
    /// `away`: they were only made for this, so they go to what is settled.
    /// `marked`: what is to stop there was said in the store, and nothing else does. Their workers only have to look.
    Stop {
        things: Vec<ThingId>,
        away: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        marked: bool,
    },
    /// A new thread begins with these words, by the agent that Nova itself uses.
    Start {
        thing: ThingId,
        workspace: WorkspaceId,
        text: String,
    },
    Out(Going),
    /// The person pressed it, and its service first wants their Allow in the browser.
    Held(Held),
    /// Does a rule of the person decide this?
    Sort(What),
    /// All of a letter is read, and its answer written.
    Letter(DecisionId),
    /// Does this contradict what Nova knows?
    Clash {
        id: MemoryId,
        since: Ms,
        tries: u32,
    },
    /// The person wants to know what an agent thinks of it.
    Check(DecisionId),
}

fn found(w: &Write, id: DecisionId) -> Result<Decision> {
    w.decision(id)?.map_or_else(|| refuse(NoCode::Missing, "This no longer exists."), Ok)
}

fn behind(w: &Write, id: DecisionId) -> Result<Behind> {
    Ok(w.kept(BEHIND, id.0)?.unwrap_or_default())
}

/// Somebody decided it once and took that back.
pub(crate) fn was_taken_back(w: &Write, id: DecisionId) -> Result<bool> {
    Ok(behind(w, id)?.hands_off)
}

fn errand(w: &mut Write, id: Uuid, it: &Errand) -> Result<()> {
    w.keep(ERRAND, id, Some(it))
}

fn scheduled(w: &Write, job: Uuid, id: DecisionId, due: Ms) -> Result<bool> {
    Ok(matches!(w.kept::<Errand>(ERRAND, job)?, Some(Errand::At { decision, until }) if decision == id && until == due))
}

fn done(w: &mut Write, id: Uuid) -> Result<()> {
    w.keep::<Errand>(ERRAND, id, None)
}

fn put_card(w: &mut Write, card: Decision, behind: Behind) -> Result<()> {
    w.keep(BEHIND, card.id.0, Some(&behind))?;
    w.put_decision(card)
}

fn stop_things(w: &mut Write, things: Vec<ThingId>, away: bool) -> Result<()> {
    if things.is_empty() { Ok(()) } else { errand(w, Uuid::now_v7(), &Errand::Stop { things, away, marked: false }) }
}

/// Nova may do there what the person presses. Gives the service when that one first wants their Allow in the browser.
fn lets(w: &Write, card: &Decision) -> Result<Option<ServerId>> {
    let Some((service, _)) = card.there else { return Ok(None) };
    match w.server(service)?.filter(|it| it.on && it.may() > May::Reads) {
        None => refuse(NoCode::Forbidden, "Nova has read-only access there."),
        Some(it) => Ok((!it.takes()).then_some(service)),
    }
}

/// The person chose, by what they had read. Gives the place of that.
pub fn decide(w: &mut Write, id: DecisionId, choice: &str, asked: Ms) -> Result<u32> {
    let it = found(w, id)?;
    // One that is over says so itself.
    let n = it.meant(choice, asked);
    match n {
        None if it.state == Decided::Open => {
            refuse(NoCode::Late, "This changed since you read it, so nothing was done.")
        }
        _ => chosen(w, it, n.unwrap_or_default()).map(|()| n.unwrap_or_default()),
    }
}

fn chosen(w: &mut Write, mut it: Decision, choice: u32) -> Result<()> {
    let id = it.id;
    match it.state {
        Decided::Open if it.busy => return refuse(NoCode::Late, "Your last reply is still being sent."),
        Decided::Open => {}
        Decided::Passed { .. } => return refuse(NoCode::Late, "This is finished and no longer needs an answer."),
        _ => return refuse(NoCode::Late, "This was already answered."),
    }
    match it.choices.get(choice as usize).map(|way| &way.does) {
        None => return refuse(NoCode::Invalid, "This isn't one of the options."),
        Some(Does::Open(_) | Does::Model | Does::Folder) => {
            return refuse(NoCode::Invalid, "This is for information only. There is nothing to answer.");
        }
        Some(Does::Which) => return refuse(NoCode::Invalid, "Choose a project first."),
        Some(Does::Back | Does::There | Does::Final) => {}
    }
    let mut behind = behind(w, id)?;
    if let Some(Deed::Out(out @ Out::Set { .. })) = behind.deeds.get(choice as usize)
        && let Some(service) = lets(w, &it)?
    {
        return outside::waits(w, it, service, out.clone());
    }
    it.state = Decided::Chosen { choice, at: w.now };
    it.came.clear();
    it.busy = matches!(behind.deeds.get(choice as usize), Some(Deed::Out(_)));
    let source = it.source.clone();
    w.put_decision(it)?;
    follow(w, id, &source, &mut behind, choice)
}

/// Does what a choice does. The decision is written down before.
fn follow(w: &mut Write, id: DecisionId, source: &str, behind: &mut Behind, choice: u32) -> Result<()> {
    if let Some(it) = behind.update.as_ref().filter(|_| choice == 0) {
        return trouble::updates(w, it);
    }
    if let Some(it) = behind.anew.as_ref().filter(|_| choice == 1) {
        it.tells(w)?;
    }
    if let Some((thing, agent)) = behind.fresh.as_ref().filter(|_| choice == 1) {
        crate::mends::wants_anew(w, *thing, agent)?;
    }
    match behind.deeds.get_mut(choice as usize) {
        None | Some(Deed::Nothing | Deed::Where { .. }) => Ok(()),
        Some(Deed::Resume) => trouble::retry(w, id, behind),
        Some(Deed::ResumeAt(until)) => {
            let job = Uuid::now_v7();
            errand(w, job, &Errand::At { decision: id, until: *until })?;
            behind.timer = Some(job);
            w.keep(BEHIND, id.0, Some(behind))
        }
        Some(Deed::Again(id)) => routines::again(w, *id),
        Some(Deed::Copy { thing, take }) => copies::wants(w, *thing, take.then_some(Who::Me)),
        Some(Deed::Out(out)) => outside::goes(w, id, behind.via.as_deref().unwrap_or(source), out.clone()),
        Some(Deed::Start { workspace, text, thing }) => {
            let new = ThingId::new();
            *thing = Some(new);
            let (workspace, text) = (*workspace, text.clone());
            errand(w, new.0, &Errand::Start { thing: new, workspace, text })?;
            w.keep(BEHIND, id.0, Some(behind))
        }
    }
}

/// As it was before somebody, or a rule, decided it. No rule decides it again.
pub fn undo(w: &mut Write, id: DecisionId) -> Result<acts::Then> {
    let mut it = found(w, id)?;
    if !it.can_undo() {
        return refuse(NoCode::Late, "This can't be undone.");
    }
    let mut behind = behind(w, id)?;
    if let Some(ask) = behind.ask {
        it.state = Decided::Passed { at: w.now };
        w.put_decision(it)?;
        return ask_again(w, ask);
    }
    let choice = if let Decided::Chosen { choice, .. } = it.state { Some(choice) } else { behind.chose };
    if let Some(it) = behind.anew.as_ref().filter(|_| choice == Some(1)) {
        it.back(w)?;
    }
    let deed = choice.and_then(|choice| behind.deeds.get(choice as usize));
    // Nothing happened yet, so it is the same question, and a press that came before this was answered means it.
    let same = matches!(deed, Some(Deed::ResumeAt(_)));
    match deed {
        // It went on since, so there is nothing to ask any more.
        Some(Deed::Nothing) if it.source == trouble::SOURCE && !trouble::stands(w, &it)? => {
            return refuse(NoCode::Late, "This has already ended.");
        }
        None | Some(Deed::Nothing | Deed::Where { .. }) => {}
        // One that is still on its way there is put back as soon as it is there.
        Some(Deed::Out(out @ Out::Set { .. })) => {
            if !std::mem::replace(&mut it.busy, true) {
                outside::goes(w, id, &it.source, out.back())?;
            }
        }
        Some(Deed::Resume) => {
            let things = trouble::take_back(w, &mut it, &mut behind)?;
            if things.is_empty() {
                return refuse(NoCode::Late, "This has already ended.");
            }
            errand(w, Uuid::now_v7(), &Errand::Stop { things, away: false, marked: true })?;
        }
        Some(Deed::Out(_) | Deed::Copy { .. }) => return refuse(NoCode::Late, "This can't be undone."),
        Some(Deed::Again(id)) => {
            let things = routines::not_again(w, *id, (it.id == id.stuck()).then_some(&it.why))?.into_iter().collect();
            stop_things(w, things, false)?;
        }
        Some(Deed::Start { thing, .. }) => {
            let things: Vec<_> = thing.iter().copied().collect();
            for thing in &things {
                done(w, thing.0)?;
            }
            stop_things(w, things, true)?;
        }
        Some(Deed::ResumeAt(until)) => {
            let job = behind.timer.take().unwrap_or(id.0);
            if !scheduled(w, job, id, *until)? {
                return refuse(NoCode::Late, "This has already ended.");
            }
            done(w, job)?;
        }
    }
    behind.hands_off = true;
    behind.chose = None;
    if std::mem::take(&mut behind.alone) {
        trouble::still_stand(w, &mut it, &behind)?;
    }
    w.keep(BEHIND, id.0, Some(&behind))?;
    if it.source == trouble::SOURCE && !same {
        it.made = w.now.max(it.made.saturating_add(1));
    }
    (it.state, it.later) = (Decided::Open, None);
    it.came.clear();
    w.put_decision(it)?;
    Ok(None)
}

/// Lets threads go on: what did not get through is sent again, else they are told to go on. Gives what goes out now.
/// `by`: the choice that can still be taken back, and with it these messages. `alone`: no person is there, so nothing counts
/// as said by one.
fn resume(
    w: &mut Write,
    waits: &[(ThingId, Vec<ItemId>)],
    by: Option<DecisionId>,
    alone: bool,
) -> Result<Vec<(ThingId, Vec<ItemId>)>> {
    let mut sent = vec![];
    for (thing, items) in waits {
        if w.thing(*thing)?.is_none() {
            continue;
        }
        goals::goes_on(w, *thing)?;
        let mut again = vec![];
        for id in items {
            let Some(mut item) = w.item(*id)? else { continue };
            let Body::Said(said) = &mut item.body else { continue };
            if !matches!(said.sent, Sent::NotSent | Sent::Unsure) {
                continue;
            }
            said.sent = Sent::Waiting;
            // No turn has it now, so whoever hears of it wakes the thread.
            again.push((*id, item.run.take()));
            let n = item.n;
            w.put_item(item)?;
            crate::turn::refused_no_more(w, *id)?;
            crate::rooms::asks_again(w, *thing, n)?;
        }
        if !again.is_empty() {
            if !alone {
                crate::tools::person(w, *thing)?;
            }
            acts::goes_on(w, *thing)?;
        } else if !w.thing(*thing)?.is_some_and(|t| matches!(t.mark, Mark::Working { .. } | Mark::Asks)) {
            let (item, chain) = (ItemId::new(), w.chain(*thing)?);
            acts::generated(w, *thing, item, GO_ON, How::Next, |_| true)?;
            if alone {
                foreign::wrote(w, *thing, item)?;
                w.set_chain(*thing, chain)?;
            }
            plans::goes_on(w, *thing, item, true)?;
            again.push((item, None));
        }
        for (item, run) in by.iter().flat_map(|_| &again) {
            w.keep(AGAIN, item.0, by.map(|by| (by, *run)).as_ref())?;
        }
        sent.push((*thing, again.into_iter().map(|(item, _)| item).collect()));
    }
    Ok(sent)
}

/// The person sends it themselves, so it is not taken back with an earlier choice.
pub fn sent_by_hand(w: &mut Write, item: ItemId) -> Result<()> {
    crate::turn::refused_no_more(w, item)?;
    w.keep::<Retried>(AGAIN, item.0, None)
}

/// What the person does here beside deciding and undoing.
pub fn control(w: &mut Write, it: &DoControl) -> Result<acts::Then> {
    match it {
        DoControl::Reply { decision, text } => {
            let mut card = found(w, *decision)?;
            let to = behind(w, *decision)?.to.or(card.url.clone());
            let Some(url) = to.filter(|_| card.replies) else {
                return refuse(NoCode::Invalid, "You can't reply there.");
            };
            if card.busy {
                return refuse(NoCode::Late, "Your last reply is still being sent.");
            }
            let text = text.trim();
            if text.is_empty() || text.len() > REPLY {
                return refuse(NoCode::Invalid, "This is too long to send there.");
            }
            let out = Out::Say { url, text: text.into() };
            if let Some(service) = lets(w, &card)? {
                return outside::waits(w, card, service, out).map(|()| None);
            }
            outside::goes(w, *decision, &card.source, out)?;
            card.busy = true;
            card.came.clear();
            w.put_decision(card)?;
        }
        DoControl::Check { decision } => check::asks(w, *decision)?,
        DoControl::LookIn { decision, workspace } => {
            let (mut card, mut behind) = (found(w, *decision)?, behind(w, *decision)?);
            let Some(n) = card.choices.iter().position(|way| way.does == Does::Which) else {
                return refuse(NoCode::Late, "This no longer needs an answer.");
            };
            let Some(Deed::Where { name, text }) = behind.deeds.get(n).cloned() else {
                return refuse(NoCode::Invalid, "There is nothing here for an agent to check.");
            };
            if w.workspace(*workspace)?.is_none_or(|space| space.closed) {
                return refuse(NoCode::Missing, "This project no longer exists.");
            }
            outside::is_in(w, &name, *workspace)?;
            behind.deeds[n] = Deed::Start { workspace: *workspace, text, thing: None };
            card.choices[n].does = Does::Back;
            w.keep(BEHIND, decision.0, Some(&behind))?;
            chosen(w, card, n as u32)?;
        }
        DoControl::Rule { id, text } => rule(w, *id, text)?,
        DoControl::DropRule { id } => w.delete_rule(*id)?,
        DoControl::Later { decision, until } => {
            let card = found(w, *decision)?;
            if card.state != Decided::Open {
                return refuse(NoCode::Late, "This no longer needs you.");
            }
            w.put_decision(Decision { later: *until, ..card })?;
        }
        DoControl::AskAgain { ask } => return ask_again(w, *ask),
    }
    Ok(None)
}

fn rule(w: &mut Write, id: RuleId, text: &str) -> Result<()> {
    let text = memory::one_line(text)?;
    let made = match w.row(id.0)? {
        None => w.now,
        Some(Row::Rule(before)) => before.made,
        Some(_) => return refuse(NoCode::Clash, "This already exists."),
    };
    w.put_rule(Rule { id, rev: 0, text, made })
}

/// The question stands again, as one that outlives the turn, and its agent hears that the answer does not count.
fn ask_again(w: &mut Write, ask: AskId) -> Result<acts::Then> {
    let late = || refuse(NoCode::Late, "This answer can't be undone.");
    let Some(item) = w.item(ItemId(ask.0))? else { return late() };
    let Body::Ask(mut again) = item.body else { return late() };
    let id = ItemId(ask.again().0);
    let answered = matches!(again.state, AskState::Answered(_)) && matches!(again.kind, AskKind::Choice { .. });
    if !answered || w.item(id)?.is_some() || w.thing(item.thing)?.is_none() {
        return late();
    }
    // What it was answered can still lie here, with nobody having heard it.
    w.end_wait(ItemId(ask.0))?;
    let tells = crate::tools::meant::asked_again(w, item.thing, ItemId(ask.0), id)?;
    let words = format!(
        "I take back my answer to your question \"{}\". Do nothing more because of it. The question stands again, and my \
         answer comes by itself.",
        if tells { WITHOUT_NAME } else { &again.text }
    );
    (again.id, again.state) = (AskId(id.0), AskState::Open);
    let new = ItemId::new();
    foreign::wrote(w, item.thing, new)?;
    let then = acts::generated(w, item.thing, new, &words, How::Now, |_| true)?;
    w.add(item.thing, id, None, Body::Ask(again))?;
    w.put_wait(&Wait { id, thing: item.thing, upon: None, held: false, answer: None })?;
    crate::tools::shows(w, item.thing)?;
    Ok(then)
}

/// A thread goes on, or the person put it away: nobody has to help it any more.
pub fn helped(w: &mut Write, thing: ThingId) -> Result<()> {
    trouble::over(w, thing)
}

/// A routine went wrong, so often in a row. `rests`: too often, so it does nothing until the person says so. One card
/// for all of it.
pub fn stuck(
    w: &mut Write,
    routine: RoutineId,
    name: &str,
    why: &str,
    about: Option<ThingId>,
    (often, rests): (u32, bool),
) -> Result<()> {
    let (id, title) = match rests {
        true => (routine.stuck(), "Paused after failing three times"),
        false if often > 1 => (routine.went_wrong(), "This failed twice"),
        false => (routine.went_wrong(), "This failed"),
    };
    if rests {
        calms(w, routine)?;
    }
    let mut card = Decision::new(id, "nova", title, why, w.now);
    card.from = name.into();
    card.about = about.map(|thing| (thing, None));
    card.choices = vec![Way::new("Try again", Does::Back), Way::new("Leave it", Does::Back)];
    put_card(w, card, Behind { deeds: vec![Deed::Again(routine), Deed::Nothing], ..Behind::default() })
}

/// Asks what becomes of the changes in a copy, once nobody did anything about them for a day. When only the person can go
/// on, or what it worked towards is over, at once.
pub fn copy_waits(w: &mut Write, thing: &Thing) -> Result<()> {
    let id = DecisionId(Uuid::new_v5(&thing.id.0, b"copy"));
    let Some(copy) = thing.copy.as_ref().filter(|it| it.waits()) else { return trouble::pass(w, id) };
    let only = copy.stuck.is_none() && copy.changed == 0;
    let (title, why) = match only {
        true => ("Discard its separate copy?".into(), format!("This exists only there: {}.", copy.left.join(", "))),
        false => (
            copy.stuck.clone().unwrap_or_else(|| "Apply its changes?".into()),
            "The changes in its separate copy aren't in your project yet.".into(),
        ),
    };
    let mut card = Decision::new(id, "nova", title, why, w.now);
    (card.from, card.about) = (thing.name.clone(), Some((thing.id, None)));
    card.later = (copy.stuck.is_none() && thing.goal.is_none()).then_some(w.now + learn::DAY);
    card.choices =
        vec![Way::new(if only { "Keep it" } else { "Take over" }, Does::Back), Way::new("Throw away", Does::Final)];
    let take = |take| Deed::Copy { thing: thing.id, take };
    put_card(
        w,
        card,
        Behind { deeds: vec![if only { Deed::Nothing } else { take(true) }, take(false)], ..Behind::default() },
    )
}

/// The person saw to a routine elsewhere, or it is gone.
pub fn helps(w: &mut Write, routine: RoutineId) -> Result<()> {
    trouble::pass(w, routine.stuck())?;
    calms(w, routine)
}

/// What went wrong the last time is no question any more.
pub fn calms(w: &mut Write, routine: RoutineId) -> Result<()> {
    trouble::pass(w, routine.went_wrong())
}

pub use trouble::{all_stay, chose, refuses, refuses_no_more, stopped, told, went_well};

/// After every write, under its lock: whether there is something to do here.
pub fn heard(host: &Host, news: &News) {
    let stirs = |row: &Row| match row {
        Row::Decision(_) | Row::Memory(_) => true,
        // Something may have waited for its Allow.
        Row::Server(it) => it.takes() || it.thinks,
        Row::Thing(thing) if thing.mark == Mark::Asks => true,
        Row::Thing(thing) => !matches!(thing.mark, Mark::Working { .. }) || matches!(thing.kind, Kind::Terminal { .. }),
        _ => false,
    };
    if news.rows.iter().any(stirs) {
        host.control.wake.notify_one();
    }
    let sources = lock(&host.control.sources);
    let signed_in = |thing: &Thing| match &thing.kind {
        Kind::Terminal { shell: Some(command) } if matches!(thing.mark, Mark::Seen | Mark::Stopped) => {
            sources.iter().any(|source| source.sign_in() == Some(command.as_str()))
        }
        _ => false,
    };
    // A rule may name a page to look at.
    if news.rows.iter().any(|row| match row {
        Row::Rule(_) | Row::Gone(Gone::Rule(_)) => true,
        Row::Thing(thing) => signed_in(thing),
        _ => false,
    }) {
        host.control.look_again();
    }
}

/// Does what is to be done, each on its own, and sleeps when there is nothing.
pub async fn errands(host: Arc<Host>) {
    let _ = trouble::terminals(&host);
    loop {
        // What cannot be read now is tried with the next word that wakes this.
        let next = host.begin_errands().unwrap_or(None);
        loops::point(&host, "questions");
        let woken = host.control.wake.notified();
        match next {
            Some(next) => _ = timeout(TIMER.min(Duration::from_millis((next - now()).max(1) as u64)), woken).await,
            None => woken.await,
        }
        let _ = trouble::terminals(&host);
    }
}

impl Host {
    pub fn source(&self, name: &str) -> Option<Arc<dyn Source>> {
        lock(&self.control.sources).iter().find(|s| s.name() == name).cloned()
    }

    /// Starts all that is due. Gives when the next one is, if one waits.
    fn begin_errands(self: &Arc<Self>) -> Result<Option<Ms>> {
        // Before the look at the store: what ends in between still stands in what is read here, and would be done twice.
        let doing = lock(&self.control.doing).clone();
        let all = self.write(Keep::Soon, |w| w.all_kept::<Errand>(ERRAND))?;
        let mut next: Option<Ms> = None;
        for (id, it) in all {
            let until = match it {
                Errand::At { until, .. } => until,
                Errand::Learn { since, .. } => self.rested(since),
                Errand::Clash { since, .. } => since,
                Errand::Held(ref it)
                    if !self.write(Keep::Soon, |w| w.server(it.service))?.is_some_and(|it| it.takes()) =>
                {
                    it.until
                }
                _ => 0,
            };
            if until > now() {
                next = Some(next.map_or(until, |next| next.min(until)));
                continue;
            }
            if doing.contains(&id) {
                continue;
            }
            lock(&self.control.doing).insert(id);
            let host = self.clone();
            self.spawn(async move {
                match loops::whole(host.go_and_do(id, it)).await {
                    Some(Ok(())) => {}
                    // A full disk, say.
                    Some(Err(_)) => tokio::time::sleep(Duration::from_secs(5)).await,
                    // It broke. What had begun is looked for first, as after a start.
                    None => tokio::time::sleep(Duration::from_secs(300)).await,
                }
                lock(&host.control.doing).remove(&id);
                host.control.wake.notify_one();
            });
        }
        Ok(next)
    }

    async fn go_and_do(self: &Arc<Self>, id: Uuid, it: Errand) -> Result<()> {
        match it {
            Errand::Look(it) => trouble::look(self, id, it).await,
            Errand::SignedIn { agent, terminal, asked } => trouble::signed_in(self, id, &agent, terminal, asked).await,
            Errand::At { decision, until } => self.write(Keep::Disk, |w| {
                if !scheduled(w, id, decision, until)? || until > w.now {
                    return Ok(());
                }
                done(w, id)?;
                let Some(mut card) = w.decision(decision)? else { return Ok(()) };
                let Decided::Chosen { choice, .. } = card.state else { return Ok(()) };
                let behind = behind(w, decision)?;
                if behind.timer.unwrap_or(decision.0) == id
                    && behind.deeds.get(choice as usize) == Some(&Deed::ResumeAt(until))
                {
                    card.state = Decided::Passed { at: w.now };
                    w.put_decision(card)?;
                    trouble::recover(w, decision, &behind, None)?;
                }
                Ok(())
            }),
            Errand::Out(it) => {
                outside::bring(self, id, it).await?;
                self.control.look_again();
                Ok(())
            }
            Errand::Held(it) => self.write(Keep::Disk, |w| outside::held(w, id, it)),
            Errand::Sort(what) => sort::sort(self, id, what).await,
            Errand::Clash { id: memory, tries, .. } => clash::look(self, id, memory, tries).await,
            Errand::Check(decision) => check::read(self, id, decision).await,
            Errand::Letter(letter) => letters::read(self, id, letter).await,
            Errand::Learn { thing, after, since } => learn::look(self, thing, after, since).await,
            Errand::Start { thing, workspace, text } => {
                let agents = self.for_nova().await;
                self.write(Keep::Disk, |w| {
                    // The person may have undone the choice while agents were checked.
                    if w.kept::<Errand>(ERRAND, id)?.is_none() {
                        return Ok(());
                    }
                    done(w, id)?;
                    let Some(agent) = agents.first() else { return Ok(()) };
                    if w.workspace(workspace)?.is_none() || w.row(thing.0)?.is_some() {
                        return Ok(());
                    }
                    let own = self.nova_pick(w)?.filter(|pick| pick.agent == agent.name());
                    let pick = own.unwrap_or(Pick { agent: agent.name().into(), model: None, effort: None });
                    let kind = Kind::Thread { pick: Some(pick) };
                    let make = Act::Make { id: thing, workspace, kind, name: None };
                    acts::perform(w, &make, Who::Me, self.nova, true, |_| true)?;
                    let first = ItemId::new();
                    foreign::comes(w, thing, "what came into the Inbox")?;
                    foreign::wrote(w, thing, first)?;
                    acts::generated(w, thing, first, &text, How::Next, |_| true).map(drop)
                })
            }
            Errand::Stop { things, away, marked } => {
                for thing in things {
                    if marked {
                        self.change(|_| Ok(((), vec![(thing, Order::Stop)])))?;
                    } else {
                        self.stop_one(thing)?;
                    }
                    if away {
                        self.write(Keep::Disk, |w| {
                            w.thing(thing)?.map_or(Ok(()), |t| w.put_thing(Thing { settled: true, ..t }))
                        })?;
                    }
                }
                self.write(Keep::Disk, |w| done(w, id))
            }
        }
    }

    /// As the person would. One that does not run is stopped already.
    fn stop_one(self: &Arc<Self>, thing: ThingId) -> Result<()> {
        let stop = |w: &mut Write| acts::perform(w, &Act::Stop { thing }, Who::Me, self.nova, true, |_| true);
        match self.change(|w| Ok(((), stop(w)?.into_iter().collect()))) {
            Err(Error::No(_)) => Ok(()),
            done => done,
        }
    }
}
