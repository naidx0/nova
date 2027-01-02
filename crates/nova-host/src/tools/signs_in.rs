//! An agent wants to be signed in on its page (`signIn()`). Its program has ended by then. The person is asked once for each
//! site, in the talk, and then the window signs in by itself, while no program of the agent runs there. The agent hears what
//! came of it and nothing else: not who signed in, and no password is known here at all.

use std::sync::Arc;

use nova_model::{
    Answer, AskKind, AskState, Body, Choice, ItemId, Ms, PageAnswer, PageWant, SignsIn, Thing, ThingId, Wants, WantsIn,
};
use nova_store::{Keep, Result, Write, now};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Host, routines, run};

/// What stands open, by the id of the question.
const ASKED: &str = "signs-in";
/// What the person said to it, by the same id, until the agent has used it.
const SAID: &str = "signs-in-said";
/// So long an answer counts that the agent did not use. "Always here" is for the window to know, so that one stays until then.
const LASTS: Ms = 60 * 60 * 1000;
/// With more of them the person goes to the page and picks there.
const FEW: usize = 4;

const NOBODY: &str =
    "Nobody sits here who could say yes to a sign-in. Go on without it, and say at the end what it was for.";
const NO: &str =
    "The person said no, so nobody signed in. Do not ask for it again. What works without a sign-in goes on.";
/// It looked at the page and passed over the rest.
const OLDER: &str = "You aren't signed in: the window with this page is an older Nova. Tell the person to update it.";
const AGAIN: &str = "Call signIn() there once more.";

#[derive(Serialize, Deserialize)]
struct Asked {
    thing: ThingId,
    origin: String,
    names: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Said {
    thing: ThingId,
    origin: String,
    /// None: the person said no.
    name: Option<String>,
    always: bool,
    at: Ms,
}

enum May {
    Yes {
        name: String,
        always: bool,
    },
    /// What the agent hears in place of it.
    Not(String),
}

/// The person answered. It counts also when the call waits no more. What the agent reads of it says no name.
pub fn answered(w: &mut Write, id: ItemId, answer: &Answer) -> Result<String> {
    let Some(it) = w.kept::<Asked>(ASKED, id.0)? else { return Ok("No".into()) };
    w.keep::<Asked>(ASKED, id.0, None)?;
    let picked = if let Answer::Picked(it) = answer { it.first().map(|it| *it as usize) } else { None };
    let (name, always) = match (&it.names[..], picked) {
        ([name], Some(at @ (0 | 1))) => (Some(name.clone()), at == 1),
        ([_], _) => (None, false),
        (names, at) => (at.and_then(|at| names.get(at)).cloned(), false),
    };
    let says = if name.is_some() { format!("Yes. {AGAIN}") } else { "No".into() };
    let Asked { thing, origin, .. } = it;
    w.keep(SAID, id.0, Some(&Said { thing, origin, name, always, at: now() }))?;
    Ok(says)
}

impl Host {
    /// The window stopped the program at a form to sign in with. `so_far`: what it said until then.
    pub(super) async fn signs_in_there(
        self: &Arc<Self>,
        thing: ThingId,
        proof: &str,
        ids: (Uuid, Uuid),
        page: &Thing,
        wants: WantsIn,
        so_far: String,
    ) -> Result<PageAnswer> {
        let says = |words: &str| format!("{so_far}\n{words}").trim().to_owned();
        let origin = wants.origin.clone();
        let (name, always) = match self.may_sign_in(thing, wants).await? {
            May::Yes { name, always } => (name, always),
            May::Not(words) => return Ok(PageAnswer { text: says(&words), ..Default::default() }),
        };
        let signs_in = Some(SignsIn { origin: origin.clone(), name: name.clone(), always });
        let done = self.in_page(thing, proof, ids, page, (PageWant::Look, signs_in)).await?;
        if done.ok && !done.signed_in {
            return Ok(PageAnswer { text: says(OLDER), ..Default::default() });
        }
        if done.signed_in {
            let site = nova_model::house_of(&origin);
            let as_whom = if name.trim().is_empty() { String::new() } else { format!(" as {}", name.trim()) };
            let note = Body::Note(format!("Signed in to {site}{as_whom}."));
            self.write(Keep::Disk, |w| {
                let run = run(w, thing)?;
                w.add(thing, ItemId::new(), run, note)
            })?;
        }
        Ok(PageAnswer { text: says(&done.text), ..done })
    }

    async fn may_sign_in(self: &Arc<Self>, thing: ThingId, wants: WantsIn) -> Result<May> {
        let WantsIn { origin, mut names, free } = wants;
        names.truncate(FEW);
        let id = Uuid::now_v7();
        enum Now {
            Is(May),
            Asks,
        }
        let agent = self.write(Keep::Soon, |w| w.turn(thing))?.map(|it| it.agent).unwrap_or_default();
        let now_is = self.write(Keep::Disk, |w| {
            if !Self::has_person(w, thing)? || routines::alone(w, thing)? || names.is_empty() {
                return Ok(Now::Is(May::Not(NOBODY.into())));
            }
            if let (true, [name]) = (free, &names[..]) {
                return Ok(Now::Is(May::Yes { name: name.clone(), always: true }));
            }
            if let Some(it) = said(w, thing, &origin)? {
                return Ok(Now::Is(it));
            }
            for (id, it) in w.all_kept::<Asked>(ASKED)? {
                if (it.thing, &it.origin) != (thing, &origin) {
                    continue;
                }
                match w.item(ItemId(id))?.map(|it| it.body) {
                    // It stands there since before, and nobody is asked twice.
                    Some(Body::Ask(ask)) if ask.state == AskState::Open => {
                        return Ok(Now::Is(May::Not(super::Held::Later.words())));
                    }
                    None => {}
                    Some(_) => w.keep::<Asked>(ASKED, id, None)?,
                }
            }
            w.keep(ASKED, id, Some(&Asked { thing, origin: origin.clone(), names: names.clone() }))?;
            Ok(Now::Asks)
        })?;
        if let Now::Is(it) = now_is {
            return Ok(it);
        }
        let choice = |label: &str| Choice { label: label.into(), note: String::new() };
        let options = match &names[..] {
            [_] => nova_model::SIGN_IN_MAY.map(choice).into(),
            all => all.iter().map(String::as_str).chain([nova_model::SIGN_IN_MAY[2]]).map(choice).collect(),
        };
        let kind = AskKind::Choice { options, many: false, free: false };
        let title = nova_model::sign_in_for(&origin, &self.label_of(&agent));
        let held = self.question(thing, id, kind, title, nova_model::sign_in_as(&names), None, Wants::SignsIn).await;
        let held = match held {
            Ok(held) => held,
            Err(why) => {
                self.write(Keep::Disk, |w| w.keep::<Asked>(ASKED, id, None))?;
                return Err(why);
            }
        };
        let it = self.write(Keep::Disk, |w| said(w, thing, &origin))?;
        Ok(it.unwrap_or_else(|| May::Not(held.words())))
    }
}

/// What the person said of this thread at this address and was not used yet. A yes is used now, and a no counts on.
fn said(w: &mut Write, thing: ThingId, origin: &str) -> Result<Option<May>> {
    let mut found = None;
    for (id, it) in w.all_kept::<Said>(SAID)? {
        let over = !it.always && now() - it.at > LASTS;
        let of = w.thing(it.thing)?;
        // After a no they can think of something else, and then they say so.
        let over = over || it.name.is_none() && of.as_ref().is_some_and(|of| of.spoke.is_some_and(|at| at > it.at));
        let its = (it.thing, &*it.origin) == (thing, origin);
        if over || its && it.name.is_some() || of.is_none() {
            w.keep::<Said>(SAID, id, None)?;
        }
        if its && !over {
            found = Some(it);
        }
    }
    Ok(found.map(|it| match it.name {
        Some(name) => May::Yes { name, always: it.always },
        None => May::Not(NO.into()),
    }))
}
