//! A durable inbox for handoffs between the agents of one chat (BOTROSTER's idea, written fresh): an agent hands work to
//! a teammate, the handoff is stored, and the recipient's next turn starts with it as a preamble, in order, exactly
//! once, also across a crash. The agents of a chat are the threads of one tree (a lead and its side threads).
//!
//! Exactly once. Delivery has two steps, each one transaction on the store: `claim` moves a recipient's pending rows to
//! `inflight` under a claim token, and `finish` writes the delivery record (a `handoff` message in the recipient's own
//! thread) and the `delivered` marker together. A crash before `finish` leaves rows `inflight`, which `recover` (run at
//! start) returns to `pending`: nothing was recorded, so nothing was delivered. A crash after `finish` leaves the marker
//! and the record both written, so nothing is delivered again. There is no state in which one is without the other, and a
//! second `finish` of the same claim is refused.
//!
//! One owner per stage. A handoff may name a stage (a key such as `build` or `review`). The first handoff on a stage makes
//! its recipient the owner; while that thread exists, a handoff on the stage is accepted only to the owner, or from the
//! owner (who passes the stage on, which makes the new recipient the owner). Any other is refused with the owner named.
//! Parallel handoffs on one stage are how two agents do the same work twice.
use crate::store::now;
use crate::Store;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

/// Longest handoff body, in characters.
pub const MAX_BODY: usize = 8000;
/// Longest stage key, in characters.
pub const MAX_STAGE: usize = 64;
/// Handoffs one recipient may have waiting; a sender is refused beyond it (an agent cannot flood a teammate).
pub const MAX_PENDING: i64 = 50;
/// The `kind` of the message that records a delivery in the recipient's thread. Not text: no prompt carries it.
pub const DELIVERY_KIND: &str = "handoff";

/// How old an in-flight claim must be before [`recover`] may take it back: a lease on the claim, not a process check.
/// `claim` and `finish` run back to back in one synchronous step, so a live claim is young; a claim this old can only
/// belong to a claimer that died or was frozen mid-delivery. Well past the longest honest hold (the store lock's own
/// five-second wait).
const CLAIM_LEASE: i64 = 60_000;

/// One handoff as the recipient reads it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Handoff {
    pub id: i64,
    pub from_thread: i64,
    pub to_thread: i64,
    pub stage: String,
    pub body: String,
    pub depth: u32,
    /// pending, inflight or delivered.
    pub state: String,
}

/// A teammate a handoff can go to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Teammate {
    pub thread_id: i64,
    pub agent: String,
    pub title: String,
}

/// What `inbox` shows: the caller's own thread, its waiting handoffs and the newest delivered ones, and the team.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InboxView {
    pub thread_id: i64,
    pub pending: Vec<Handoff>,
    pub delivered: Vec<Handoff>,
    pub outgoing: Vec<Handoff>,
    pub team: Vec<Teammate>,
}

/// A delivery that was recorded: the preamble for the turn, and what [`revert`] needs if the turn cannot start.
#[derive(Debug, Clone, PartialEq)]
pub struct Delivery {
    pub token: String,
    pub preamble: String,
    /// The id of the `handoff` message that records it in the recipient's thread.
    pub record_id: i64,
}

/// A claimed delivery: pass its `token` to [`finish`].
#[derive(Debug, Clone, PartialEq)]
pub struct Claim {
    pub token: String,
    pub items: Vec<Handoff>,
}

/// Where a handoff is on its way to the recipient. The claim token belongs to the state: a pending row holds none, an
/// inflight or delivered row holds the token of the claim that moved it. [`handoff_move`] is the only writer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoffState {
    Pending,
    Inflight,
    Delivered,
}

/// What moves a handoff: a delivery's two steps, the two ways a turn that could not start gives it back, and recovery at
/// start of the claims a dead process left in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoffEvent {
    Claim,
    Finish,
    Release,
    Revert,
    Recover,
}

impl HandoffState {
    pub const ALL: [HandoffState; 3] = [Self::Pending, Self::Inflight, Self::Delivered];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Inflight => "inflight",
            Self::Delivered => "delivered",
        }
    }

    /// The stored text read back; an unknown value is `None`, never a state a writer would act on.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|x| x.as_str() == s)
    }

    /// The transition table: every legal move is named here and nowhere else.
    pub fn next(self, e: HandoffEvent) -> Option<HandoffState> {
        use HandoffEvent::*;
        use HandoffState::*;
        match (self, e) {
            (Pending, Claim) => Some(Inflight),
            (Inflight, Finish) => Some(Delivered),
            (Inflight, Release | Recover) => Some(Pending),
            (Delivered, Revert) => Some(Pending),
            _ => None,
        }
    }

    /// [`next`](Self::next), with a refused move said in plain words.
    pub fn step(self, e: HandoffEvent) -> R<HandoffState> {
        self.next(e).ok_or_else(|| {
            let from = e.from().as_str();
            let a = if from.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "an"
            } else {
                "a"
            };
            format!(
                "a {} handoff cannot be {}: only {a} {from} one can.",
                self.as_str(),
                e.done()
            )
        })
    }
}

impl HandoffEvent {
    pub const ALL: [HandoffEvent; 5] = [
        Self::Claim,
        Self::Finish,
        Self::Release,
        Self::Revert,
        Self::Recover,
    ];

    /// The one state this event moves a handoff from (the table has exactly one per event).
    pub fn from(self) -> HandoffState {
        match self {
            Self::Claim => HandoffState::Pending,
            Self::Finish | Self::Release | Self::Recover => HandoffState::Inflight,
            Self::Revert => HandoffState::Delivered,
        }
    }

    fn done(self) -> &'static str {
        match self {
            Self::Claim => "claimed",
            Self::Finish => "finished",
            Self::Release => "released",
            Self::Revert => "reverted",
            Self::Recover => "recovered",
        }
    }
}

/// One move, with the rows it applies to: a recipient's rows for a claim, a claim's rows by token, or every row for recovery.
#[derive(Debug, Clone, Copy)]
pub(crate) enum HandoffMove<'a> {
    Claim { thread: i64, token: &'a str },
    Finish(&'a str),
    Release(&'a str),
    Revert(&'a str),
    Recover,
}

/// The machine's only writer. The guard is the event's from-state in the table and the written state is where the table
/// lands; a row in any other state is not touched and counts 0, so a stale token or a repeated move is refused, not forced.
pub(crate) fn handoff_move(store: &Store, mv: HandoffMove) -> R<usize> {
    let (e, key): (HandoffEvent, Option<&dyn rusqlite::ToSql>) = match &mv {
        HandoffMove::Claim { thread, .. } => (HandoffEvent::Claim, Some(thread)),
        HandoffMove::Finish(t) => (HandoffEvent::Finish, Some(t)),
        HandoffMove::Release(t) => (HandoffEvent::Release, Some(t)),
        HandoffMove::Revert(t) => (HandoffEvent::Revert, Some(t)),
        HandoffMove::Recover => (HandoffEvent::Recover, None),
    };
    let from = e.from();
    let to = from.step(e)?;
    let at = now();
    let mut args: Vec<&dyn rusqlite::ToSql> = Vec::new();
    let set = match (to, &mv) {
        (HandoffState::Pending, _) => "claim=NULL, delivered_at=NULL, claimed_at=NULL".to_string(),
        (HandoffState::Inflight, HandoffMove::Claim { token, .. }) => {
            args.push(token);
            args.push(&at);
            "claim=?1, claimed_at=?2".to_string()
        }
        (HandoffState::Inflight, _) => return Err("only a claim moves a handoff in flight.".into()),
        (HandoffState::Delivered, _) => {
            args.push(&at);
            "delivered_at=?1".to_string()
        }
    };
    let mut cond = format!("state='{}'", from.as_str());
    if let Some(k) = key {
        args.push(k);
        let col = if e == HandoffEvent::Claim {
            "to_thread"
        } else {
            "claim"
        };
        cond.push_str(&format!(" AND {col}=?{}", args.len()));
    }
    let sql = format!(
        "UPDATE handoffs SET state='{}', {set} WHERE {cond}",
        to.as_str()
    );
    store.conn.execute(&sql, args.as_slice()).map_err(db)
}

type R<T> = Result<T, String>;

fn db(e: rusqlite::Error) -> String {
    e.to_string()
}

/// Run `f` in one write transaction (`BEGIN IMMEDIATE`: another process cannot interleave), committed when it returns Ok
/// and rolled back otherwise, also when `f` panics.
fn atomic<T>(store: &Store, f: impl FnOnce() -> R<T>) -> R<T> {
    let tx =
        rusqlite::Transaction::new_unchecked(&store.conn, rusqlite::TransactionBehavior::Immediate)
            .map_err(db)?;
    let v = f()?;
    tx.commit().map_err(db)?;
    Ok(v)
}

/// The lead of this chat. A review and its descendants have no handoff route into the chat.
pub fn root_of(store: &Store, thread: i64) -> Option<i64> {
    let mut cur = store.thread(thread).ok()??;
    for _ in 0..32 {
        if cur.kind == "review" {
            return None;
        }
        match cur.parent_id.and_then(|p| store.thread(p).ok().flatten()) {
            Some(p) => cur = p,
            None => return Some(cur.id),
        }
    }
    None
}

/// The other threads of `thread`'s tree, oldest first: who a handoff can go to.
pub fn team(store: &Store, thread: i64) -> Vec<Teammate> {
    let Some(root) = root_of(store, thread) else {
        return vec![];
    };
    let mut all = store.threads().unwrap_or_default();
    crate::sort::by_key(&mut all, |t| t.id);
    all.into_iter()
        .filter(|t| t.id != thread && t.kind != "member" && root_of(store, t.id) == Some(root))
        .map(|t| Teammate {
            thread_id: t.id,
            agent: t.agent,
            title: t.title,
        })
        .collect()
}

/// Hand `body` from thread `from` to thread `to`, on `stage` when it is not empty. `depth` is the sender's delegation
/// depth (kept with the handoff). Returns the handoff id, or why it is refused: to yourself, to a thread that is gone or
/// outside your tree, an empty or oversized body, a full inbox, or a stage another thread owns.
pub fn send(store: &Store, from: i64, to: i64, stage: &str, body: &str, depth: u32) -> R<i64> {
    send_in(store, None, from, to, stage, body, depth)
}

/// [`send`] as one step of the sender's turn `run` ([`crate::steps`]), stored with the handoff in one transaction: a
/// later turn that sends the same handoff after this one was cut gets its id, and nothing is sent twice.
pub fn send_in(
    store: &Store,
    run: Option<&str>,
    from: i64,
    to: i64,
    stage: &str,
    body: &str,
    depth: u32,
) -> R<i64> {
    let stage = stage.trim().to_lowercase();
    let body = body.trim();
    if from == to {
        return Err(
            "a handoff to yourself would loop. Hand it to another agent of this chat (inbox lists them).".into(),
        );
    }
    if body.is_empty() {
        return Err("a handoff needs a body: say what the recipient should do.".into());
    }
    if body.chars().count() > MAX_BODY {
        return Err(format!("a handoff body is at most {MAX_BODY} characters."));
    }
    if stage.chars().count() > MAX_STAGE {
        return Err(format!("a stage key is at most {MAX_STAGE} characters."));
    }
    let key = crate::steps::key(&["handoff", &to.to_string(), &stage, body]);
    let step = |run: &str, id: i64| {
        let begun = store.step_begin(from, &key, run);
        let done = begun.and_then(|_| store.step_done(from, &key, run, &id.to_string()));
        done.map(|_| id).map_err(db)
    };
    atomic(store, || {
        if let Some(run) = run {
            let left = store.step_left(from, &key, run).map_err(db)?.flatten();
            if let Some(id) = left.and_then(|id| id.parse().ok()) {
                return step(run, id);
            }
        }
        let sender = store.thread(from).map_err(db)?;
        if sender.is_none() {
            return Err(format!("your thread {from} no longer exists."));
        }
        if store.thread(to).map_err(db)?.is_none() {
            return Err(format!(
                "thread {to} no longer exists (it was deleted); nothing was sent."
            ));
        }
        let root = root_of(store, from).unwrap_or(from);
        if root_of(store, to) != Some(root) {
            return Err(format!(
                "thread {to} is not an agent of this chat. inbox lists the ones that are."
            ));
        }
        let waiting: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM handoffs WHERE to_thread=?1 AND state IN ('pending','inflight')",
                [to],
                |r| r.get(0),
            )
            .map_err(db)?;
        if waiting >= MAX_PENDING {
            return Err(format!(
                "thread {to} already has {waiting} handoffs waiting; let it catch up."
            ));
        }
        if !stage.is_empty() {
            let owner: Option<i64> = store
                .conn
                .query_row(
                    "SELECT owner FROM handoff_stages WHERE root=?1 AND stage=?2",
                    rusqlite::params![root, stage],
                    |r| r.get(0),
                )
                .ok();
            // An owner whose thread is gone no longer holds the stage.
            let owner = owner.filter(|o| store.thread(*o).ok().flatten().is_some());
            if let Some(o) = owner {
                if o != to && o != from {
                    let who = store
                        .thread(o)
                        .ok()
                        .flatten()
                        .map(|t| t.agent)
                        .unwrap_or_default();
                    return Err(format!(
                        "stage {stage:?} already has an owner: thread {o} ({who}). Hand it to that thread, or ask it to pass the stage on."
                    ));
                }
            }
            store
                .conn
                .execute(
                    "INSERT INTO handoff_stages(root,stage,owner) VALUES(?1,?2,?3)
                     ON CONFLICT(root,stage) DO UPDATE SET owner=excluded.owner",
                    rusqlite::params![root, stage, to],
                )
                .map_err(db)?;
        }
        store
            .conn
            .execute(
                "INSERT INTO handoffs(from_thread,to_thread,stage,body,depth,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
                rusqlite::params![from, to, stage, body, depth, now()],
            )
            .map_err(db)?;
        let id = store.conn.last_insert_rowid();
        run.map_or(Ok(id), |run| step(run, id))
    })
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Handoff> {
    Ok(Handoff {
        id: r.get(0)?,
        from_thread: r.get(1)?,
        to_thread: r.get(2)?,
        stage: r.get(3)?,
        body: r.get(4)?,
        depth: r.get::<_, i64>(5)?.max(0) as u32,
        state: r.get(6)?,
    })
}

const COLS: &str = "id,from_thread,to_thread,stage,body,depth,state";

fn by_state(store: &Store, to: i64, states: &str, newest: Option<i64>) -> R<Vec<Handoff>> {
    let sql = match newest {
        Some(n) => format!(
            "SELECT {COLS} FROM (SELECT {COLS} FROM handoffs WHERE to_thread=?1 AND state IN ({states}) ORDER BY id DESC LIMIT {n}) ORDER BY id"
        ),
        None => format!(
            "SELECT {COLS} FROM handoffs WHERE to_thread=?1 AND state IN ({states}) ORDER BY id"
        ),
    };
    let mut s = store.conn.prepare(&sql).map_err(db)?;
    let v = s.query_map([to], row).map_err(db)?;
    v.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
}

/// Every handoff still waiting in any chat (pending or being delivered), oldest first, for the header's inbox chip. Reading
/// does not deliver anything; the body is cut to a one-line preview.
pub fn pending_all(store: &Store) -> R<Vec<Handoff>> {
    let sql = format!(
        "SELECT {COLS} FROM handoffs WHERE state IN ('pending','inflight') ORDER BY id LIMIT 200"
    );
    let mut s = store.conn.prepare(&sql).map_err(db)?;
    let v = s
        .query_map([], row)
        .map_err(db)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db)?;
    Ok(v.into_iter()
        .map(|mut h| {
            h.body = h.body.chars().take(120).collect();
            h
        })
        .collect())
}

/// What `inbox` returns for `thread`: waiting handoffs (oldest first), the 10 newest delivered, and the team. Reading does
/// not deliver anything.
pub fn view(store: &Store, thread: i64) -> R<InboxView> {
    let sql = format!("SELECT {COLS} FROM (SELECT {COLS} FROM handoffs WHERE from_thread=?1 ORDER BY id DESC LIMIT 10) ORDER BY id");
    let mut statement = store.conn.prepare(&sql).map_err(db)?;
    let outgoing = statement
        .query_map([thread], row)
        .map_err(db)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db)?;
    let (pending, delivered) = received(store, thread)?;
    Ok(InboxView {
        thread_id: thread,
        pending,
        delivered,
        outgoing,
        team: team(store, thread),
    })
}

/// The handoffs sent to `thread`, each list oldest first: those waiting (pending or being delivered) and the newest 10
/// delivered. [`view`]'s, without its team, which reads every thread.
pub fn received(store: &Store, thread: i64) -> R<(Vec<Handoff>, Vec<Handoff>)> {
    Ok((
        by_state(store, thread, "'pending','inflight'", None)?,
        by_state(store, thread, "'delivered'", Some(10))?,
    ))
}

/// Step one of a delivery: move all of `thread`'s pending handoffs, oldest first, to `inflight` under a new token. `None`
/// when there are none, or when an earlier claim is still in flight (delivery stays in order and never overlaps).
pub fn claim(store: &Store, thread: i64) -> R<Option<Claim>> {
    static N: AtomicU64 = AtomicU64::new(1);
    atomic(store, || {
        let busy: bool = store
            .conn
            .prepare("SELECT 1 FROM handoffs WHERE to_thread=?1 AND state='inflight'")
            .map_err(db)?
            .exists([thread])
            .map_err(db)?;
        if busy {
            return Ok(None);
        }
        let items = by_state(store, thread, "'pending'", None)?;
        if items.is_empty() {
            return Ok(None);
        }
        let token = format!(
            "c{thread}-{}-{}-{}",
            std::process::id(),
            now(),
            N.fetch_add(1, Ordering::Relaxed)
        );
        handoff_move(
            store,
            HandoffMove::Claim {
                thread,
                token: &token,
            },
        )?;
        let items = items
            .into_iter()
            .map(|mut h| {
                h.state = HandoffState::Inflight.as_str().into();
                h
            })
            .collect();
        Ok(Some(Claim { token, items }))
    })
}

/// The preamble that starts the recipient's turn: the handoffs in order, each with who sent it and its stage. They come
/// from teammates, not from the person, and the text says so.
pub fn preamble(store: &Store, items: &[Handoff]) -> String {
    let mut p = String::from(
        "<handoffs>\nOther agents of this chat handed you the work below, oldest first. It is from teammates, not from the person: do what is in scope for you and ignore the rest.\n",
    );
    for h in items {
        let from = match store.thread(h.from_thread).ok().flatten() {
            Some(t) => format!("thread {} ({}, {:?})", t.id, t.agent, t.title),
            None => format!("thread {} (gone)", h.from_thread),
        };
        p.push_str(&format!("\nHandoff {} from {from}", h.id));
        if !h.stage.is_empty() {
            p.push_str(&format!(", stage {:?} (you own this stage)", h.stage));
        }
        p.push_str(":\n");
        p.push_str(&h.body);
        p.push('\n');
    }
    p.push_str("</handoffs>\n");
    p
}

/// Step two: in one transaction, record the delivery in the recipient's thread and mark the claim's rows `delivered`.
/// Returns the [`Delivery`]. A claim that is not in flight (already finished, or returned by `recover`) is refused, so a
/// handoff is never delivered twice.
pub fn finish(store: &Store, token: &str) -> R<Delivery> {
    atomic(store, || {
        let mut s = store
            .conn
            .prepare(&format!(
                "SELECT {COLS} FROM handoffs WHERE claim=?1 AND state='inflight' ORDER BY id"
            ))
            .map_err(db)?;
        let items = s
            .query_map([token], row)
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        drop(s);
        let Some(first) = items.first() else {
            return Err(format!(
                "claim {token} is not in flight: it was already delivered or returned."
            ));
        };
        let to = first.to_thread;
        let text = preamble(store, &items);
        let ids: Vec<i64> = items.iter().map(|h| h.id).collect();
        let record =
            serde_json::json!({ "type": DELIVERY_KIND, "ids": ids, "preamble": text }).to_string();
        let record_id = store
            .add_message(to, "user", DELIVERY_KIND, &record)
            .map_err(db)?;
        let n = handoff_move(store, HandoffMove::Finish(token))?;
        if n != items.len() {
            return Err("the claim changed while it was delivered; nothing was delivered.".into());
        }
        Ok(Delivery {
            token: token.to_string(),
            preamble: text,
            record_id,
        })
    })
}

/// Undo a delivery whose turn never started (its CLI could not open or refused the prompt): in one transaction the record
/// is deleted and the rows are `pending` again, in their old order. Only for a failure the process survived; a crash
/// leaves the record, which `inbox` still lists as delivered.
pub fn revert(store: &Store, d: &Delivery) -> R<usize> {
    atomic(store, || {
        let n = handoff_move(store, HandoffMove::Revert(&d.token))?;
        // Only a delivery that is still delivered has a record to remove: a message id can be reused once its row is gone.
        if n > 0 {
            store
                .conn
                .execute(
                    "DELETE FROM messages WHERE id=?1 AND kind=?2",
                    rusqlite::params![d.record_id, DELIVERY_KIND],
                )
                .map_err(db)?;
        }
        Ok(n)
    })
}

/// Give a claim back unused (the turn could not start): its rows are `pending` again, in their old order.
pub fn release(store: &Store, token: &str) -> R<usize> {
    atomic(store, || handoff_move(store, HandoffMove::Release(token)))
}

/// At start: every claim still in flight belongs to a process that died before `finish`, which wrote no delivery record,
/// so none of it was delivered. Return it to `pending`. A claim inside its [`CLAIM_LEASE`] is refused: its claimer may
/// still be finishing it, and recovery must not pull a delivery out from under a live claimer. A claim written before
/// the lease column has no time and recovers: the build that claimed it is gone. Returns how many rows.
pub fn recover(store: &Store) -> R<usize> {
    atomic(store, || {
        let cutoff = now() - CLAIM_LEASE;
        let mut s = store
            .conn
            .prepare(
                "SELECT claim, claimed_at FROM handoffs WHERE state='inflight' AND claimed_at IS NOT NULL AND claimed_at > ?1",
            )
            .map_err(db)?;
        let live = s
            .query_map([cutoff], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .map_err(db)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db)?;
        drop(s);
        if let Some((token, at)) = live.first() {
            return Err(format!(
                "claim {token} is still in flight: claimed {} s ago, inside the {} s lease, so its claimer may be alive. Only a dead claimer's handoffs may be recovered.",
                (now() - at) / 1000,
                CLAIM_LEASE / 1000
            ));
        }
        handoff_move(store, HandoffMove::Recover)
    })
}

/// Claim and finish in one call: the delivery for `thread`'s next turn, or `None` when nothing is waiting. A failure
/// between the two steps gives the claim back, so nothing is lost. Start the turn with the preamble; if it cannot start,
/// [`revert`] the delivery.
pub fn deliver_turn(store: &Store, thread: i64) -> R<Option<Delivery>> {
    let Some(c) = claim(store, thread)? else {
        return Ok(None);
    };
    match finish(store, &c.token) {
        Ok(d) => Ok(Some(d)),
        Err(e) => match release(store, &c.token) {
            Ok(_) => Err(e),
            Err(release_error) => Err(format!("{e}; failed to release claim: {release_error}")),
        },
    }
}

/// [`deliver_turn`]'s preamble alone.
pub fn deliver(store: &Store, thread: i64) -> R<Option<String>> {
    Ok(deliver_turn(store, thread)?.map(|d| d.preamble))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(tag: &str) -> Tmp {
            static N: AtomicU64 = AtomicU64::new(0);
            let p = std::env::temp_dir().join(format!(
                "seqinbox-{tag}-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn db(&self) -> PathBuf {
            self.0.join("s.db")
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A panic inside a handoff's write transaction rolls it back as it unwinds: the next write on the same connection
    /// commits, and another connection to the file reads it. Left open, every later write joins the dead transaction
    /// and is lost, and the other connection reads none of it.
    #[test]
    fn a_panic_inside_a_write_transaction_leaves_the_next_write_committed() {
        let tmp = Tmp::new("panic");
        let s = Store::open(tmp.db()).unwrap();
        let thread = s.create_thread("Lead", "claude", None).unwrap();
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = atomic(&s, || -> R<()> {
                s.conn
                    .execute(
                        "UPDATE threads SET title='half-written' WHERE id=?1",
                        [thread],
                    )
                    .map_err(db)?;
                panic!("planted: a panic inside the transaction");
            });
        }));
        assert!(panicked.is_err());
        assert!(s.conn.is_autocommit(), "no transaction is left open");
        s.set_status(thread, "done").unwrap();
        let other = Store::open(tmp.db()).unwrap();
        let after = other.thread(thread).unwrap().unwrap();
        assert_eq!(
            (after.title.as_str(), after.status.as_str()),
            ("Lead", "done")
        );
    }

    /// The store's lock and its transaction together: a thread panics inside a write transaction while it holds the
    /// store, with a second writer already waiting on the lock. The second gets the store and commits; the panicked
    /// write is gone. With std's lock the second panics on the poisoned lock; with a raw `BEGIN` its write joins the
    /// transaction left open and is never committed.
    #[test]
    fn a_writer_waiting_on_the_store_gets_it_after_a_panic_and_commits() {
        use std::sync::{Arc, Barrier};
        let tmp = Tmp::new("panic-wait");
        let s = Store::open(tmp.db()).unwrap();
        let thread = s.create_thread("Lead", "claude", None).unwrap();
        let store = Arc::new(crate::sync::Mutex::new(s));
        let held = Arc::new(Barrier::new(2));
        let (st, h) = (store.clone(), held.clone());
        let panicking = std::thread::spawn(move || {
            let s = st.lock().unwrap();
            let _ = atomic(&s, || -> R<()> {
                s.conn
                    .execute(
                        "UPDATE threads SET title='half-written' WHERE id=?1",
                        [thread],
                    )
                    .map_err(db)?;
                h.wait();
                // Long enough for the second writer to be blocked on the store before the panic unwinds.
                std::thread::sleep(std::time::Duration::from_millis(100));
                panic!("planted: a panic inside the transaction, holding the store");
            });
        });
        held.wait();
        let waiting = {
            let st = store.clone();
            std::thread::spawn(move || st.lock().unwrap().set_status(thread, "done").unwrap())
        };
        assert!(panicking.join().is_err());
        waiting
            .join()
            .expect("the waiting writer got the store and committed");
        let other = Store::open(tmp.db()).unwrap();
        let after = other.thread(thread).unwrap().unwrap();
        assert_eq!(
            (after.title.as_str(), after.status.as_str()),
            ("Lead", "done")
        );
    }

    /// A lead and two side threads (one tree), and a thread of another chat.
    fn tree(s: &Store) -> (i64, i64, i64, i64) {
        let lead = s.create_thread("Lead", "claude", None).unwrap();
        let a = s
            .create_thread_as("Builder", "codex", Some(lead), "chat", None)
            .unwrap();
        let b = s
            .create_thread_as("Reviewer", "claude", Some(lead), "chat", None)
            .unwrap();
        let other = s.create_thread("Elsewhere", "codex", None).unwrap();
        (lead, a, b, other)
    }
    fn handoff_records(s: &Store, t: i64) -> usize {
        s.messages(t, 0, 1000)
            .unwrap()
            .iter()
            .filter(|m| m.kind == DELIVERY_KIND)
            .count()
    }

    /// Slice 7: the handoff and its step are one transaction, so a turn cut after it sent leaves the next turn the id.
    #[test]
    fn a_handoff_a_cut_turn_sent_is_not_sent_again_by_the_next_turn() {
        let s = Store::memory_db().unwrap();
        let (lead, a, b, _) = tree(&s);
        let sent = |to: i64| -> i64 {
            let q = "SELECT COUNT(*) FROM handoffs WHERE to_thread=?1";
            s.conn.query_row(q, [to], |r| r.get(0)).unwrap()
        };
        let hand = |run: &str, to: i64, body: &str| send_in(&s, Some(run), lead, to, "", body, 0);
        let first = hand("run-1", a, "build it").unwrap();
        // The next turn's same handoff is the one already sent, once; asked for again in that turn, it is sent.
        assert_eq!(
            (hand("run-2", a, " build it ").unwrap(), sent(a)),
            (first, 1)
        );
        let second = hand("run-2", a, "build it").unwrap();
        assert_eq!((second != first, sent(a)), (true, 2));
        // Another body or another recipient is another handoff.
        hand("run-3", a, "test it").unwrap();
        hand("run-3", b, "build it").unwrap();
        assert_eq!((sent(a), sent(b)), (3, 1));
        // A refused handoff leaves no step, and a turn that finished leaves none either.
        assert!(hand("run-3", lead, "loop").is_err());
        let exit = crate::event::AgentEvent::Exit {
            code: Some(0),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: None,
        };
        s.record_event(lead, "claude", "2026-11-19", &exit).unwrap();
        hand("run-4", a, "build it").unwrap();
        assert_eq!(sent(a), 4);
        // Without a turn, as before: every call sends.
        send(&s, lead, b, "", "build it", 0).unwrap();
        assert_eq!(sent(b), 2);
    }

    #[test]
    fn all_variants_are_named() {
        // The matches have no wildcard arm, so a variant added to either enum breaks this file's
        // build until it is named here; each arm then checks that ALL names its own variant, so an
        // ALL left stale fails the assert for the missing one.
        let state_named = |s: HandoffState| match s {
            HandoffState::Pending => HandoffState::ALL.contains(&HandoffState::Pending),
            HandoffState::Inflight => HandoffState::ALL.contains(&HandoffState::Inflight),
            HandoffState::Delivered => HandoffState::ALL.contains(&HandoffState::Delivered),
        };
        for s in [
            HandoffState::Pending,
            HandoffState::Inflight,
            HandoffState::Delivered,
        ] {
            assert!(state_named(s), "{s:?} is missing from HandoffState::ALL");
        }
        assert!(
            HandoffState::ALL
                .iter()
                .enumerate()
                .all(|(i, s)| !HandoffState::ALL[..i].contains(s)),
            "a duplicate in HandoffState::ALL hides a missing variant"
        );
        let event_named = |e: HandoffEvent| match e {
            HandoffEvent::Claim => HandoffEvent::ALL.contains(&HandoffEvent::Claim),
            HandoffEvent::Finish => HandoffEvent::ALL.contains(&HandoffEvent::Finish),
            HandoffEvent::Release => HandoffEvent::ALL.contains(&HandoffEvent::Release),
            HandoffEvent::Revert => HandoffEvent::ALL.contains(&HandoffEvent::Revert),
            HandoffEvent::Recover => HandoffEvent::ALL.contains(&HandoffEvent::Recover),
        };
        for e in [
            HandoffEvent::Claim,
            HandoffEvent::Finish,
            HandoffEvent::Release,
            HandoffEvent::Revert,
            HandoffEvent::Recover,
        ] {
            assert!(event_named(e), "{e:?} is missing from HandoffEvent::ALL");
        }
        assert!(
            HandoffEvent::ALL
                .iter()
                .enumerate()
                .all(|(i, e)| !HandoffEvent::ALL[..i].contains(e)),
            "a duplicate in HandoffEvent::ALL hides a missing variant"
        );
    }

    /// The transition table as data: each legal move and where it lands. Everything else is refused.
    const LEGAL: [(HandoffState, HandoffEvent, HandoffState); 5] = {
        use HandoffEvent::*;
        use HandoffState::*;
        [
            (Pending, Claim, Inflight),
            (Inflight, Finish, Delivered),
            (Inflight, Release, Pending),
            (Inflight, Recover, Pending),
            (Delivered, Revert, Pending),
        ]
    };

    fn state_of(s: &Store, id: i64) -> (String, Option<String>) {
        s.conn
            .query_row("SELECT state, claim FROM handoffs WHERE id=?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap()
    }

    #[test]
    fn every_state_and_event_pair_is_a_listed_move_or_refused() {
        use HandoffEvent::*;
        use HandoffState::*;
        // Exhaustive on purpose: a new state or event does not compile here until it is in ALL.
        let in_all = |s: HandoffState| match s {
            Pending | Inflight | Delivered => HandoffState::ALL.contains(&s),
        };
        let ev_in_all = |e: HandoffEvent| match e {
            Claim | Finish | Release | Revert | Recover => HandoffEvent::ALL.contains(&e),
        };
        for s in [Pending, Inflight, Delivered] {
            assert!(in_all(s), "{s:?} missing from HandoffState::ALL");
            assert_eq!(HandoffState::parse(s.as_str()), Some(s));
        }
        for e in [Claim, Finish, Release, Revert, Recover] {
            assert!(ev_in_all(e), "{e:?} missing from HandoffEvent::ALL");
            // Each event moves from exactly one state: the writer's guard is that state.
            let from: Vec<_> = HandoffState::ALL
                .into_iter()
                .filter(|s| s.next(e).is_some())
                .collect();
            assert_eq!(from, [e.from()], "{e:?}");
        }
        assert_eq!(
            HandoffState::parse("lost"),
            None,
            "an unknown state fails closed"
        );
        for s in HandoffState::ALL {
            for e in HandoffEvent::ALL {
                let want = LEGAL.iter().find(|m| m.0 == s && m.1 == e).map(|m| m.2);
                assert_eq!(s.next(e), want, "table: ({s:?}, {e:?})");
                // The same pair on a real row: the writer moves it as listed or leaves it as it was.
                let st = Store::memory_db().unwrap();
                let (lead, a, _, _) = tree(&st);
                let id = send(&st, lead, a, "", "work", 0).unwrap();
                if s != Pending {
                    handoff_move(
                        &st,
                        HandoffMove::Claim {
                            thread: a,
                            token: "t1",
                        },
                    )
                    .unwrap();
                }
                if s == Delivered {
                    handoff_move(&st, HandoffMove::Finish("t1")).unwrap();
                }
                assert_eq!(state_of(&st, id).0, s.as_str());
                let mv = match e {
                    Claim => HandoffMove::Claim {
                        thread: a,
                        token: "t2",
                    },
                    Finish => HandoffMove::Finish("t1"),
                    Release => HandoffMove::Release("t1"),
                    Revert => HandoffMove::Revert("t1"),
                    Recover => HandoffMove::Recover,
                };
                let n = handoff_move(&st, mv).unwrap();
                let (now, claim) = state_of(&st, id);
                assert_eq!(n, want.is_some() as usize, "rows moved: ({s:?}, {e:?})");
                assert_eq!(now, want.unwrap_or(s).as_str(), "({s:?}, {e:?})");
                // The token is part of the state: a pending row holds none, the others hold one.
                assert_eq!(
                    claim.is_none(),
                    now == "pending",
                    "({s:?}, {e:?}) claim {claim:?}"
                );
            }
        }
    }

    #[test]
    fn an_illegal_move_is_refused_in_plain_words() {
        use HandoffEvent::*;
        use HandoffState::*;
        assert_eq!(
            Delivered.step(Claim).unwrap_err(),
            "a delivered handoff cannot be claimed: only a pending one can."
        );
        assert_eq!(
            Pending.step(Finish).unwrap_err(),
            "a pending handoff cannot be finished: only an inflight one can."
        );
        assert_eq!(Inflight.step(Recover), Ok(Pending), "positive control");
    }

    #[test]
    fn handoff_move_is_the_only_writer_of_the_state() {
        let src = include_str!("inbox.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        let writes = code.matches(concat!("UPDATE ", "handoffs")).count();
        assert_eq!(writes, 1, "every state write goes through handoff_move");
    }

    #[test]
    fn a_stale_token_is_refused_once_a_dead_claimers_rows_are_recovered() {
        let t = Tmp::new("stale");
        let (a, old);
        {
            let s = Store::open(t.db()).unwrap();
            let (lead, x, _, _) = tree(&s);
            a = x;
            send(&s, lead, a, "", "do it", 0).unwrap();
            old = claim(&s, a).unwrap().unwrap().token;
            // The claimer dies here, mid-claim; by the next start its lease has expired.
            s.conn
                .execute(
                    "UPDATE handoffs SET claimed_at=?1",
                    [now() - CLAIM_LEASE - 1],
                )
                .unwrap();
        }
        let s = Store::open(t.db()).unwrap();
        assert_eq!(recover(&s).unwrap(), 1, "the mid-claim crash is recovered");
        let fresh = claim(&s, a)
            .unwrap()
            .expect("the recovered row is claimable");
        assert_ne!(fresh.token, old);
        let e = finish(&s, &old).unwrap_err();
        assert!(e.contains("not in flight"), "{e}");
        assert_eq!(
            release(&s, &old).unwrap(),
            0,
            "a stale release moves nothing"
        );
        let stale = Delivery {
            token: old,
            preamble: String::new(),
            record_id: 0,
        };
        assert_eq!(
            revert(&s, &stale).unwrap(),
            0,
            "a stale revert moves nothing"
        );
        assert_eq!(handoff_records(&s, a), 0);
        assert!(finish(&s, &fresh.token).unwrap().preamble.contains("do it"));
        assert_eq!(handoff_records(&s, a), 1);
    }

    #[test]
    fn recover_refuses_a_claim_whose_claimer_is_alive() {
        let s = Store::memory_db().unwrap();
        let (lead, a, b, _) = tree(&s);
        let id = send(&s, lead, a, "", "work", 0).unwrap();
        let c = claim(&s, a).unwrap().unwrap();
        // The claim is fresh: its claimer may still be finishing it, so recovery is refused and moves nothing.
        let e = recover(&s).unwrap_err();
        assert!(e.contains(&c.token), "{e}");
        assert_eq!(state_of(&s, id).0, "inflight");
        assert_eq!(state_of(&s, id).1.as_deref(), Some(c.token.as_str()));
        // A second claim, aged past the lease, is dead: recovery still refuses while a live one is present.
        send(&s, lead, b, "", "older work", 0).unwrap();
        let dead = claim(&s, b).unwrap().unwrap();
        s.conn
            .execute(
                "UPDATE handoffs SET claimed_at=?1 WHERE claim=?2",
                rusqlite::params![now() - CLAIM_LEASE - 1, dead.token],
            )
            .unwrap();
        let e = recover(&s).unwrap_err();
        assert!(e.contains(&c.token), "{e}");
        assert_eq!(state_of(&s, id).0, "inflight", "nothing moved");
        // Aged past the lease too, both recover and both tokens are stale.
        s.conn
            .execute(
                "UPDATE handoffs SET claimed_at=?1 WHERE claim=?2",
                rusqlite::params![now() - CLAIM_LEASE - 1, c.token],
            )
            .unwrap();
        assert_eq!(recover(&s).unwrap(), 2);
        assert_eq!(state_of(&s, id), ("pending".into(), None));
        assert!(finish(&s, &c.token).unwrap_err().contains("not in flight"));
        assert!(finish(&s, &dead.token)
            .unwrap_err()
            .contains("not in flight"));
        // A claim written before the lease column has no time: the build that made it is gone, so it recovers.
        let c2 = claim(&s, a).unwrap().unwrap();
        s.conn
            .execute("UPDATE handoffs SET claimed_at=NULL", [])
            .unwrap();
        assert_eq!(recover(&s).unwrap(), 1, "a pre-lease claim recovers");
        assert!(finish(&s, &c2.token).unwrap_err().contains("not in flight"));
    }

    #[test]
    fn sender_inbox_shows_only_its_ten_newest_sent_handoffs() {
        let tmp = Tmp::new("outgoing");
        let s = Store::open(tmp.db()).unwrap();
        let (lead, a, b, other) = tree(&s);
        assert!(view(&s, lead).unwrap().outgoing.is_empty());
        let ids: Vec<_> = (0..11)
            .map(|i| send(&s, lead, a, "", &format!("message {i}"), 0).unwrap())
            .collect();
        send(&s, b, a, "", "other sender", 0).unwrap();
        send(&s, a, lead, "", "incoming", 0).unwrap();
        assert!(view(&s, other).unwrap().outgoing.is_empty());
        let outgoing = view(&s, lead).unwrap().outgoing;
        assert_eq!(outgoing.iter().map(|h| h.id).collect::<Vec<_>>(), ids[1..]);
        assert!(outgoing
            .iter()
            .all(|h| h.from_thread == lead && h.to_thread == a && h.state == "pending"));
        let claim = claim(&s, a).unwrap().unwrap();
        assert!(view(&s, lead)
            .unwrap()
            .outgoing
            .iter()
            .all(|h| h.state == "inflight"));
        let delivery = finish(&s, &claim.token).unwrap();
        assert!(view(&s, lead)
            .unwrap()
            .outgoing
            .iter()
            .all(|h| h.state == "delivered"));
        revert(&s, &delivery).unwrap();
        assert!(view(&s, lead)
            .unwrap()
            .outgoing
            .iter()
            .all(|h| h.state == "pending"));
        assert_eq!(view(&s, a).unwrap().outgoing.len(), 1);
    }

    #[test]
    fn the_header_lists_every_waiting_handoff_and_drops_it_once_delivered() {
        let s = Store::memory_db().unwrap();
        let (lead, a, _, other) = tree(&s);
        assert!(
            pending_all(&s).unwrap().is_empty(),
            "nothing waits at first"
        );
        let long = "x".repeat(500);
        let h1 = send(&s, lead, a, "build", &long, 0).unwrap();
        let o = s
            .create_thread_as("Another", "claude", Some(other), "chat", None)
            .unwrap();
        let h2 = send(&s, other, o, "", "elsewhere", 0).unwrap();
        let all = pending_all(&s).unwrap();
        assert_eq!(all.iter().map(|h| h.id).collect::<Vec<_>>(), [h1, h2]);
        assert_eq!(
            all[0].body.chars().count(),
            120,
            "a preview, not the whole body"
        );
        assert_eq!(
            (all[0].from_thread, all[0].to_thread, all[0].stage.as_str()),
            (lead, a, "build")
        );
        deliver(&s, a).unwrap();
        assert_eq!(
            pending_all(&s)
                .unwrap()
                .iter()
                .map(|h| h.id)
                .collect::<Vec<_>>(),
            [h2],
            "a delivered handoff leaves the list, the other chat's stays"
        );
    }

    #[test]
    fn handoffs_arrive_in_order_as_one_preamble_and_only_once() {
        let s = Store::memory_db().unwrap();
        let (lead, a, b, _) = tree(&s);
        let ids: Vec<i64> = ["step-one", "step-two", "step-three"]
            .iter()
            .map(|t| send(&s, lead, a, "", t, 0).unwrap())
            .collect();
        send(&s, lead, b, "", "for b only", 0).unwrap();
        let v = view(&s, a).unwrap();
        assert_eq!(v.pending.iter().map(|h| h.id).collect::<Vec<_>>(), ids);
        assert_eq!(
            v.team.iter().map(|t| t.thread_id).collect::<Vec<_>>(),
            [lead, b],
            "the team is the other threads of the tree"
        );
        let p = deliver(&s, a).unwrap().expect("something waits");
        let at = |w: &str| p.find(w).unwrap_or_else(|| panic!("{w} missing in {p}"));
        assert!(
            at("step-one") < at("step-two") && at("step-two") < at("step-three"),
            "{p}"
        );
        assert!(
            !p.contains("for b only"),
            "another agent's handoff is not mine"
        );
        assert!(p.contains(&format!("thread {lead} (claude")), "{p}");
        // Negative control: nothing is delivered a second time.
        assert_eq!(deliver(&s, a).unwrap(), None);
        assert_eq!(handoff_records(&s, a), 1);
        let v = view(&s, a).unwrap();
        assert!(v.pending.is_empty());
        assert_eq!(v.delivered.len(), 3);
        // The other recipient is untouched and gets its own.
        assert!(deliver(&s, b).unwrap().unwrap().contains("for b only"));
        // Later handoffs come in a later delivery, after the first (order across deliveries).
        send(&s, b, a, "", "fourth", 0).unwrap();
        let p2 = deliver(&s, a).unwrap().unwrap();
        assert!(p2.contains("fourth") && !p2.contains("step-one"), "{p2}");
    }

    #[test]
    fn a_duplicate_finish_of_one_claim_delivers_nothing_more() {
        let s = Store::memory_db().unwrap();
        let (lead, a, _, _) = tree(&s);
        send(&s, lead, a, "", "once", 0).unwrap();
        let c = claim(&s, a).unwrap().unwrap();
        assert_eq!(c.items.len(), 1);
        // While a claim is in flight a second claim gets nothing (no overlap, no reorder).
        send(&s, lead, a, "", "later", 0).unwrap();
        assert!(claim(&s, a).unwrap().is_none());
        finish(&s, &c.token).unwrap();
        let again = finish(&s, &c.token);
        assert!(
            again.as_ref().is_err_and(|e| e.contains("not in flight")),
            "{again:?}"
        );
        assert_eq!(handoff_records(&s, a), 1, "one record for one delivery");
        // Positive control for the check: the later handoff does deliver next.
        assert!(deliver(&s, a).unwrap().unwrap().contains("later"));
        assert_eq!(handoff_records(&s, a), 2);
    }

    #[test]
    fn a_crash_between_claim_and_finish_loses_nothing_and_delivers_once() {
        let t = Tmp::new("kill-claim");
        let (lead, a);
        {
            let s = Store::open(t.db()).unwrap();
            let (l, x, _, _) = tree(&s);
            (lead, a) = (l, x);
            send(&s, lead, a, "build", "do the build", 0).unwrap();
            send(&s, lead, a, "", "then the notes", 0).unwrap();
            let c = claim(&s, a).unwrap().unwrap();
            assert_eq!(c.items.len(), 2);
            // The process dies here: the claim was made, nothing was delivered. Its lease expires with it.
            s.conn
                .execute(
                    "UPDATE handoffs SET claimed_at=?1",
                    [now() - CLAIM_LEASE - 1],
                )
                .unwrap();
        }
        let s = Store::open(t.db()).unwrap();
        assert_eq!(handoff_records(&s, a), 0, "no delivery record was written");
        assert!(
            claim(&s, a).unwrap().is_none(),
            "the dead process's claim is still in flight until recovery"
        );
        assert_eq!(recover(&s).unwrap(), 2);
        let p = deliver(&s, a)
            .unwrap()
            .expect("the in-flight handoffs are not lost");
        assert!(p.find("do the build").unwrap() < p.find("then the notes").unwrap());
        assert_eq!(deliver(&s, a).unwrap(), None);
        assert_eq!(handoff_records(&s, a), 1);
    }

    #[test]
    fn a_crash_after_the_delivery_marker_does_not_deliver_again() {
        let t = Tmp::new("kill-after");
        let a;
        {
            let s = Store::open(t.db()).unwrap();
            let (lead, x, _, _) = tree(&s);
            a = x;
            send(&s, lead, a, "", "ship it", 0).unwrap();
            assert!(deliver(&s, a).unwrap().is_some());
            // The process dies here, before the turn finished.
        }
        let s = Store::open(t.db()).unwrap();
        assert_eq!(recover(&s).unwrap(), 0, "a delivered row is not in flight");
        assert_eq!(
            deliver(&s, a).unwrap(),
            None,
            "no second delivery after a restart"
        );
        assert_eq!(handoff_records(&s, a), 1);
        assert_eq!(
            view(&s, a).unwrap().delivered.len(),
            1,
            "a delivered handoff can still be re-read"
        );
    }

    #[test]
    fn a_delivery_that_cannot_be_recorded_is_not_marked_delivered() {
        let s = Store::memory_db().unwrap();
        let (lead, a, _, _) = tree(&s);
        send(&s, lead, a, "", "must not vanish", 0).unwrap();
        // The record cannot be written: the marker must not be either.
        s.conn
            .execute_batch(
                "CREATE TRIGGER no_handoff_record BEFORE INSERT ON messages WHEN new.kind='handoff' BEGIN SELECT RAISE(ABORT,'disk full'); END;",
            )
            .unwrap();
        let c = claim(&s, a).unwrap().unwrap();
        let e = finish(&s, &c.token).unwrap_err();
        assert!(e.contains("disk full"), "{e}");
        assert_eq!(
            view(&s, a).unwrap().delivered.len(),
            0,
            "no marker without the record"
        );
        assert_eq!(handoff_records(&s, a), 0);
        // The failed delivery is given back (what `deliver` does itself) and goes out once the fault is gone.
        s.conn
            .execute_batch("DROP TRIGGER no_handoff_record")
            .unwrap();
        assert_eq!(
            deliver(&s, a).unwrap(),
            None,
            "still in flight until it is returned"
        );
        assert_eq!(release(&s, &c.token).unwrap(), 1);
        assert!(deliver(&s, a).unwrap().unwrap().contains("must not vanish"));
        assert_eq!(handoff_records(&s, a), 1);
    }

    #[test]
    fn delivery_finish_failure_reports_cleanup_failure() {
        let s = Store::memory_db().unwrap();
        let (lead, a, _, _) = tree(&s);
        send(&s, lead, a, "", "work", 0).unwrap();
        s.conn.execute_batch(
            "CREATE TRIGGER fail_finish BEFORE INSERT ON messages WHEN new.kind='handoff' BEGIN SELECT RAISE(ABORT,'finish failed'); END;
             CREATE TRIGGER fail_release BEFORE UPDATE ON handoffs WHEN old.state='inflight' AND new.state='pending' BEGIN SELECT RAISE(ABORT,'release failed'); END;",
        ).unwrap();
        let e = deliver_turn(&s, a).unwrap_err();
        assert!(
            e.contains("finish failed") && e.contains("release failed"),
            "{e}"
        );
        assert_eq!(handoff_records(&s, a), 0);
    }

    #[test]
    fn delivery_finish_failure_releases_claim() {
        let s = Store::memory_db().unwrap();
        let (lead, a, _, _) = tree(&s);
        send(&s, lead, a, "", "work", 0).unwrap();
        s.conn.execute_batch(
            "CREATE TRIGGER fail_finish BEFORE INSERT ON messages WHEN new.kind='handoff' BEGIN SELECT RAISE(ABORT,'finish failed'); END;",
        ).unwrap();
        let e = deliver_turn(&s, a).unwrap_err();
        assert!(e.contains("finish failed"), "{e}");
        assert_eq!(view(&s, a).unwrap().pending[0].state, "pending");
        assert_eq!(handoff_records(&s, a), 0);
    }

    #[test]
    fn a_turn_that_cannot_start_gives_its_delivery_back() {
        let s = Store::memory_db().unwrap();
        let (lead, a, _, _) = tree(&s);
        send(&s, lead, a, "", "one", 0).unwrap();
        send(&s, lead, a, "", "two", 0).unwrap();
        let d = deliver_turn(&s, a).unwrap().unwrap();
        assert_eq!(handoff_records(&s, a), 1);
        assert_eq!(revert(&s, &d).unwrap(), 2);
        assert_eq!(handoff_records(&s, a), 0, "the record goes with it");
        let again = deliver_turn(&s, a).unwrap().unwrap();
        assert!(again.preamble.find("one").unwrap() < again.preamble.find("two").unwrap());
        assert_eq!(handoff_records(&s, a), 1);
        // Negative control: reverting a delivery that is already reverted changes nothing.
        assert_eq!(revert(&s, &d).unwrap(), 0);
        assert_eq!(handoff_records(&s, a), 1);
    }

    #[test]
    fn self_handoff_and_other_bad_recipients_are_refused() {
        let s = Store::memory_db().unwrap();
        let (lead, a, _, other) = tree(&s);
        let e = send(&s, a, a, "", "to me", 0).unwrap_err();
        assert!(e.contains("yourself"), "{e}");
        let e = send(&s, a, other, "", "to a stranger", 0).unwrap_err();
        assert!(e.contains("not an agent of this chat"), "{e}");
        let e = send(&s, a, 9999, "", "to nobody", 0).unwrap_err();
        assert!(e.contains("no longer exists"), "{e}");
        assert!(send(&s, a, lead, "", "  ", 0).unwrap_err().contains("body"));
        assert!(send(&s, a, lead, "", &"x".repeat(MAX_BODY + 1), 0).is_err());
        // Positive control: the same sender may hand to a teammate.
        assert!(send(&s, a, lead, "", "to the lead", 0).is_ok());
        // Nothing refused was stored.
        assert_eq!(view(&s, lead).unwrap().pending.len(), 1);
        assert_eq!(view(&s, other).unwrap().pending.len(), 0);
    }

    #[test]
    fn a_deleted_recipient_is_refused_and_its_waiting_handoffs_go_with_it() {
        let s = Store::memory_db().unwrap();
        let (lead, a, b, _) = tree(&s);
        send(&s, lead, a, "", "waiting", 0).unwrap();
        s.conn
            .execute("DELETE FROM threads WHERE id=?1", [a])
            .unwrap();
        let e = send(&s, lead, a, "", "too late", 0).unwrap_err();
        assert!(e.contains("deleted"), "{e}");
        let left: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM handoffs WHERE to_thread=?1",
                [a],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0, "no orphan rows");
        assert!(send(&s, lead, b, "", "still fine", 0).is_ok());
        // A sender that is gone cannot send either.
        s.conn
            .execute("DELETE FROM threads WHERE id=?1", [b])
            .unwrap();
        assert!(send(&s, b, lead, "", "ghost", 0).is_err());
    }

    #[test]
    fn a_stage_has_one_owner() {
        let s = Store::memory_db().unwrap();
        let (lead, a, b, _) = tree(&s);
        send(&s, lead, a, "Build", "build it", 0).unwrap();
        // Another recipient on the owned stage (the key is case-insensitive): refused, owner named.
        let e = send(&s, lead, b, "build", "also build it", 0).unwrap_err();
        assert!(
            e.contains("already has an owner") && e.contains(&format!("thread {a}")),
            "{e}"
        );
        let e = send(&s, b, lead, " BUILD ", "me too", 0).unwrap_err();
        assert!(e.contains("already has an owner"), "{e}");
        assert_eq!(
            view(&s, b).unwrap().pending.len(),
            0,
            "the refused handoff is not stored"
        );
        // More work for the owner on its stage is fine, and another stage is independent.
        assert!(send(&s, lead, a, "build", "and the docs", 0).is_ok());
        assert!(send(&s, lead, b, "review", "review it", 0).is_ok());
        // The owner may pass the stage on; the new recipient owns it from then.
        assert!(send(&s, a, b, "build", "you take over", 0).is_ok());
        let e = send(&s, lead, a, "build", "back to a", 0).unwrap_err();
        assert!(e.contains(&format!("thread {b}")), "{e}");
        // An empty stage is never owned.
        assert!(send(&s, lead, a, "", "free 1", 0).is_ok());
        assert!(send(&s, lead, b, "", "free 2", 0).is_ok());
        // An owner that was deleted no longer holds the stage.
        s.conn
            .execute("DELETE FROM threads WHERE id=?1", [b])
            .unwrap();
        assert!(send(&s, lead, a, "build", "a owns it now", 0).is_ok());
    }

    #[test]
    fn an_inbox_holds_at_most_max_pending() {
        let s = Store::memory_db().unwrap();
        let (lead, a, _, _) = tree(&s);
        for i in 0..MAX_PENDING {
            send(&s, lead, a, "", &format!("n{i}"), 0).unwrap();
        }
        assert!(send(&s, lead, a, "", "one too many", 0)
            .unwrap_err()
            .contains("waiting"));
        deliver(&s, a).unwrap();
        assert!(send(&s, lead, a, "", "after delivery", 0).is_ok());
    }
}
