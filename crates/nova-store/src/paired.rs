//! The durable part of handing work to one paired computer. A receipt belongs to the peer the road admitted.
use crate::{Error, Keep, News, Result, Store, Write, column, no};
use nova_model::{
    Body, ItemId, NoCode, Sent, ThingId, Who,
    paired::{Answer, End, Reply},
    servers::Across,
};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const IN: &str = "paired-received";
const OUT: &str = "paired-outgoing";
const ACTIVE: &str = "paired-active";
const FIRST: &str = "paired-priority";
const QUEUE: &str = "paired-queue";
const BACK: &str = "paired-answered";
const SEEN: &str = "paired-woke";
const TOLD: &str = "paired-told";
const ACK: &str = "paired-collected";
const CLOSED: &str = "paired-finished";
const STOP: &str = "paired-stopped";
const WITHDRAWN: &str = "paired-withdrawn";

#[derive(Serialize, Deserialize)]
struct Receipt {
    stamp: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    caller: Option<ThingId>,
    answer: Answer,
}

/// Live turns only. A blank Instead must withdraw just this caller's messages, even without a watch.
#[derive(Serialize, Deserialize)]
struct Incoming {
    peer: String,
    id: Uuid,
    thread: ThingId,
    from: ThingId,
    helper: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Outgoing {
    pub peer: String,
    pub id: Uuid,
    #[serde(skip)]
    pub priority: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unanswered: Option<u8>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    check: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<ThingId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to: Option<ThingId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    after: Vec<Uuid>,
}

fn acknowledges(request: &Across) -> bool {
    matches!(request, Across::Collected { .. } | Across::Watch { received: Some(_), .. })
}

fn order(request: &Across) -> &'static str {
    match request {
        Across::Stop { .. } => FIRST,
        Across::Say { when: nova_model::tools::When::Instead, words, .. } if words.trim().is_empty() => FIRST,
        _ => QUEUE,
    }
}

impl Outgoing {
    fn blocked(&self, w: &Write) -> Result<bool> {
        for id in &self.after {
            if w.kept::<Outgoing>(FIRST, key(&self.peer, *id))?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Pair discovery and dialing can take long enough for a stop to pass this request.
    pub fn on_open(&self, w: &Write) -> Result<Option<(Across, bool)>> {
        if self.blocked(w)? {
            return Ok(None);
        }
        let mut first = self;
        let stops;
        if !self.priority {
            stops = w.all_kept::<Outgoing>(FIRST)?;
            for (_, stop) in &stops {
                if stop.peer != self.peer {
                    continue;
                }
                if stop.unanswered.is_none() && !stop.blocked(w)? {
                    if first.id == self.id || stop.id < first.id {
                        first = stop;
                    }
                } else if stop.from.is_none() && matches!(stop.load(w)?, Across::Stop { start, .. } if start == self.id)
                {
                    return Ok(None);
                }
            }
        }
        let Some(call) = w.kept(OUT, key(&self.peer, first.id))? else { return Ok(None) };
        w.may_send(&call)?;
        Ok(Some((call, first.check)))
    }

    pub fn load(&self, w: &Write) -> Result<Across> {
        w.kept(OUT, key(&self.peer, self.id))?.ok_or_else(invalid)
    }
}

fn key(peer: &str, id: Uuid) -> Uuid {
    Uuid::new_v5(&id, peer.as_bytes())
}

fn turn(peer: &str, owner: Uuid, run: Uuid) -> Uuid {
    Uuid::new_v5(&key(peer, owner), run.as_bytes())
}

fn invalid() -> Error {
    Error::No(no(NoCode::Invalid, "This request does not fit the work on the other computer."))
}

fn frame(value: &impl Serialize) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(value).map_err(|_| invalid())?;
    if bytes.len() > nova_model::MAX_FRAME {
        return Err(Error::No(no(NoCode::Invalid, "This is too much to send in one message.")));
    }
    Ok(bytes)
}

fn identify(request: &Across) -> Result<(Uuid, Uuid)> {
    let id = request.id().filter(|id| id.get_version_num() == 7).ok_or_else(invalid)?;
    let words = frame(request)?;
    Ok((id, Uuid::new_v5(&id, &words)))
}

fn source(request: &Across) -> Option<ThingId> {
    match request {
        Across::Start { by, .. } | Across::Say { by, .. } | Across::Find { by, .. } | Across::Read { by, .. } => {
            Some(by.thread)
        }
        _ => None,
    }
}

fn caller(request: &Across) -> Option<ThingId> {
    match request {
        Across::Start { by, .. } | Across::Say { by, .. } if request.waits() => Some(by.thread),
        _ => None,
    }
}

fn clash() -> nova_model::No {
    no(NoCode::Clash, "This request was already used for different work.")
}

impl Store {
    /// Apply the work and remember its answer in one disk transaction. Only the first call returns orders.
    pub fn receive<T: Default>(
        &mut self,
        peer: &str,
        request: &Across,
        apply: impl FnOnce(&mut Write) -> Result<(Reply, T)>,
    ) -> Result<((Answer, T), News)> {
        let (id, stamp) = identify(request)?;
        let slot = key(peer, id);
        let save = |w: &mut Write, result, orders| {
            let mut receipt = Receipt { stamp, caller: caller(request), answer: Answer { id, result } };
            // A reply that cannot cross the line must not leave a committed operation behind.
            if let Err(e) = frame(&receipt.answer) {
                match e {
                    Error::No(why) if receipt.answer.result.is_err() => receipt.answer.result = Err(why),
                    other => return Err(other),
                }
            }
            // Keep the identity, never a second copy of a session's words.
            let words = match &mut receipt.answer.result {
                Ok(Reply::End(End { words, .. }) | Reply::Words(words)) => std::mem::take(words),
                _ => String::new(),
            };
            if let (Across::Read { thread, .. }, Ok(Reply::Words(_))) = (request, &receipt.answer.result) {
                receipt.caller = Some(*thread);
                w.keep(&reading(*thread), slot, Some(&words))?;
            }
            w.keep(IN, slot, Some(&receipt))?;
            if let Ok(Reply::End(End { words: out, .. }) | Reply::Words(out)) = &mut receipt.answer.result {
                *out = words;
            }
            Ok((receipt.answer, orders))
        };
        let done = self.write(Keep::Disk, |w| {
            if let Some(before) = w.kept::<Receipt>(IN, slot)? {
                if before.stamp != stamp {
                    return Ok((Answer { id, result: Err(clash()) }, T::default()));
                }
                if let (Across::Watch { start, .. }, Ok(Reply::End(end))) = (request, &before.answer.result) {
                    let saved = w.kept::<End>(&ends(peer, *start), end.run.0)?;
                    return Ok((Answer { id, result: Ok(saved.map_or(Reply::Closed, Reply::End)) }, T::default()));
                }
                if let (Across::Read { thread, .. }, Ok(Reply::Words(_))) = (request, &before.answer.result) {
                    let saved = w.kept::<String>(&reading(*thread), slot)?;
                    return Ok((Answer { id, result: Ok(saved.map_or(Reply::Closed, Reply::Words)) }, T::default()));
                }
                // Only an empty poll can advance. A repeated acknowledgment cannot pick up a new turn.
                if let Across::Watch { start, received: None, .. } = request
                    && before.answer.result == Ok(Reply::Waiting)
                    && let Some(news) = w.news_for(peer, *start)?
                {
                    return save(w, Ok(news), T::default());
                }
                // Only a stop tied to one request can be retried after a refusal.
                // Replaying a blank Instead could withdraw newer words.
                let read = matches!(request, Across::Find { .. } | Across::Read { .. })
                    && matches!(before.answer.result, Ok(Reply::Words(_)));
                let pending =
                    (matches!(request, Across::Stop { .. }) || acknowledges(request)) && before.answer.result.is_err();
                if !read && !pending {
                    return Ok((before.answer, T::default()));
                }
            }
            let (reply, orders) = match request {
                Across::Collected { read, .. } => {
                    let slot = key(peer, *read);
                    let Some(Receipt {
                        caller: Some(thread), answer: Answer { result: Ok(Reply::Words(_)), .. }, ..
                    }) = w.kept(IN, slot)?
                    else {
                        return Err(invalid());
                    };
                    w.keep::<String>(&reading(thread), slot, None)?;
                    (Reply::Closed, T::default())
                }
                Across::Watch { start, received, .. } => {
                    w.belongs(IN, peer, *start)?;
                    if let Some(run) = received
                        && w.kept::<End>(&ends(peer, *start), run.0)?.is_some()
                    {
                        w.keep(ACK, turn(peer, *start, run.0), Some(&true))?;
                        w.keep::<End>(&ends(peer, *start), run.0, None)?;
                    }
                    let reply = w.news_for(peer, *start)?.unwrap_or(Reply::Waiting);
                    if reply == Reply::Closed {
                        w.keep::<Incoming>(ACTIVE, key(peer, *start), None)?;
                    }
                    (reply, T::default())
                }
                Across::Stop { start, .. } => {
                    let job = key(peer, *start);
                    if w.kept::<bool>(STOP, job)? == Some(true) || w.kept::<bool>(CLOSED, job)?.is_some() {
                        return save(w, Ok(Reply::Stopped), T::default());
                    }
                    w.keep(STOP, job, Some(&true))?;
                    // A stop can pass its start on the way, or refer to a different peer's id.
                    if let Some(work) = w.kept::<Incoming>(ACTIVE, job)? {
                        let stopped = apply(w)?;
                        if stopped.0 != Reply::Stopped {
                            return Err(invalid());
                        }
                        w.withdraw_words(&work)?;
                        // A helper stopped in the queue has no turn to report. A running one still owes its end.
                        if w.item(ItemId(*start))?.is_none_or(|it| it.run.is_none()) {
                            w.close_work(job)?;
                        }
                        stopped
                    } else {
                        (Reply::Stopped, T::default())
                    }
                }
                Across::Start { .. } | Across::Say { .. } if w.kept::<bool>(STOP, slot)?.is_some() => {
                    return Err(Error::No(no(NoCode::Forbidden, "This helper was stopped before it started.")));
                }
                _ => apply(w)?,
            };
            if let (Across::Say { by, to, .. }, FIRST) = (request, order(request)) {
                for (job, work) in w.all_kept::<Incoming>(ACTIVE)? {
                    if !work.helper && work.peer == peer && work.from == by.thread && work.thread == *to {
                        w.withdraw_words(&work)?;
                        if w.item(ItemId(work.id))?.is_none_or(|it| it.run.is_none()) {
                            w.close_work(job)?;
                        }
                    }
                }
            } else if let (Some(from), Reply::Started { thread, .. } | Reply::Told { thread }) =
                (source(request), &reply)
            {
                let work = Incoming {
                    peer: peer.into(),
                    id,
                    thread: *thread,
                    from,
                    helper: matches!(request, Across::Start { .. }),
                };
                w.keep(ACTIVE, slot, Some(&work))?;
                w.news.paired = true;
            }
            save(w, Ok(reply), orders)
        });
        match done {
            // A refusal rolls the whole operation back before we remember only its reason.
            Err(Error::No(why)) => self.write(Keep::Disk, |w| {
                if let Across::Stop { start, .. } = request {
                    // False means requested but not yet carried out. An update can retry this exact stop.
                    let job = key(peer, *start);
                    w.keep(STOP, job, Some(&false))?;
                    if let Some(work) = w.kept::<Incoming>(ACTIVE, job)? {
                        w.withdraw_words(&work)?;
                    }
                }
                save(w, Err(why), T::default())
            }),
            other => other,
        }
    }
}

fn ends(peer: &str, start: Uuid) -> String {
    format!("paired-ends-{}", key(peer, start))
}

fn reading(thread: ThingId) -> String {
    format!("paired-reading-{}", thread.0)
}

fn unread(caller: ThingId) -> String {
    format!("paired-unread-{}", caller.0)
}

impl Write<'_> {
    fn clear_answers(&mut self, kind: &str) -> Result<()> {
        self.db.prepare_cached("DELETE FROM kept WHERE kind = ?")?.execute([kind])?;
        Ok(())
    }

    pub(crate) fn forget_paired(&mut self, thing: ThingId) -> Result<()> {
        self.clear_answers(&unread(thing))?;
        self.clear_answers(&reading(thing))?;
        for (slot, work) in self.all_kept::<Incoming>(ACTIVE)? {
            if work.thread == thing {
                self.clear_answers(&ends(&work.peer, work.id))?;
                self.close_work(slot)?;
            }
        }
        for (_, item) in self.all_kept::<Outgoing>(QUEUE)? {
            if item.from != Some(thing) {
                continue;
            }
            let call = item.load(self)?;
            if let Across::Watch { start, .. } = &call {
                // Still collect and acknowledge its last turn, without waking the deleted caller.
                self.queue_for(&item.peer, &Across::Stop { id: Uuid::now_v7(), start: *start })?;
                continue;
            }
            if !item.check && matches!(call, Across::Start { .. } | Across::Say { .. }) {
                self.queue_for(&item.peer, &Across::Stop { id: Uuid::now_v7(), start: item.id })?;
            }
            let answer = Answer { id: item.id, result: Err(no(NoCode::Forbidden, "The session was deleted.")) };
            self.delivered(&item.peer, &answer, |_, _| Ok(()))?;
        }
        Ok(())
    }

    /// Only a message that could still start a turn must wait for the pairing list at startup.
    pub fn waiting_for_pairs(&self) -> Result<Vec<(ThingId, ItemId)>> {
        let mut waiting = vec![];
        for (_, work) in self.all_kept::<Incoming>(ACTIVE)? {
            if let Some(item) = self.item(ItemId(work.id))?
                && item.thing == work.thread
                && matches!(item.body, Body::Said(s) if s.by == Who::Agent(work.from) && s.sent == Sent::Waiting)
            {
                waiting.push((work.thread, item.id));
            }
        }
        Ok(waiting)
    }

    pub fn receiving_from(&self) -> Result<Vec<String>> {
        Ok(self.all_kept::<Incoming>(ACTIVE)?.into_iter().map(|(_, it)| it.peer).collect())
    }

    /// Removal is final, even if the same computer pairs again before our next dial.
    pub fn removed(
        &mut self,
        peer: &str,
        sending: bool,
        receiving: bool,
        mut tell: impl FnMut(&mut Write, &Across, &Answer) -> Result<()>,
    ) -> Result<Vec<ThingId>> {
        if sending {
            for it in self.outgoing()?.into_iter().filter(|it| it.peer == peer) {
                let answer =
                    Answer { id: it.id, result: Err(no(NoCode::Forbidden, "This computer is no longer paired.")) };
                let call = it.load(self)?;
                if it.priority || acknowledges(&call) {
                    self.complete(key(peer, it.id), &call, &answer)?;
                } else {
                    self.delivered(peer, &answer, |w, r| tell(w, r, &answer))?;
                }
            }
        }
        let mut stop = vec![];
        if receiving {
            for (slot, work) in self.all_kept::<Incoming>(ACTIVE)? {
                if work.peer != peer {
                    continue;
                }
                self.clear_answers(&ends(peer, work.id))?;
                if self.kept::<bool>(CLOSED, slot)?.is_none() {
                    self.withdraw_words(&work)?;
                    // Never interrupt a later turn in the same session.
                    let run = self.item(ItemId(work.id))?.and_then(|item| item.run);
                    if (work.helper || run.is_some())
                        && self.turn(work.thread)?.map(|t| t.run) == run
                        && !stop.contains(&work.thread)
                    {
                        stop.push(work.thread);
                    }
                }
                self.close_work(slot)?;
            }
        }
        Ok(stop)
    }

    fn close_work(&mut self, job: Uuid) -> Result<()> {
        self.keep::<Incoming>(ACTIVE, job, None)?;
        self.keep(CLOSED, job, Some(&true))
    }

    fn withdraw_words(&mut self, work: &Incoming) -> Result<()> {
        if let Some(mut item) = self.item(ItemId(work.id))?
            && item.thing == work.thread
            && let Body::Said(said) = &mut item.body
            && said.by == Who::Agent(work.from)
            && said.sent == Sent::Waiting
        {
            said.sent = Sent::TakenBack;
            self.put_item(item)?;
        }
        Ok(())
    }

    fn belongs(&self, side: &str, peer: &str, start: Uuid) -> Result<(ThingId, ThingId)> {
        match self.kept::<Receipt>(side, key(peer, start))? {
            Some(Receipt {
                caller: Some(caller),
                answer: Answer { result: Ok(Reply::Started { thread, .. } | Reply::Told { thread }), .. },
                ..
            }) => Ok((thread, caller)),
            _ => Err(Error::No(no(NoCode::Forbidden, "This computer did not start this work."))),
        }
    }

    /// Only the sender knows who to wake. A result on the wire never names that session.
    pub fn paired_caller(&self, peer: &str, start: Uuid) -> Result<ThingId> {
        self.belongs(BACK, peer, start).map(|(_, caller)| caller)
    }

    /// An end waits on the same route as the start or message that began its turn.
    pub fn report_to(&mut self, peer: &str, start: Uuid, end: &End) -> Result<()> {
        let (thread, caller) = self.belongs(IN, peer, start)?;
        if thread != end.thread {
            return Err(invalid());
        }
        if self.kept::<bool>(ACK, turn(peer, start, end.run.0))?.is_some() {
            return Ok(());
        }
        let kind = ends(peer, start);
        if let Some(before) = self.kept::<End>(&kind, end.run.0)? {
            return if before == *end { Ok(()) } else { Err(Error::No(clash())) };
        }
        if self.kept::<bool>(CLOSED, key(peer, start))?.is_some() {
            return Err(invalid());
        }
        // A later turn of the same session may have been started by somebody else.
        let item = self.item(ItemId(start))?.ok_or_else(invalid)?;
        if item.thing != thread
            || item.run != Some(end.run)
            || !matches!(item.body, Body::Said(s) if s.by == Who::Agent(caller) && s.sent == Sent::Taken && !s.left_out)
        {
            return Err(invalid());
        }
        // Ordinary words fit even when every byte is escaped. Check the full envelope for a longer reply.
        if end.words.len() > (nova_model::MAX_FRAME - 512) / 6 {
            frame(&Answer { id: start, result: Ok(Reply::End(end.clone())) })?;
        }
        self.keep(&kind, end.run.0, Some(end))
    }

    /// No further turns belong to this message. Until then a quiet spell is not the end.
    pub fn finish_to(&mut self, peer: &str, start: Uuid, end: &End) -> Result<()> {
        self.report_to(peer, start, end)?;
        // Until the last acknowledgment the session still owns those words.
        self.keep(CLOSED, key(peer, start), Some(&true))
    }

    fn news_for(&self, peer: &str, start: Uuid) -> Result<Option<Reply>> {
        if let Some(end) = self.first_end(&ends(peer, start))? {
            return Ok(Some(Reply::End(end)));
        }
        Ok(self.kept::<bool>(CLOSED, key(peer, start))?.map(|_| Reply::Closed))
    }

    fn first_end(&self, kind: &str) -> Result<Option<End>> {
        let mut first = self.db.prepare_cached("SELECT json FROM kept WHERE kind = ? ORDER BY id LIMIT 1")?;
        Ok(first.query_row([kind], column).optional()?)
    }

    // A room and a routine may both ask through a helper. Neither fact is on the line.
    fn may_send(&self, request: &Across) -> Result<()> {
        let Some(mut at) = source(request) else { return Ok(()) };
        let refused = || Error::No(no(NoCode::Forbidden, "Only a private session can ask another computer."));
        for _ in 0..8 {
            let thing = self.thing(at)?.ok_or_else(refused)?;
            if !matches!(thing.kind, nova_model::Kind::Thread { .. })
                || thing.routine.is_some()
                || matches!(self.row(nova_model::RoomId::of(at).0)?, Some(nova_model::Row::Room(room)) if !room.alone())
            {
                return Err(refused());
            }
            let chain = self.chain(at)?;
            if chain.hops >= nova_model::paired::HOPS
                && order(request) != FIRST
                && matches!(request, Across::Start { .. } | Across::Say { .. })
            {
                return Err(Error::No(no(NoCode::Forbidden, "These sessions have asked each other too often.")));
            }
            if matches!((chain.by, thing.from), (Some(a), Some(b)) if a != b) {
                return Err(refused());
            }
            let Some(parent) = chain.by.or(thing.from) else { return Ok(()) };
            at = parent;
        }
        Err(refused())
    }

    /// The caller commits this before the first send. A retry uses the exact same request.
    pub fn queue_for(&mut self, peer: &str, request: &Across) -> Result<Option<Answer>> {
        let (id, stamp) = identify(request)?;
        let slot = key(peer, id);
        if let Some(mut receipt) = self.kept::<Receipt>(BACK, slot)? {
            if receipt.stamp != stamp {
                return Err(Error::No(clash()));
            }
            if let Across::Find { by, .. } | Across::Read { by, .. } = request
                && let Some(words) = self.kept::<String>(&unread(by.thread), slot)?
            {
                receipt.answer.result = Ok(Reply::Words(words));
                self.keep::<String>(&unread(by.thread), slot, None)?;
            }
            return Ok(Some(receipt.answer));
        }
        if let Some(old) = self.kept::<Across>(OUT, slot)? {
            return if identify(&old)?.1 == stamp { Ok(None) } else { Err(Error::No(clash())) };
        }
        self.may_send(request)?;
        let mut from = source(request);
        let mut to = None;
        let mut after = vec![];
        if let Across::Watch { start, .. } = request {
            let (thread, caller) = self.belongs(BACK, peer, *start)?;
            from = Some(caller);
            to = Some(thread);
        }
        if let Across::Say { to: target, .. } = request {
            to = Some(*target);
            // A retry of an earlier blank must not take back these later words.
            for (_, stop) in self.all_kept::<Outgoing>(FIRST)? {
                if stop.peer == peer && stop.from == from && stop.to == to {
                    after.push(stop.id);
                }
            }
            if order(request) == FIRST {
                // Use enqueue order, even when a clock went backwards or the caller chose its ids earlier.
                for (_, it) in self.all_kept::<Outgoing>(QUEUE)? {
                    if it.peer != peer || it.from != from || it.to != Some(*target) {
                        continue;
                    }
                    if let Across::Watch { start, .. } = it.load(self)? {
                        self.keep(WITHDRAWN, key(peer, start), Some(&true))?;
                    } else if it.check {
                        let reply =
                            Answer { id: it.id, result: Err(no(NoCode::Forbidden, "The sender took this back.")) };
                        self.delivered(peer, &reply, |_, _| Ok(()))?;
                    } else {
                        // The blank cannot be confirmed while earlier words are still on the line.
                        let stop = Uuid::now_v7();
                        self.queue_for(peer, &Across::Stop { id: stop, start: it.id })?;
                        after.push(stop);
                    }
                }
            }
        }
        if let Across::Stop { start, .. } = request {
            self.keep(WITHDRAWN, key(peer, *start), Some(&true))?;
        }
        self.news.paired = true;
        self.keep(OUT, slot, Some(request))?;
        let check = !matches!(request, Across::Watch { .. } | Across::Stop { .. } | Across::Collected { .. });
        self.keep(
            order(request),
            slot,
            Some(&Outgoing { peer: peer.into(), id, check, from, to, after, priority: false, unanswered: None }),
        )?;
        Ok(None)
    }

    /// From this write on, only the receiver's receipt can settle the call. Even a downgrade cannot undo it.
    pub fn sending_to(&mut self, peer: &str, request: &Across) -> Result<()> {
        self.may_send(request)?;
        let slot = key(peer, request.id().ok_or_else(invalid)?);
        let kind = order(request);
        let mut queued = self.kept::<Outgoing>(kind, slot)?.ok_or_else(invalid)?;
        if queued.check {
            queued.check = false;
            self.keep(kind, slot, Some(&queued))?;
        }
        Ok(())
    }

    /// The text stays on disk until there is a line for that computer.
    pub fn outgoing(&self) -> Result<Vec<Outgoing>> {
        let mut all = vec![];
        for kind in [FIRST, QUEUE] {
            let first = all.len();
            all.extend(self.all_kept::<Outgoing>(kind)?.into_iter().map(|(_, mut it)| {
                it.priority = kind == FIRST;
                it
            }));
            all[first..].sort_unstable_by_key(|it| (it.priority && !it.after.is_empty(), it.id));
        }
        Ok(all)
    }

    /// A dial that cannot send anything would put this request on its own retry timer.
    pub fn ready_to_send(&self) -> Result<Vec<Outgoing>> {
        let mut ready = vec![];
        for item in self.outgoing()? {
            if !item.blocked(self)? {
                ready.push(item);
            }
        }
        Ok(ready)
    }

    /// Count only exchanges on an open line. Sleeping computers can be away indefinitely.
    pub fn unanswered(
        &mut self,
        peer: &str,
        id: Uuid,
        tell: impl FnOnce(&mut Write, &Across, &Answer) -> Result<()>,
    ) -> Result<()> {
        let slot = key(peer, id);
        let Some(call) = self.kept::<Across>(OUT, slot)? else { return Ok(()) };
        // The caller already heard this result. Only a receipt or removal ends the retries.
        if acknowledges(&call) {
            return Ok(());
        }
        let kind = order(&call);
        let mut it = self.kept::<Outgoing>(kind, slot)?.ok_or_else(invalid)?;
        if kind == FIRST && it.unanswered.is_some() {
            return Ok(());
        }
        let tries = it.unanswered.unwrap_or(0).saturating_add(1);
        if tries < 3 || kind == FIRST {
            it.unanswered = Some(tries);
            return self.keep(kind, slot, Some(&it));
        }
        let why = no(NoCode::Failed, "The other computer did not answer. Check there before trying again.");
        let answer = Answer { id, result: Err(why) };
        self.delivered(peer, &answer, |w, call| tell(w, call, &answer))?;
        let start = match call {
            Across::Start { .. } | Across::Say { .. } if !it.check => id,
            Across::Watch { start, .. } => start,
            _ => return Ok(()),
        };
        if self.kept::<bool>(WITHDRAWN, key(peer, start))?.is_none() {
            self.queue_for(peer, &Across::Stop { id: Uuid::now_v7(), start })?;
        }
        Ok(())
    }

    /// Apply a reply, wake the caller and queue acknowledgment in the same write. A failed write leaves the request pending.
    pub fn delivered<T>(
        &mut self,
        peer: &str,
        answer: &Answer,
        apply: impl FnOnce(&mut Write, &Across) -> Result<T>,
    ) -> Result<Option<T>> {
        let slot = key(peer, answer.id);
        let Some(request) = self.kept::<Across>(OUT, slot)? else { return Ok(None) };
        let mut wake = true;
        match (&request, &answer.result) {
            (_, Err(_)) if acknowledges(&request) => return Ok(None),
            (Across::Stop { .. }, Err(_)) => {
                let mut it = self.kept::<Outgoing>(FIRST, slot)?.ok_or_else(invalid)?;
                if it.unanswered.is_none() {
                    it.unanswered = Some(1);
                    self.keep(FIRST, slot, Some(&it))?;
                }
                return Ok(None);
            }
            (Across::Watch { start, .. }, Err(_)) if self.kept::<bool>(WITHDRAWN, key(peer, *start))?.is_some() => {
                wake = false
            }
            (_, Err(_)) if self.kept::<bool>(WITHDRAWN, slot)?.is_some() => wake = false,
            (_, Err(_))
            | (Across::Find { .. } | Across::Read { .. }, Ok(Reply::Words(_)))
            | (Across::Start { .. }, Ok(Reply::Started { .. }))
            | (Across::Stop { .. }, Ok(Reply::Stopped)) => {}
            (Across::Say { to, .. }, Ok(Reply::Told { thread })) if to == thread => {}
            (Across::Say { when: nova_model::tools::When::Instead, words, .. }, Ok(Reply::Stopped))
                if words.trim().is_empty() => {}
            (Across::Watch { received: None, .. }, Ok(Reply::Waiting)) => {
                if let Some(mut it) = self.kept::<Outgoing>(QUEUE, slot)?
                    && it.unanswered.take().is_some()
                {
                    self.keep(QUEUE, slot, Some(&it))?;
                }
                return Ok(None);
            }
            (Across::Watch { start, received: Some(_), .. }, Ok(Reply::Waiting)) => {
                self.queue_for(peer, &Across::Watch { id: Uuid::now_v7(), start: *start, received: None })?;
                wake = false;
            }
            (Across::Collected { .. }, Ok(Reply::Closed)) => wake = false,
            (Across::Watch { start, received, .. }, Ok(Reply::Closed)) => {
                // A session deleted before its first result still owes the caller one answer.
                let job = key(peer, *start);
                wake = received.is_none()
                    && self.kept::<bool>(WITHDRAWN, job)?.is_none()
                    && self.kept::<bool>(TOLD, job)?.is_none();
                if wake {
                    self.keep(TOLD, job, Some(&true))?;
                }
            }
            (Across::Watch { start, .. }, Ok(Reply::End(end))) => {
                let (thread, caller) = self.belongs(BACK, peer, *start)?;
                if thread != end.thread {
                    return Err(invalid());
                }
                // Several messages can enter one turn. Each request needs its own acknowledgment.
                self.keep(TOLD, key(peer, *start), Some(&true))?;
                let seen = turn(peer, caller.0, end.run.0);
                wake = self.kept::<bool>(WITHDRAWN, key(peer, *start))?.is_none()
                    && self.kept::<bool>(SEEN, seen)?.is_none();
                if wake {
                    self.keep(SEEN, seen, Some(&true))?;
                }
                self.queue_for(peer, &Across::Watch { id: Uuid::now_v7(), start: *start, received: Some(end.run) })?;
            }
            _ => return Err(invalid()),
        }
        self.complete(slot, &request, answer)?;
        if wake { apply(self, &request).map(Some) } else { Ok(None) }
    }

    fn complete(&mut self, slot: Uuid, request: &Across, answer: &Answer) -> Result<()> {
        let stamp = identify(request)?.1;
        let caller = caller(request);
        // The message itself belongs to the caller's history. Only the receipt outlives that history.
        let saved = match &answer.result {
            Ok(Reply::Words(words)) => {
                self.keep(&unread(source(request).ok_or_else(invalid)?), slot, Some(words))?;
                Answer { id: answer.id, result: Ok(Reply::Closed) }
            }
            Ok(Reply::End(_)) => Answer { id: answer.id, result: Ok(Reply::Closed) },
            _ => answer.clone(),
        };
        self.keep(BACK, slot, Some(&Receipt { stamp, caller, answer: saved }))?;
        self.keep::<Across>(OUT, slot, None)?;
        self.keep::<Outgoing>(order(request), slot, None)
    }
}

#[cfg(test)]
mod tests;
