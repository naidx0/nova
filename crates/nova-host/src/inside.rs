//! Helpers within the program of a thread, and commands that run on behind its turn. A helper is a session to look into:
//! what it says and does stands there as it comes, and the call that started it has its id. It ends with that call.

use crate::{
    turn::{LONG, answers, clipped, put},
    words,
};
use nova_agents::Event;
use nova_model::{
    Body, Call, CallState, Ended, Item, ItemId, Kind, Mark, Ms, Pick, Ran, RunId, Said, Sent, Thing, ThingId, Tool,
    Who, Why, Work,
};
use nova_store::{Result, Write};
use std::collections::HashMap;

/// The calls that can go on when their turn is over, by their program's names for them.
#[derive(Default)]
pub struct Inside(HashMap<String, Goes>, HashMap<String, ThingId>);

struct Goes {
    call: ItemId,
    helper: Option<Helper>,
    unknown: bool,
}

struct Helper {
    thing: ThingId,
    run: RunId,
    /// Its own calls, by their names.
    calls: HashMap<String, ItemId>,
    /// Those of them that run now, the newest last, and what each does.
    runs: Vec<(String, (Work, String))>,
    heard: Ms,
}

impl Inside {
    /// The helper that this call started, also when it is done: its program can write to it still.
    pub fn who(&self, part: &str) -> Option<ThingId> {
        self.1.get(part).copied()
    }

    /// The item of a call that began in a turn before this one.
    pub fn item(&self, part: &str) -> Option<ItemId> {
        self.0.get(part).map(|goes| goes.call)
    }

<<<<<<< the-base
    /// Something is known to go on.
    pub fn any(&self) -> bool {
        !self.0.is_empty()
    }

    /// What its program calls the call of this helper, as long as it goes on.
    pub fn part_of(&self, helper: ThingId) -> Option<String> {
        self.0
            .iter()
            .find_map(|(part, goes)| goes.helper.as_ref().is_some_and(|it| it.thing == helper).then(|| part.clone()))
    }

||||||| d0ad81d337
=======
    /// What its program calls the call of this helper, as long as it goes on.
    pub fn part_of(&self, helper: ThingId) -> Option<String> {
        self.0
            .iter()
            .find_map(|(part, goes)| goes.helper.as_ref().is_some_and(|it| it.thing == helper).then(|| part.clone()))
    }

>>>>>>> as-it-was
    /// What its program calls this one, as long as it goes on.
    pub fn part(&self, call: ItemId) -> Option<String> {
        self.0.iter().find_map(|(part, goes)| (goes.call == call).then(|| part.clone()))
    }

    pub fn servers(&self, w: &mut Write) -> Result<()> {
        self.0.values().try_for_each(|goes| crate::commands::server(w, goes.call.0))
    }

    pub fn forget_unknown(&self, w: &mut Write) -> Result<()> {
        self.0.values().filter(|it| it.unknown).try_for_each(|it| crate::commands::cancel(w, it.call.0))
    }

    /// Its program is gone, and with it all that went on. True when something did.
    pub fn cut(&self, w: &mut Write) -> Result<bool> {
        self.forget_unknown(w)?;
        let mut any = false;
        for goes in self.0.values() {
            if let Some(item) = w.item(goes.call)? {
                any |= cut_call(w, item, |_| true)?;
            }
        }
        Ok(any)
    }

    /// A call as it is now, wherever it stands. With its end the helper that it started ends too.
    pub fn call(
        &mut self,
        w: &mut Write,
        (thing, run): (ThingId, RunId),
        known: Option<ItemId>,
        part: &str,
        mut call: Call,
    ) -> Result<ItemId> {
        let known = known.or(self.item(part));
        let (runs, goes_on) = (call.state == CallState::Running, call.tool == Tool::Agent || call.behind);
        call.helper = self.0.get(part).and_then(|it| it.helper.as_ref()).map(|it| it.thing);
        let prints = runs && call.tool == Tool::Run && !call.out.is_empty();
        let old = known.filter(|_| prints || call.tool == Tool::Agent || call.helper.is_some());
        let was = old
            .map_or(Ok(None), |id| w.item(id))?
            .and_then(|it| if let Body::Call(c) = it.body { Some(c) } else { None });
        // A repeated end must not replace the link or the result of the helper that has already left.
        if let Some(id) = known
            && was.as_ref().is_some_and(|it| it.helper.is_some() && it.state != CallState::Running)
        {
            return Ok(id);
        }
        if prints {
            call.said = was.as_ref().filter(|it| it.out == call.out).map_or(Some(w.now), |it| it.said);
        }
        if !runs && let Some(helper) = call.helper {
            over(w, helper, &mut call, was.is_some_and(|it| it.result == STOPPING))?;
        }
        let unknown = call.exit_unknown;
        let item = put(w, thing, run, known, Body::Call(call))?;
        if unknown {
            if let Some(goes) = self.0.get_mut(part) {
                goes.unknown = true;
            }
        } else if !runs {
            self.0.remove(part);
        } else if goes_on {
            self.0.entry(part.into()).or_insert(Goes { call: item, helper: None, unknown: false });
        }
        Ok(item)
    }

    /// The helper of this call said or did something. Its session begins with the first of it.
    pub fn hear(&mut self, w: &mut Write, part: &str, event: Event) -> Result<()> {
        let Some(goes) = self.0.get_mut(part) else { return Ok(()) };
        // Ending an ancestor cuts its calls in the store, even those whose first event is still on the way.
        let helper = match &mut goes.helper {
            Some(helper) => helper,
            none => {
                let Some(helper) = begin(w, goes.call)? else { return Ok(()) };
                self.1.insert(part.into(), helper.thing);
                none.insert(helper)
            }
        };
        let (thing, run) = (helper.thing, helper.run);
        let Some(row) = w.thing(thing)?.filter(|it| matches!(it.mark, Mark::Working { .. })) else { return Ok(()) };
        let took = Some(w.now - std::mem::replace(&mut helper.heard, w.now));
        let mut add = |body| w.add(thing, ItemId::new(), Some(run), body).map(drop);
        // What it did last stands there until it does something else. Its program tells nothing in between.
        let (mut work, mut steps) = (None, 0);
        match event {
            Event::Began(Some(_)) | Event::Heard(_) => {
                let (by, text) = match event {
                    Event::Heard(text) => (Who::Me, text),
                    Event::Began(Some(text)) => (row.from.map_or(Who::Me, Who::Agent), text),
                    _ => return Ok(()),
                };
                let said = Said {
                    by,
                    text: words::clip(&text, LONG),
                    files: vec![],
                    pick: None,
                    sent: Sent::Taken,
                    answers: vec![],
                    left_out: false,
                    chosen: vec![],
                };
                add(Body::Said(said))?;
            }
            Event::Words { more, .. } => add(Body::Words { text: words::clip(&more, LONG), done: true })?,
            Event::Thought { more, .. } => add(Body::Thought { text: words::clip(&more, LONG), took })?,
            // So it ran on no computer that Nova knows, and not where its program is.
            Event::Cloud => return w.change_thing(thing, |it| (it.cloud, it.ran) = (true, vec![])),
            Event::Ready { model, .. } => {
                let agent = if let Kind::Thread { pick } = row.kind { pick } else { None };
                return agent.map_or(Ok(()), |it| answers(w, thing, Pick { model, ..it }));
            }
            Event::Call { part: own, call } => {
                let mut call = clipped(call);
                let known = helper.calls.get(&own).copied();
                helper.runs.retain(|it| it.0 != own);
                if call.state == CallState::Running {
                    helper.runs.push((own.clone(), words::doing_for(&call)));
                }
                work = helper
                    .runs
                    .last()
                    .map(|it| it.1.clone())
                    .or_else(|| Some((Work::Think, words::doing_for(&call).1)));
                steps = u32::from(known.is_none());
                let ended = known.filter(|_| call.state != CallState::Running && call.took.is_none());
                if let Some(item) = ended.map_or(Ok(None), |id| w.item(id))? {
                    call.took = Some(w.now - item.at);
                }
                let item = self.call(w, (thing, run), known, &own, call)?;
                if let Some(helper) = self.0.get_mut(part).and_then(|goes| goes.helper.as_mut()) {
                    helper.calls.insert(own, item);
                }
            }
            // What it did last stands there on. One knows only that something comes of it.
            Event::Thinks => {}
            _ => return Ok(()),
        }
        let (work, line) = work.map_or_else(|| (None, row.line.clone()), |(work, line)| (Some(work), line));
        let mark = work.map_or(row.mark, |work| Mark::Working { work });
        w.put_thing(Thing { mark, line, steps: row.steps + steps, touched: w.now, ..row })
    }
}

/// Stands in a call that the person has stopped until its program says how it ended.
pub const STOPPING: &str = "Stopping";

/// Several windows can ask at once. Tell the program once, until it reports that the command still runs.
pub fn stopping(w: &mut Write, call: ItemId, send: impl FnOnce() -> bool) -> Result<()> {
    let Some(mut item) = w.item(call)? else { return Ok(()) };
    if let Body::Call(it) = &mut item.body
        && it.state == CallState::Running
        && it.result != STOPPING
        && send()
    {
        it.result = STOPPING.into();
        w.put_item(item)?;
    }
    Ok(())
}

fn begin(w: &mut Write, call: ItemId) -> Result<Option<Helper>> {
    let Some(mut item) = w.item(call)? else { return Ok(None) };
    let Body::Call(it) = &mut item.body else { return Ok(None) };
    let from = item.thing;
    if it.state != CallState::Running {
        return Ok(None);
    }
    let Some(of) = w.thing(from)? else { return Ok(None) };
    let (thing, run) = (ThingId::new(), RunId::new());
    // Its program may give it another model than the one that asked it, and says which.
    let agent = if let Kind::Thread { pick: Some(it) } = &of.kind { it.agent.clone() } else { String::new() };
    let kind = Kind::Thread { pick: Some(Pick { agent, model: None, effort: None }) };
    let name = words::unlike(
        w,
        from,
        None,
        if it.target.is_empty() { "Helper".into() } else { nova_model::short_job(&it.target) },
    )?;
    let ran = of.ran.last().map(|it| Ran {
        at: w.now,
        pick: Pick { model: None, effort: None, ..it.pick.clone() },
        model: None,
        ..it.clone()
    });
    w.put_thing(Thing {
        ran: ran.into_iter().collect(),
        line: words::AT_WORK.into(),
        role: it.kind.clone(),
        mark: Mark::Working { work: Work::Think },
        from: Some(from),
        inside: true,
        call: Some(call),
        ..Thing::new(thing, of.workspace, kind, name, w.now)
    })?;
    it.helper = Some(thing);
    w.put_item(item)?;
    Ok(Some(Helper { thing, run, calls: HashMap::new(), runs: vec![], heard: w.now }))
}

/// The call that started this helper has ended, and all that the helper still had to do ends with it. `stopped`: the person
/// did that, so nothing went wrong.
pub fn over(w: &mut Write, thing: ThingId, call: &mut Call, stopped: bool) -> Result<()> {
    if stopped && call.state == CallState::CutOff {
        call.result = nova_model::STOPPED.into();
    }
    let Some(mut row) = w.thing(thing)?.filter(|it| matches!(it.mark, Mark::Working { .. })) else { return Ok(()) };
    cut(w, thing, |_| true)?;
    let why = match call.state {
        CallState::Done => Why::Done,
        _ if stopped => Why::Stopped,
        CallState::Failed => {
            Why::Failed(if call.out.is_empty() { "It did not get to its end.".into() } else { words::line(&call.out) })
        }
        _ => Why::CutOff,
    };
    let newest = w.newest(thing, 0, 1)?;
    let run = newest.first().and_then(|it| it.run);
    // The last words can be progress, the answer itself, or the full text of a shortened result.
    let out = call.out.trim();
    let said = matches!(newest.first(), Some(Item { body: Body::Words { text, .. }, .. })
        if text.trim() == out || out.strip_suffix("\n…").is_some_and(|start| text.trim().starts_with(start)));
    if why == Why::Done && !out.is_empty() && !said {
        w.add(thing, ItemId::new(), run, Body::Words { text: call.out.clone(), done: true })?;
    }
    let model = row.answers.as_ref().and_then(|it| it.model.clone());
    (row.mark, row.line) = match why {
        Why::Done => (Mark::Seen, words::line(&call.out)),
        Why::Stopped => (Mark::Seen, nova_model::STOPPED.into()),
        _ => (Mark::Stopped, words::line(&call.out)),
    };
    (row.touched, row.settled) = (w.now, true);
    let ended = Ended { why, took: w.now - row.made, model, ..Ended::default() };
    w.add(thing, ItemId::new(), run, Body::Ended(ended))?;
    w.put_thing(row)
}

/// Ends the calls of a session that have no end yet, as far as they are meant, with their helpers.
pub fn cut(w: &mut Write, thing: ThingId, which: impl Fn(&Call) -> bool) -> Result<()> {
    for item in w.unfinished(thing)? {
        cut_call(w, item, &which)?;
    }
    Ok(())
}

fn cut_call(w: &mut Write, mut item: Item, which: impl FnOnce(&Call) -> bool) -> Result<bool> {
    let Body::Call(call) = &mut item.body else { return Ok(false) };
    if call.state != CallState::Running || !which(call) {
        return Ok(false);
    }
    if call.behind && matches!(call.tool, Tool::Run | Tool::Agent) {
        crate::commands::interrupted(w, item.id.0)?;
    }
    call.state = CallState::CutOff;
    let stopped = call.result == STOPPING;
    call.helper.map_or(Ok(()), |helper| over(w, helper, call, stopped))?;
    w.put_item(item)?;
    Ok(true)
}
