//! What went wrong and needs a hand: an agent that is not signed in or not there, a limit that is reached, a message that
//! did not get through, work that was cut off. One card for each agent or thread, with the button that solves it. What
//! one card is about goes on by itself once it is solved elsewhere.

use super::{AGAIN, BEHIND, Behind, Deed, ERRAND, Errand, Retried, behind, done, errand, put_card, resume};
use crate::{
    Host, accounts, acts, turn,
    updates::{self, Came, InTheWay},
};
use nova_agents::Agent;
use nova_model::health::Who;
use nova_model::{
    AgentInfo, Body, Decided, Decision, DecisionId, Does, Item, ItemId, Kind, Mark, Pick, Profile, RunId, Said, Sent,
    Thing, ThingId, Way, Why,
};
use nova_store::{Keep, Result, Turn, Write};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, sync::Arc};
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
/// What a driver says when its program is not there.
const NOT_HERE: &str = "is not installed on this computer";
const OFFLINE: &str = "No connection to the model. Is this computer online?";
const NO_MODEL: &str = "Your plan does not open this model, or it is gone.";
const OUT: &str = "You are signed out.";
const OUT_OF: &str = "You are signed out of ";

/// An agent speaks to somebody at its own prompt: of sockets, `/login` and `/model`. What a person here can do something
/// about is said in plain words, everything else as it came.
pub fn plain(words: &str) -> Cow<'_, str> {
    let low = words.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|it| low.contains(it));
    if let Some(plan) = ended(words) {
        return format!("{OUT_OF}{}.", nova_model::service(plan)).into();
    }
    let plain = if has(&["run /login", "claude auth login"]) {
        OUT
    } else if has(&["unable to connect to api (", "check your internet connection", "error sending request"]) {
        OFFLINE
    } else if has(&["issue with the selected model", "model is not supported when using"]) {
        NO_MODEL
    } else if nova_model::other_account(words) {
        nova_model::OTHER_ACCOUNT
    } else {
        words
    };
    plain.into()
}

/// The plan whose sign-in is over, as OMP says that. Of a key that one gave it in another way these words are right.
fn ended(words: &str) -> Option<&str> {
    let plan = words.strip_prefix("No API key found for ")?.split_whitespace().next()?;
    plan.strip_suffix('.').filter(|plan| nova_model::has_sign_in(plan))
}

/// The model is there, but not for a program as old as this one.
pub fn needs_newer(words: &str) -> bool {
    let low = words.to_lowercase();
    ["requires a newer version", "not supported in this version", "to the latest version"]
        .iter()
        .any(|it| low.contains(it))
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
        return resume(w, &[(it.thing, vec![target.id])], None).map(drop);
    }
    manual(w, it.thing)
}

fn manual(w: &mut Write, thing: ThingId) -> Result<()> {
    let Some(thread) = w.thing(thing)? else { return Ok(()) };
    let mut card = Decision::new(
        of_thread(thing),
        SOURCE,
        "Check who should answer",
        format!(
            "Nothing was sent again. Choose the agent and model, then use “{}” on the message or write a new one.",
            nova_model::SEND_IT_AGAIN
        ),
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
}

impl Stopped {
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
pub fn stopped(w: &mut Write, thing: ThingId, turn: &Turn, why: &Why, prompt: Option<(ItemId, &Pick)>) -> Result<()> {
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
    };
    errand(w, lookup(thing), &Errand::Look(it))
}

const NO_MODEL_YET: &str = " has no model yet";
const ONCE_THERE: &str = "once it has one";

/// Finds out why, and puts it before the person.
pub async fn look(host: &Arc<Host>, id: Uuid, it: Stopped) -> Result<()> {
    let agent = host.agent_of(&it.agent);
    let old = matches!(&it.why, Why::Failed(words) if needs_newer(words));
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
        (Why::Failed(words), Some(agent)) if nova_model::other_account(words) => host.who_is_in(&**agent).await,
        _ => None,
    };
    let help = agent.map(|a| a.help()).unwrap_or_default();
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
        let again = (Way::new("Try again", Does::Back), Deed::Resume);
        let leave = (Way::new(LEAVE, Does::Back), Deed::Nothing);
<<<<<<< the-base
        let plan = it.plan(&thing).filter(|_| help.no_model);
        let agent_card = |w: &mut Write, plan: Option<&str>, title: &str, then, until, ways| {
            let whose = plan.map_or_else(|| it.agent.clone(), |plan| of_plan(&it.agent, plan));
            with_agent(w, &it, &whose, title, then, until, ways)
        };
        // It may have others, and works on with them.
        let over = matches!(&it.why, Why::Failed(words) if words == OUT || words.starts_with(OUT_OF));
        // One that began after that does not know its models.
        let unknown = matches!(&it.why, Why::Failed(words) if words.starts_with("Model not found: "));
        let has = |plan: &str| info.iter().any(|i| nova_model::services(&i.models).iter().any(|it| it.0 == plan));
        let over = over || unknown && plan.as_deref().is_some_and(|plan| !has(plan));
        let ended = plan.as_deref().filter(|plan| (out || over) && nova_model::has_sign_in(plan));
        if out || ended.is_some() {
||||||| e0b68fc501
        let agent_card =
            |w: &mut Write, title: &str, then, until, ways| with_agent(w, &it, &thing.name, title, then, until, ways);
        if out {
=======
        let refused = w.kept::<Refused>(REFUSED, it.thing.0)?.filter(|refused| refused.key == it.agent);
        if matches!(&it.why, Why::Failed(words) if nova_model::other_account(words)) {
            refuses_no_more(w, it.thing)?;
            // They said yes to this one, and its program stops all the same. The next one is told the talk anew.
            if accounts::goes_on(w, &it.agent, there)? && w.talk(it.thing, &it.agent)?.0.is_some() {
                // Where another one was there when it stopped, that says nothing about this one, and the session is as it was.
                let was = refused.as_ref().and_then(|it| it.who);
                if was.is_none() || accounts::goes_on(w, &it.agent, was)? {
                    w.set_talk(it.thing, &it.agent, None, 0)?;
                }
                return once_more(w, &it);
            }
            let who = refused.and_then(|it| it.who).or(there);
            accounts::refused(w, &it.agent, who)?;
            let own = info.as_ref().map(|i| i.sign_in.clone()).filter(|it| !it.is_empty());
            return other_account(w, &it.agent, &label, own.or(help.sign_in), Some(&it), who);
        }
        let agent_card =
            |w: &mut Write, title: &str, then, until, ways| with_agent(w, &it, &thing.name, title, then, until, ways);
        if out {
>>>>>>> as-it-was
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
            } else {
                (format!("{label} is not signed in"), "once you are signed in")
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
                &format!("{label} is not on this computer"),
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
            let then = if first.0.label == GO_ON_THEN { "then, once you press it here" } else { "when you try again" };
            let whose = plan.as_deref().map_or_else(|| "The plan".into(), nova_model::service);
            let title = format!("{whose}'s limit is reached");
            return agent_card(w, plan.as_deref(), &title, then, until, vec![first, leave]);
        }
        refuses_no_more(w, it.thing)?;
        if let Why::Failed(words) = &it.why
            && let Some(refused) = refused
            && !could
            && stuck.is_empty()
            && ![OFFLINE, NO_MODEL].contains(&words.as_str())
            && !nova_model::no_plan(words)
            && nova_model::folder_gone(words).is_none()
        {
            let title = "It could not open this session again";
            let mut card = Decision::new(of_thread(it.thing), SOURCE, title, words.clone(), w.now);
            card.from.clone_from(&thing.name);
            card.about = Some((it.thing, None));
            card.holds = true;
            card.choices =
                [again.0.label.as_str(), "Tell it all again", LEAVE].map(|it| Way::new(it, Does::Back)).into();
            let (resume, knows) = w.talk(it.thing, &it.agent)?;
            let heard = accounts::heard(w, it.thing, &it.agent)?;
            let behind = Behind {
                anew: Some(Anew { thing: it.thing, key: it.agent.clone(), resume, knows, heard, who: refused.who }),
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
            _ => "Nova or the agent ended in the middle of it.".into(),
        };
        let send = nova_model::SEND_IT_AGAIN;
        let old = nova_model::gone(&it.agent).map(|label| format!("Nova does not run {label} any more"));
        let (title, main, does) = if let Some(old) = &old {
            (&**old, "Choose another model", Does::Model)
        } else if nova_model::no_plan(&words) {
            ("This account has no plan for it", "Another plan", Does::Model)
        } else if states.contains(&Some(Sent::Unsure)) {
            ("Nobody knows whether your message arrived", send, Does::Back)
        } else if nova_model::folder_gone(&words).is_some() {
            ("The folder is gone", "Choose a folder", Does::Folder)
        } else if words == NO_MODEL {
            ("This model is not open to you", "Choose another model", Does::Model)
        } else if words == OFFLINE {
            ("No connection", "Try again", Does::Back)
        } else if states.contains(&Some(Sent::NotSent)) {
            ("Your message was not sent", send, Does::Back)
        } else if it.why == Why::CutOff {
            ("This was cut off in the middle", "Go on", Does::Back)
        } else {
            ("The agent could not go on", "Go on", Does::Back)
        };
        let mut card = Decision::new(of_thread(it.thing), SOURCE, title, words, w.now);
        card.from.clone_from(&thing.name);
        card.about = Some((it.thing, None));
        card.holds = true;
        card.choices = vec![Way::new(main, does), leave.0];
        let mut deeds = vec![Deed::Resume, Deed::Nothing];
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
            let rests = if names.len() > 1 { "they rest" } else { "it rests" };
            (
                format!("{label} is at work in another session"),
                format!(
                    "\"{}\"{more} works with it. Once {rests}, it is updated and your message goes again.",
                    names[0]
                ),
            )
        }
        InTheWay::Outside => (
            format!("{label} runs outside Nova"),
            "Say, in a terminal. Once it has ended there, it is updated and your message goes again.".into(),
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
        resume(w, &behind.waits, None)?;
    }
    Ok(())
}

<<<<<<< the-base
/// One card for all threads that this agent, or this one of its plans, leaves standing.
||||||| e0b68fc501
/// One card for all threads that this agent leaves standing.
=======
const ANOTHER: &str = "This is another account";
const GO_ON_ON_IT: &str = "Go on with your old sessions on it?";

/// Another account is signed in than the one that the old sessions were with. One question for all of them, and one that
/// waits for this agent already waits here. `it`: the session that its program did not go on with.
pub fn other_account(
    w: &mut Write,
    key: &str,
    label: &str,
    sign_in: Option<String>,
    it: Option<&Stopped>,
    who: Option<Who>,
) -> Result<()> {
    let old = Way::new("Use the old account", Does::Open(Kind::Terminal { shell: sign_in.clone() }));
    let ways = [(Way::new("Go on", Does::Back), Deed::Resume)].into_iter();
    let ways = ways.chain(sign_in.map(|_| (old, Deed::Nothing))).chain([(Way::new(LEAVE, Does::Back), Deed::Nothing)]);
    at_agent(w, key, it, label, (ANOTHER, GO_ON_ON_IT, who), None, ways.collect())
}

/// The account that the open question is about. Nothing: none is open. In it nothing: nobody could tell which one.
pub fn asks_about(w: &Write, key: &str) -> Result<Option<Option<Who>>> {
    let id = current(w, key)?;
    let open = w.decision(id)?.is_some_and(|card| card.state == Decided::Open && card.title == ANOTHER);
    Ok(if open { behind(w, id)?.switches.map(|it| it.1) } else { None })
}

/// The old account is there again, so there is nothing to ask, and what waited goes on.
pub fn same_again(w: &mut Write, key: &str) -> Result<()> {
    let id = current(w, key)?;
    if w.decision(id)?.is_some_and(|card| card.state == Decided::Open && card.title == ANOTHER) {
        let behind = behind(w, id)?;
        pass(w, id)?;
        recover(w, id, &behind, None)?;
    }
    Ok(())
}

/// One card for all threads that this agent leaves standing.
>>>>>>> as-it-was
fn with_agent(
    w: &mut Write,
    it: &Stopped,
    whose: &str,
    title: &str,
    then: &str,
    until: Option<i64>,
    ways: Vec<(Way, Deed)>,
) -> Result<()> {
    at_agent(w, &it.agent, Some(it), name, (title, then, None), until, ways)
}

fn at_agent(
    w: &mut Write,
    agent: &str,
    it: Option<&Stopped>,
    name: &str,
    (title, then, who): (&str, &str, Option<Who>),
    until: Option<i64>,
    ways: Vec<(Way, Deed)>,
) -> Result<()> {
    // A chosen card still owns its waits and Undo, even when the same agent fails again. One that is over by itself
    // owns nothing, and stands again.
<<<<<<< the-base
    let mut id = current(w, whose)?;
||||||| e0b68fc501
    let mut id = current(w, &it.agent)?;
=======
    let mut id = current(w, agent)?;
>>>>>>> as-it-was
    let mut before = w.decision(id)?;
    if before.as_ref().is_some_and(|card| matches!(card.state, Decided::Chosen { .. } | Decided::Handled { .. })) {
        id = DecisionId::new();
<<<<<<< the-base
        w.keep(CURRENT, of_agent(whose).0, Some(&id))?;
||||||| e0b68fc501
        w.keep(CURRENT, of_agent(&it.agent).0, Some(&id))?;
=======
        w.keep(CURRENT, of_agent(agent).0, Some(&id))?;
>>>>>>> as-it-was
        before = None;
    }
    if whose != it.agent {
        w.keep(PLANS, of_agent(whose).0, Some(&whose))?;
    }
    let open = before.as_ref().is_some_and(|card| card.state == Decided::Open);
    let Behind { mut waits, mut targets, .. } = if open { behind(w, id)? } else { Behind::default() };
    if let Some(it) = it {
        targets.remove(&it.thing);
        if let Some(target) = &it.target {
            targets.insert(it.thing, target.clone());
        }
        waits.retain(|(thing, _)| *thing != it.thing);
        waits.push((it.thing, it.items.clone()));
    }
    let made = before.map_or(w.now, |b| w.now.max(b.made.saturating_add(1)));
    let mut card = Decision::new(id, SOURCE, title, String::new(), made);
    let name = w.thing(it.thing)?.map(|it| it.name).unwrap_or_default();
    stand_at(&mut card, &waits, &name, then);
    card.until = until;
    card.holds = true;
    let (choices, deeds) = ways.into_iter().unzip();
    card.choices = choices;
    if let Some(it) = it {
        w.keep(WAITS, it.thing.0, Some(&Waiting::Card { id }))?;
    }
    let switches = (title == ANOTHER).then(|| (agent.to_owned(), who));
    put_card(w, card, Behind { switches, deeds, waits, targets, ..Behind::default() })
}

fn stand_at(card: &mut Decision, waits: &[(ThingId, Vec<ItemId>)], name: &str, then: &str) {
    let count = waits.len();
    card.from = if count < 2 { name.into() } else { format!("{count} sessions") };
    card.why = match waits {
        _ if then == GO_ON_ON_IT => then.into(),
        [(_, items)] if !items.is_empty() => format!("Your message waits here. It goes out by itself {then}."),
        [_] => format!("This session stands still. It goes on by itself {then}."),
        _ => format!("{count} sessions stand still. They go on by themselves {then}."),
    };
    card.about = waits.first().map(|(thing, _)| (*thing, None));
    card.also = waits.iter().skip(1).map(|(thing, _)| *thing).collect();
}

/// The card names those that still wait at it.
fn still_stand(w: &Write, card: &mut Decision, behind: &Behind) -> Result<()> {
    let name = match &behind.waits[..] {
        [(one, _)] => w.thing(*one)?.map(|t| t.name).unwrap_or_default(),
        _ => String::new(),
    };
    let then = if card.title == ANOTHER {
        GO_ON_ON_IT
    } else if behind.deeds.iter().any(|it| matches!(it, Deed::ResumeAt(_))) {
        "then, once you press it here"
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
<<<<<<< the-base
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
||||||| e0b68fc501
/// had begun already when a limit was reached says nothing about it: they would send at once and be refused again.
pub fn went_well(w: &mut Write, agent: &str, began: i64) -> Result<()> {
    let id = current(w, agent)?;
    if w.decision(id)?.is_some_and(|card| card.state == Decided::Open && card.made <= began) {
        let behind = behind(w, id)?;
        pass(w, id)?;
        recover(w, id, &behind, None)?;
=======
/// had begun already when a limit was reached says nothing about it: they would send at once and be refused again.
pub fn went_well(w: &mut Write, agent: &str, began: i64) -> Result<()> {
    let id = current(w, agent)?;
    // That another session gets on says nothing about the old ones of another account.
    let over = |card: &Decision| card.state == Decided::Open && card.made <= began && card.title != ANOTHER;
    if w.decision(id)?.is_some_and(|card| over(&card)) {
        let behind = behind(w, id)?;
        pass(w, id)?;
        recover(w, id, &behind, None)?;
>>>>>>> as-it-was
    }
    Ok(())
}

/// Only a thread's own card asks the person to resend even an uncertain message.
pub(super) fn retry(w: &mut Write, id: DecisionId, behind: &mut Behind) -> Result<()> {
    if matches!(&behind.waits[..], [(thing, _)] if of_thread(*thing) == id) {
        behind.waits = resume(w, &behind.waits, Some(id))?;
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

/// Takes back what "Try again" sent, as long as it waits or is at work, and nothing that was said there since. Gives the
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
            started.extend(resume(w, &[(*thing, goes)], by)?);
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
    // Whoever it is now, their old sessions go on only when they say so.
    let another = host.knows_who(agent, info.as_ref().and_then(|it| it.who)).await?;
    host.write(Keep::Disk, |w| {
        if !matches!(w.kept::<Errand>(ERRAND, id)?, Some(Errand::SignedIn { agent: who, terminal: end, asked: made })
            if who == agent && end == terminal && made == asked)
        {
            return Ok(());
        }
        done(w, id)?;
        let is_in = info.is_some_and(|it| it.signed_in == Some(true)) && !another;
        // Somebody may have started something else in it since.
        if is_in
            && let Some(mut it) =
                terminal.map(|it| w.thing(it)).transpose()?.flatten().filter(|it| it.mark == Mark::Seen)
        {
            it.settle(true);
            w.put_thing(it)?;
        }
        let card = current(w, agent)?;
        // Another session may have joined it meanwhile: who is signed in is signed in for all of them.
        if card.0 != id || w.decision(card)?.is_none_or(|it| it.state != Decided::Open) {
            return Ok(());
        }
<<<<<<< the-base
        if !there {
||||||| e0b68fc501
        if info.is_none_or(|i| i.signed_in != Some(true)) {
=======
        if !is_in {
>>>>>>> as-it-was
            return Ok(());
        }
        pass(w, card)?;
        recover(w, card, &behind(w, card)?, None).map(drop)
    })
}
