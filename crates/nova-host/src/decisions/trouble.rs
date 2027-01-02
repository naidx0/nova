//! What went wrong and needs a hand: an agent that is not signed in or not there, a limit that is reached, a message that
//! did not get through, work that was cut off. One card for each agent or thread, with the button that solves it. What
//! one card is about goes on by itself once it is solved elsewhere.

use super::{AGAIN, BEHIND, Behind, Deed, ERRAND, Errand, Retried, behind, done, errand, put_card, resume};
use crate::{
    Host, accounts, acts, mends, turn,
    updates::{self, Came, InTheWay},
};
use nova_agents::Agent;
use nova_model::health::{Used, Who};
use nova_model::{
    AgentInfo, Body, CallState, Decided, Decision, DecisionId, Does, Item, ItemId, Kind, Mark, Pick, Profile, Reason,
    RunId, Said, Sent, Thing, ThingId, Way, Why,
};
use nova_store::{Keep, Result, Turn, Write};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

pub(super) const SOURCE: &str = "trouble";
const GO_ON_THEN: &str = "Go on then";
/// Which agent's card a thread waits at.
const WAITS: &str = "waits";
const CURRENT: &str = "trouble-current";
/// Whose cards are about one of the plans that an agent works with, by the names that they have here.
const PLANS: &str = "trouble-plans";

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Waiting {
    Agent(String),
    Card { id: DecisionId },
}

fn waiting(w: &Write, thing: ThingId) -> Result<Option<DecisionId>> {
    Ok(w.kept::<Waiting>(WAITS, thing.0)?.map(|wait| match wait {
        Waiting::Agent(agent) => of_agent(&agent),
        Waiting::Card { id } => id,
    }))
}

/// One that works with the plans of others stands still for one of them, and works on with the rest: "omp/stencil".
fn of_plan(agent: &str, plan: &str) -> String {
    format!("{agent}/{plan}")
}

/// `agent`: or one of its plans.
fn current(w: &Write, agent: &str) -> Result<DecisionId> {
    let first = of_agent(agent);
    Ok(w.kept(CURRENT, first.0)?.unwrap_or(first))
}

const LEAVE: &str = "Leave it";
const ENDS: &str = " What still runs for it in the background ends.";

/// A session that a limit cut off in its work goes on by itself when that is over within this time. One of a week asks.
const DAY: i64 = 24 * 60 * 60_000;
/// So often, while no step of it is finished in between. Then it asks.
const TIMES: u32 = 3;
/// Those that wait for one plan do not all go on in the same moment: the first one finds out whether it is open.
const APART: i64 = 10_000;
/// Two times so close to each other are of the same limit.
const SAME: i64 = 10 * 60_000;
/// From so much on a plan is used up. Its maker may round that down.
const NEARLY: u8 = 95;
/// The cards of those that go on by themselves, for each agent or plan.
const ALONE: &str = "trouble-alone";
/// Under a session: how often that was, and up to which place of its talk.
const WENT: &str = "trouble-went-on";

#[derive(Default, Serialize, Deserialize)]
struct Went {
    times: u32,
    after: u64,
}

/// What a session does once the limit that cut it off is over.
enum Then {
    Goes(Went),
    /// It did that too often for nothing.
    Tired,
    Asks,
}
/// What a driver says when its program is not there.
const NOT_HERE: &str = "isn't installed on this computer";
const OUT: &str = "You're signed out.";
const RETRY: &str = "Retry";

/// Why a turn ended, and the reason beside it. What a driver says of a request comes with its reason (`known`) and in plain
/// words. What was said elsewhere, say while its program started, gets both here. Nova's own words stay as they are.
pub fn told(label: &str, why: Why, known: Option<Reason>) -> (Why, Option<Reason>) {
    let Why::Failed(words) = why else { return (why, None) };
    if known.is_some() {
        return (Why::Failed(words), known);
    }
    match Reason::of(None, &words) {
        // That somebody is to sign in it says already, and by its name.
        Reason::SignedOut
            if !words.to_lowercase().contains("login") && Reason::SignedOut.says(label, &words) == OUT =>
        {
            (Why::Failed(words), Some(Reason::SignedOut))
        }
        // Of these it is certain whose words they are. Nothing that Nova does by itself follows from a guess.
        it @ (Reason::SignedOut | Reason::NoModel | Reason::Offline | Reason::OtherAccount) => {
            (Why::Failed(it.says(label, &words)), Some(it))
        }
        it @ (Reason::Newer | Reason::NoPlan) => (Why::Failed(words), Some(it)),
        _ => (Why::Failed(words), None),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Target {
    run: RunId,
    id: ItemId,
    pick: Pick,
}

impl Target {
    /// This message was tried once more, in this run.
    fn now_in(&mut self, id: ItemId, run: RunId) {
        if id == self.id {
            self.run = run;
        }
    }

    fn prompt(&self, w: &Write, thing: ThingId) -> Result<Option<Item>> {
        let Some(item) = w.item(self.id)?.filter(|i| i.thing == thing && i.run == Some(self.run)) else {
            return Ok(None);
        };
        let Body::Said(Said { pick: Some(pick), .. }) = &item.body else { return Ok(None) };
        Ok((accounts::resolve(w, thing, pick)? == self.pick).then_some(item))
    }

    /// What goes out when the thread goes on. Nothing in it: it only goes on. None: nobody knows who should answer.
    /// What may have arrived, or is for another agent, stays where it is and holds up nobody.
    fn goes(&self, w: &Write, thread: &Thing, items: &[ItemId]) -> Result<Option<Vec<ItemId>>> {
        let Some(Item { body: Body::Said(prompt), .. }) = self.prompt(w, thread.id)? else { return Ok(None) };
        if prompt.left_out || prompt.sent != if items.contains(&self.id) { Sent::NotSent } else { Sent::Taken } {
            return Ok(None);
        }
        let same =
            |pick: &Pick| -> Result<bool> { Ok(accounts::resolve(w, thread.id, pick)?.agent == self.pick.agent) };
        let mut goes = vec![];
        for &id in items {
            // One that was typed into the turn has its run, one that waited behind it has none.
            if let Some(Item { thing, run, body: Body::Said(said), .. }) = w.item(id)?
                && (thing, said.sent) == (thread.id, Sent::NotSent)
                && run.is_none_or(|run| run == self.run)
                && said.pick.as_ref().map_or(Ok(false), same)?
            {
                goes.push(id);
            }
        }
        let Kind::Thread { pick: Some(pick) } = &thread.kind else { return Ok(None) };
        Ok((!goes.is_empty() || same(pick)?).then_some(goes))
    }
}

/// Retry only the prompt. Steers can share its run, even ones that never got through.
fn once_more(w: &mut Write, it: &Stopped) -> Result<()> {
    if let Some(target) = &it.target
        && let Some(mut item) = target.prompt(w, it.thing)?
        && let Body::Said(said) = &mut item.body
        && matches!(said.sent, Sent::Taken | Sent::NotSent)
        && !said.left_out
    {
        said.sent = Sent::NotSent;
        w.put_item(item)?;
        return resume(w, &[(it.thing, vec![target.id])], None, false).map(drop);
    }
    manual(w, it.thing)
}

fn manual(w: &mut Write, thing: ThingId) -> Result<()> {
    let Some(thread) = w.thing(thing)? else { return Ok(()) };
    let mut card = Decision::new(
        of_thread(thing),
        SOURCE,
        "Choose an agent and model",
        "Nothing was sent again. Choose them, then click “Send again” on the message or write a new one.",
        w.now,
    );
    card.from = thread.name;
    card.about = Some((thing, None));
    card.holds = true;
    card.choices = vec![Way::new(LEAVE, Does::Back)];
    put_card(w, card, Behind { deeds: vec![Deed::Nothing], ..Behind::default() })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stopped {
    thing: ThingId,
    agent: String,
    why: Why,
    /// What the person said and the agent did not get, and what nobody is sure of.
    items: Vec<ItemId>,
    /// The person wants a newer program for it.
    #[serde(default)]
    update: bool,
    #[serde(default)]
    run: Option<RunId>,
    #[serde(default)]
    target: Option<Target>,
    /// Nothing in one that an engine from before wrote.
    #[serde(default)]
    reason: Option<Reason>,
}

impl Stopped {
    fn reason(&self) -> Reason {
        let said = || if let Why::Failed(words) = &self.why { Reason::of(None, words) } else { Reason::Other };
        self.reason.unwrap_or_else(said)
    }

    /// Whose plan was to answer, where an agent works with those of others. Who chose no model has the one that answered.
    fn plan(&self, thread: &Thing) -> Option<String> {
        let now = if let Kind::Thread { pick } = &thread.kind { pick.as_ref() } else { None };
        let pick = self.target.as_ref().map(|it| &it.pick).or(now)?;
        let answers = thread.answers.as_ref().filter(|it| it.agent == nova_model::of_account(&self.agent).0);
        let model = pick.model.as_deref().or_else(|| answers?.model.as_deref())?;
        nova_model::plan_of(model).map(Into::into)
    }
}

const REFUSED: &str = "refused";

/// The sign-in whose program did not open the old talk of a thread again, and who was there then.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Refused {
    key: String,
    who: Option<Who>,
}

pub fn refuses(w: &mut Write, thing: ThingId, key: &str, who: Option<Who>) -> Result<()> {
    w.keep(REFUSED, thing.0, Some(&Refused { key: key.into(), who }))
}

/// It works with one again.
pub fn refuses_no_more(w: &mut Write, thing: ThingId) -> Result<()> {
    match w.kept::<Refused>(REFUSED, thing.0)? {
        Some(_) => w.keep::<Refused>(REFUSED, thing.0, None),
        None => Ok(()),
    }
}

/// A talk as it was before the person let it be told again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Anew {
    thing: ThingId,
    key: String,
    resume: Option<String>,
    knows: u64,
    #[serde(default)]
    heard: Option<accounts::Heard>,
    /// Who the card was about. The person says yes to nobody else.
    #[serde(default)]
    who: Option<Who>,
}

impl Anew {
    pub(super) fn tells(&self, w: &mut Write) -> Result<()> {
        refuses_no_more(w, self.thing)?;
        accounts::hears(w, self.thing, &self.key, Some(&accounts::Heard::lets(self.who)))?;
        w.set_talk(self.thing, &self.key, None, 0)
    }

    pub(super) fn back(&self, w: &mut Write) -> Result<()> {
        accounts::hears(w, self.thing, &self.key, self.heard.as_ref())?;
        w.set_talk(self.thing, &self.key, self.resume.as_deref(), self.knows)
    }
}

fn lookup(thing: ThingId) -> Uuid {
    Uuid::new_v5(&thing.0, b"look")
}

/// They pressed that at the card of this thread.
pub fn updates(w: &mut Write, it: &Stopped) -> Result<()> {
    errand(w, lookup(it.thing), &Errand::Look(Stopped { update: true, ..it.clone() }))
}

fn of_thread(thing: ThingId) -> DecisionId {
    DecisionId(Uuid::new_v5(&thing.0, SOURCE.as_bytes()))
}

fn of_agent(agent: &str) -> DecisionId {
    DecisionId(Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("nova {SOURCE} {agent}").as_bytes()))
}

/// A turn has ended without being done, in the write that says so.
pub fn stopped(
    w: &mut Write,
    thing: ThingId,
    turn: &Turn,
    (why, reason): (&Why, Option<Reason>),
    prompt: Option<(ItemId, &Pick)>,
) -> Result<()> {
    // Its routine sees to it. Where the person writes on in what is left of one, only they can say who may hear it.
    if w.thing(thing)?.is_some_and(|thing| thing.routine.is_some()) {
        let mine = match prompt {
            Some((id, _)) => {
                matches!(w.item(id)?, Some(Item { body: Body::Said(Said { by: nova_model::Who::Me, .. }), .. }))
            }
            None => false,
        };
        if !mine || w.kept::<Refused>(REFUSED, thing.0)?.is_none() {
            return refuses_no_more(w, thing);
        }
    }
    let newest = w.newest(thing, 0, 200)?;
    let Some(rev) = newest.first().map(|item| item.rev) else { return Ok(()) };
    // Only what this very end left behind. What the person left lying before that is their business.
    let left = |body: &Body| matches!(body, Body::Said(said) if matches!(said.sent, Sent::NotSent | Sent::Unsure));
    let mut items: Vec<_> = newest.iter().filter(|i| i.rev == rev && left(&i.body)).map(|i| i.id).collect();
    items.reverse();
    let target = prompt.map(|(id, pick)| Target { run: turn.run, id, pick: pick.clone() });
    if let Some(target) = &target
        && !items.contains(&target.id)
        && let Some(item) = w.item(target.id)?
        && item.thing == thing
        && item.run == Some(turn.run)
        && left(&item.body)
    {
        items.insert(0, target.id);
    }
    let it = Stopped {
        thing,
        agent: turn.agent.clone(),
        why: why.clone(),
        items,
        update: false,
        run: Some(turn.run),
        target,
        reason,
    };
    errand(w, lookup(thing), &Errand::Look(it))
}

const NO_MODEL_YET: &str = " has no model yet";
const ONCE_THERE: &str = "once it has one";
const ONCE_PRESSED: &str = "then, once you press it here";

/// Finds out why, and puts it before the person.
pub async fn look(host: &Arc<Host>, id: Uuid, it: Stopped) -> Result<()> {
    let agent = host.agent_of(&it.agent);
    let reason = it.reason();
    let old = reason == Reason::Newer;
    let (mut came, mut way) = (Came::Not, None);
    if let Some(agent) = agent.as_ref().filter(|_| old && (it.update || host.may_renew())) {
        loop {
            if !waits_for_the_program(host, id, &it, &**agent, &mut way).await? {
                return Ok(());
            }
            came = host.renew(&**agent, true).await;
            if came != Came::Busy {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    }
    let newer = came == Came::Newer;
    let could = old && !it.update && agent.as_ref().is_some_and(|agent| host.could_renew(&**agent));
    let stuck = if it.update { host.stuck(nova_model::of_account(&it.agent).0) } else { String::new() };
    let info = match (&it.why, &agent) {
        (Why::Failed(_), Some(agent)) => Some(host.look(&**agent, crate::By::Nova).await),
        _ => None,
    };
    // Its program said so in the middle of a turn, and nobody has looked yet who is there.
    let there = match (&it.why, &agent) {
        (Why::Failed(words), Some(agent)) if words == nova_model::ANOTHER_ACCOUNT => host.who_is_in(&**agent).await,
        _ => None,
    };
    // What was said here may be told again to whoever is signed in now.
    let knows = host.write(Keep::Soon, |w| w.talk(it.thing, &it.agent))?.0.is_some();
    let tells = match agent.as_ref().filter(|_| knows) {
        Some(agent) => host.withholds(it.thing, &it.agent, &**agent).await.is_none(),
        None => false,
    };
    let behind = tells && (host.has_jobs(it.thing) || host.goes_on(it.thing).await);
    let help = agent.map(|a| a.help()).unwrap_or_default();
    let used = if matches!(it.why, Why::Limit { .. }) { host.core().plans.clone() } else { vec![] };
    host.write(Keep::Disk, |w| {
        // A retry retires this look. Another failure can already own the same slot.
        if !matches!(w.kept::<Errand>(ERRAND, id)?, Some(Errand::Look(current)) if current == it) {
            return Ok(());
        }
        done(w, id)?;
        // It went on meanwhile, or the person put it away.
        let Some(thing) = w.thing(it.thing)?.filter(|t| t.mark == Mark::Stopped && !t.settled) else { return Ok(()) };
        if newer {
            return once_more(w, &it);
        }
        let label = info.as_ref().map_or(it.agent.as_str(), |i| &i.label).to_owned();
        let out = info.as_ref().is_some_and(|i: &AgentInfo| i.signed_in == Some(false));
        let gone = matches!(&it.why, Why::Failed(words) if words.contains(NOT_HERE));
        let again = (Way::new(RETRY, Does::Back), Deed::Resume);
        let leave = (Way::new(LEAVE, Does::Back), Deed::Nothing);
        let plan = it.plan(&thing).filter(|_| help.no_model);
        let agent_card = |w: &mut Write, plan: Option<&str>, title: &str, then, until, ways| {
            let whose = plan.map_or_else(|| it.agent.clone(), |plan| of_plan(&it.agent, plan));
            with_agent(w, &it, &whose, title, then, until, ways)
        };
        // It may have others, and works on with them.
        let over = reason == Reason::SignedOut;
        // One that began after that does not know its models.
        let unknown = matches!(&it.why, Why::Failed(words) if words.starts_with("Model not found: "));
        let has = |plan: &str| info.iter().any(|i| nova_model::services(&i.models).iter().any(|it| it.0 == plan));
        let over = over || unknown && plan.as_deref().is_some_and(|plan| !has(plan));
        let ended = plan.as_deref().filter(|plan| (out || over) && nova_model::has_sign_in(plan));
        // Its program may say that somebody is signed in, and the one that it asked says no.
        if out || ended.is_some() || over && !help.no_model {
            // Its own words know where its program is: an app that was opened from the Dock has none of them on its way.
            let own = info.as_ref().map(|i| i.sign_in.clone()).filter(|it| !it.is_empty());
            let sign = own.or(help.sign_in).map(|c| {
                let shell = Some(ended.map_or_else(|| c.clone(), |plan| format!("{c} {plan}")));
                (Way::new("Sign in", Does::Open(Kind::Terminal { shell })), Deed::Nothing)
            });
            let (title, then) = if let Some(plan) = ended {
                (format!("{label} is signed out of {}", nova_model::service(plan)), "once you are signed in")
            } else if help.no_model {
                (format!("{label}{NO_MODEL_YET}"), ONCE_THERE)
            } else if let Why::Failed(words) = &it.why
                && let Some(expired) = words.strip_suffix(" expired.")
            {
                (format!("{expired} expired"), "once you are signed in")
            } else {
                (format!("{label} isn't signed in"), "once you are signed in")
            };
            return agent_card(w, ended, &title, then, None, sign.into_iter().chain([again, leave]).collect());
        }
        if gone {
            let get = help.get.map(|url| {
                (Way::new("Get it", Does::Open(Kind::Page { url: url.into(), profile: Profile::Mine })), Deed::Nothing)
            });
            return agent_card(
                w,
                None,
                &format!("{label} isn't installed on this computer"),
                "when you try again",
                None,
                get.into_iter().chain([again, leave]).collect(),
            );
        }
        if let Why::Limit { until } = it.why {
            let first = match until.filter(|until| *until > w.now) {
                Some(until) => (Way::new(GO_ON_THEN, Does::Back), Deed::ResumeAt(until)),
                None => again,
            };
            let then = if first.0.label == GO_ON_THEN { ONCE_PRESSED } else { "when you try again" };
            let title = plan.as_deref().map_or_else(
                || "Plan limit reached".into(),
                |plan| format!("{} plan limit reached", nova_model::service(plan)),
            );
            // That it was to be open by now helps nobody: it was refused all the same.
            let until = until.filter(|until| *until > w.now);
            if let Some(until) = until {
                let of = plan.as_deref().map_or_else(|| it.agent.clone(), |plan| of_plan(&it.agent, plan));
                match by_itself(w, host.nova, &it, until, &used)? {
                    Then::Goes(went) => return alone(w, &it, &of, &title, until, Some(went)),
                    Then::Tired => return alone(w, &it, &of, &title, until, None),
                    Then::Asks => {}
                }
            }
            return agent_card(w, plan.as_deref(), &title, then, until, vec![first, leave]);
        }
        let refused = w.kept::<Refused>(REFUSED, it.thing.0)?.filter(|refused| refused.key == it.agent);
        refuses_no_more(w, it.thing)?;
        if let Why::Failed(words) = &it.why
            && (refused.is_some() || words == nova_model::ANOTHER_ACCOUNT)
            && !could
            && stuck.is_empty()
            && ![Reason::Offline, Reason::NoModel, Reason::NoPlan].contains(&reason)
            && nova_model::folder_gone(words).is_none()
        {
            let another = words == nova_model::ANOTHER_ACCOUNT;
            let (title, anew) = if another {
                ("Another account is signed in", "Go on with this account")
            } else {
                ("Couldn't reopen this session", "Tell it all again")
            };
            let mut card = Decision::new(of_thread(it.thing), SOURCE, title, words.clone(), w.now);
            card.from.clone_from(&thing.name);
            card.about = Some((it.thing, None));
            card.holds = true;
            card.choices = [again.0.label.as_str(), anew, LEAVE].map(|it| Way::new(it, Does::Back)).into();
            let (resume, knows) = w.talk(it.thing, &it.agent)?;
            let heard = accounts::heard(w, it.thing, &it.agent)?;
            let behind = Behind {
                anew: Some(Anew {
                    thing: it.thing,
                    key: it.agent.clone(),
                    resume,
                    knows,
                    heard,
                    who: refused.and_then(|it| it.who).or(there),
                }),
                deeds: vec![Deed::Resume, Deed::Resume, Deed::Nothing],
                waits: vec![(it.thing, it.items.clone())],
                ..Behind::default()
            };
            return put_card(w, card, behind);
        }
        // Whoever started this helper hears of it and deals with it.
        let chain = w.chain(it.thing)?;
        if chain.by.is_some() && chain.hops > 0 {
            return Ok(());
        }
        let sent = |id: &ItemId| -> Result<Option<Sent>> {
            Ok(w.item(*id)?.and_then(|i| if let Body::Said(said) = i.body { Some(said.sent) } else { None }))
        };
        let states = it.items.iter().map(sent).collect::<Result<Vec<_>>>()?;
        let words = match &it.why {
            _ if !stuck.is_empty() => stuck,
            Why::Failed(words) => words.clone(),
            _ => "Nova or the agent closed before it finished.".into(),
        };
        let send = nova_model::SEND_IT_AGAIN;
        // That message has a button of its own for it, and here it is called the same.
        let unsent = states.contains(&Some(Sent::NotSent));
        let old = nova_model::gone(&it.agent).map(|label| format!("Nova no longer supports {label}"));
        // The line itself is what one has to know. Nothing is left to say below it.
        let said = words.trim_end_matches('.').to_owned();
        let (title, main, does) = if let Some(old) = &old {
            (&**old, "Choose another model", Does::Model)
        } else if reason == Reason::NoPlan {
            ("This account's plan doesn't include it", "Choose another plan", Does::Model)
        } else if states.contains(&Some(Sent::Unsure)) {
            ("Nova can't tell if your message arrived", send, Does::Back)
        } else if nova_model::folder_gone(&words).is_some() {
            ("The folder no longer exists", "Choose a folder", Does::Folder)
        } else if matches!(reason, Reason::TooLong | Reason::History | Reason::File) {
            (&*said, if unsent { send } else { RETRY }, Does::Back)
        } else if reason == Reason::Silent {
            (&*said, if unsent { send } else { "Resume" }, Does::Back)
        } else if reason == Reason::NoModel {
            ("You don't have access to this model", "Choose another model", Does::Model)
        } else if reason == Reason::Offline {
            ("No connection", if unsent { send } else { RETRY }, Does::Back)
        } else if unsent {
            ("Your message wasn't sent", send, Does::Back)
        } else if it.why == Why::CutOff {
            ("This was interrupted", "Go on", Does::Back)
        } else {
            ("The agent couldn't continue", RETRY, Does::Back)
        };
        let mut words = if title == said { String::new() } else { words };
        let about = it.target.as_ref().map(|it| it.id).or(it.items.first().copied());
        let about = about.filter(|_| tells && !could).map_or(Ok(None), |id| w.item(id))?;
        let fresh = about.map_or(Ok(None), |item| mends::offers(w, &item, &it.agent, reason))?;
        if let Some(ends) = fresh {
            if !words.is_empty() {
                words = format!("{}. ", words.trim_end_matches('.'));
            }
            words += nova_model::FORGETS;
            words += if ends || behind { ENDS } else { "" };
        }
        let mut card = Decision::new(of_thread(it.thing), SOURCE, title, words, w.now);
        card.from.clone_from(&thing.name);
        card.about = Some((it.thing, None));
        card.holds = true;
        card.choices = vec![Way::new(main, does), leave.0];
        let mut deeds = vec![Deed::Resume, Deed::Nothing];
        if fresh.is_some() {
            card.choices.insert(1, Way::new(nova_model::START_FRESH, Does::Final));
            deeds.insert(1, Deed::Resume);
        }
        if could {
            card.choices.insert(0, Way::new("Update", Does::Final));
            deeds.insert(0, Deed::Resume);
        }
        put_card(
            w,
            card,
            Behind {
                update: could.then(|| it.clone()),
                deeds,
                fresh: fresh.map(|_| (it.thing, it.agent.clone())),
                waits: vec![(it.thing, it.items.clone())],
                ..Behind::default()
            },
        )
    })
}

/// Until nobody works with the program of this agent any more. Meanwhile a card says who does. False: the person let it be,
/// or the session went on.
/// `said`: what stands on the card already.
async fn waits_for_the_program(
    host: &Arc<Host>,
    id: Uuid,
    it: &Stopped,
    agent: &dyn Agent,
    said: &mut Option<InTheWay>,
) -> Result<bool> {
    loop {
        // A session may have to let go of it first, and the person can let it be meanwhile.
        let way = host.in_the_way(agent).await;
        let goes = host.write(Keep::Disk, |w| {
            let still = matches!(w.kept::<Errand>(ERRAND, id)?, Some(Errand::Look(current)) if current == *it);
            let Some(thing) = w.thing(it.thing)?.filter(|t| still && t.mark == Mark::Stopped && !t.settled) else {
                return Ok(false);
            };
            let card = w.decision(of_thread(it.thing))?;
            if said.is_some() && matches!(card.map(|it| it.state), Some(Decided::Chosen { choice, .. }) if choice > 0) {
                done(w, id)?;
                return Ok(false);
            }
            if let Some(way) = way.as_ref().filter(|way| said.as_ref() != Some(*way)) {
                in_use(w, it, &thing, &agent.label(), way)?;
            }
            Ok(true)
        })?;
        if !goes || way.is_none() {
            return Ok(goes);
        }
        *said = way;
        tokio::time::sleep(updates::AGAIN).await;
    }
}

fn in_use(w: &mut Write, it: &Stopped, thing: &Thing, label: &str, way: &InTheWay) -> Result<()> {
    let (title, why) = match way {
        InTheWay::Sessions(names) => {
            let more = if names.len() > 1 { format!(" and {} more", names.len() - 1) } else { String::new() };
            let (uses, rests) = if names.len() > 1 { ("are", "they finish") } else { ("is", "it finishes") };
            (
                format!("{label} is working in another session"),
                format!(
                    "\"{}\"{more} {uses} using it. When {rests}, Nova updates it and sends your message again.",
                    names[0]
                ),
            )
        }
        InTheWay::Outside => (
            format!("{label} is running outside Nova"),
            "For example, in a terminal. When it closes, Nova updates it and sends your message again.".into(),
        ),
    };
    let mut card = Decision::new(of_thread(it.thing), SOURCE, &title, why, w.now);
    card.from.clone_from(&thing.name);
    card.about = Some((it.thing, None));
    card.holds = true;
    card.choices = vec![Way::new("Update", Does::Final), Way::new(LEAVE, Does::Back)];
    let update = Some(Stopped { update: true, ..it.clone() });
    let waits = vec![(it.thing, it.items.clone())];
    put_card(w, card, Behind { update, deeds: vec![Deed::Resume, Deed::Nothing], waits, ..Behind::default() })
}

/// The person chose another model, another account or another folder. When its card asked for that, it goes on.
pub fn chose(w: &mut Write, thing: ThingId, does: &Does) -> Result<()> {
    let id = of_thread(thing);
    if w.decision(id)?
        .is_some_and(|card| card.state == Decided::Open && card.choices.first().is_some_and(|it| it.does == *does))
    {
        let behind = behind(w, id)?;
        pass(w, id)?;
        resume(w, &behind.waits, None, false)?;
    }
    Ok(())
}

/// One card for all threads that this agent, or this one of its plans, leaves standing.
fn with_agent(
    w: &mut Write,
    it: &Stopped,
    whose: &str,
    title: &str,
    then: &str,
    until: Option<i64>,
    ways: Vec<(Way, Deed)>,
) -> Result<()> {
    // A chosen card still owns its waits and Undo, even when the same agent fails again. One that is over by itself
    // owns nothing, and stands again.
    let mut id = current(w, whose)?;
    let mut before = w.decision(id)?;
    if before.as_ref().is_some_and(|card| matches!(card.state, Decided::Chosen { .. } | Decided::Handled { .. })) {
        id = DecisionId::new();
        w.keep(CURRENT, of_agent(whose).0, Some(&id))?;
        before = None;
    }
    if whose != it.agent {
        w.keep(PLANS, of_agent(whose).0, Some(&whose))?;
    }
    let open = before.as_ref().is_some_and(|card| card.state == Decided::Open);
    let Behind { mut waits, mut targets, .. } = if open { behind(w, id)? } else { Behind::default() };
    targets.remove(&it.thing);
    if let Some(target) = &it.target {
        targets.insert(it.thing, target.clone());
    }
    waits.retain(|(thing, _)| *thing != it.thing);
    waits.push((it.thing, it.items.clone()));
    let made = before.map_or(w.now, |b| w.now.max(b.made.saturating_add(1)));
    let mut card = Decision::new(id, SOURCE, title, String::new(), made);
    let name = w.thing(it.thing)?.map(|it| it.name).unwrap_or_default();
    stand_at(&mut card, &waits, &name, then);
    card.until = until;
    card.holds = true;
    let (choices, deeds) = ways.into_iter().unzip();
    card.choices = choices;
    // A message that did not go has a button of its own for that, and here it is called the same.
    let mut unsent = waits.iter().flat_map(|(_, items)| items).peekable();
    let is = |id: &ItemId| -> Result<bool> {
        Ok(matches!(w.item(*id)?.map(|it| it.body), Some(Body::Said(said)) if said.sent == Sent::NotSent))
    };
    if unsent.peek().is_some() && unsent.map(is).collect::<Result<Vec<_>>>()?.into_iter().all(|it| it) {
        for way in card.choices.iter_mut().filter(|it| it.label == RETRY) {
            way.label = nova_model::SEND_IT_AGAIN.into();
        }
    }
    w.keep(WAITS, it.thing.0, Some(&Waiting::Card { id }))?;
    put_card(w, card, Behind { deeds, waits, targets, ..Behind::default() })
}

/// Only what the limit cut off in its work, and not when it is long or about money: nobody is to pay for what they did not press.
fn by_itself(w: &Write, nova: ThingId, it: &Stopped, until: i64, used: &[Used]) -> Result<Then> {
    if until - w.now > DAY || long(it, until, used) || w.thing(nova)?.is_some_and(|it| it.stays) {
        return Ok(Then::Asks);
    }
    let newest = w.newest(it.thing, 0, 200)?;
    let came = |body: &Body| {
        !matches!(
            body,
            Body::Said(_) | Body::Note(_) | Body::Compacted(_) | Body::Speaks(_) | Body::Ended(_) | Body::Did(_)
        )
    };
    if newest.iter().any(|item| item.run == it.run && matches!(&item.body, Body::Ended(it) if it.pays)) {
        return Ok(Then::Asks);
    }
    if it.run.is_none() || !newest.iter().any(|item| item.run == it.run && came(&item.body)) {
        return Ok(Then::Asks);
    }
    let before = w.kept::<Went>(WENT, it.thing.0)?.unwrap_or_default();
    let finished = |body: &Body| match body {
        Body::Call(call) => call.state == CallState::Done,
        Body::Ended(ended) => ended.why == Why::Done,
        _ => false,
    };
    let times = if newest.iter().any(|item| item.n > before.after && finished(&item.body)) { 0 } else { before.times };
    let after = newest.iter().map(|item| item.n).max().unwrap_or_default();
    Ok(if times < TIMES { Then::Goes(Went { times: times + 1, after }) } else { Then::Tired })
}

/// Whether it is a stretch of a day or more that is used up until then, as that of a week in its last hours.
fn long(it: &Stopped, until: i64, used: &[Used]) -> bool {
    let model = it.target.as_ref().and_then(|target| target.pick.model.as_deref());
    used.iter().filter(|used| used.agent == it.agent).flat_map(|used| &used.spans).any(|span| {
        span.minutes.is_some_and(|minutes| i64::from(minutes) * 60_000 >= DAY)
            && span.percent >= NEARLY
            && span.until.is_some_and(|it| (it - until).abs() < SAME)
            && model.is_none_or(|model| span.counts(model))
    })
}

/// A card for this session alone, so that "Do not" is said for no other. `went`: it is chosen already, and goes on then.
fn alone(w: &mut Write, it: &Stopped, whose: &str, title: &str, until: i64, went: Option<Went>) -> Result<()> {
    let id = DecisionId::new();
    let waits = vec![(it.thing, it.items.clone())];
    let name = w.thing(it.thing)?.map(|it| it.name).unwrap_or_default();
    let mut card = Decision::new(id, SOURCE, title, String::new(), w.now);
    (card.until, card.holds) = (Some(until), true);
    card.choices = [GO_ON_THEN, LEAVE].map(|label| Way::new(label, Does::Back)).into();
    let targets = it.target.iter().map(|target| (it.thing, target.clone())).collect();
    let mut all = alone_at(w, whose)?;
    let mut at = until;
    for (_, other) in &all {
        if let Some(Deed::ResumeAt(other)) = other.deeds.first()
            && (other - until).abs() < SAME
        {
            at = at.max(other + APART);
        }
    }
    let mut behind = Behind {
        deeds: vec![Deed::ResumeAt(at), Deed::Nothing],
        waits,
        targets,
        alone: went.is_some(),
        ..Behind::default()
    };
    w.keep(WAITS, it.thing.0, Some(&Waiting::Card { id }))?;
    let Some(went) = went else {
        stand_at(&mut card, &behind.waits, &name, ONCE_PRESSED);
        card.why = format!("It continued automatically three times without finishing. {}", card.why);
        return put_card(w, card, behind);
    };
    stand_at(&mut card, &behind.waits, &name, "then");
    card.state = Decided::Chosen { choice: 0, at: w.now };
    w.keep(WENT, it.thing.0, Some(&went))?;
    all.push((id, Behind::default()));
    w.keep(ALONE, of_agent(whose).0, Some(&all.into_iter().map(|it| it.0).collect::<Vec<_>>()))?;
    put_card(w, card, behind.clone())?;
    super::follow(w, id, SOURCE, &mut behind, 0)
}

/// Who still goes on by itself when this one opens.
fn alone_at(w: &Write, whose: &str) -> Result<Vec<(DecisionId, Behind)>> {
    let mut all = vec![];
    for id in w.kept::<Vec<DecisionId>>(ALONE, of_agent(whose).0)?.unwrap_or_default() {
        let behind = behind(w, id)?;
        if behind.alone && w.decision(id)?.is_some_and(|card| matches!(card.state, Decided::Chosen { .. })) {
            all.push((id, behind));
        }
    }
    Ok(all)
}

/// The person wants none of them to go on by itself any more.
pub fn all_stay(w: &mut Write) -> Result<()> {
    for (_, all) in w.all_kept::<Vec<DecisionId>>(ALONE)? {
        for id in all {
            let chosen = w.decision(id)?.is_some_and(|card| matches!(card.state, Decided::Chosen { .. }));
            if chosen && behind(w, id)?.alone {
                super::undo(w, id)?;
            }
        }
    }
    Ok(())
}

fn stand_at(card: &mut Decision, waits: &[(ThingId, Vec<ItemId>)], name: &str, then: &str) {
    let count = waits.len();
    card.from = if count == 1 { name.into() } else { format!("{count} sessions") };
    card.why = match waits {
        [(_, items)] if !items.is_empty() => format!("Your message is queued here. It sends automatically {then}."),
        [_] => format!("This session is paused. It resumes automatically {then}."),
        _ => format!("{count} sessions are paused. They resume automatically {then}."),
    };
    card.about = waits.first().map(|(thing, _)| (*thing, None));
    card.also = waits.iter().skip(1).map(|(thing, _)| *thing).collect();
}

/// The card names those that still wait at it.
pub(super) fn still_stand(w: &Write, card: &mut Decision, behind: &Behind) -> Result<()> {
    let name = match &behind.waits[..] {
        [(one, _)] => w.thing(*one)?.map(|t| t.name).unwrap_or_default(),
        _ => String::new(),
    };
    let then = if behind.deeds.iter().any(|it| matches!(it, Deed::ResumeAt(_))) {
        ONCE_PRESSED
    } else if card.title.ends_with(NO_MODEL_YET) {
        ONCE_THERE
    } else if card.choices.iter().any(|way| matches!(way.does, Does::Open(Kind::Terminal { .. }))) {
        "once you are signed in"
    } else {
        "when you try again"
    };
    stand_at(card, &behind.waits, &name, then);
    Ok(())
}

/// A thread goes on or was put away.
pub fn over(w: &mut Write, thing: ThingId) -> Result<()> {
    done(w, lookup(thing))?;
    pass(w, of_thread(thing))?;
    let Some(id) = waiting(w, thing)? else { return Ok(()) };
    w.keep::<Waiting>(WAITS, thing.0, None)?;
    let Some(mut card) = w.decision(id)? else { return Ok(()) };
    let mut behind = behind(w, id)?;
    let deed = match card.state {
        Decided::Open => None,
        Decided::Chosen { choice, .. } => behind.deeds.get(choice as usize),
        _ => return Ok(()),
    };
    let Some(index) = behind.waits.iter().position(|(member, _)| *member == thing) else { return Ok(()) };
    behind.waits.remove(index);
    behind.targets.remove(&thing);
    if behind.waits.is_empty() {
        if let Some(Deed::ResumeAt(until)) = deed {
            let job = behind.timer.unwrap_or(id.0);
            if super::scheduled(w, job, id, *until)? {
                done(w, job)?;
            }
        }
        card.state = Decided::Passed { at: w.now };
    } else {
        card.made = w.now.max(card.made.saturating_add(1));
        still_stand(w, &mut card, &behind)?;
    }
    put_card(w, card, behind)
}

pub fn pass(w: &mut Write, id: DecisionId) -> Result<()> {
    if let Some(mut card) = w.decision(id)?.filter(|card| card.state == Decided::Open) {
        card.state = Decided::Passed { at: w.now };
        w.put_decision(card)?;
    }
    Ok(())
}

/// An agent got through a turn that began at this time, so whatever kept others of it from working before is over. One that
/// had begun already when a limit was reached says nothing about it: they would send at once and be refused again. Nor does
/// one with this model say anything about another plan that the agent works with.
pub fn went_well(w: &mut Write, agent: &str, model: Option<&str>, began: i64) -> Result<()> {
    let plan = model.and_then(nova_model::plan_of).map(|plan| of_plan(agent, plan));
    for whose in [Some(agent), plan.as_deref()].into_iter().flatten() {
        let id = current(w, whose)?;
        if w.decision(id)?.is_some_and(|card| card.state == Decided::Open && card.made <= began) {
            let behind = behind(w, id)?;
            pass(w, id)?;
            recover(w, id, &behind, None)?;
        }
        // It is open earlier than it was said. Only who works with the same model knows that.
        let all = alone_at(w, whose)?.into_iter();
        let same = |it: &Behind| it.targets.values().all(|it| it.pick.model.as_deref() == model);
        let mut at = w.now;
        for (id, mut behind) in all.filter(|(_, it)| same(it)).collect::<Vec<_>>() {
            let Some(mut card) = w.decision(id)?.filter(|card| card.made <= began) else { continue };
            let later = |deed: &Deed| matches!(deed, Deed::ResumeAt(until) if *until > at);
            if !behind.deeds.first().is_some_and(later) {
                continue;
            }
            if let Some(job) = behind.timer.take() {
                done(w, job)?;
            }
            card.until = Some(at);
            w.put_decision(card)?;
            behind.deeds[0] = Deed::ResumeAt(at);
            super::follow(w, id, SOURCE, &mut behind, 0)?;
            at += APART;
        }
    }
    Ok(())
}

/// Only a thread's own card asks the person to resend even an uncertain message.
pub(super) fn retry(w: &mut Write, id: DecisionId, behind: &mut Behind) -> Result<()> {
    if matches!(&behind.waits[..], [(thing, _)] if of_thread(*thing) == id) {
        behind.waits = resume(w, &behind.waits, Some(id), false)?;
    } else {
        behind.waits = recover(w, id, behind, Some(id))?;
        let started: super::HashSet<_> = behind.waits.iter().map(|(thing, _)| *thing).collect();
        behind.targets.retain(|thing, _| started.contains(thing));
        if started.is_empty() {
            let mut card = super::found(w, id)?;
            card.state = Decided::Passed { at: w.now };
            w.put_decision(card)?;
        }
    }
    w.keep(BEHIND, id.0, Some(behind))
}

/// Whether one that this is about still stands still.
pub(super) fn stands(w: &Write, card: &Decision) -> Result<bool> {
    for thing in card.about.map(|(thing, _)| thing).iter().chain(&card.also) {
        if w.thing(*thing)?.is_some_and(|it| it.mark == Mark::Stopped && !it.settled) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Takes back what "Retry" sent, as long as it waits or is at work, and nothing that was said there since. Gives the
/// threads where there was something, which stand at the card again.
pub(super) fn take_back(w: &mut Write, card: &mut Decision, behind: &mut Behind) -> Result<Vec<ThingId>> {
    let mut waits = vec![];
    for (thing, items) in std::mem::take(&mut behind.waits) {
        let Some(row) = w.thing(thing)? else { continue };
        let current = w.turn(thing)?.map(|turn| turn.run);
        let (mut any, mut left) = (false, vec![]);
        for id in items {
            let Some((_, before)) = w.kept::<Retried>(AGAIN, id.0)?.filter(|(by, _)| *by == card.id) else { continue };
            w.keep::<Retried>(AGAIN, id.0, None)?;
            let Some(item) = w.item(id)? else { continue };
            let (n, run) = (item.n, item.run);
            let Body::Said(said) = &item.body else { continue };
            if said.sent == Sent::Waiting {
                acts::withdraw(w, &row, item, before)?;
                left.push(id);
            } else if let Some(run) = run.filter(|run| said.sent == Sent::Starting || current == Some(*run)) {
                turn::stop_run(w, run, n)?;
                behind.targets.entry(thing).and_modify(|it| it.now_in(id, run));
            } else {
                continue;
            }
            any = true;
        }
        if any {
            if current.is_none() && w.unfinished(thing)?.is_empty() {
                acts::rests(w, thing)?;
            }
            if of_thread(thing) != card.id {
                w.keep(WAITS, thing.0, Some(&Waiting::Card { id: card.id }))?;
            }
            waits.push((thing, left));
        }
    }
    behind.waits = waits;
    if behind.waits.first().is_some_and(|(thing, _)| of_thread(*thing) != card.id) {
        still_stand(w, card, behind)?;
    }
    Ok(behind.waits.iter().map(|(thing, _)| *thing).collect())
}

/// A missing message is not permission to generate a continuation.
pub(super) fn recover(
    w: &mut Write,
    id: DecisionId,
    behind: &Behind,
    by: Option<DecisionId>,
) -> Result<Vec<(ThingId, Vec<ItemId>)>> {
    let card = super::found(w, id)?;
    let visible: super::HashSet<_> = card.about.map(|(thing, _)| thing).into_iter().chain(card.also).collect();
    let mut started = vec![];
    for (thing, items) in &behind.waits {
        if !visible.contains(thing) || waiting(w, *thing)? != Some(id) {
            continue;
        }
        // Consume this membership before resume calls over again.
        w.keep::<Waiting>(WAITS, thing.0, None)?;
        let Some(thread) = w.thing(*thing)?.filter(|t| t.mark == Mark::Stopped && !t.settled) else { continue };
        if let Some(target) = behind.targets.get(thing)
            && let Some(goes) = target.goes(w, &thread, items)?
        {
            if !behind.alone {
                w.keep::<Went>(WENT, thing.0, None)?;
            }
            started.extend(resume(w, &[(*thing, goes)], by, behind.alone)?);
        } else {
            manual(w, *thing)?;
        }
    }
    Ok(started)
}

/// A terminal in which somebody signed in has ended.
pub fn terminals(host: &Arc<Host>) -> Result<()> {
    let mut all = host.sign_ins();
    host.write(Keep::Soon, |w| {
        all.extend(w.all_kept(PLANS)?.into_iter().map(|(_, whose)| whose));
        for agent in &all {
            let Some(card) = w.decision(current(w, agent)?)?.filter(|card| card.state == Decided::Open) else {
                continue;
            };
            // The very command that stands behind its button.
            let command = card.choices.iter().find_map(|way| match &way.does {
                Does::Open(Kind::Terminal { shell }) => shell.as_deref(),
                _ => None,
            });
            for (terminal, mark) in command.map_or_else(|| Ok(vec![]), |it| w.terminals(it))? {
                // Each of them is looked at once.
                let over = matches!(mark, Mark::Seen | Mark::Stopped);
                if over && w.kept::<bool>("signed", terminal.0)?.is_none() {
                    w.keep("signed", terminal.0, Some(&true))?;
                    errand(
                        w,
                        card.id.0,
                        &Errand::SignedIn {
                            agent: agent.clone(),
                            terminal: (mark == Mark::Seen).then_some(terminal),
                            asked: Some(card.made),
                        },
                    )?;
                }
            }
        }
        Ok(())
    })
}

/// `agent`: or one of its plans. `terminal`: it ended well, so it has nothing to say once the agent is signed in.
pub async fn signed_in(
    host: &Arc<Host>,
    id: Uuid,
    agent: &str,
    terminal: Option<ThingId>,
    asked: Option<i64>,
) -> Result<()> {
    let (name, plan) = agent.split_once('/').map_or((agent, None), |(name, plan)| (name, Some(plan)));
    let there = match host.agent_of(name) {
        Some(agent) => {
            let info = host.look(&*agent, crate::By::Person).await;
            let has = |plan| nova_model::services(&info.models).iter().any(|it| it.0 == plan);
            info.signed_in == Some(true) && plan.is_none_or(has)
        }
        None => false,
    };
    host.write(Keep::Disk, |w| {
        if !matches!(w.kept::<Errand>(ERRAND, id)?, Some(Errand::SignedIn { agent: who, terminal: end, asked: made })
            if who == agent && end == terminal && made == asked)
        {
            return Ok(());
        }
        done(w, id)?;
        let card = current(w, agent)?;
        // Another session may have joined it meanwhile: who is signed in is signed in for all of them.
        if card.0 != id || w.decision(card)?.is_none_or(|it| it.state != Decided::Open) {
            return Ok(());
        }
        if !there {
            return Ok(());
        }
        // Somebody may have started something else in it since.
        if let Some(mut it) = terminal.map(|it| w.thing(it)).transpose()?.flatten().filter(|it| it.mark == Mark::Seen) {
            it.settle(true);
            w.put_thing(it)?;
        }
        pass(w, card)?;
        recover(w, card, &behind(w, card)?, None).map(drop)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::{Call, Ended, WorkspaceId, health::Span};
    use nova_store::Store;

    const HOUR: i64 = 60 * 60_000;

    /// A session in the middle of a turn that the limit of its plan ends.
    fn cut_off(w: &mut Write, thing: ThingId, words: bool) -> Result<Stopped> {
        let run = RunId::new();
        if words {
            let words = Body::Words { text: "I began".into(), done: true };
            w.add(thing, ItemId::new(), Some(run), words)?;
        }
        let why = Why::Limit { until: None };
        w.add(thing, ItemId::new(), Some(run), Body::Ended(Ended { why: why.clone(), ..Ended::default() }))?;
        Ok(Stopped {
            thing,
            agent: "a".into(),
            why,
            items: vec![],
            update: false,
            run: Some(run),
            target: None,
            reason: None,
        })
    }

    fn sessions(w: &mut Write, many: usize) -> Result<Vec<ThingId>> {
        let space = WorkspaceId::new();
        w.put_workspace(nova_model::Workspace::new(space, "Work".into(), None, w.now))?;
        let all: Vec<_> = (0..many).map(|_| ThingId::new()).collect();
        for id in &all {
            let kind = Kind::Thread { pick: Some(Pick { agent: "a".into(), model: None, effort: None }) };
            w.put_thing(Thing { mark: Mark::Stopped, ..Thing::new(*id, space, kind, "One".into(), w.now) })?;
        }
        Ok(all)
    }

    fn with(test: impl FnOnce(&mut Write) -> Result<()>) -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut store = Store::open(&folder.path().join("nova.db"))?;
        store.write(Keep::Soon, test).map(drop)
    }

    fn says(w: &Write, it: &Stopped, until: i64, used: &[Used]) -> Result<&'static str> {
        Ok(match by_itself(w, ThingId::new(), it, until, used)? {
            Then::Goes(_) => "goes",
            Then::Tired => "tired",
            Then::Asks => "asks",
        })
    }

    #[test]
    fn only_work_that_a_short_limit_cut_off_goes_on_by_itself() -> Result<()> {
        with(|w| {
            let all = sessions(w, 2)?;
            let (at, none) = (cut_off(w, all[0], true)?, cut_off(w, all[1], false)?);
            let now = w.now;
            assert_eq!(says(w, &at, now + 5 * HOUR, &[])?, "goes");
            assert_eq!(says(w, &at, now + 25 * HOUR, &[])?, "asks", "longer than a night");
            assert_eq!(says(w, &none, now + 5 * HOUR, &[])?, "asks", "nothing had begun");
            let span = |minutes, percent| Span {
                minutes: Some(minutes),
                model: String::new(),
                percent,
                until: Some(now + 5 * HOUR),
            };
            let used = |spans| {
                let (plan, no) = (String::new(), String::new());
                vec![Used { agent: "a".into(), at: now, spans, plan, others: vec![], amounts: vec![], no, of: None }]
            };
            assert_eq!(says(w, &at, now + 5 * HOUR, &used(vec![span(300, 100)]))?, "goes");
            assert_eq!(says(w, &at, now + 5 * HOUR, &used(vec![span(7 * 24 * 60, 100)]))?, "asks", "that of a week");
            assert_eq!(says(w, &at, now + 5 * HOUR, &used(vec![span(300, 100), span(7 * 24 * 60, 40)]))?, "goes");
            Ok(())
        })
    }

    #[test]
    fn after_three_times_for_nothing_it_asks_and_a_finished_step_counts_anew() -> Result<()> {
        with(|w| {
            let thing = sessions(w, 1)?[0];
            let went = |w: &mut Write, step: bool| {
                if step {
                    let call = Call { state: CallState::Done, ..Call::default() };
                    w.add(thing, ItemId::new(), Some(RunId::new()), Body::Call(call))?;
                }
                let it = cut_off(w, thing, true)?;
                let until = w.now + HOUR;
                let then = says(w, &it, until, &[])?;
                let went = match by_itself(w, ThingId::new(), &it, until, &[])? {
                    Then::Goes(went) => Some(went),
                    _ => None,
                };
                alone(w, &it, "a", "Your plan limit reached", until, went)?;
                Ok::<_, nova_store::Error>(then)
            };
            let all = [false, false, false, false, true].map(|step| went(w, step));
            assert_eq!(all.into_iter().collect::<Result<Vec<_>>>()?, ["goes", "goes", "goes", "tired", "goes"]);
            Ok(())
        })
    }

    #[test]
    fn those_that_wait_for_one_plan_go_on_one_after_the_other() -> Result<()> {
        with(|w| {
            let until = w.now + HOUR;
            for thing in sessions(w, 3)? {
                let it = cut_off(w, thing, true)?;
                alone(w, &it, "a", "Your plan limit reached", until, Some(Went::default()))?;
            }
            let at = |w: &Write| -> Result<Vec<i64>> {
                let all = w.all_kept::<Errand>(ERRAND)?.into_iter();
                let mut all: Vec<_> = all
                    .filter_map(|(_, it)| if let Errand::At { until, .. } = it { Some(until) } else { None })
                    .collect();
                all.sort();
                Ok(all)
            };
            assert_eq!(at(w)?, [until, until + APART, until + 2 * APART]);
            // A turn that began after that went well, so it is open already.
            let now = w.now;
            went_well(w, "a", None, now)?;
            assert_eq!(at(w)?, [now, now + APART, now + 2 * APART]);
            Ok(())
        })
    }

    /// Nobody said "Go on": agents may not talk to each other more than they might before, and nothing is learned from it.
    #[test]
    fn what_goes_on_by_itself_counts_as_said_by_nobody() -> Result<()> {
        with(|w| {
            for (alone, hops, mine) in [(true, 3, 0), (false, 0, 1)] {
                let thing = sessions(w, 1)?[0];
                w.set_chain(thing, nova_store::Chain { hops: 3, ..w.chain(thing)? })?;
                resume(w, &[(thing, vec![])], None, alone)?;
                assert_eq!((w.chain(thing)?.hops, crate::foreign::mine(w, thing)?.len()), (hops, mine), "{alone}");
            }
            Ok(())
        })
    }
}
