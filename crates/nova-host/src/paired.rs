//! Work uses the same authenticated door as services. Only the sender opens a line, including for the reply to a turn.
use crate::{Host, servers::Pipe, tools};
use nova_link::{Computer, Out, Pairing};
use nova_model::{
    Answered, ItemId, NoCode, Why,
    paired::{Answer, End, Reply, Status},
    servers::{Across, FromService},
    tools::short,
};
use nova_store::{Error, Keep, Outgoing, Result, Wait, Write, no};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tokio::{
    task::JoinSet,
    time::{Instant, sleep, timeout},
};
use uuid::Uuid;

pub(super) const DISCOVERY: Duration = Duration::from_secs(30);

fn older(computer: &str) -> nova_model::No {
    no(NoCode::Invalid, format!("{computer} needs Nova 0.0.10 for this"))
}

impl Host {
    pub(super) fn paired_answer(
        self: &Arc<Self>,
        peer: &str,
        request: &Across,
        active: &(dyn Fn() -> bool + Send + Sync),
    ) -> Option<Out> {
        let mut core = self.core();
        if !active() {
            return None;
        }
        let ((answer, ()), news) = core.store.receive(peer, request, |_| Err(Error::No(older(&self.me.name)))).ok()?;
        self.after(&mut core, news);
        Out::words(&answer).ok()
    }

    async fn exchange(self: &Arc<Self>, peer: &Computer, item: &Outgoing, on_line: &mut Option<Uuid>) -> Option<Uuid> {
        let mut pipe = Pipe::open(peer).await.ok()?;
        *on_line = Some(item.id);
        let Some((mut request, check)) = self.write(Keep::Soon, |w| item.on_open(w)).ok()? else {
            return Some(item.id);
        };
        *on_line = request.id();
        if check {
            // The read-only list is understood by older engines. None of the task is on that line.
            let list = Across::ServiceList { workspace: nova_model::WorkspaceId(Uuid::nil()), reads: true };
            let reply = pipe.exchange::<std::result::Result<FromService, nova_model::No>>(&list).await.ok()?.ok()?;
            if !reply.takes_work() {
                let FromService::List { computer, .. } = reply else { return None };
                return self.accepted(peer, Answer { id: request.id()?, result: Err(older(&computer)) });
            }
            *on_line = None;
            pipe = Pipe::open(peer).await.ok()?;
            *on_line = Some(item.id);
            // A stop may have arrived while this computer was answering.
            let next = self
                .write(Keep::Disk, |w| {
                    let Some((call, check)) = item.on_open(w)? else { return Ok(None) };
                    if check {
                        w.sending_to(&peer.id, &call)?;
                    }
                    Ok(Some(call))
                })
                .ok()?;
            let Some(next) = next else { return Some(item.id) };
            request = next;
        }
        *on_line = request.id();
        let answer: Answer = pipe.exchange(&request).await.ok()?;
        if Some(answer.id) != request.id() {
            return None;
        }
        let done = self.accepted(peer, answer);
        drop(pipe);
        done
    }

    fn resume_paired(self: &Arc<Self>) {
        let mut core = self.core();
        for thing in std::mem::take(&mut core.waiting_for_pairs).into_keys() {
            self.order(&mut core, thing, crate::turn::Order::Look);
        }
    }

    fn removed(self: &Arc<Self>, peer: &str, sending: bool, receiving: bool) -> Result<()> {
        self.change(|w| {
            let threads = w.removed(peer, sending, receiving, |w, r, a| heard(w, peer, r, a))?;
            let mut orders = vec![];
            for thing in threads {
                if w.thing(thing)?.is_some_and(|it| it.busy())
                    && let Some(order) = crate::acts::perform(
                        w,
                        &nova_model::Act::Stop { thing },
                        nova_model::Who::Me,
                        self.nova,
                        true,
                        |_| true,
                    )?
                {
                    orders.push(order);
                }
            }
            Ok(((), orders))
        })
    }

    fn accepted(self: &Arc<Self>, peer: &Computer, answer: Answer) -> Option<Uuid> {
        self.write(Keep::Disk, |w| w.delivered(&peer.id, &answer, |w, request| heard(w, &peer.id, request, &answer)))
            .ok()?;
        Some(answer.id)
    }
}

fn heard(w: &mut Write, peer: &str, request: &Across, answer: &Answer) -> Result<()> {
    match (request, &answer.result) {
        (Across::Read { .. }, Ok(Reply::Words(_))) => {
            w.queue_for(peer, &Across::Collected { id: Uuid::now_v7(), read: answer.id })?;
        }
        (_, Ok(Reply::Started { .. } | Reply::Told { .. })) if request.waits() => {
            w.queue_for(peer, &Across::Watch { id: Uuid::now_v7(), start: answer.id, received: None })?;
        }
        (_, Err(_) | Ok(Reply::Closed)) if request.waits() || matches!(request, Across::Watch { .. }) => {
            let (to, caller) = match request {
                Across::Start { by, .. } | Across::Say { by, .. } => (by.id, by.thread),
                Across::Watch { start, .. } => (*start, w.paired_caller(peer, *start)?),
                _ => return Ok(()),
            };
            if w.thing(caller)?.is_some() {
                let text = match &answer.result {
                    Err(reason) => tools::cut(&reason.words, tools::RESULT).into(),
                    Ok(_) => "This work ended on the other computer without a result.".into(),
                };
                let wait = Wait { id: ItemId(to), thing: caller, upon: None, held: false, answer: Some(text) };
                tools::bring(w, caller, vec![(wait, None)])?;
            }
        }
        (Across::Watch { start, .. }, Ok(Reply::End(end))) => {
            let caller = w.paired_caller(peer, *start)?;
            if w.thing(caller)?.is_some() {
                let to = ItemId(*start);
                let line = nova_model::said_line(tools::cut(&end.words, tools::RESULT));
                let why = match end.status {
                    Status::Done => Why::Done,
                    Status::Stopped => Why::Stopped,
                    Status::Failed => Why::Failed("The helper failed.".into()),
                };
                let answered = Answered { to, from: end.thread, last: None, why: Some(why), line };
                let wait = Wait { id: to, thing: caller, upon: None, held: false, answer: Some(message(end)) };
                tools::bring(w, caller, vec![(wait, Some(answered))])?;
                // There is no local session to look up for this step in the chain.
                let mut chain = w.chain(caller)?;
                chain.hops = chain.hops.max(end.hops.saturating_add(1).min(nova_model::paired::HOPS));
                w.set_chain(caller, chain)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn message(end: &End) -> String {
    let status = match end.status {
        Status::Done => "finished",
        Status::Stopped => "stopped",
        Status::Failed => "failed",
    };
    let mut text = format!("Helper {} {status}.", short(end.thread.0));
    let words = end.words.trim();
    if !words.is_empty() {
        text.push_str("\n\n");
        text.push_str(tools::cut(words, tools::RESULT));
        if words.len() > tools::RESULT {
            text.push_str("\n\nRead the session for the rest.");
        }
    }
    text
}

async fn try_again(host: Arc<Host>, peer: Computer, request: Outgoing) -> Uuid {
    let mut opened = None;
    if let Ok(Some(id)) = timeout(peer.road.welcome_in(), host.exchange(&peer, &request, &mut opened)).await {
        return id;
    }
    // An unanswered call counts against this id alone. A failed dial counts against the computer.
    if let Some(id) = opened {
        let _ = host.write(Keep::Disk, |w| w.unanswered(&peer.id, id, |w, r, a| heard(w, &peer.id, r, a)));
    }
    opened.unwrap_or_default()
}

pub(super) async fn keep(host: Arc<Host>) {
    let mut jobs = JoinSet::new();
    let mut busy = HashMap::new();
    let mut changes = None;
    let mut recovering = true;
    let mut gone = HashSet::<String>::new();
    let mut pauses = HashMap::<(String, Uuid), (usize, Instant)>::new();
    loop {
        let next = host.paired_work.notified();
        gone.retain(|peer| host.removed(peer, true, true).is_err());
        let work = host.write(Keep::Soon, |w| Ok((w.ready_to_send()?, w.receiving_from()?)));
        let retry = !matches!(&work, Ok((items, from)) if items.is_empty() && from.is_empty()) || !gone.is_empty();
        let mut delay = Duration::from_secs(30);
        if retry && let Ok((items, from)) = work {
            match host.outside.as_ref().map_or(Ok(None), |road| road.work_links()) {
                Ok(links) => {
                    let mut incoming = vec![];
                    if let Some(links) = links {
                        changes.get_or_insert(links.changes);
                        incoming = links.incoming;
                    }
                    let mut settled = gone.is_empty();
                    for peer in from.into_iter().collect::<HashSet<_>>() {
                        if !incoming.contains(&peer) && host.removed(&peer, false, true).is_err() {
                            settled = false;
                            delay = Duration::from_secs(1);
                        }
                    }
                    if recovering && settled {
                        host.resume_paired();
                        recovering = false;
                    }
                }
                Err(_) => delay = Duration::from_secs(1),
            }
            let now = Instant::now();
            let pending: HashSet<_> =
                items.iter().flat_map(|it| [(&it.peer, it.id), (&it.peer, Uuid::nil())]).collect();
            pauses.retain(|(peer, id), _| pending.contains(&(peer, *id)));
            let mut ready = HashMap::new();
            for item in items {
                if gone.contains(&item.peer)
                    || ready.contains_key(&item.peer)
                    || busy.values().any(|(peer, stop, _)| peer == &item.peer && (*stop || !item.priority))
                {
                    continue;
                }
                let mut due = true;
                for id in [Uuid::nil(), item.id] {
                    if let Some((_, until)) = pauses.get(&(item.peer.clone(), id))
                        && *until > now
                    {
                        delay = delay.min(*until - now);
                        due = false;
                    }
                }
                if due {
                    ready.insert(item.peer.clone(), item);
                }
            }
            if !ready.is_empty()
                && let Ok(Ok(computers)) = timeout(DISCOVERY, host.computers()).await
            {
                for peer in computers {
                    let Some(item) = ready.remove(&peer.id) else { continue };
                    let (name, stop) = (peer.id.clone(), item.priority);
                    let job = jobs.spawn(try_again(host.clone(), peer, item));
                    busy.insert(job.id(), (name, stop, job));
                }
                // A successful local snapshot is authoritative. An error opening it is not a removal.
                for peer in ready.keys() {
                    let _ = host.removed(peer, true, false);
                }
            }
        } else if !retry {
            if recovering {
                host.resume_paired();
                recovering = false;
            }
            pauses.clear();
            changes = None;
        }
        // A stop needs its own line while the first one is waiting for an answer.
        if !jobs.is_empty() {
            delay = delay.min(Duration::from_secs(1));
        }
        tokio::select! {
            biased;
            event = async { changes.as_mut()?.recv().await.ok() }, if changes.is_some() => {
                match event {
                    Some(Pairing::Removed(peer)) => {
                        for (name, _, task) in busy.values() {
                            if name == &peer {
                                task.abort();
                            }
                        }
                        gone.insert(peer);
                    }
                    Some(Pairing::Back(peer)) => pauses.retain(|(name, _), _| name != &peer),
                    None => changes = None,
                }
            }
            _ = next => {}
            _ = sleep(delay), if retry => {}
            Some(result) = jobs.join_next_with_id(), if !jobs.is_empty() => {
                let (task, id) = result.unwrap_or_else(|e| (e.id(), Uuid::nil()));
                let Some((peer, _, _)) = busy.remove(&task) else { continue };
                if !id.is_nil() {
                    pauses.remove(&(peer.clone(), Uuid::nil()));
                }
                let (step, until) = pauses.entry((peer, id)).or_insert((0, Instant::now()));
                *until = Instant::now() + Duration::from_secs([1, 2, 5, 15, 30][*step]);
                *step = (*step + 1).min(4);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::acts;
    use nova_model::{
        Body, Kind, Pick, Rights, RunId, Thing, ThingId, Who, WorkspaceId,
        paired::{By, Job},
        tools::When,
    };

    #[test]
    fn a_silent_or_very_long_turn_still_leaves_one_message_and_one_receipt() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut book = nova_store::Store::open(&dir.path().join("nova.db"))?;
        let caller = ThingId::new();
        let thread = ThingId::new();
        let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
        book.write(Keep::Disk, |w| {
            w.put_thing(Thing::new(caller, WorkspaceId::new(), Kind::Thread { pick }, "Home".into(), w.now))
        })?;
        let long = "経".repeat(acts::LONG / 3 + 1);
        for (status, words, expect) in [
            (Status::Done, "", "finished"),
            (Status::Failed, " ", "failed"),
            (Status::Stopped, "\n", "stopped"),
            (Status::Done, long.as_str(), "経"),
            (Status::Done, "Partial output", "finished"),
            (Status::Failed, "Partial output", "failed"),
            (Status::Stopped, "Partial output", "stopped"),
        ] {
            let by = By { id: Uuid::now_v7(), thread: caller, rights: Rights::Reads, hops: 0, depth: 0 };
            let run = RunId::new();
            let job = Job { agent: "pretend".into(), words: "Check".into(), ..Job::default() };
            let reply = Reply::Started { thread, name: "Check".into(), branch: None, commit: None, waiting: false };
            let first = Answer { id: by.id, result: Ok(reply) };
            book.write(Keep::Disk, |w| {
                w.queue_for("there", &Across::Start { by, job: Box::new(job) })?;
                w.delivered("there", &first, |w, request| heard(w, "there", request, &first))?;
                let id = w
                    .outgoing()?
                    .into_iter()
                    .find_map(|it| match it.load(w).unwrap() {
                        Across::Watch { id, start, received: None } if start == by.id => Some(id),
                        _ => None,
                    })
                    .unwrap();
                let end = End { hops: 0, run, thread, words: words.into(), status };
                let answer = Answer { id, result: Ok(Reply::End(end)) };
                let before = w.last(caller)?;
                w.delivered("there", &answer, |w, request| heard(w, "there", request, &answer))?;
                assert_eq!(w.last(caller)?, before + 1);
                let item = w.newest(caller, 0, 1)?.pop().unwrap();
                let Body::Said(said) = item.body else { panic!() };
                // A result uses the waiting session's voice. The answer records who actually did the work.
                assert_eq!(said.by, Who::Agent(caller));
                assert_eq!(said.answers.len(), 1);
                let answer = &said.answers[0];
                assert_eq!((answer.to, answer.from), (ItemId(by.id), thread));
                assert!(matches!(
                    (status, &answer.why),
                    (Status::Done, Some(Why::Done))
                        | (Status::Failed, Some(Why::Failed(_)))
                        | (Status::Stopped, Some(Why::Stopped))
                ));
                if words == "Partial output" {
                    assert!(said.text.contains(words));
                    assert_eq!(answer.line, words);
                }
                assert!(said.text.contains(expect) && said.text.len() <= acts::LONG);
                let acks = w.outgoing()?.into_iter().filter(|it| {
                    matches!(it.load(w).unwrap(),
                    Across::Watch { start, received: Some(id), .. } if start == by.id && id == run)
                });
                assert_eq!(acks.count(), 1);
                Ok(())
            })?;
        }
        Ok(())
    }

    #[test]
    fn stopping_with_instead_does_not_wait_for_a_turn_that_never_started() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut book = nova_store::Store::open(&dir.path().join("nova.db"))?;
        let thread = ThingId::new();
        for result in [Reply::Told { thread }, Reply::Stopped] {
            let by = By { id: Uuid::now_v7(), thread: ThingId::new(), rights: Rights::Reads, hops: 0, depth: 0 };
            let call = Across::Say { by, to: thread, words: "  ".into(), when: When::Instead, wake: false, wait: true };
            let reply = Answer { id: by.id, result: Ok(result) };
            book.write(Keep::Disk, |w| {
                w.put_thing(Thing::new(
                    by.thread,
                    WorkspaceId::new(),
                    Kind::Thread { pick: None },
                    "Home".into(),
                    w.now,
                ))?;
                w.queue_for("there", &call)?;
                w.delivered("there", &reply, |w, r| heard(w, "there", r, &reply))?;
                assert!(w.outgoing()?.is_empty());
                let watch = Across::Watch { id: Uuid::now_v7(), start: by.id, received: None };
                assert!(w.queue_for("there", &watch).is_err());
                Ok(())
            })?;
        }
        Ok(())
    }

    #[test]
    fn a_refusal_after_restart_reaches_the_waiting_session_once() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let open = || nova_store::Store::open(&dir.path().join("refused.db"));
        let thread = ThingId::new();
        let by = By { id: Uuid::now_v7(), thread, rights: Rights::Reads, hops: 1, depth: 0 };
        let call = Across::Start { by, job: Box::new(Job::default()) };
        open()?.write(Keep::Disk, |w| {
            let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
            w.put_thing(Thing::new(thread, WorkspaceId::new(), Kind::Thread { pick }, "Here".into(), w.now))?;
            w.put_wait(&Wait { id: ItemId(by.id), thing: thread, upon: None, held: false, answer: None })?;
            w.queue_for("there", &call)
        })?;
        let no = Answer { id: by.id, result: Err(no(NoCode::Forbidden, "Choose another project.")) };
        for _ in 0..2 {
            open()?.write(Keep::Disk, |w| w.delivered("there", &no, |w, r| heard(w, "there", r, &no)))?;
        }
        open()?.write(Keep::Soon, |w| {
            assert!(w.wait(ItemId(by.id))?.is_none());
            assert_eq!(w.last(thread)?, 1);
            assert!(
                matches!(&w.newest(thread,0,1)?[0].body, Body::Said(s) if s.text.contains("Choose another project."))
            );
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn a_result_crossing_computers_counts_as_one_more_hop() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut book = nova_store::Store::open(&dir.path().join("hops.db"))?;
        let caller = ThingId::new();
        let thread = ThingId::new();
        let by = By { id: Uuid::now_v7(), thread: caller, rights: Rights::Reads, hops: 1, depth: 0 };
        book.write(Keep::Disk, |w| {
            let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
            w.put_thing(Thing::new(caller, WorkspaceId::new(), Kind::Thread { pick }, "Here".into(), w.now))?;
            w.queue_for("there", &Across::Start { by, job: Box::new(Job::default()) })?;
            let answer = Answer {
                id: by.id,
                result: Ok(Reply::Started { thread, name: "Check".into(), branch: None, commit: None, waiting: false }),
            };
            w.delivered("there", &answer, |w, r| heard(w, "there", r, &answer))?;
            let id = w.outgoing()?[0].id;
            let raw = serde_json::json!({"thread":thread,"run":RunId::new(),"status":"done","words":"Done","hops":19});
            let end: End = serde_json::from_value(raw).unwrap();
            let answer = Answer { id, result: Ok(Reply::End(end)) };
            w.delivered("there", &answer, |w, r| heard(w, "there", r, &answer))?;
            assert_eq!(w.chain(caller)?.hops, 20);
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn a_deleted_session_tells_the_caller_once_and_only_before_the_first_result() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut book = nova_store::Store::open(&dir.path().join("deleted.db"))?;
        for finished in [false, true] {
            let (caller, thread) = (ThingId::new(), ThingId::new());
            let by = By { id: Uuid::now_v7(), thread: caller, rights: Rights::Reads, hops: 0, depth: 0 };
            let start = Across::Start { by, job: Box::new(Job::default()) };
            let reply = Reply::Started { thread, name: "Job".into(), branch: None, commit: None, waiting: false };
            book.write(Keep::Disk, |w| {
                let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
                w.put_thing(Thing::new(caller, WorkspaceId::new(), Kind::Thread { pick }, "Here".into(), w.now))?;
                w.put_wait(&Wait { id: ItemId(by.id), thing: caller, upon: None, held: false, answer: None })?;
                w.queue_for("there", &start)?;
                let send = |w: &mut Write, id, result| {
                    let answer = Answer { id, result: Ok(result) };
                    w.delivered("there", &answer, |w, r| heard(w, "there", r, &answer))
                };
                send(w, by.id, reply)?;
                if finished {
                    let end = End {
                        thread,
                        run: RunId::new(),
                        hops: 0,
                        status: Status::Done,
                        words: "Finished first".into(),
                    };
                    let watch = w.outgoing()?[0].id;
                    send(w, watch, Reply::End(end))?;
                    let ack = w.outgoing()?[0].id;
                    send(w, ack, Reply::Waiting)?;
                }
                let poll = w.outgoing()?[0].id;
                for _ in 0..2 {
                    send(w, poll, Reply::Closed)?;
                }
                assert!(w.wait(ItemId(by.id))?.is_none());
                assert!(w.outgoing()?.is_empty());
                assert_eq!(w.last(caller)?, 1);
                // Closed also follows unpairing. The caller cannot tell that from deletion.
                let word =
                    if finished { "Finished first" } else { "This work ended on the other computer without a result." };
                let item = &w.newest(caller, 0, 1)?[0];
                assert!(
                    matches!(&item.body, Body::Said(s) if s.text.contains(word) && !s.text.contains("deleted")),
                    "{item:?}"
                );
                Ok(())
            })?;
        }
        Ok(())
    }
}
