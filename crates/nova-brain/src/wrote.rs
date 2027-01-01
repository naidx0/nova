//! The letters that the person writes, until they are gone. They lie beside those that came, and no agent has a view of them.

use super::{Brain, machine};
use nova_model::{Ms, servers::is_address, wrote::Wrote};
use rusqlite::{OptionalExtension, Result, params};

/// So many names are enough to find one.
const NAMES: usize = 8;

/// The letter of a talk that one answers, or sends on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Last {
    pub feed: String,
    /// What the talk is called at its source, and what the letter is.
    pub talk: String,
    pub ext: String,
    pub title: String,
    pub mine: bool,
    /// `Ada Byron <ada@example.com>`, or the address alone. Empty: the person wrote it.
    pub who: String,
    pub text: String,
}

fn whole(name: &str, handle: &str) -> String {
    if name.is_empty() || name == handle {
        return handle.into();
    }
    let bare = |c: char| c.is_alphanumeric() || " .-_'&".contains(c);
    if name.chars().all(bare) {
        return format!("{name} <{handle}>");
    }
    format!("\"{}\" <{handle}>", name.replace('\\', "\\\\").replace('"', "\\\""))
}

impl Brain {
    /// All of them, the one that was changed last first.
    pub fn wrote(&self) -> Result<Vec<Wrote>> {
        let mut all = self.db.prepare_cached("SELECT it FROM wrote ORDER BY at DESC, id")?;
        let all = all.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>>>()?;
        // One of a newer Nova stays where it is until that one is back.
        Ok(all.iter().filter_map(|it| serde_json::from_str(it).ok()).collect())
    }

    pub fn writes(&self, id: &str) -> Result<Option<Wrote>> {
        let mut it = self.db.prepare_cached("SELECT it FROM wrote WHERE id = ?")?;
        let it: Option<String> = it.query_row([id], |r| r.get(0)).optional()?;
        Ok(it.and_then(|it| serde_json::from_str(&it).ok()))
    }

    pub fn keeps_letter(&mut self, it: &Wrote) -> Result<()> {
        let text = serde_json::to_string(it).unwrap_or_default();
        self.db
            .prepare_cached(
                "INSERT INTO wrote (id, at, it) VALUES (?1, ?2, ?3)
                 ON CONFLICT (id) DO UPDATE SET at = ?2, it = ?3 WHERE it IS NOT ?3",
            )?
            .execute(params![it.id.to_string(), it.at, text])
            .map(drop)
    }

    pub fn drops_letter(&mut self, id: &str) -> Result<()> {
        self.db.execute("DELETE FROM wrote WHERE id = ?", [id]).map(drop)
    }

    /// What was taken out of the file stands nowhere beside it either.
    pub fn forgets(&self) -> Result<()> {
        self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
    }

    /// Whether a letter with this name lies among what the person sent.
    pub fn has_sent(&self, feed: &str, ext: &str) -> Result<bool> {
        let sql = "SELECT EXISTS (SELECT 1 FROM entries WHERE feed = ? AND ext = ? AND mine = 1)";
        self.db.prepare_cached(sql)?.query_row([feed, ext], |r| r.get(0))
    }

    /// The newest letter of this talk. `theirs`: the newest that somebody else wrote, if there is one.
    pub fn last_letter(&self, talk: i64, theirs: bool) -> Result<Option<Last>> {
        let sql = "SELECT t.feed, t.ext, e.ext, t.title, e.mine, coalesce(p.name, ''), coalesce(p.handle, ''), e.text
                   FROM entries e JOIN talks t ON t.id = e.talk LEFT JOIN people p ON p.id = e.person
                   WHERE e.talk = ?1 ORDER BY (?2 AND e.mine), e.at DESC, e.id DESC LIMIT 1";
        let one = |r: &rusqlite::Row<'_>| {
            let (name, handle): (String, String) = (r.get(5)?, r.get(6)?);
            Ok(Last {
                feed: r.get(0)?,
                talk: r.get(1)?,
                ext: r.get(2)?,
                title: r.get(3)?,
                mine: r.get(4)?,
                who: whole(&name, &handle),
                text: r.get(7)?,
            })
        };
        self.db.prepare_cached(sql)?.query_row(params![talk, theirs], one).optional()
    }

    /// Whom these letters are the beginning of, by a word of the name or by the address. Those to whom the person wrote before
    /// come first, and then whoever wrote last. Nobody reads an answer to a program.
    pub fn names(&self, words: &str) -> Result<Vec<String>> {
        let words = words.trim().to_lowercase();
        if words.is_empty() {
            return Ok(vec![]);
        }
        let mut all = self.db.prepare_cached(
            "SELECT id, name, handle, wrote FROM people WHERE handle LIKE '%_@_%' AND (wrote = 1 OR EXISTS (SELECT 1 FROM entries WHERE person = people.id))",
        )?;
        let fits = |name: &str, handle: &str| {
            let name = name.to_lowercase();
            handle.starts_with(&words)
                || name.starts_with(&words)
                || name.split(|c: char| !c.is_alphanumeric()).any(|it| !it.is_empty() && it.starts_with(&words))
        };
        let mut found: Vec<(bool, Ms, String)> = vec![];
        let mut last = self.db.prepare_cached("SELECT coalesce(max(at), 0) FROM entries WHERE person = ?")?;
        let mut rows = all.query([])?;
        while let Some(r) = rows.next()? {
            let (name, handle): (String, String) = (r.get(1)?, r.get(2)?);
            if fits(&name, &handle) && is_address(&handle) && !machine(&handle) {
                let at = last.query_row([r.get::<_, i64>(0)?], |r| r.get(0))?;
                found.push((r.get(3)?, at, whole(&name, &handle)));
            }
        }
        found.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then_with(|| a.2.cmp(&b.2)));
        Ok(found.into_iter().take(NAMES).map(|it| it.2).collect())
    }
}
