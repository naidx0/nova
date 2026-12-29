//! When something came into what is remembered, or changed there, and how that is taken back. Every write of a sentence
//! goes through here. What the person forgets leaves no word in it.

use crate::{Result, Write, column, json, no, parse, write::missing};
use nova_model::{Memory, MemoryId, Moment, MomentBy, MomentChange, MomentId, MomentLine, Ms, NoCode, Row};
use rusqlite::{Connection, OptionalExtension, params};

const HOUR: Ms = 3_600_000;
/// What the same one does within so long is one moment.
const TOGETHER: Ms = 12 * HOUR;
/// So long it can be taken back, and so long the words of what an agent forgot stay for that.
const BACK: Ms = 30 * 24 * HOUR;
/// What the person removed can be brought back for so long. Then its words go.
const UNDO: Ms = HOUR;
const KEPT: Ms = 365 * 24 * HOUR;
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

/// What happened to a sentence, and what was there before.
type Did = (MomentBy, Ms, MomentChange, Option<Memory>);

fn comes(it: &Memory) -> Did {
    let (id, text) = (it.id, it.text.clone());
    let was = it.over.as_deref().cloned();
    let change = match &was {
        Some(old) => MomentChange::Changed { id, was: old.text.clone(), text },
        None => MomentChange::Added { id, text, until: it.until },
    };
    (from(it), it.made, change, was)
}

fn did(old: Option<&Memory>, it: &Memory, now: Ms) -> Option<Did> {
    let (id, text) = (it.id, it.text.clone());
    let Some(old) = old else { return Some(comes(it)) };
    if old.text != it.text {
        let change = MomentChange::Changed { id, was: old.text.clone(), text };
        return Some((MomentBy::Person, now, change, Some(old.clone())));
    }
    if old.until != it.until {
        return Some((MomentBy::Person, now, MomentChange::Lasts { id, text, until: it.until }, Some(old.clone())));
    }
    // Another one had to go for it.
    let over = it.over.as_ref().filter(|over| old.over.as_ref() != Some(over));
    over.map(|_| (from(it), now, comes(it).2, it.over.as_deref().cloned()))
}

fn notes(db: &Connection, folder: Option<&str>, (by, at, change, was): Did) -> Result<()> {
    let Some((memory, _)) = change.about() else { return Ok(()) };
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
    db.prepare_cached(
        "INSERT INTO moment_lines SELECT ?1, coalesce(max(n) + 1, 0), ?2, ?3, ?4, NULL, NULL FROM moment_lines WHERE moment = ?1",
    )?
    .execute(params![id, memory.0, json(&change), was.map(|it| json(&it))])?;
    Ok(())
}

/// Its lines go, words and all, and so do those of what it took the place of. Whether there were any.
fn unsays(db: &Connection, id: MemoryId) -> Result<bool> {
    let (mut next, mut had, mut some) = (vec![id], std::collections::HashSet::new(), false);
    while let Some(id) = next.pop().filter(|id| had.insert(*id)) {
        let mut all = db.prepare_cached("DELETE FROM moment_lines WHERE memory = ? RETURNING was")?;
        for was in all.query_map([id.0], |r| r.get::<_, Option<String>>(0))? {
            next.extend(was?.map(|was| parse::<Memory>(&was)).transpose()?.map(|it| it.id));
            some = true;
        }
    }
    empties(db)?;
    Ok(some)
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
    db.execute(&format!("UPDATE moment_lines SET was = NULL WHERE was IS NOT NULL AND {old}"), [now - BACK])?;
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
        notes(&self.db, it.folder.as_deref(), (by, self.now, change, Some(it.clone())))
    }

    /// The person forgets it, here or on another of their computers. No word of it stays.
    /// Whether there were any.
    pub fn unsays_memory(&mut self, id: MemoryId) -> Result<bool> {
        unsays(&self.db, id)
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
            it.did = self.lines(it.id)?.into_iter().map(|it| MomentLine { change: it.change, back: it.back }).collect();
        }
        Ok(all)
    }

    fn lines(&self, moment: MomentId) -> Result<Vec<Kept>> {
        let mut all = self.db.prepare_cached(
            "SELECT json, n, back IS NOT NULL, was, left FROM moment_lines WHERE moment = ? ORDER BY n",
        )?;
        let whole = |it: Option<String>| it.map(|it| parse::<Memory>(&it)).transpose();
        let all = all.query_map([moment.0], |r| {
            Ok(Kept {
                change: column(r)?,
                n: r.get(1)?,
                back: r.get(2)?,
                was: whole(r.get(3)?)?,
                left: whole(r.get(4)?)?,
            })
        })?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// All of a moment, or this line of it, counted from 0. What changed since then stays as it is.
    pub fn take_back_moment(&mut self, moment: MomentId, line: Option<usize>) -> Result<()> {
        let at: Option<Ms> =
            self.db.query_row("SELECT at FROM moments WHERE id = ?", [moment.0], |r| r.get(0)).optional()?;
        let old = at.is_none_or(|at| at + BACK <= self.now);
        // What was added can be removed however old it is.
        let may = |it: &Kept| !it.back && (!old || matches!(it.change, MomentChange::Added { .. }));
        // What came last first: two lines can be about the same sentence.
        self.each(moment, line, true, may, |w, it| {
            let left = w.reverts(it)?;
            Ok((Some(w.now), left))
        })
    }

    /// The person forgets every sentence that came or changed there and still stands. No word of them stays.
    pub fn forget_moment(&mut self, moment: MomentId) -> Result<()> {
        let mut done = false;
        for it in self.lines(moment)? {
            let Some((id, _)) = it.change.about() else { continue };
            if self.memory(id)?.is_some() {
                self.delete_memory(id)?;
                unsays(&self.db, id)?;
                done = true;
            }
        }
        if done { Ok(()) } else { missing() }
    }

    /// What was taken back is done once more.
    pub fn moment_again(&mut self, moment: MomentId, line: Option<usize>) -> Result<()> {
        self.each(moment, line, false, |it| it.back, |w, it| w.redoes(it).map(|()| (None, None)))
    }

    /// Does this with each line that it can be done with. When it is none, the first one that is in the way says so.
    fn each(
        &mut self,
        moment: MomentId,
        line: Option<usize>,
        last_first: bool,
        may: impl Fn(&Kept) -> bool,
        does: impl Fn(&mut Self, Kept) -> Result<(Option<Ms>, Option<Memory>)>,
    ) -> Result<()> {
        let all = self.lines(moment)?.into_iter().enumerate();
        let mut those: Vec<i64> =
            all.filter(|(at, it)| line.is_none_or(|line| line == *at) && may(it)).map(|it| it.1.n).collect();
        if last_first {
            those.reverse();
        }
        let (mut done, mut wrong) = (false, no(NoCode::Missing, "This cannot be taken back any more."));
        for n in those {
            // Read anew, for the one before can have given a sentence another id.
            let Some(it) = self.lines(moment)?.into_iter().find(|it| it.n == n) else { continue };
            match does(self, it) {
                Ok((back, left)) => {
                    done = true;
                    self.db.execute(
                        "UPDATE moment_lines SET back = ?3, left = ?4 WHERE moment = ?1 AND n = ?2",
                        params![moment.0, n, back, left.map(|it| json(&it))],
                    )?;
                }
                // Refused before anything was written.
                Err(crate::Error::No(no)) => wrong = no,
                Err(e) => return Err(e),
            }
        }
        if done { Ok(()) } else { Err(wrong.into()) }
    }

    /// Gives the sentence that went with it.
    fn reverts(&mut self, Kept { change, was, .. }: Kept) -> Result<Option<Memory>> {
        let Some((id, text)) = change.about() else {
            return Err(no(NoCode::Invalid, "Nova has to be updated.").into());
        };
        let now = self.memory(id)?;
        let same = match &change {
            MomentChange::Gone { .. } => now.is_none(),
            MomentChange::Added { until, .. } | MomentChange::Lasts { until, .. } => {
                now.as_ref().is_some_and(|it| it.text == text && it.until == *until)
            }
            _ => now.as_ref().is_some_and(|it| it.text == text),
        };
        if !same {
            return Err(no(NoCode::Clash, format!("This has changed since, so it stays: {text}")).into());
        }
        match (&change, was, now.clone()) {
            (MomentChange::Added { .. }, ..) => self.delete_memory(id)?,
            // The same sentence with what it said before.
            (_, Some(was), Some(now)) if was.id == id => self.sets_memory(as_before(now, was), None)?,
            (_, Some(was), now) => {
                if now.is_some() {
                    self.delete_memory(id)?;
                }
                self.comes_back(was)?;
            }
            _ => return Err(no(NoCode::Missing, "What it was before is not known.").into()),
        }
        Ok(now)
    }

    fn redoes(&mut self, Kept { change, was, left, .. }: Kept) -> Result<()> {
        // What stands there since it was taken back.
        let there = was.as_ref().map(|was| self.memory(was.id)).transpose()?.flatten();
        let same = was.as_ref().is_none_or(|was| there.as_ref().is_some_and(|it| it.text == was.text));
        if !same {
            return Err(no(NoCode::Clash, "This has changed since, so it stays as it is now.").into());
        }
        match (change, there, left) {
            (MomentChange::Gone { .. }, Some(there), _) => self.delete_memory(there.id),
            (_, Some(there), Some(left)) if there.id == left.id => self.sets_memory(as_before(there, left), None),
            (_, there, Some(left)) => {
                if let Some(there) = there {
                    self.delete_memory(there.id)?;
                }
                self.comes_back(left)
            }
            _ => Err(no(NoCode::Missing, "This is not there any more.").into()),
        }
    }

    /// What was gone cannot come back under its old id, on no computer. Its lines are about the new one from then on.
    fn comes_back(&mut self, it: Memory) -> Result<()> {
        let (old, new) = (it.id, MemoryId::new());
        self.sets_memory(Memory { id: new, ..it }, None)?;
        let (was, is) = (json(&old), json(&new));
        self.db.execute(
            "UPDATE moment_lines SET memory = ?1, json = replace(json, ?3, ?4) WHERE memory = ?2",
            params![new.0, old.0, was, is],
        )?;
        for of in ["was", "left"] {
            let sql = format!("UPDATE moment_lines SET {of} = replace({of}, ?1, ?2) WHERE instr({of}, ?1)");
            self.db.execute(&sql, params![was, is])?;
        }
        Ok(())
    }
}

/// A line as it is kept.
struct Kept {
    n: i64,
    change: MomentChange,
    back: bool,
    was: Option<Memory>,
    left: Option<Memory>,
}

fn as_before(now: Memory, was: Memory) -> Memory {
    Memory { text: was.text, until: was.until, folder: was.folder, over: was.over, ..now }
}
