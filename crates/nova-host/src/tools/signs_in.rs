//! An agent wants to be signed in on its page (`signIn()`). Its program has ended by then. The person is asked once for each
//! site, in the talk, and then the window signs in by itself, while no program of the agent runs there. The agent hears what
//! came of it and nothing else: not who signed in, and no password is known here at all.

use std::sync::Arc;

use nova_model::{
    Answer, AskKind, AskState, Body, Choice, ItemId, Ms, OnItsWay, PageAnswer, PageWant, SignsIn, Thing, ThingId,
    Wants, WantsIn,
};
use nova_store::{Keep, Result, Write, now};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Host, routines, run};

/// What stands open, by the id of the question.
const ASKED: &str = "signs-in";
/// What the person said to it, by the same id, until the agent has used it.
const SAID: &str = "signs-in-said";
/// So long a yes counts that the agent did not use, whichever it is.
const LASTS: Ms = 60 * 60 * 1000;
/// With more of them the person goes to the page and picks there.
const FEW: usize = 4;

const NOBODY: &str =
    "Nobody sits here who could say yes to a sign-in. Go on without it, and say at the end what it was for.";
const NO: &str =
    "The person said no, so nobody signed in. Do not ask for it again. What works without a sign-in goes on.";
/// It looked at the page and passed over the rest.
const OLDER: &str = "You aren't signed in: the window with this page is an older Nova. Tell the person to update it.";
/// A sign-in that goes on, by the page, until somebody heard what came of it.
const GOES: &str = "signs-in-goes";
const AGAIN: &str = "Call signIn() there once more.";

#[derive(Serialize, Deserialize)]
struct Asked {
    thing: ThingId,
    origin: String,
    names: Vec<String>,
    /// Whom the question named, without the account.
    #[serde(default)]
    agent: String,
}

#[derive(Serialize, Deserialize)]
struct Goes {
    thing: ThingId,
    site: String,
    /// The line in the talk that says what it waits for. Later the same one says what came of it.
    note: Option<ItemId>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Said {
    thing: ThingId,
    origin: String,
    /// None: the person said no.
    name: Option<String>,
    always: bool,
    at: Ms,
    #[serde(default)]
    agent: String,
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
    let Asked { thing, origin, agent, .. } = it;
    w.keep(SAID, id.0, Some(&Said { thing, origin, name, always, at: now(), agent }))?;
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
        let site = nova_model::house_of(&origin).to_owned();
        self.write(Keep::Disk, |w| w.keep(GOES, page.id.0, Some(&Goes { thing, site, note: None })))?;
        let signs_in = Some(SignsIn { origin, name, always });
        let done = self.in_page(thing, proof, ids, page, (PageWant::Look, signs_in)).await;
        if !done.as_ref().is_ok_and(|it| it.signs_in_still) {
            let is = done.as_ref().is_ok_and(|it| it.signed_in);
            self.write(Keep::Disk, |w| came_of_it(w, page.id, is))?;
        }
        let done = done?;
        if done.ok && !done.signed_in {
            return Ok(PageAnswer { text: says(OLDER), ..Default::default() });
        }
        Ok(PageAnswer { text: says(&done.text), ..done })
    }

    /// The window that has this page says how it stands with a sign-in there, which can take longer than an agent waits.
    pub(crate) fn signs_in_still(self: &Arc<Self>, window: u64, it: OnItsWay) {
        if !self.core().windows.get(&window).is_some_and(|w| w.pages.contains(&it.page)) {
            return;
        }
        let kept = self.write(Keep::Disk, |w| {
            let Some(opens) = it.opens else { return came_of_it(w, it.page, it.signed_in) };
            let Some(goes) = w.kept::<Goes>(GOES, it.page.0)?.filter(|it| it.note.is_none()) else { return Ok(()) };
            let (id, run) = (ItemId::new(), run(w, goes.thing)?);
            w.add(goes.thing, id, run, Body::Note(format!("Waiting for {opens}.")))?;
            w.keep(GOES, it.page.0, Some(&Goes { note: Some(id), ..goes }))
        });
        if let Err(e) = kept {
            eprintln!("What became of a sign-in could not be written down: {e}");
        }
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
        let named = nova_model::of_account(&agent).0.to_owned();
        let now_is = self.write(Keep::Disk, |w| {
            if !Self::has_person(w, thing)? || routines::alone(w, thing)? || names.is_empty() {
                return Ok(Now::Is(May::Not(NOBODY.into())));
            }
            if let (true, [name]) = (free, &names[..]) {
                // The window knows that it is for always. Said once more it would undo what they took back meanwhile.
                return Ok(Now::Is(May::Yes { name: name.clone(), always: false }));
            }
            if let Some(it) = said(w, thing, &origin, &named)? {
                return Ok(Now::Is(it));
            }
            for (id, it) in w.all_kept::<Asked>(ASKED)? {
                if (it.thing, &it.origin, &it.agent) != (thing, &origin, &named) {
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
            let it = Asked { thing, origin: origin.clone(), names: names.clone(), agent: named.clone() };
            w.keep(ASKED, id, Some(&it))?;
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
        let it = self.write(Keep::Disk, |w| said(w, thing, &origin, &named))?;
        Ok(it.unwrap_or_else(|| May::Not(held.words())))
    }
}

/// A sign-in on this page is over, and the talk says what came of it. As whom is not in there: others can read it, now or
/// later.
fn came_of_it(w: &mut Write, page: ThingId, signed_in: bool) -> Result<()> {
    let Some(Goes { thing, site, note }) = w.kept::<Goes>(GOES, page.0)? else { return Ok(()) };
    w.keep::<Goes>(GOES, page.0, None)?;
    let says = Body::Note(format!("{} in to {site}.", if signed_in { "Signed" } else { "Not signed" }));
    match note.map_or(Ok(None), |id| w.item(id))? {
        Some(mut item) => {
            item.body = says;
            w.put_item(item)?;
        }
        None if signed_in => {
            let run = run(w, thing)?;
            w.add(thing, ItemId::new(), run, says)?;
        }
        None => {}
    }
    Ok(())
}

/// What the person said of this thread at this address and was not used yet. A yes is for the agent that the question named,
/// and it is used now. A no is for each that works here, and counts until they write something new.
fn said(w: &mut Write, thing: ThingId, origin: &str, agent: &str) -> Result<Option<May>> {
    let mut found = None;
    for (id, it) in w.all_kept::<Said>(SAID)? {
        let Some(of) = w.thing(it.thing)? else {
            w.keep::<Said>(SAID, id, None)?;
            continue;
        };
        let over = match it.name {
            Some(_) => now() - it.at > LASTS,
            None => of.spoke.is_some_and(|at| at > it.at),
        };
        let its = (it.thing, &*it.origin) == (thing, origin)
            && (it.name.is_none() || it.agent == nova_model::of_account(agent).0);
        if over || its && it.name.is_some() {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::atomic::Ordering::Relaxed;

    use super::*;
    use nova_model::{Kind, WorkspaceId};
    use nova_store::{AHEAD, Store};

    const SHOP: &str = "https://shop.example";
    const HOUR: Ms = 60 * 60 * 1000;

    fn place() -> (tempfile::TempDir, Store, ThingId) {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let thing = ThingId::new();
        let it = Thing::new(thing, WorkspaceId::new(), Kind::Room, "Clerk".into(), now());
        store.write(Keep::Soon, |w| w.put_thing(it)).unwrap();
        (folder, store, thing)
    }

    fn answers(store: &mut Store, thing: ThingId, agent: &str, answer: &Answer) {
        let id = ItemId::new();
        let asked = Asked { thing, origin: SHOP.into(), names: vec!["ada".into()], agent: agent.into() };
        store
            .write(Keep::Soon, |w| {
                w.keep(ASKED, id.0, Some(&asked))?;
                answered(w, id, answer)
            })
            .unwrap();
    }

    fn says(store: &mut Store, thing: ThingId, agent: &str) -> Option<bool> {
        let may = store.write(Keep::Soon, |w| said(w, thing, SHOP, agent)).unwrap().0;
        may.map(|it| matches!(it, May::Yes { .. }))
    }

    #[test]
    fn a_yes_that_nobody_used_is_over_after_an_hour_and_a_no_is_not() {
        for (picked, then) in [(0, None), (1, None), (2, Some(false))] {
            let (_folder, mut store, thing) = place();
            answers(&mut store, thing, "claude", &Answer::Picked(vec![picked]));
            AHEAD.fetch_add(2 * HOUR, Relaxed);
            assert_eq!(says(&mut store, thing, "claude"), then, "{picked}");
        }
    }

    #[test]
    fn a_no_is_over_when_the_person_writes_something_new() {
        let (_folder, mut store, thing) = place();
        answers(&mut store, thing, "claude", &Answer::Picked(vec![2]));
        assert_eq!(says(&mut store, thing, "claude"), Some(false));
        store.write(Keep::Soon, |w| w.change_thing(thing, |it| it.spoke = Some(now() + 1))).unwrap();
        assert_eq!(says(&mut store, thing, "claude"), None);
    }

    /// The question named one of them. With another account it is the same one.
    #[test]
    fn a_yes_is_for_the_agent_that_the_question_named() {
        let (_folder, mut store, thing) = place();
        answers(&mut store, thing, "claude", &Answer::Picked(vec![0]));
        assert_eq!(says(&mut store, thing, "codex"), None);
        assert_eq!(says(&mut store, thing, "claude@2"), Some(true));
        assert_eq!(says(&mut store, thing, "claude"), None, "it is used up");
        // A no is for whoever works there.
        answers(&mut store, thing, "claude", &Answer::Deny);
        assert_eq!(says(&mut store, thing, "codex"), Some(false));
    }
}
