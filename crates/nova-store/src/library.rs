//! What agents made for the person: files that a turn named at its end, and what one showed as a table, cards or a chart.
//! Each thing once, however often it was made. It stands in a table and an index of its own: `find` counts on it that
//! every word of the other index is of a talk, and an older window would not know this kind of row.

use crate::{Finder, PLACES, Result, Write, column, json};
use nova_model::{
    Body, Errand, HostId, Item, ItemId, Made, Ms, Piece, PieceId, Row, Thing, ThingId, Version,
    tools::{self, Shape},
};
use rusqlite::{OptionalExtension, params};
use std::collections::{HashMap, HashSet};

/// More than these nobody looks through.
const VERSIONS: usize = 20;
/// So many changes another computer hears of at once.
const CHANGES: usize = 100;
/// Before the place of what another computer has. Nothing here ever lies there.
const ELSEWHERE: &str = "on:";
const COLUMNS: &str = "SELECT key, place, mark, json FROM library";

struct Kept {
    key: i64,
    place: String,
    mark: String,
    is: Piece,
}

fn kept(row: &rusqlite::Row) -> rusqlite::Result<Kept> {
    let is: String = row.get(3)?;
    let is = serde_json::from_str(&is)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e)))?;
    Ok(Kept { key: row.get(0)?, place: row.get(1)?, mark: row.get(2)?, is })
}

/// Where a thing is found again: a file at its address, what was shown by its name in that talk.
pub fn place(thing: ThingId, is: &Made) -> String {
    match is {
        Made::File(url) => url.clone(),
        Made::Shown { title, .. } => format!("shown:{thing}:{}", title.to_lowercase()),
    }
}

impl Write<'_> {
    /// Something was made. `mark` tells what is in it; empty when nobody knows any more. The same twice is once.
    pub fn makes(&mut self, mark: &str, new: Piece) -> Result<()> {
        let place = place(new.thing, &new.is);
        let ask = |by: &str, what: &str| -> Result<Option<Kept>> {
            Ok(self.db.prepare_cached(&format!("{COLUMNS} WHERE {by}"))?.query_row([what], kept).optional()?)
        };
        let old = match ask("place = ?", &place)? {
            // Moved: another place, and nothing lies at the old one.
            None if !mark.is_empty() => ask("mark = ? AND gone = 1", mark)?,
            old => old,
        };
        let Some(Kept { key, place: was, mark: had, is: mut old }) = old else {
            self.db
                .prepare_cached(
                    "INSERT INTO library (id, place, mark, at, gone, changed, json) VALUES (?, ?, ?, ?, 0, ?, ?)",
                )?
                .execute(params![new.id.0, place, mark, new.at, self.changes()?, json(&new)])?;
            return self.index_piece(self.db.last_insert_rowid(), &new);
        };
        let known = old.item == new.item || old.before.iter().any(|it| it.item == new.item);
        let (mut had, mut later) = (had, false);
        if known || !mark.is_empty() && mark == had {
            // Nothing new is in it. Perhaps it lies somewhere else.
            if was != place {
                (old.name, later) = (if old.better { old.name } else { new.name }, true);
                old.is = new.is;
            }
        } else if new.at < old.at {
            old.before.push(Version { at: new.at, thing: new.thing, item: new.item, line: new.line });
            old.before.sort_by_key(|it| it.at);
        } else {
            old.before.push(Version {
                at: old.at,
                thing: old.thing,
                item: old.item,
                line: std::mem::take(&mut old.line),
            });
            let (name, line, topics) = if old.better {
                (old.name, old.before.last().map(|it| it.line.clone()).unwrap_or_default(), old.topics)
            } else {
                (new.name, new.line, new.topics)
            };
            old = Piece { id: old.id, better: old.better, before: old.before, name, line, topics, ..new };
            (had, later) = (mark.into(), true);
        }
        let many = old.before.len().saturating_sub(VERSIONS);
        old.before.drain(..many);
        self.db
            .prepare_cached(
                "UPDATE library SET place = ?, mark = ?, at = ?, gone = 0, changed = ?, json = ? WHERE key = ?",
            )?
            .execute(params![place, had, old.at, self.changes()?, json(&old), key])?;
        if later { self.index_piece(key, &old) } else { Ok(()) }
    }

    /// Each change has a moment of its own, so that nobody who asks for what came after one misses its neighbour.
    fn changes(&self) -> Result<Ms> {
        let last: Option<Ms> =
            self.db.prepare_cached("SELECT max(changed) FROM library")?.query_row([], |row| row.get(0))?;
        Ok(self.now.max(last.unwrap_or(0) + 1))
    }

    /// What another computer of the person has. Gives its last change that is known here now.
    pub fn shelves(&mut self, on: &(HostId, String), pieces: Vec<Piece>) -> Result<Ms> {
        let its = format!("{ELSEWHERE}{}:", on.0);
        for it in pieces {
            // Of a folder that was copied from one to the other each has the same.
            let mut same = self.db.prepare_cached("SELECT 1 FROM library WHERE id = ? AND place NOT LIKE 'on:%'")?;
            if same.exists([it.id.0])? {
                continue;
            }
            let (gone, changed, place) = (it.gone, it.changed, format!("{its}{}", it.id));
            let it = Piece { on: Some(on.clone()), changed: 0, gone: false, before: vec![], ..it };
            let sql = "INSERT INTO library (id, place, mark, at, gone, changed, json) VALUES (?, ?, '', ?, ?, ?, ?)
                       ON CONFLICT (place) DO UPDATE SET at = excluded.at, gone = excluded.gone, changed = excluded.changed, json = excluded.json
                       RETURNING key";
            let key = self
                .db
                .prepare_cached(sql)?
                .query_row(params![it.id.0, place, it.at, gone, changed, json(&it)], |row| row.get(0))?;
            self.index_piece(key, &it)?;
        }
        let sql = "SELECT max(changed) FROM library WHERE place >= ?1 AND place < ?1 || char(0x10FFFF)";
        Ok(self.db.prepare_cached(sql)?.query_row([its], |row| row.get::<_, Option<Ms>>(0))?.unwrap_or(0))
    }

    fn index_piece(&self, key: i64, it: &Piece) -> Result<()> {
        let text = format!("{}\n{}\n{}", it.name, it.line, it.topics.join(" "));
        self.db
            .prepare_cached("INSERT OR REPLACE INTO made (rowid, text) VALUES (?, ?)")?
            .execute(params![key, text])?;
        Ok(())
    }

    /// These words are in the file that lies there.
    pub fn reads(&mut self, place: &str, words: &str) -> Result<()> {
        let sql = "INSERT OR REPLACE INTO made_in (rowid, text) SELECT key, ? FROM library WHERE place = ?";
        self.db.prepare_cached(sql)?.execute([words, place])?;
        Ok(())
    }

    /// Whether something lies there. What is gone from the disk is out of sight, not out of the record.
    pub fn lies(&mut self, place: &str, there: bool) -> Result<()> {
        self.db
            .prepare_cached("UPDATE library SET gone = ?1, changed = ?3 WHERE place = ?2 AND gone != ?1")?
            .execute(params![!there, place, self.changes()?])?;
        Ok(())
    }

    /// The places where the same lies, as far as anybody knows.
    pub fn same(&self, mark: &str) -> Result<Vec<String>> {
        let mut all = self.db.prepare_cached("SELECT place FROM library WHERE mark = ? AND mark != '' AND gone = 0")?;
        Ok(all.query_map([mark], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    /// The one that this names, as `9f3ab2`.
    pub fn piece(&self, what: &str) -> Result<Option<Piece>> {
        let Some(end) = tools::end_of(what) else { return Ok(None) };
        let mut one = self.db.prepare_cached(&format!("{COLUMNS} WHERE hex(id) LIKE '%' || ? LIMIT 1"))?;
        Ok(one.query_row([end], kept).optional()?.map(|it| it.is).filter(|it| !it.name.is_empty()))
    }

    /// The one that came of this message.
    pub fn piece_of(&self, thing: ThingId, wish: ItemId) -> Result<Option<Piece>> {
        let mut one = self.db.prepare_cached(&format!("{COLUMNS} WHERE instr(json, ?) ORDER BY at DESC LIMIT 1"))?;
        Ok(one
            .query_row([format!("\"wish\":\"{wish}\"")], kept)
            .optional()?
            .map(|it| it.is)
            .filter(|it| it.thing == thing))
    }

    /// Where the newest lie of which nothing was there, and what was in them.
    pub fn lost(&self) -> Result<Vec<String>> {
        let mut all = self.db.prepare_cached("SELECT place FROM library WHERE gone = 1 AND place >= 'file:' AND place < 'file;' ORDER BY at DESC LIMIT 200")?;
        Ok(all.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn mark(&self, place: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .prepare_cached("SELECT mark FROM library WHERE place = ?")?
            .query_row([place], |row| row.get(0))
            .optional()?)
    }

    pub fn piece_at(&self, place: &str) -> Result<Option<Piece>> {
        let mut one = self.db.prepare_cached(&format!("{COLUMNS} WHERE place = ?"))?;
        Ok(one.query_row([place], kept).optional()?.map(|it| it.is))
    }

    /// Better words for it. What it is and how it came about nobody changes.
    pub fn betters(&mut self, it: &Piece) -> Result<()> {
        let mut one = self.db.prepare_cached(&format!("{COLUMNS} WHERE id = ?"))?;
        let Some(Kept { key, is: old, .. }) = one.query_row([it.id.0], kept).optional()? else {
            return crate::missing();
        };
        let new =
            Piece { name: it.name.clone(), line: it.line.clone(), topics: it.topics.clone(), better: true, ..old };
        self.db.prepare_cached("UPDATE library SET json = ?, changed = ? WHERE key = ?")?.execute(params![
            json(&new),
            self.changes()?,
            key
        ])?;
        self.index_piece(key, &new)
    }

    /// What a talk only showed goes with it, and only that it is gone stays, for other computers. A file still lies there.
    pub(crate) fn unshow(&mut self, thing: ThingId) -> Result<()> {
        let its = format!("shown:{thing}:");
        let sql = "SELECT key, place, mark, json FROM library WHERE place >= ?1 AND place < ?1 || char(0x10FFFF)";
        let all: Vec<Kept> = self.db.prepare_cached(sql)?.query_map([its], kept)?.collect::<rusqlite::Result<_>>()?;
        for Kept { key, mut is, .. } in all {
            (is.name, is.line, is.from, is.topics, is.before) = Default::default();
            is.is = Made::Shown { shape: Shape::Table, title: String::new() };
            self.db.prepare_cached("DELETE FROM made WHERE rowid = ?")?.execute([key])?;
            let sql = "UPDATE library SET mark = '', gone = 1, changed = ?, json = ? WHERE key = ?";
            self.db.prepare_cached(sql)?.execute(params![self.changes()?, json(&is), key])?;
        }
        Ok(())
    }
}

impl Finder {
    /// So many after this one, as it was made then. By now it may be gone, or made again.
    pub fn library_after(&self, nova: ThingId, (at, after): (Ms, PieceId), count: usize) -> Result<Vec<Piece>> {
        let sql = "SELECT key, place, mark, json FROM library
                   WHERE gone = 0 AND (at, key) < (?, IFNULL((SELECT key FROM library WHERE id = ?), 9223372036854775807))
                   ORDER BY at DESC, key DESC LIMIT ?";
        let mut all = self.0.prepare_cached(sql)?;
        let all = all.query_map(params![at, after.0, count as i64], kept)?.map(|it| it.map(|it| it.is));
        let all = all.collect::<rusqlite::Result<Vec<_>>>()?;
        self.about(nova, all)
    }

    /// The newest first: so many of all, and so many that are Nova's own.
    pub fn library(&self, nova: ThingId, count: usize) -> Result<Vec<Piece>> {
        let mut all = self
            .0
            .prepare_cached("SELECT key, place, mark, json FROM library WHERE gone = 0 ORDER BY at DESC, key DESC")?;
        let all = all.query_map([], kept)?.map(|it| it.map(|it| it.is)).collect::<rusqlite::Result<Vec<_>>>()?;
        let (mut any, mut own) = (0, 0);
        let mut all = self.about(nova, all)?;
        all.retain(|it| {
            any += 1;
            own += usize::from(it.own);
            any <= count || it.own && own <= count
        });
        Ok(all)
    }

    /// What changed here after this, the first change first.
    pub fn changed_since(&self, since: Ms, nova: ThingId) -> Result<Vec<Piece>> {
        let sql = "SELECT json, changed, gone FROM library WHERE changed > ? AND (place < ?2 OR place >= ?2 || char(0x10FFFF)) ORDER BY changed LIMIT ?";
        let mut all = self.0.prepare_cached(sql)?;
        let all = all.query_map(params![since, ELSEWHERE, CHANGES as i64], |row| {
            Ok(Piece { changed: row.get(1)?, gone: row.get(2)?, before: vec![], ..column(row)? })
        })?;
        self.about(nova, all.collect::<rusqlite::Result<_>>()?)
    }

    /// Those with all these words in their name, their line or their topics, the newest first. The last word may be half
    /// typed.
    pub fn finds_made(&self, words: &str, nova: ThingId, count: usize) -> Result<Vec<Piece>> {
        let words: Vec<_> = words
            .split(|c: char| !c.is_alphanumeric())
            .filter(|it| !it.is_empty())
            .map(|it| format!("\"{it}\""))
            .collect();
        if words.is_empty() {
            return Ok(vec![]);
        }
        let sql = "SELECT key, place, mark, json FROM library WHERE key IN
                   (SELECT key FROM library WHERE gone = 0 AND key IN (SELECT rowid FROM made WHERE made MATCH ?) ORDER BY at DESC, key DESC LIMIT ?)
                   ORDER BY at DESC, key DESC";
        let mut all = self.0.prepare_cached(sql)?;
        let all = all.query_map(params![words.join(" ") + "*", count as i64], kept)?.map(|it| it.map(|it| it.is));
        let all = all.collect::<rusqlite::Result<Vec<_>>>()?;
        self.about(nova, all)
    }

    /// So many files of this computer of which nobody knows yet which words are in them.
    pub fn unread(&self, before: i64, count: usize) -> Result<Vec<(i64, String)>> {
        let sql = "SELECT key, place FROM library WHERE gone = 0 AND place >= 'file:' AND place < 'file;' AND key < ?
                   AND key NOT IN (SELECT rowid FROM made_in) ORDER BY key DESC LIMIT ?";
        let mut all = self.0.prepare_cached(sql)?;
        Ok(all
            .query_map([before, count as i64], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// For the person: each of these words is in its name, its line, its topics, the name of its talk or in the file itself.
    /// `shows`: the person sees such a one. The others take no place of those.
    pub fn searches_made(
        &self,
        words: &str,
        nova: ThingId,
        count: usize,
        shows: impl Fn(&Piece) -> bool,
    ) -> Result<Vec<Piece>> {
        let words: Vec<_> = words.split(|c: char| !c.is_alphanumeric()).filter(|it| !it.is_empty()).collect();
        if words.is_empty() {
            return Ok(vec![]);
        }
        let mut has = self.0.prepare_cached(
            "SELECT rowid FROM made WHERE made MATCH ?1 UNION SELECT rowid FROM made_in WHERE made_in MATCH ?1",
        )?;
        let mut keys = vec![];
        for word in &words {
            // Any of them may be half typed.
            let its = has.query_map([format!("\"{word}\"*")], |row| row.get(0))?;
            let its = match its.collect::<rusqlite::Result<HashSet<i64>>>() {
                // The index takes a word of some scripts for several, and has no answer to those. Then the names have one.
                Err(rusqlite::Error::SqliteFailure(no, _)) if no.extended_code.get() == 1 => None,
                its => Some(its?),
            };
            keys.push((its, word.to_lowercase()));
        }
        let of = self.things()?.0.into_iter().map(|it| (it.id, it.name.to_lowercase())).collect::<HashMap<_, _>>();
        let mut all = self
            .0
            .prepare_cached("SELECT key, place, mark, json FROM library WHERE gone = 0 ORDER BY at DESC, key DESC")?;
        let all = all.query_map([], kept)?.filter(|it| {
            it.as_ref().map_or(true, |it| {
                let from = of.get(&it.is.thing).unwrap_or(&it.is.from);
                let called = |word| format!("{}\n{}", it.is.name, it.is.line).to_lowercase().contains(word);
                keys.iter().all(|(keys, word)| {
                    from.contains(word.as_str())
                        || keys.as_ref().map_or_else(|| called(word), |keys| keys.contains(&it.key))
                })
            })
        });
        let all = all.map(|it| it.map(|it| it.is)).filter(|it| it.as_ref().map_or(true, &shows));
        let all = all.take(count).collect::<rusqlite::Result<Vec<_>>>()?;
        self.about(nova, all)
    }

    /// With what stands about it elsewhere: the name of its talk and its project now, and whether that works for Nova.
    fn about(&self, nova: ThingId, mut all: Vec<Piece>) -> Result<Vec<Piece>> {
        if all.is_empty() {
            return Ok(all);
        }
        let things = self.things()?.0;
        let things: HashMap<ThingId, &Thing> = things.iter().map(|it| (it.id, it)).collect();
        let mut errands =
            self.0.prepare_cached("SELECT json FROM rows WHERE json >= '{\"errand\"' AND json < '{\"errand#'")?;
        let errands = errands.query_map([], column::<Row>)?.flatten();
        let its: HashSet<ThingId> =
            errands.filter_map(|row| if let Row::Errand(Errand { thing, .. }) = row { thing } else { None }).collect();
        let its =
            |id: &ThingId| *id == nova || its.contains(id) || things.get(id).is_some_and(|it| it.routine.is_some());
        // Whoever was started by one of them works for Nova as well.
        let from = |id: &ThingId| things.get(id).and_then(|it| it.from);
        for it in all.iter_mut().filter(|it| it.on.is_none()) {
            it.own = std::iter::successors(Some(it.thing), from).take(8).any(|id| its(&id));
            if let Some(thing) = things.get(&it.thing) {
                (it.from, it.project) = (thing.name.clone(), Some(thing.workspace));
            }
        }
        Ok(all)
    }

    /// What talks since then hold that belongs in the library, the oldest first. A Nova from before kept no list of it.
    pub fn made_since(&self, since: Ms, nova: ThingId) -> Result<Vec<(ThingId, ItemId, Ms, Made)>> {
        let mut all = vec![];
        for thing in self.things()?.0.iter().filter(|it| it.touched >= since) {
            let mut items = self.0.prepare_cached(
                "SELECT items.json FROM rows JOIN items ON items.key > rows.key * ?2 AND items.key < (rows.key + 1) * ?2
                 WHERE rows.id = ?1 AND (instr(items.json, '\"made\":[') OR instr(items.json, '\"text\":\"**') OR instr(items.json, '\"text\":\"```mermaid'))",
            )?;
            // One damaged item costs only itself.
            for Item { id, at, body, .. } in
                items.query_map(params![thing.id.0, PLACES], column::<Item>)?.flatten().filter(|it| it.at >= since)
            {
                let made = match body {
                    Body::Ended(it) => {
                        it.made.into_iter().rev().filter(|it| it.starts_with("file:")).map(Made::File).collect()
                    }
                    Body::Words { text, .. } => shown(&text).into_iter().collect(),
                    _ => vec![],
                };
                all.extend(made.into_iter().map(|is| (thing.id, id, at, is)));
            }
        }
        all.sort_by_key(|it| (it.2, it.1));
        // Nova names what others made for it. It is theirs.
        let file = |it: &Made| if let Made::File(url) = it { Some(url.clone()) } else { None };
        let theirs: HashSet<_> = all.iter().filter(|it| it.0 != nova).filter_map(|it| file(&it.3)).collect();
        all.retain(|it| it.0 != nova || file(&it.3).is_none_or(|url| !theirs.contains(&url)));
        Ok(all)
    }
}

/// As the tool `show` writes it down.
fn shown(text: &str) -> Option<Made> {
    let (shape, title) = if let Some(rest) = text.strip_prefix("**") {
        let (title, rest) = rest.split_once("**\n\n")?;
        let shape = if rest.starts_with(":::cards") {
            Shape::Cards
        } else if rest.starts_with("| ") {
            Shape::Table
        } else {
            return None;
        };
        (shape, title)
    } else {
        let rest = text.strip_prefix("```mermaid\n")?;
        if let Some(rest) = rest.strip_prefix("pie title ") {
            (Shape::Pie, rest.lines().next()?)
        } else {
            let title = rest.strip_prefix("xychart-beta\ntitle ")?.lines().next()?;
            (if rest.contains("\nline ") { Shape::Line } else { Shape::Bar }, title.trim_matches('"'))
        }
    };
    (!title.contains('\n')).then(|| Made::Shown { shape, title: title.into() })
}
