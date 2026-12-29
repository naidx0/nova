//! What T3 Code kept of Claude Code's logs. Claude Code deletes those after a month, and T3 Code has read them before: how
//! many tokens each answer took, under the same name that it has in the log. Its file is one JSON of many megabytes, so it is
//! read as a stream, once to see that all of it is as it is known here and once to take it. Nothing else of T3 Code is opened.

use crate::{
    Said, Talk,
    logs::{MADE_UP, millionths},
};
use nova_model::{
    Ms,
    health::{Tokens, Untold},
};
use serde::{
    Deserialize, Deserializer,
    de::{DeserializeSeed, Error, IgnoredAny, MapAccess, Visitor},
};
use std::{
    collections::HashMap,
    fmt,
    fs::File,
    io::{self, BufReader, Seek},
    path::{Path, PathBuf},
};

/// In these it writes a row in the way that is read here. Each has a file of its own.
const VERSIONS: std::ops::RangeInclusive<u64> = 17..=23;

/// Where it keeps them, and beside each what changed since.
pub fn counted(home: &Path) -> Vec<PathBuf> {
    let file = |n| [format!("usage-scan-cache-v{n}.json"), format!("usage-scan-cache-v{n}.json.changes")];
    VERSIONS.flat_map(file).map(|it| home.join(".t3/userdata").join(it)).collect()
}

/// How far back it goes: from `looked` on it read everything that lay there, and `first` is the first answer that it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    pub looked: Ms,
    pub first: Ms,
}

/// Takes the answers out of such a file whose logs lay below `folder`. It is an error when it is not as it is known here, and
/// then nothing of it was taken.
pub fn counts(mut file: &File, folder: &Path, says: &mut dyn FnMut(&Talk, Said)) -> io::Result<Option<Reach>> {
    let mut read = |each: &mut dyn FnMut(Log) -> bool| {
        file.rewind()?;
        let mut all = serde_json::Deserializer::from_reader(BufReader::with_capacity(1 << 18, file));
        let mut each = |path: &str, log: Log| !Path::new(path).starts_with(folder) || each(log);
        let head = Whole(&mut each).deserialize(&mut all)?;
        all.end()?;
        io::Result::Ok(head)
    };
    let (mut models, mut sessions, mut first) = (0, 0, Ms::MAX);
    let head = read(&mut |log| {
        log.rows().all(|row| {
            let Some(it) = row.answer() else { return row.again() };
            (models, sessions, first) = (models.max(it.model + 1), sessions.max(it.session + 1), first.min(it.at));
            true
        })
    })?;
    if !VERSIONS.contains(&head.version) || models > head.models.len() || sessions > head.sessions.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut talk = Talk::default();
    read(&mut |log| {
        for it in log.rows().filter_map(Row::answer) {
            let Some(name) = it.name.and_then(named).filter(|_| head.models[it.model] != MADE_UP) else { continue };
            talk.model.clone_from(&head.models[it.model]);
            talk.session.clone_from(&head.sessions[it.session]);
            says(&talk, Said { name, at: it.at, tokens: it.tokens, speed: it.speed, cost: millionths(it.cost) });
        }
        true
    })?;
    let of =
        |key: &str| key.strip_prefix("claude\0").is_some_and(|it| it.split('\0').next().map(Path::new) == Some(folder));
    let looked = head.looked.iter().find(|(key, _)| of(key)).map(|it| *it.1 as Ms);
    Ok(looked.filter(|_| first < Ms::MAX).map(|looked| Reach { looked, first }))
}

/// As `claude` in `logs` calls the same answer.
fn named(name: &str) -> Option<String> {
    match name.split(':').collect::<Vec<_>>()[..] {
        [id, request] => Some(format!("{id} {request}")),
        [id, request, "advisor", n] => Some(format!("{id} {request} {n}")),
        _ => None,
    }
}

/// What stands in it beside the logs.
#[derive(Default)]
struct Head {
    version: u64,
    models: Vec<String>,
    sessions: Vec<String>,
    looked: HashMap<String, f64>,
}

/// Gives each log on as soon as it is read, and keeps none. What it is asked with says whether that one is as it should be.
struct Whole<'a>(&'a mut dyn FnMut(&str, Log) -> bool);

impl<'de> DeserializeSeed<'de> for Whole<'_> {
    type Value = Head;

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<Head, D::Error> {
        from.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Whole<'_> {
    type Value = Head;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the counts of T3 Code")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Head, A::Error> {
        let mut head = Head::default();
        while let Some(key) = map.next_key::<String>()? {
            match &*key {
                "files" => map.next_value_seed(Files(&mut *self.0))?,
                "version" => head.version = map.next_value()?,
                "models" => head.models = map.next_value()?,
                "sessions" => head.sessions = map.next_value()?,
                "coveredSince" => head.looked = map.next_value()?,
                _ => _ = map.next_value::<IgnoredAny>()?,
            }
        }
        Ok(head)
    }
}

struct Files<'a>(&'a mut dyn FnMut(&str, Log) -> bool);

impl<'de> DeserializeSeed<'de> for Files<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<(), D::Error> {
        from.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Files<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("logs by their path")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some((path, log)) = map.next_entry::<String, Log>()? {
            // Those of the others are still there, or have no names.
            if log.p == "claude" && !(self.0)(&path, log) {
                return Err(A::Error::custom("another way to write a row"));
            }
        }
        Ok(())
    }
}

/// One log: whose it is, and its rows. The last ones may stand in `t`, while the log is still written.
#[derive(Deserialize)]
struct Log {
    p: String,
    r: Vec<Row>,
    #[serde(default)]
    t: Vec<Row>,
}

impl Log {
    fn rows(&self) -> impl Iterator<Item = &Row> {
        self.r.iter().chain(&self.t)
    }
}

#[derive(Deserialize)]
struct Row(Vec<Cell>);

#[derive(Deserialize)]
#[serde(untagged)]
enum Cell {
    Number(f64),
    Text(String),
    None(()),
}

struct Answer<'a> {
    at: Ms,
    model: usize,
    session: usize,
    tokens: Tokens,
    name: Option<&'a str>,
    cost: Option<f64>,
    speed: u8,
}

impl Cell {
    fn number(&self) -> Option<f64> {
        if let Self::Number(it) = self { Some(*it).filter(|it| *it >= 0.0) } else { None }
    }

    fn text(&self) -> Option<&str> {
        if let Self::Text(it) = self { Some(it) } else { None }
    }
}

impl Row {
    fn answer(&self) -> Option<Answer<'_>> {
        let number = |n: usize| self.0.get(n)?.number().map(|it| it as u64);
        let or_none = |n: usize| self.0.get(n).is_none_or(|it| matches!(it, Cell::None(())) || it.number().is_some());
        let well = matches!(self.0.get(8)?, Cell::Text(_) | Cell::None(())) && or_none(9) && or_none(13);
        let (kept, wrote) = (number(5)?, number(6)?);
        let tokens = Tokens {
            input: number(3)?,
            kept,
            hour: number(13).unwrap_or(0).min(kept),
            cached: number(4)?,
            wrote,
            thought: number(7)?.min(wrote),
            // It writes 0 for what it was not told, too.
            untold: Untold { thought: number(7)? == 0, ..Untold::default() },
        };
        let speed = number(10).filter(|it| *it < 3)? as u8;
        let (model, session) = (number(1)? as usize, number(2)? as usize);
        let (name, cost) = (self.0[8].text(), self.0[9].number());
        well.then_some(Answer { at: number(0)? as Ms, model, session, tokens, name, cost, speed })
    }

    /// A stretch of another log, which stands there by itself: where, from which row on, and how many.
    fn again(&self) -> bool {
        matches!(self.0[..], [Cell::Text(_), Cell::Number(_), Cell::Number(_)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::io::Write;

    /// What it says of a file with these logs, by its name, and how far back that goes.
    fn all(version: u64, files: &Value) -> Option<(Vec<(String, String, String, Said)>, Option<Reach>)> {
        let mut file = tempfile::tempfile().unwrap();
        // The names of models and sessions stand behind all that says them by number.
        let looked = json!({"claude\0/home/logs": 500, "codex\0/home/logs": 1});
        let whole = format!(
            r#"{{"files":{files},"baseId":"b","coveredSince":{looked},"version":{version},"models":["opus","<synthetic>"],"sessions":["one","two"]}}"#
        );
        file.write_all(whole.as_bytes()).unwrap();
        let mut said = vec![];
        let mut says =
            |talk: &Talk, it: Said| said.push((talk.session.clone(), talk.model.clone(), it.name.clone(), it));
        let reach = counts(&file, Path::new("/home/logs"), &mut says);
        reach.ok().map(|reach| (said, reach))
    }

    #[test]
    fn what_t3_code_kept_of_a_log_has_the_name_that_it_has_there() {
        let row =
            |at: u64, model: u64, name: Value| json!([at, model, 1, 3, 900, 40, 7, 5, name, null, 1, null, null, 30]);
        let log = |of: &str, rows: Value| json!({"s": 9, "m": 1.5, "p": of, "r": rows, "t": [], "o": 9, "cs": null});
        let mut last = log("claude", json!([row(700, 0, json!("m:r"))]));
        last["t"] = json!([[800, 0, 0, 1, 0, 0, 1, 0, "m2:r2:advisor:3", 0.25, 0]]);
        let files = json!({
            "/home/logs/shop/a.jsonl": last,
            "/home/logs/shop/b.jsonl": log("claude", json!([["/home/logs/shop/a.jsonl", 0, 1], row(900, 1, json!("m3:r3")), row(900, 0, Value::Null)])),
            "/home/logs-of-another/a.jsonl": log("claude", json!([row(100, 0, json!("m4:r4"))])),
            "/home/logs/c.jsonl": log("codex", json!([row(100, 0, json!("[1]"))])),
        });
        let (said, reach) = all(23, &files).unwrap();
        let tokens = Tokens { input: 3, kept: 40, hour: 30, cached: 900, wrote: 7, thought: 5, ..Tokens::default() };
        let first = Said { name: "m r".into(), at: 700, tokens, speed: 1, cost: None };
        let untold = Untold { thought: true, ..Untold::default() };
        let tokens = Tokens { input: 1, wrote: 1, untold, ..Tokens::default() };
        let other = Said { name: "m2 r2 3".into(), at: 800, tokens, speed: 0, cost: Some(250_000) };
        let is = |session: &str, it: Said| (session.into(), "opus".into(), it.name.clone(), it);
        assert_eq!(said, [is("two", first), is("one", other)]);
        assert_eq!(reach, Some(Reach { looked: 500, first: 700 }));

        assert!(all(24, &files).is_none() && all(3, &files).is_none(), "nobody knows how those are written");
        for odd in [json!([[1, 0, 1, 3]]), json!([row(700, 2, json!("m:r"))]), json!([{"at": 1}]), json!("no rows")] {
            let mut files = files.clone();
            files["/home/logs/z.jsonl"] = log("claude", odd.clone());
            assert!(all(23, &files).is_none(), "a part of it was taken: {odd}");
        }
    }
}
