use crate::{PLACES, Result, column};
use nova_model::health::{QUARTER, Spending, Tokens};
use nova_model::prices::Price;
use nova_model::{Body, Found, Item, Ms, Rev, Row, ThingId, plain, tools};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

#[cfg(test)]
mod pairs;

/// Searches names, messages and answers on its own connection, so a long search holds nobody up.
pub struct Finder(pub(crate) Connection);

/// A turn that ended: when, and what it used.
pub(crate) struct Turn {
    pub agent: String,
    pub model: String,
    pub thing: ThingId,
    pub from: Ms,
    pub at: Ms,
    pub tokens: Tokens,
    /// In dollars, as its program said it.
    pub cost: Option<f64>,
}

/// A thread that was found, and its place that fits best.
#[derive(Clone, Copy)]
pub struct Hit {
    pub thing: ThingId,
    key: i64,
}

fn words_of(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

fn use_ranges(eligible: usize) -> bool {
    // Each range repeats the prefix lookup. In scoped_search_pairs the cost crosses over at four threads.
    eligible <= 3
}

impl Finder {
    pub fn open(file: &Path) -> Result<Self> {
        Ok(Self(Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?))
    }

    /// See `Store::rests`.
    pub fn rests(&self) {
        // What it cannot let go of now stays until the next time.
        _ = self.0.release_memory();
    }

    /// Every thread that holds all these words (the last one may be half typed), each once: those that have them in their
    /// name, then those in which they were said, what was used last first. How well each fits is not worked out: for the
    /// first letters that took longer than all the rest, and nobody looks for the best of his own talks but for the last.
    pub fn find(&self, text: &str, count: u32) -> Result<Vec<Found>> {
        self.find_in(text, count, |_| true)
    }

    /// Only eligible threads compete for a place, including when the only match is in a message.
    pub fn find_in(&self, text: &str, count: u32, eligible: impl Fn(ThingId) -> bool) -> Result<Vec<Found>> {
        self.find_after(text, count, 0, eligible)
    }

    /// A room with a hidden prefix also hides its title (place zero). Filter before choosing a thread's best hit.
    pub fn find_after(
        &self,
        text: &str,
        count: u32,
        after: u64,
        eligible: impl Fn(ThingId) -> bool,
    ) -> Result<Vec<Found>> {
        self.show(text, &self.search(text, count, after, None, eligible)?)
    }

    /// The rows of a session that came or changed after this change and began at this time or later, the newest first. Gives the
    /// last change that was seen among them. `after` nothing: all of them.
    pub fn changed(&self, thing: ThingId, after: Rev, since: Ms, mut each: impl FnMut(Item)) -> Result<Rev> {
        let key = self.0.prepare_cached("SELECT key FROM rows WHERE id = ?")?.query_row([thing.0], |r| r.get(0));
        let Some(key) = key.optional()? else { return Ok(after) };
        let key: i64 = key;
        // Of a long session only its end is read the first time.
        let (sql, places) = if after == 0 {
            ("SELECT json FROM items WHERE key > ? AND key < ? ORDER BY key DESC", [key * PLACES, (key + 1) * PLACES])
        } else {
            ("SELECT json FROM items WHERE key >> 32 = ? AND rev > ? ORDER BY key DESC", [key, after as i64])
        };
        let mut last = after;
        for item in self.0.prepare_cached(sql)?.query_map(places, column::<Item>)? {
            let item = item?;
            if item.at >= since {
                last = last.max(item.rev);
                each(item);
            } else if after == 0 {
                break;
            }
        }
        Ok(last)
    }

    /// What the links lead to that were said in this session, by whomever.
    pub fn links_in(&self, thing: ThingId) -> Result<Vec<String>> {
        let key =
            self.0.prepare_cached("SELECT key FROM rows WHERE id = ?")?.query_row([thing.0], |r| r.get::<_, i64>(0));
        let Some(key) = key.optional()? else { return Ok(vec![]) };
        let mut all = self.0.prepare_cached(
            "SELECT json FROM items WHERE key BETWEEN ? AND ? AND instr(json, 'nova:') > 0 ORDER BY key",
        )?;
        let mut all = all.query([key * PLACES, key * PLACES + (PLACES - 1)])?;
        let mut links = vec![];
        while let Some(row) = all.next()? {
            if let Ok(Item { body: Body::Said(nova_model::Said { text, .. }) | Body::Words { text, .. }, .. }) =
                column(row)
            {
                links.extend(tools::links_in(&text));
            }
        }
        links.sort_unstable();
        links.dedup();
        Ok(links)
    }

    /// Only which they are: `show` reads the words, and thousands can be found where thirty are shown.
    /// A few rowid ranges cost less than walking every match in unrelated threads.
    pub fn find_among<T>(&self, text: &str, count: u32, after: u64, ids: &HashMap<ThingId, T>) -> Result<Vec<Hit>> {
        let few = use_ranges(ids.len()).then(|| ids.keys().copied().collect::<Vec<_>>());
        self.search(text, count, after, few.as_deref(), |id| ids.contains_key(&id))
    }

    fn search(
        &self,
        text: &str,
        count: u32,
        after: u64,
        few: Option<&[ThingId]>,
        eligible: impl Fn(ThingId) -> bool,
    ) -> Result<Vec<Hit>> {
        let words = words_of(text);
        if words.is_empty() {
            return Ok(vec![]);
        }
        // One letter begins a word of nearly every message, so by itself it is a word.
        let half = words.len() > 1 || !(words[0].len() == 1 && words[0].is_ascii());
        let ask = words.iter().map(|w| format!("\"{w}\"")).collect::<Vec<_>>().join(" ") + if half { "*" } else { "" };
        // In the order of the file, so all that is in one thread comes together: its first place and its last.
        let mut threads: Vec<(i64, i64)> = vec![];
        if let Some(ids) = few {
            if after >= PLACES as u64 - 1 {
                return Ok(vec![]);
            }
            let mut lookup = self.0.prepare_cached("SELECT key FROM rows WHERE id = ?")?;
            let mut hits = self.0.prepare_cached(
                "SELECT rowid FROM words WHERE words MATCH ? AND rowid BETWEEN ? AND ? ORDER BY rowid",
            )?;
            for id in ids {
                let Some(key) = lookup.query_row([id.0], |r| r.get::<_, i64>(0)).optional()? else { continue };
                let base = key * PLACES;
                let start = if after == 0 { base } else { base + after as i64 + 1 };
                let mut rows = hits.query(params![ask, start, base + (PLACES - 1)])?;
                if let Some(row) = rows.next()? {
                    let first: i64 = row.get(0)?;
                    let mut last = first;
                    if first != base {
                        while let Some(row) = rows.next()? {
                            last = row.get(0)?;
                        }
                    }
                    threads.push((first, last));
                }
            }
        } else {
            let mut all = self.0.prepare_cached("SELECT rowid FROM words WHERE words MATCH ? ORDER BY rowid")?;
            let mut all = all.query([ask])?;
            while let Some(row) = all.next()? {
                let key: i64 = row.get(0)?;
                if after != 0 && (key % PLACES) as u64 <= after {
                    continue;
                }
                match threads.last_mut() {
                    Some(it) if it.0 / PLACES == key / PLACES => it.1 = key,
                    _ => threads.push((key, key)),
                }
            }
        }
        let mut rev = self
            .0
            .prepare_cached("SELECT rev, id FROM rows WHERE key = ?1 AND ?1 NOT IN (SELECT key FROM clearing)")?;
        let mut best: Vec<(bool, i64, i64, ThingId)> = vec![];
        for (first, last) in threads {
            // Something deleted since the search is left out.
            let row = rev.query_row([first / PLACES], |r| Ok((r.get(0)?, ThingId(r.get(1)?)))).optional()?;
            if let Some((rev, id)) = row
                && eligible(id)
            {
                let named = first % PLACES == 0;
                best.push((named, rev, if named { first } else { last }, id));
            }
        }
        best.sort_unstable_by(|a, b| b.cmp(a));
        Ok(best.into_iter().take(count as usize).map(|(_, _, key, thing)| Hit { thing, key }).collect())
    }

    /// The words around what was found with this text.
    pub fn show(&self, text: &str, hits: &[Hit]) -> Result<Vec<Found>> {
        let words = words_of(text);
        let mut found = vec![];
        for &Hit { key, .. } in hits {
            if key % PLACES == 0 {
                let row =
                    self.0.prepare_cached("SELECT json FROM rows WHERE key = ?")?.query_row([key / PLACES], column);
                if let Ok(Row::Thing(thing)) = row {
                    found.push(Found { thing: thing.id, item: None, around: thing.name });
                }
            } else if let Ok(Item {
                id,
                thing,
                body: Body::Said(nova_model::Said { text, .. }) | Body::Words { text, .. },
                ..
            }) = self.0.prepare_cached("SELECT json FROM items WHERE key = ?")?.query_row([key], column)
            {
                found.push(Found { thing, item: Some(id), around: around(nova_model::own_words(&text), &words) });
            }
        }
        Ok(found)
    }

    /// The ends that a file from before `ends` still has to be told of, and nothing when it knows them all. This reads
    /// everything in it, once.
    pub fn ends_left(&self) -> Result<Option<Vec<(i64, Ms)>>> {
        if !self.0.prepare_cached("SELECT 1 FROM ends_left")?.exists([])? {
            return Ok(None);
        }
        let sql = "SELECT key, json_extract(json, '$.at') FROM items WHERE open = 0 AND instr(json, '\"spent\":{') > 0";
        let all =
            self.0.prepare(sql)?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(Some(all))
    }

    /// What the turns that ended since then used, by agent, model, quarter of an hour and session. `price` says what a model of
    /// an agent costs, if anybody knows.
    pub fn spent(&self, since: Ms, price: &dyn Fn(&str, &str) -> Option<Price>) -> Result<Vec<Spending>> {
        let mut all: BTreeMap<(String, String, Ms, ThingId), (Tokens, f64, Option<f64>)> = BTreeMap::new();
        for it in self.turns(since, Ms::MAX)? {
            let its = (it.agent, it.model, it.at - it.at.rem_euclid(QUARTER), it.thing);
            // How much was sent at once is in no turn, so the steps for much are not in this.
            let list = || Some(price(&its.0, &its.1)?.dollars_of_many(&it.tokens));
            let dollars = it.cost.or_else(list);
            let sums = all.entry(its).or_insert((Tokens::default(), 0.0, Some(0.0)));
            sums.0.adds(it.tokens);
            sums.1 += it.cost.unwrap_or(0.0);
            sums.2 = sums.2.zip(dollars).map(|(sum, it)| sum + it);
        }
        Ok(all
            .into_iter()
            .map(|((agent, model, at, thing), (tokens, cost, price))| {
                let millionths = |it: f64| (it * 1e6).round() as u64;
                let (cost, price) = (millionths(cost), price.map(millionths));
                let mut all = Spending { agent, model, at, thing: Some(thing), cost, price, ..Spending::default() };
                all.puts(tokens);
                all
            })
            .collect())
    }

    /// The turns that ended in that time and used something. One that was kept before it said whose it is counts when only one
    /// agent ever worked in its thread. Else nobody knows, and it is left out.
    pub(crate) fn turns(&self, since: Ms, until: Ms) -> Result<Vec<Turn>> {
        let mut all = vec![];
        let mut only = self.0.prepare_cached("SELECT max(agent) FROM talks WHERE thing = ? HAVING count(*) = 1")?;
        let mut only = |thing: ThingId| only.query_row([thing.0], |r| r.get::<_, String>(0)).optional();
        // What was deleted has another key, so nothing of it is found.
        let mut ends = self.0.prepare_cached(
            "SELECT items.json FROM ends JOIN items ON items.key = ends.item JOIN rows ON rows.key = ends.item >> 32
             WHERE ends.at >= ? AND ends.at < ?",
        )?;
        for item in ends.query_map([since, until], column::<Item>)? {
            let Item { at, thing, body: Body::Ended(end), .. } = item? else { continue };
            // Each step reads the whole talk again, mostly from the cache: only what was new counts, as under an answer.
            let Some(spent) = end.spent else { continue };
            let tokens = Tokens::of(&spent);
            if tokens.is_none() {
                continue;
            }
            let agent = if end.agent.is_empty() { only(thing)? } else { Some(end.agent) };
            let Some(agent) = agent else { continue };
            let model = end.model.unwrap_or_default();
            all.push(Turn { agent, model, thing, from: at - end.took, at, tokens, cost: spent.dollars });
        }
        Ok(all)
    }
}

/// The words around the first place where one of `words` stands, on one line and without Markdown's marks. What stands only
/// in the marks, as in the address of a link, is shown as it was written.
fn around(text: &str, words: &[String]) -> String {
    let begins =
        |here: &str, word: &str| here.chars().flat_map(char::to_lowercase).take(word.chars().count()).eq(word.chars());
    let place = |text: &str| {
        let mut inside = false;
        let mut all = text.char_indices();
        all.find(|(i, c)| {
            !std::mem::replace(&mut inside, c.is_alphanumeric()) && words.iter().any(|w| begins(&text[*i..], w))
        })
    };
    let plain = plain(text);
    let (text, at) = [&*plain, text].into_iter().find_map(|it| Some((it, place(it)?.0))).unwrap_or((&plain, 0));
    let from = text[..at].char_indices().rev().nth(40).map_or(0, |(i, _)| i);
    let to = text[at..].char_indices().nth(120).map_or(text.len(), |(i, _)| at + i);
    let line = text[from..to].split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{}{line}{}", if from > 0 { "…" } else { "" }, if to < text.len() { "…" } else { "" })
}
