//! When something came into what is remembered, or changed there, and how that is taken back. Every write of a sentence
//! goes through here. What the person forgets leaves no word in it.

use crate::{Result, Write, column, json, no, parse};
use nova_model::{Memory, MemoryId, Moment, MomentBy, MomentChange, MomentId, MomentLine, Ms, NoCode, Row};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;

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

/// What happened to a sentence.
struct Did {
    by: MomentBy,
    at: Ms,
    change: MomentChange,
    /// All that it was about, as they were before.
    was: Vec<Memory>,
    after: Option<Memory>,
}

fn comes(it: &Memory) -> Did {
    let (id, text) = (it.id, it.text.clone());
    let was: Vec<_> = it.over.as_deref().cloned().into_iter().collect();
    let change = match was.first() {
        Some(old) => MomentChange::Changed { id, was: old.text.clone(), text },
        None => MomentChange::Added { id, text, until: it.until },
    };
    Did { by: from(it), at: it.made, change, was, after: Some(it.clone()) }
}

fn did(old: Option<&Memory>, it: &Memory, now: Ms) -> Option<Did> {
    let (id, text) = (it.id, it.text.clone());
    let Some(old) = old else { return Some(comes(it)) };
    // Another one had to go for it.
    let over = it.over.as_deref().filter(|over| old.over.as_deref() != Some(over));
    let (mut by, mut was) = (MomentBy::Person, vec![old.clone()]);
    let change = if old.text != it.text {
        MomentChange::Changed { id, was: old.text.clone(), text }
    } else if let Some(over) = over {
        by = from(it);
        MomentChange::Changed { id, was: over.text.clone(), text }
    } else if old.asleep != it.asleep {
        if it.asleep.is_some() { MomentChange::Slept { id, text } } else { MomentChange::Woke { id, text } }
    } else if old.until != it.until {
        MomentChange::Lasts { id, text, until: it.until }
    } else {
        return None;
    };
    was.extend(over.cloned());
    Some(Did { by, at: now, change, was, after: Some(it.clone()) })
}

fn notes(db: &Connection, folder: Option<&str>, Did { by, at, change, mut was, after }: Did) -> Result<()> {
    let Some((memory, _)) = change.about() else { return Ok(()) };
    let all = was.iter().chain(&after).flat_map(|it| [Some(it), it.over.as_deref()]).flatten();
    let ids: HashSet<_> = all.map(|it| it.id).filter(|id| *id != memory).collect();
    // One about everything stays for all other projects when a project has it otherwise. It did not go.
    let mut went = vec![];
    for it in was.drain(..) {
        if it.id == memory || !stands(db, it.id)? {
            went.push(it);
        }
    }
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
    db.prepare_cached(
        "INSERT INTO moment_lines SELECT ?1, max(coalesce(max(n) + 1, 0), ?2), ?3, ?4, ?5, ?6, ?7, NULL FROM moment_lines
         WHERE moment = ?1",
    )?
    .execute(params![
        id,
        at,
        memory.0,
        json(&change),
        json(&ids),
        (!went.is_empty()).then(|| json(&went)),
        after.map(|it| json(&it))
    ])?;
    Ok(())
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
    all.iter().try_for_each(|it| notes(db, it.folder.as_deref(), comes(it)))
}

/// What is old goes. Done when the file is opened.
pub(crate) fn tidies(db: &Connection, now: Ms) -> Result<()> {
    forgets(db, now)?;
    db.execute("DELETE FROM moment_lines WHERE moment IN (SELECT id FROM moments WHERE at < ?)", [now - KEPT])?;
    let old = "moment IN (SELECT id FROM moments WHERE at < ?)";
    db.execute(&format!("DELETE FROM moment_lines WHERE json LIKE '{{\"gone\"%' AND {old}"), [now - BACK])?;
    // What was added can be removed however old it is.
    let rest =
        "UPDATE moment_lines SET was = NULL, after = NULL WHERE after IS NOT NULL AND json NOT LIKE '{\"added\"%'";
    db.execute(&format!("{rest} AND {old}"), [now - BACK])?;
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
        if it.own() {
            return Ok(());
        }
        did(old, it, self.now).map_or(Ok(()), |did| notes(&self.db, it.folder.as_deref(), did))
    }

    /// An agent forgets it. It can be taken back, and the person sees who it was.
    pub fn drops_memory(&mut self, it: &Memory, by: MomentBy) -> Result<()> {
        self.delete_memory(it.id)?;
        let change = MomentChange::Gone { id: it.id, text: it.text.clone() };
        let did = Did { by, at: self.now, change, was: vec![it.clone()], after: None };
        notes(&self.db, it.folder.as_deref(), did)
    }

    /// What Nova does by itself at night: these go, and one that is still there afterwards is `is`. It can be taken back.
    pub fn tidies_memory(&mut self, change: MomentChange, was: Vec<Memory>, is: Memory) -> Result<()> {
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
        let (id, folder) = (is.id, is.folder.clone());
        self.sets_memory(is, None)?;
        let did = Did { by: MomentBy::Night, at: self.now, change, was, after: self.memory(id)? };
        notes(&self.db, folder.as_deref(), did)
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
                was: r.get::<_, Option<String>>(3)?.map_or(Ok(vec![]), |it| parse(&it))?,
                after: r.get::<_, Option<String>>(4)?.map(|it| parse(&it)).transpose()?,
            })
        })?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// All of a moment, or the line of it with this number. What changed since then stays as it is. Gives each two of which
    /// one had to go for the other, and that both stand again.
    pub fn take_back_moment(&mut self, moment: MomentId, line: Option<i64>) -> Result<Vec<(Memory, Memory)>> {
        let mut both = vec![];
        // What came last first: two lines can be about the same sentence.
        self.each(moment, line, true, |w, it| {
            both.extend(w.reverts(moment, it)?);
            w.stay(moment, &it.was, true)
        })?;
        Ok(both)
    }

    /// What was taken back is done once more.
    pub fn moment_again(&mut self, moment: MomentId, line: Option<i64>) -> Result<()> {
        self.each(moment, line, false, |w, it| {
            w.redoes(it)?;
            w.stay(moment, &it.was, false)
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
        mut does: impl FnMut(&mut Self, &Kept) -> Result<()>,
    ) -> Result<()> {
        let at: Option<Ms> =
            self.db.query_row("SELECT at FROM moments WHERE id = ?", [moment.0], |r| r.get(0)).optional()?;
        let old = at.is_none_or(|at| at + BACK <= self.now);
        // What was added can be removed however old it is.
        let may = |it: &Kept| it.back != back && (!old || back && matches!(it.change, MomentChange::Added { .. }));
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
            match does(self, &it) {
                Ok(()) => {
                    done = true;
                    self.db.execute(
                        "UPDATE moment_lines SET back = ?3 WHERE moment = ?1 AND n = ?2",
                        params![moment.0, n, back.then_some(self.now)],
                    )?;
                }
                // Refused before anything was written.
                Err(crate::Error::No(no)) => wrong = no,
                Err(e) => return Err(e),
            }
        }
        if done { Ok(()) } else { Err(wrong.into()) }
    }

    fn reverts(&mut self, moment: MomentId, it: &Kept) -> Result<Vec<(Memory, Memory)>> {
        let (id, text) = it.about()?;
        let now = self.memory(id)?;
        if !same(now.as_ref(), it.after.as_ref()) {
            return Err(no(NoCode::Clash, format!("This has changed since, so it stays: {text}")).into());
        }
        let mut others = vec![];
        for was in it.was.iter().filter(|was| was.id != id || now.is_none()) {
            if self.memory(was.id)?.is_none() {
                self.comes_back(was.clone())?;
                others.push(was.clone());
            }
        }
        let Some(now) = now else { return Ok(vec![]) };
        // Read anew: it can name one that has just come back under another id.
        let was = self.lines(moment)?.into_iter().find(|one| one.n == it.n).map(|it| it.was).unwrap_or_default();
        let Some(was) = was.into_iter().find(|was| was.id == id) else {
            self.delete_memory(id)?;
            self.unnames(&HashSet::from([id]))?;
            return Ok(vec![]);
        };
        // The same sentence with what it said before.
        self.sets_memory(as_before(now, was.clone()), None)?;
        Ok(others.into_iter().filter(|_| was.counts()).map(|other| (was.clone(), other)).collect())
    }

    fn redoes(&mut self, it: &Kept) -> Result<()> {
        let (id, _) = it.about()?;
        let mut stands = true;
        for was in &it.was {
            stands &= same(self.memory(was.id)?.as_ref(), Some(was));
        }
        // What went when it was taken back is still gone.
        if !it.was.iter().any(|was| was.id == id) {
            stands &= self.memory(id)?.is_none();
        }
        if !stands {
            return Err(no(NoCode::Clash, "This has changed since, so it stays as it is now.").into());
        }
        let after = it.after.as_ref();
        for was in it.was.iter().filter(|was| after.is_none_or(|it| it.id != was.id)) {
            self.delete_memory(was.id)?;
        }
        let Some(after) = after.cloned() else { return Ok(()) };
        match self.memory(after.id)? {
            Some(there) => self.sets_memory(as_before(there, after), None),
            None => self.comes_back(after),
        }
    }

    /// What was gone cannot come back under its old id, on no computer. Its lines are about the new one from then on.
    fn comes_back(&mut self, it: Memory) -> Result<()> {
        let (old, id) = (it.id, MemoryId::new());
        self.sets_memory(Memory { id, ..it }, None)?;
        self.renames_memory(old, id)
    }

    /// What was noted about one sentence is about the other from now on.
    pub fn renames_memory(&mut self, old: MemoryId, new: MemoryId) -> Result<()> {
        self.db.execute("UPDATE moment_lines SET memory = ?1 WHERE memory = ?2", params![new.0, old.0])?;
        for of in ["json", "ids", "was", "after"] {
            let sql = format!("UPDATE moment_lines SET {of} = replace({of}, ?1, ?2) WHERE instr({of}, ?1)");
            self.db.execute(&sql, params![json(&old), json(&new)])?;
        }
        Ok(())
    }
}

/// A line as it is kept.
struct Kept {
    n: i64,
    change: MomentChange,
    back: bool,
    was: Vec<Memory>,
    after: Option<Memory>,
}

impl Kept {
    /// What it is about, when enough of it is still known to take it back or to do it again.
    fn about(&self) -> Result<(MemoryId, &str)> {
        let Some(about) = self.change.about() else {
            return Err(no(NoCode::Invalid, "Nova has to be updated.").into());
        };
        if self.after.is_none() && (self.was.is_empty() || !matches!(self.change, MomentChange::Gone { .. })) {
            return Err(no(NoCode::Missing, "What it was before is not known.").into());
        }
        Ok(about)
    }
}

/// Whether nobody changed it. That an agent was given it is no change, and neither is that the person keeps it.
fn same(now: Option<&Memory>, then: Option<&Memory>) -> bool {
    let of = |it: &Memory| (it.text.clone(), it.until, it.asleep, it.folder.clone());
    now.map(of) == then.map(of)
}

fn words_of(it: &Memory) -> uuid::Uuid {
    uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, it.text.as_bytes())
}

/// The sentence as it was. Its place in the store and what agents got of it stay.
fn as_before(now: Memory, was: Memory) -> Memory {
    Memory { rev: now.rev, changed: now.changed, used: now.used, by: now.by, ..was }
}
