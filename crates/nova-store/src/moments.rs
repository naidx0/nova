//! When something came into what is remembered, or changed there, and how that is taken back. Every write of a sentence
//! goes through here. What the person forgets leaves no word in it.

use crate::{Result, Write, column, json, no, parse};
use nova_model::{
    Body, Memory, MemoryId, Moment, MomentBy, MomentChange, MomentId, MomentLine, Ms, NoCode, Row, step_of_line, tools,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeSet, HashSet};

const HOUR: Ms = 3_600_000;
/// What the same one does within so long is one moment.
const TOGETHER: Ms = 12 * HOUR;
/// So long it can be taken back, and so long the words of what an agent forgot stay for that.
const BACK: Ms = 30 * 24 * HOUR;
/// What the person removed can be brought back for so long. Then its words go.
const UNDO: Ms = HOUR;
const KEPT: Ms = 365 * 24 * HOUR;
/// Under this name the store keeps the words that the person took back from a night. No night of this computer touches them
/// again.
const STAYS: &str = "stays";
/// So many go out at once.
const MANY: u32 = 100;

/// Who brought a sentence.
fn from(it: &Memory) -> MomentBy {
    match (it.from, &it.letter) {
        (Some(thing), _) => MomentBy::Session(thing),
        (None, Some(letter)) => MomentBy::Inbox(letter.talk),
        (None, None) => MomentBy::Person,
    }
}

/// Who did it, when, and what one reads of it.
type Did = (MomentBy, Ms, MomentChange);

fn comes(it: &Memory) -> Did {
    let (id, text) = (it.id, it.text.clone());
    let change = match &it.over {
        Some(old) => MomentChange::Changed { id, was: old.text.clone(), text },
        None => MomentChange::Added { id, text, until: it.until },
    };
    (from(it), it.made, change)
}

fn did(old: Option<&Memory>, it: &Memory, now: Ms) -> Option<Did> {
    let (id, text) = (it.id, it.text.clone());
    let Some(old) = old else { return Some(comes(it)) };
    let change = if old.text != it.text {
        MomentChange::Changed { id, was: old.text.clone(), text }
    } else if it.over.is_some() && it.over != old.over {
        // Another one had to go for it.
        return Some((from(it), now, comes(it).2));
    } else if old.asleep != it.asleep {
        if it.asleep.is_some() { MomentChange::Slept { id, text } } else { MomentChange::Woke { id, text } }
    } else if old.until != it.until {
        MomentChange::Lasts { id, text, until: it.until }
    } else {
        return None;
    };
    Some((MomentBy::Person, now, change))
}

/// All that a line changed: each sentence that was otherwise, as it was before and as it was after.
#[derive(Default)]
struct Both {
    was: Vec<Memory>,
    after: Vec<Memory>,
}

fn notes(db: &Connection, folder: Option<&str>, (by, at, change): Did, both: &Both) -> Result<Option<(MomentId, i64)>> {
    let Some((memory, _)) = change.about() else { return Ok(None) };
    let all = both.was.iter().chain(&both.after).flat_map(|it| [Some(it), it.over.as_deref()]).flatten();
    let ids: BTreeSet<_> = all.map(|it| it.id).filter(|id| *id != memory).collect();
    let by = json(&by);
    let near = "SELECT id FROM moments WHERE by = ?1 AND folder IS ?2 AND at BETWEEN ?3 - ?4 AND ?3 + ?4
                ORDER BY abs(at - ?3) LIMIT 1";
    let there: Option<uuid::Uuid> =
        db.prepare_cached(near)?.query_row(params![by, folder, at, TOGETHER], |r| r.get(0)).optional()?;
    let id = match there {
        Some(id) => id,
        None => {
            let id = MomentId::new().0;
            db.prepare_cached("INSERT INTO moments VALUES (?, ?, ?, ?)")?.execute(params![id, at, by, folder])?;
            id
        }
    };
    // By the time, so that the number of one that went is not that of the next one.
    let n = db
        .prepare_cached(
            "INSERT INTO moment_lines SELECT ?1, max(coalesce(max(n) + 1, 0), ?2), ?3, ?4, ?5, ?6, ?7, NULL
             FROM moment_lines WHERE moment = ?1 RETURNING n",
        )?
        .query_row(params![id, at, memory.0, json(&change), json(&ids), json(&both.was), json(&both.after)], |r| {
            r.get(0)
        })?;
    Ok(Some((MomentId(id), n)))
}

/// Whether this sentence is remembered.
fn stands(db: &Connection, id: MemoryId) -> Result<bool> {
    let mut row = db.prepare_cached("SELECT json FROM rows WHERE id = ?")?;
    let row = row.query_row([id.0], column::<Row>).optional()?;
    Ok(matches!(row, Some(Row::Memory(it)) if !it.gone()))
}

/// All lines with its words go, and with them those of what it took the place of. Whether there were any, and which
/// sentences these were.
fn unsays(db: &Connection, id: MemoryId) -> Result<(bool, HashSet<MemoryId>)> {
    let (mut next, mut had, mut some) = (vec![id], HashSet::new(), false);
    while let Some(id) = next.pop() {
        if !had.insert(id) {
            continue;
        }
        let mut its = db.prepare_cached("DELETE FROM moment_lines WHERE memory = ? RETURNING ids")?;
        for ids in its.query_map([id.0], |r| r.get::<_, String>(0))? {
            some = true;
            for old in parse::<Vec<MemoryId>>(&ids?)? {
                // What stands there, still or again, keeps its own lines.
                if !stands(db, old)? {
                    next.push(old);
                }
            }
        }
        // One that took its place still says what it was.
        some |= db.prepare_cached("DELETE FROM moment_lines WHERE instr(ids, ?)")?.execute([json(&id)])? > 0;
    }
    empties(db)?;
    Ok((some, had))
}

fn empties(db: &Connection) -> Result<()> {
    db.execute("DELETE FROM moments WHERE NOT EXISTS (SELECT 1 FROM moment_lines WHERE moment = id)", [])?;
    Ok(())
}

/// The sentences that an older version left without a moment.
pub(crate) fn begins(db: &Connection) -> Result<()> {
    let mut all = db.prepare("SELECT json FROM rows WHERE json >= '{\"memory\"' AND json < '{\"memory#'")?;
    let all = all.query_map([], column::<Row>)?;
    // One that is damaged costs only its own line.
    let one = |row| if let Ok(Row::Memory(it)) = row { Some(it) } else { None };
    let mut all: Vec<Memory> = all.filter_map(one).filter(|it| !it.gone() && !it.own()).collect();
    all.sort_by_key(|it| (it.made, it.id));
    all.iter().try_for_each(|it| {
        let mut both = Both { was: vec![], after: vec![it.clone()] };
        // One about everything stays for all other projects when a project has it otherwise.
        if let Some(over) = it.over.as_deref().filter(|over| all.iter().all(|one| one.id != over.id)) {
            both.was.push(over.clone());
        }
        notes(db, it.folder.as_deref(), comes(it), &both).map(drop)
    })
}

/// What is old goes. Done when the file is opened.
pub(crate) fn tidies(db: &Connection, now: Ms) -> Result<()> {
    forgets(db, now)?;
    db.execute("DELETE FROM moment_lines WHERE moment IN (SELECT id FROM moments WHERE at < ?)", [now - KEPT])?;
    let old = "moment IN (SELECT id FROM moments WHERE at < ?)";
    // Of what an agent forgot no word stays longer than it can be taken back.
    let gone = format!("SELECT memory FROM moment_lines WHERE back IS NULL AND json LIKE '{{\"gone\"%' AND {old}");
    let gone = db.prepare(&gone)?.query_map([now - BACK], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    gone.into_iter().try_for_each(|id| unsays(db, MemoryId(id)).map(drop))?;
    // What was added can be removed however old it is. What went for it does not come back then.
    let added = "json LIKE '{\"added\"%'";
    db.execute(&format!("UPDATE moment_lines SET was = '[]' WHERE was <> '[]' AND {added} AND {old}"), [now - BACK])?;
    let rest = "UPDATE moment_lines SET was = NULL, after = NULL WHERE after IS NOT NULL";
    db.execute(&format!("{rest} AND NOT {added} AND {old}"), [now - BACK])?;
    empties(db)
}

/// What was added and then removed goes, as if the person had forgotten it.
fn forgets(db: &Connection, now: Ms) -> Result<()> {
    let old = "SELECT memory FROM moment_lines WHERE back < ? AND json LIKE '{\"added\"%'";
    let all = db.prepare_cached(old)?.query_map([now - UNDO], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    all.into_iter().try_for_each(|id| unsays(db, MemoryId(id)).map(drop))
}

impl Write<'_> {
    pub(crate) fn notes_memory(&mut self, old: Option<&Memory>, it: &Memory) -> Result<()> {
        let went = |w: &Self| w.before.iter().any(|(id, was)| *id != it.id && was.is_some());
        let did = did(old, it, self.now)
            // The person keeps one that waited, and another one goes for it.
            .or_else(|| went(self).then(|| (MomentBy::Person, self.now, comes(it).2)));
        did.map_or(Ok(()), |did| self.notes(it.folder.as_deref(), did))
    }

    /// A line for all that was changed since the last one.
    fn notes(&mut self, folder: Option<&str>, did: Did) -> Result<()> {
        let mut both = Both::default();
        let about = did.2.about().map(|it| it.0);
        for (id, was) in std::mem::take(&mut self.before) {
            let now = self.memory(id)?;
            let of = |it: &Memory| (state(it), it.counts(), it.over.as_ref().map(|it| it.id));
            // Also when it has the same words as before: what the person does with it later is in the way then.
            if about == Some(id) || was.as_ref().map(of) != now.as_ref().map(of) {
                both.was.extend(was);
                both.after.extend(now);
            }
        }
        self.noted = notes(&self.db, folder, did, &both)?;
        Ok(())
    }

    /// The line of what was changed last, for the talk in which that happened.
    pub fn noted(&mut self) -> Option<(MomentId, i64)> {
        self.noted.take()
    }

    /// An agent forgets it. It can be taken back, and the person sees who it was.
    pub fn drops_memory(&mut self, it: &Memory, by: MomentBy) -> Result<()> {
        self.delete_memory(it.id)?;
        self.notes(it.folder.as_deref(), (by, self.now, MomentChange::Gone { id: it.id, text: it.text.clone() }))
    }

    /// What Nova does by itself at night: these go, and one that is still there afterwards is `is`. It can be taken back.
    pub fn tidies_memory(&mut self, change: MomentChange, was: &[Memory], is: Memory) -> Result<()> {
        for old in was.iter().filter(|old| old.id != is.id) {
            self.delete_memory(old.id)?;
            // How often it was given counts for the one that stays, also when this is taken back.
            self.db.execute(
                "INSERT INTO given SELECT ?1, day, agent, times FROM given WHERE memory = ?2
                 ON CONFLICT DO UPDATE SET times = times + excluded.times",
                params![is.id.0, old.id.0],
            )?;
            self.db.execute("DELETE FROM given WHERE memory = ?", [old.id.0])?;
        }
        let folder = is.folder.clone();
        self.sets_memory(is, None)?;
        self.notes(folder.as_deref(), (MomentBy::Night, self.now, change))
    }

    /// The person took back what a night did with these words.
    pub fn stays(&self, it: &Memory) -> Result<bool> {
        Ok(self.kept::<bool>(STAYS, words_of(it))?.is_some())
    }

    /// The person forgets it, here or on another of their computers. No word of it stays.
    /// Whether there were any.
    pub fn unsays_memory(&mut self, id: MemoryId) -> Result<bool> {
        let (some, all) = unsays(&self.db, id)?;
        self.unnames(&all)?;
        self.before.retain(|id, _| !all.contains(id));
        Ok(some)
    }

    /// The sentences that took the place of these do not say any more what those were.
    fn unnames(&mut self, all: &HashSet<MemoryId>) -> Result<()> {
        for it in self.all_memories()? {
            if it.over.as_ref().is_some_and(|over| all.contains(&over.id)) {
                self.sets_memory(Memory { over: None, ..it }, None)?;
            }
        }
        Ok(())
    }

    pub fn moments(&self, folder: Option<&str>, before: Option<(Ms, MomentId)>, count: u32) -> Result<Vec<Moment>> {
        forgets(&self.db, self.now)?;
        let mut all = self.db.prepare_cached(
            "SELECT id, at, by, folder FROM moments WHERE folder IS ?1 AND (?2 IS NULL OR (at, id) < (?2, ?3))
             ORDER BY at DESC, id DESC LIMIT ?4",
        )?;
        let (at, id) = before.unzip();
        let all = all.query_map(params![folder, at, id.map(|it| it.0), count.min(MANY)], |r| {
            let at: Ms = r.get(1)?;
            let by = parse(r.get_ref(2)?.as_str()?)?;
            let until = Some(at + BACK).filter(|until| *until > self.now);
            Ok(Moment { id: MomentId(r.get(0)?), at, by, folder: r.get(3)?, did: vec![], until })
        })?;
        let mut all = all.collect::<rusqlite::Result<Vec<_>>>()?;
        for it in &mut all {
            let lines = self.lines(it.id)?.into_iter();
            it.did = lines.map(|Kept { n, change, back, .. }| MomentLine { n, change, back }).collect();
        }
        Ok(all)
    }

    fn lines(&self, moment: MomentId) -> Result<Vec<Kept>> {
        let mut all = self.db.prepare_cached(
            "SELECT json, n, back IS NOT NULL, was, after FROM moment_lines WHERE moment = ? ORDER BY n",
        )?;
        let all = all.query_map([moment.0], |r| {
            Ok(Kept {
                change: column(r)?,
                n: r.get(1)?,
                back: r.get(2)?,
                both: match (r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?) {
                    (Some(was), Some(after)) => Some(Both { was: parse(&was)?, after: parse(&after)? }),
                    _ => None,
                },
            })
        })?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// All of a moment, or the line of it with this number. What changed since then stays as it is. Gives each two of which
    /// one had to go for the other, and that both stand again.
    pub fn take_back_moment(&mut self, moment: MomentId, line: Option<i64>) -> Result<Vec<(Memory, Memory)>> {
        let mut stand = vec![];
        // What came last first: two lines can be about the same sentence.
        self.each(moment, line, true, |w, it, both| {
            stand.extend(w.turns(it, &both.after, &both.was)?);
            // An hour later its words go. No other one says them then.
            if let MomentChange::Added { id, .. } = it {
                w.unnames(&HashSet::from([*id]))?;
            }
            w.stay(moment, &both.was, true)
        })?;
        Ok(stand)
    }

    /// What was taken back is done once more.
    pub fn moment_again(&mut self, moment: MomentId, line: Option<i64>) -> Result<()> {
        self.each(moment, line, false, |w, it, both| {
            w.turns(it, &both.was, &both.after)?;
            w.stay(moment, &both.was, false)
        })
    }

    fn stay(&mut self, moment: MomentId, was: &[Memory], stay: bool) -> Result<()> {
        let by = self.db.query_row("SELECT by FROM moments WHERE id = ?", [moment.0], column::<MomentBy>)?;
        let mut all = was.iter().filter(|_| by == MomentBy::Night);
        all.try_for_each(|it| self.keep(STAYS, words_of(it), stay.then_some(&true)))
    }

    /// Does this with each line that it can be done with. When it is none, the first one that is in the way says so.
    fn each(
        &mut self,
        moment: MomentId,
        line: Option<i64>,
        back: bool,
        mut does: impl FnMut(&mut Self, &MomentChange, &Both) -> Result<()>,
    ) -> Result<()> {
        let at: Option<Ms> =
            self.db.query_row("SELECT at FROM moments WHERE id = ?", [moment.0], |r| r.get(0)).optional()?;
        let old = at.is_none_or(|at| at + BACK <= self.now);
        // What was added can be removed however old it is, and that taken back as long as its words are there.
        let may = |it: &Kept| it.back != back && (!old || matches!(it.change, MomentChange::Added { .. }));
        let all = self.lines(moment)?.into_iter();
        let mut those: Vec<i64> =
            all.filter(|it| line.is_none_or(|line| line == it.n) && may(it)).map(|it| it.n).collect();
        if back {
            those.reverse();
        }
        let (mut done, mut wrong) = (false, no(NoCode::Missing, "This cannot be taken back any more."));
        for n in those {
            // Read anew, for the one before can have given a sentence another id.
            let Some(it) = self.lines(moment)?.into_iter().find(|it| it.n == n) else { continue };
            let done_with = match &it.both {
                Some(both) => does(self, &it.change, both),
                None => Err(no(NoCode::Missing, "What it was before is not known.").into()),
            };
            match done_with {
                Ok(()) => {
                    done = true;
                    self.db.execute(
                        "UPDATE moment_lines SET back = ?3 WHERE moment = ?1 AND n = ?2",
                        params![moment.0, n, back.then_some(self.now)],
                    )?;
                    // The talk in which it happened says so, too.
                    if let Some(mut item) = self.item(step_of_line(moment, n))?
                        && let Body::Did(tools::Did { kept: Some(kept), .. }) = &mut item.body
                    {
                        kept.back = back;
                        self.put_item(item)?;
                    }
                }
                // Refused before anything was written.
                Err(crate::Error::No(no)) => wrong = no,
                Err(e) => return Err(e),
            }
        }
        if done { Ok(()) } else { Err(wrong.into()) }
    }

    /// What stands as in `is` becomes what it is in `to`. Anything else that happened to one of them since is in the way, and
    /// so is another one that says the same: then nothing is written. Gives each two of which one had gone for the other.
    fn turns(&mut self, change: &MomentChange, is: &[Memory], to: &[Memory]) -> Result<Vec<(Memory, Memory)>> {
        let Some((_, text)) = change.about() else { return Err(no(NoCode::Invalid, "Nova has to be updated.").into()) };
        let of = |all: &[Memory], id: MemoryId| all.iter().find(|it| it.id == id).cloned();
        let ids: BTreeSet<_> = is.iter().chain(to).map(|it| it.id).collect();
        let mut fits = true;
        for id in &ids {
            fits &= self.memory(*id)?.as_ref().map(state) == of(is, *id).as_ref().map(state);
        }
        let others = self.all_memories()?.into_iter().filter(|it| !ids.contains(&it.id) && !it.gone() && !it.own());
        if !fits || others.into_iter().any(|one| to.iter().any(|it| one.same_as(it))) {
            return Err(no(NoCode::Clash, format!("This has changed since, so it stays: {text}")).into());
        }
        for it in is.iter().filter(|it| of(to, it.id).is_none()) {
            self.delete_memory(it.id)?;
        }
        // Those that come back first, for the others can name them.
        let (mut to, mut back) = (to.to_vec(), vec![]);
        for n in 0..to.len() {
            if of(is, to[n].id).is_none() {
                // What was gone cannot come back under its old id, on no computer.
                let (old, new) = (to[n].id, MemoryId::new());
                to = parse(&json(&to).replace(&json(&old), &json(&new)))?;
                self.sets_memory(to[n].clone(), None)?;
                self.renames_memory(old, new)?;
                back.push(to[n].clone());
            }
        }
        let mut stand = vec![];
        for it in to {
            let (Some(then), Some(now)) = (of(is, it.id), self.memory(it.id)?) else { continue };
            // What the person said about it since then holds.
            let came = if now.came == then.came { it.came.clone() } else { now.came.clone() };
            let learned = if now.learned == then.learned { it.learned } else { now.learned };
            let leaves = if now.leaves == then.leaves { it.leaves } else { now.leaves };
            let (rev, changed, used, by) = (now.rev, now.changed, now.used, now.by);
            let it = Memory { came, learned, leaves, rev, changed, used, by, ..it };
            stand.extend(back.iter().filter(|_| it.counts()).map(|other| (it.clone(), other.clone())));
            self.sets_memory(it, None)?;
        }
        // The line itself says it.
        self.before.clear();
        Ok(stand)
    }

    /// What was noted about one sentence is about the other from now on.
    pub fn renames_memory(&mut self, old: MemoryId, new: MemoryId) -> Result<()> {
        self.db.execute("UPDATE moment_lines SET memory = ?1 WHERE memory = ?2", params![new.0, old.0])?;
        for of in ["json", "ids", "was", "after"] {
            let sql = format!("UPDATE moment_lines SET {of} = replace({of}, ?1, ?2) WHERE instr({of}, ?1)");
            self.db.execute(&sql, params![json(&old), json(&new)])?;
        }
        for it in self.all_memories()? {
            let named: Memory = parse(&json(&it).replace(&json(&old), &json(&new)))?;
            if named.id == it.id && named != it {
                self.sets_memory(named, None)?;
            }
        }
        Ok(())
    }
}

/// A line as it is kept.
struct Kept {
    n: i64,
    change: MomentChange,
    back: bool,
    /// Nothing: it is too long ago.
    both: Option<Both>,
}

/// What a person or a night changes in a sentence. That an agent was given it is no change.
fn state(it: &Memory) -> (String, Option<Ms>, Option<Ms>, Option<String>) {
    (it.text.clone(), it.until, it.asleep, it.folder.clone())
}

fn words_of(it: &Memory) -> uuid::Uuid {
    uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, it.text.as_bytes())
}
