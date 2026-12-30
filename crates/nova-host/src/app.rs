//! What Nova does in the app for the person. The window does it in which they last said something, in the ways of its own
//! menus, keys and drags: so there is no second set of them, and the answer is what stands there then.

use crate::{
    Host, routines,
    tools::{data, did, did_set, given, plain, refuse},
};
use nova_model::{
    Act, Down, Mark, NoCode, PageAnswer, RunId, ThingId, Want, What, Who,
    routines::{SAY_WHEN, read_named},
    tools::{Deed, DoHere, Place, RoutineState, SetHere, is, short},
};
use nova_store::{Keep, Result};
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

/// A window does it at once, or is of another version.
const HERE: Duration = Duration::from_secs(3);

/// Its own session goes away when the turn that said so is over: the run of that turn.
const SETTLES: &str = "settles";
const NOT_YOURS: &str = "With this tool you reach only this session and the helpers, pages, files and terminals that you \
                         started. The person does the rest themselves, or Nova, their main agent, when they ask it.";

/// Told with the list, so that nobody reads it at each step.
const ROUTINES: &str = "settle, back, stop: this session, or in to a helper of yours or what you opened, several with commas. \
                        settle all: what you opened and does not run. rename: in to the new name, or for a helper its id: \
                        new name. A new routine: what is routine, to is a short name, when and what, like Week, Fridays \
                        at 9:00 and 16:00: say what was done. One that is there: what is its id, to is new words, on, off or gone.";

impl Host {
    pub async fn app(
        self: &Arc<Self>,
        (thing, proof, id): (ThingId, &str, Uuid),
        deed: Deed,
        [what, to]: [Option<String>; 2],
    ) -> Result<String> {
        let (what, to) = (given(what), given(to));
        let place = what.as_deref().and_then(Place::read);
        let (it, name) = self.write(Keep::Disk, |w| {
            let me = self.me(w, thing)?;
            let no = |it: &str| refuse(NoCode::Missing, format!("There is no {} here. Use find.", plain(it)));
            let it = match &what {
                Some(what) if place.is_none() => Some(self.one(w, &me, what)?.map_or_else(|| no(what), Ok)?),
                _ => None,
            };
            let on = match (deed, &to) {
                (Deed::Project, Some(to)) => Some(self.project(w, &me, to)?.0),
                (Deed::Beside | Deed::Below, Some(to)) => Some(self.one(w, &me, to)?.map_or_else(|| no(to), Ok)?.id.0),
                _ => None,
            };
            let here = DoHere { id, deed, place, what: it.as_ref().map(|it| it.id), on, to: to.clone() };
            Ok((here, it.map(|it| it.name).or(what).or(to)))
        })?;
        let what = it.what;
        let done = self.in_front((thing, proof, id), Down::Here(it)).await?;
        if let Some(name) = name {
            self.write(Keep::Soon, |w| did(w, &self.me(w, thing)?, deed.did(), what, &name))?;
        }
        Ok(data("the window", &done.text))
    }

    /// Nova's own settings, and its routines. Any agent may, when the person asks for it: what only a press of theirs
    /// decides the window makes a button of.
    pub async fn settings(
        self: &Arc<Self>,
        (thing, proof, id): (ThingId, &str, Uuid),
        [what, to]: [Option<String>; 2],
    ) -> Result<String> {
        let (key, to) = (given(what), given(to));
        let deed = match key.as_deref().map(str::to_lowercase).as_deref() {
            Some("settle") => Some(Deed::Settle),
            Some("back") => Some(Deed::Back),
            Some("stop") => Some(Deed::Stop),
            Some("rename") => Some(Deed::Rename),
            _ => None,
        };
        if let Some(deed) = deed {
            return self.of_its_own((thing, proof, id), deed, to).await;
        }
        let (which, mut all) = self.write(Keep::Soon, |w| {
            if w.chain(thing)?.hops > 0 {
                return refuse(NoCode::Forbidden, "Another agent began this turn. Only the person has Nova changed.");
            }
            let all = w.routines()?;
            let which = key.as_ref().and_then(|key| all.iter().find(|it| is(it.id.0, key)));
            Ok((which.map(|it| short(it.id.0)), routines::list(w)?))
        })?;
        if which.is_some() || key.as_deref().is_some_and(|it| it.eq_ignore_ascii_case("routine")) {
            let state = match to.as_deref().map(|it| it.trim().to_lowercase()).as_deref() {
                Some("on") => Some(RoutineState::On),
                Some("off" | "paused") => Some(RoutineState::Paused),
                Some("gone" | "remove") => Some(RoutineState::Gone),
                _ => None,
            };
            let said = to
                .filter(|_| state.is_none())
                .map(|to| read_named(&to).map_or_else(|| refuse(NoCode::Invalid, SAY_WHEN), Ok))
                .transpose()?;
            let (name, when, what) =
                said.map_or((None, None, None), |(name, when, what)| (name, Some(when.words()), Some(what)));
            return self.routine(
                thing,
                id,
                Want::Routine { name, what, when, which, state, project: None, a_day: None, minutes: None },
            );
        }
        let lists = key.is_none();
        let it = Down::SetHere(SetHere { id, key, to });
        let done = self.in_front((thing, proof, id), it).await?;
        if let Some(set) = done.set {
            // What is kept can be the word for another choice. An older window says no name.
            let name = format!("{} to {}", set.key, if set.name.is_empty() { &set.now } else { &set.name });
            self.write(Keep::Disk, |w| did_set(w, &self.me(w, thing)?, What::Set, None, &name, Some(set)))?;
        }
        if lists {
            all.insert(0, done.text);
            return Ok(format!("{}\n{ROUTINES}", data("the settings", &all.join("\n"))));
        }
        Ok(done.text)
    }

    /// What any agent may do with its own session and with its helpers, in the window's own way: so Undo is there.
    async fn of_its_own(
        self: &Arc<Self>,
        (thing, proof, id): (ThingId, &str, Uuid),
        deed: Deed,
        to: Option<String>,
    ) -> Result<String> {
        if matches!(deed, Deed::Settle | Deed::Back | Deed::Stop)
            && let Some(to) = to.as_deref()
            && let Some(done) = self.with_opened(thing, deed, to).await?
        {
            return Ok(done);
        }
        let (target, to) = self.write(Keep::Soon, |w| {
            let helpers: Vec<_> = w.started_by(thing)?.into_iter().filter(|it| it.is_thread() && !it.inside).collect();
            let mine = |what: &str| {
                let it = helpers
                    .iter()
                    .map(|it| (it.id, &it.name))
                    .find(|(id, name)| is(id.0, what) || name.eq_ignore_ascii_case(what.trim()));
                it.map(|it| it.0).or_else(|| is(thing.0, what).then_some(thing))
            };
            if deed != Deed::Rename {
                return match to.as_deref() {
                    None => Ok((thing, None)),
                    Some(what) => mine(what).map_or_else(|| refuse(NoCode::Forbidden, NOT_YOURS), |it| Ok((it, None))),
                };
            }
            let Some(to) = to else { return refuse(NoCode::Invalid, "Say the new name in to.") };
            if let Some((which, name)) = to.split_once(':') {
                if let Some(it) = mine(which) {
                    return Ok((it, Some(name.trim().to_owned())));
                }
                if w.ending(which)?.iter().any(|it| matches!(it, nova_model::Row::Thing(_))) {
                    return refuse(NoCode::Forbidden, NOT_YOURS);
                }
            }
            Ok((thing, Some(to)))
        })?;
        match deed {
            Deed::Stop if target == thing => {
                return refuse(
                    NoCode::Invalid,
                    "This session is you: end your turn. To stop a helper, say which in to.",
                );
            }
            Deed::Settle if target == thing => {
                let left = nova_model::stopped(&self.left_by(thing).await);
                return self.write(Keep::Soon, |w| {
                    if self.me(w, thing)?.nova {
                        return refuse(NoCode::Invalid, "This is Nova itself. It always stays where it is.");
                    }
                    if w.at_work_for(thing)? > 0 {
                        return refuse(
                            NoCode::Late,
                            "Its helpers are at work, so it was not settled. Stop them, or do it when they are done.",
                        );
                    }
                    w.keep(SETTLES, thing.0, w.turn(thing)?.map(|it| it.run).as_ref())?;
                    let then = left.as_ref().map_or(String::new(), |it| {
                        format!(
                            " What it left running is stopped then, and Undo starts it again: {}.",
                            it.trim_start_matches("Stopped ")
                        )
                    });
                    Ok(format!("This session is settled when this turn ends, not before.{then}"))
                });
            }
            Deed::Back if target == thing => {
                return self
                    .write(Keep::Soon, |w| w.keep(SETTLES, thing.0, None::<&()>))
                    .map(|()| "This session stays.".into());
            }
            _ => {}
        }
        self.app((thing, proof, id), deed, [Some(target.0.to_string()), to]).await
    }

    /// The turn is over in which its agent put this session away. Whoever said more meanwhile wants it to stay.
    pub fn puts_away(self: &Arc<Self>, thing: ThingId, run: RunId, well: bool) {
        let goes = self.write(Keep::Soon, |w| {
            let Some(said) = w.kept::<RunId>(SETTLES, thing.0)? else { return Ok(false) };
            w.keep(SETTLES, thing.0, None::<&()>)?;
            Ok(well && said == run && w.thing(thing)?.is_some_and(|it| !it.busy() && it.mark != Mark::Asks))
        });
        if !goes.unwrap_or(false) {
            return;
        }
        let here =
            DoHere { id: Uuid::now_v7(), deed: Deed::Settle, place: None, what: Some(thing), on: None, to: None };
        if let Some((_, line)) = self.near() {
            return crate::say(&line, &Down::Here(here));
        }
        // Nobody sees it, and it is there for them when they come back.
        let _ = self.change(|w| {
            let then = crate::acts::perform(
                w,
                &Act::Settle { id: thing, settled: true, at: None },
                Who::Me,
                self.nova,
                true,
                |name| self.has(name),
            )?;
            Ok(((), then.into_iter().collect()))
        });
        self.look_at_jobs();
    }

    /// The window in which the person last said something.
    fn near(&self) -> Option<(u64, nova_link::Line)> {
        let core = self.core();
        let near = core.windows.iter().filter(|(_, w)| w.guest.is_none() && w.watches);
        near.max_by_key(|(at, w)| (w.said, **at)).map(|(at, w)| (*at, w.line.clone()))
    }

    /// That window does it, and answers.
    pub(crate) async fn in_front(
        self: &Arc<Self>,
        (thing, proof, id): (ThingId, &str, Uuid),
        it: Down,
    ) -> Result<PageAnswer> {
        let come = self.near().map(|(at, line)| {
            let answer = self.hands.wait(id, at, None);
            crate::say(&line, &it);
            (at, line, answer)
        });
        let Some((window, line, answer)) = come else {
            return refuse(NoCode::Missing, "No window of Nova is open, so nobody would see it.");
        };
        let done =
            self.by_hand((thing, proof, id), None, (window, &line, answer), HERE, "The window was closed.").await?;
        if !done.ok {
            return refuse(NoCode::Invalid, done.text);
        }
        Ok(done)
    }
}
