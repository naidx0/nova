//! What the programs of agents wrote down of their own sessions, as far as it was read: a file of its own. Much of it stands
//! nowhere else any more, because some of them delete what is older than a month. No words of anybody are in it, only how many tokens each answer took.

use crate::{Error, Result, find::Finder, write::key};
use nova_model::{
    Ms,
    health::{Begins, QUARTER, Spending, Tokens, Untold},
    of_account,
    prices::Price,
};
use rusqlite::{Connection, OpenFlags, params};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    rc::Rc,
};
use uuid::Uuid;

/// How far a file was read, and what its lines said until there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub at: u64,
    /// When the file was changed last, of one that is read as a whole.
    pub changed: Ms,
    pub session: String,
    pub model: String,
    pub nova: bool,
    /// What else its reader needs of the lines before.
    pub memo: String,
}

/// One answer of a model, by a name that it has in every file.
#[derive(Default)]
pub struct Answer<'a> {
    pub name: &'a str,
    pub session: &'a str,
    pub model: &'a str,
    pub nova: bool,
    /// It was begun as Nova begins one, and as others do too, before Nova kept every name.
    /// `None`: where it stands does not say how it was begun.
    pub maybe: Option<bool>,
    pub at: Ms,
    pub tokens: Tokens,
    pub speed: u8,
    /// What its program says that it cost, in millionths of a dollar.
    pub cost: Option<u64>,
    /// Sessions whose answers until then are in this one, and stand in logs of their own as well.
    pub helpers: &'a [String],
    /// Its program may have written the same turn into another file too, where it has another name.
    pub twice: bool,
}

/// What is kept of an answer beside `tokens`, the sum of all but `cached`. One that was read before these were has only that
/// sum, for as long as its file is not read again.
const KINDS: &str = "input INTEGER NOT NULL DEFAULT 0, kept INTEGER NOT NULL DEFAULT 0, hour INTEGER NOT NULL DEFAULT 0, wrote INTEGER NOT NULL DEFAULT 0, thought INTEGER NOT NULL DEFAULT 0, speed INTEGER NOT NULL DEFAULT 0, cost INTEGER";
/// Which of them its program did not tell, as `Untold::bits`. Nothing: it was read before that was kept.
const UNTOLD: &str = "untold INTEGER";

/// The `user_version` of the file while old names may be found out from what was read, and after that.
const LOOKS: i64 = 0;
const LOOKED: i64 = 1;
/// The clock of a program and that of Nova are the same one, but the last line is written a moment later.
const NEAR: Ms = 1_000;

/// The same turn in two files of its program ended at the same time, as far as each of them can tell.
const SAME: Ms = 60_000;

/// An answer that is kept: all but what came from the cache, that, and what it wrote.
struct Known {
    name: Uuid,
    model: String,
    at: Ms,
    tokens: [u64; 3],
}

/// What answers took together.
#[derive(Default)]
struct Sum {
    priced: Tokens,
    dollars: f64,
    /// Of a model whose price nobody knows.
    unpriced: Tokens,
    /// What is known only as one sum, and of which nobody can say any more what kind it was.
    whole: u64,
}

impl Sum {
    fn adds(&mut self, by: &Self) {
        self.priced.adds(by.priced);
        self.dollars += by.dollars;
        self.unpriced.adds(by.unpriced);
        self.whole += by.whole;
    }
}

/// What was used since some moment, by agent, model and quarter of an hour.
#[derive(Default)]
pub struct Used {
    /// In sessions that Nova did not have.
    pub elsewhere: Vec<Spending>,
    /// In threads that were deleted.
    pub gone: Vec<Spending>,
    /// Of `elsewhere`, that of which nobody can say whether Nova had it: it was begun as Nova begins one, before it kept
    /// every name.
    pub unsure: Vec<Spending>,
    /// When each session said something last, by its agent and its name. That of a thread of Nova is its id: it may have
    /// begun anew under other names.
    pub last: HashMap<(String, String), Ms>,
}

pub struct Logs(Connection);

impl Logs {
    /// One that nobody can read is laid aside, and what still stands in the logs is read anew. One that is only held by
    /// somebody else, or on a disk that is full, is not.
    pub fn open(file: &Path) -> Result<Self> {
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase, Unknown};
        let named = |by: &str| {
            let mut name = file.as_os_str().to_owned();
            name.push(by);
            name
        };
        match Self::at(file) {
            Err(Error::Sql(it))
                if matches!(it.sqlite_error_code(), Some(DatabaseCorrupt | NotADatabase | Unknown))
                    || matches!(it, rusqlite::Error::SqlInputError { .. }) =>
            {
                for end in ["-wal", "-shm"] {
                    _ = std::fs::remove_file(named(end));
                }
                _ = std::fs::rename(file, named("-broken"));
                Self::at(file)
            }
            it => it,
        }
    }

    fn at(file: &Path) -> Result<Self> {
        let db = Connection::open(file)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "wal")?;
        db.pragma_update(None, "synchronous", "normal")?;
        db.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS files (path TEXT PRIMARY KEY, at INTEGER NOT NULL, session TEXT NOT NULL, model TEXT NOT NULL, nova INTEGER NOT NULL, changed INTEGER NOT NULL DEFAULT 0, memo TEXT NOT NULL DEFAULT '') WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS talks (id INTEGER PRIMARY KEY, agent TEXT NOT NULL, session TEXT NOT NULL, model TEXT NOT NULL, nova INTEGER NOT NULL, maybe INTEGER NOT NULL, thing BLOB, gone INTEGER NOT NULL DEFAULT 0, UNIQUE (agent, session, model));
             CREATE TABLE IF NOT EXISTS answers (name BLOB PRIMARY KEY, talk INTEGER NOT NULL, at INTEGER NOT NULL, tokens INTEGER NOT NULL, cached INTEGER NOT NULL DEFAULT 0, {KINDS}, {UNTOLD}) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS whole (agent TEXT PRIMARY KEY, since INTEGER NOT NULL, read INTEGER NOT NULL) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS told (agent TEXT PRIMARY KEY, looked INTEGER NOT NULL, first INTEGER NOT NULL, until INTEGER NOT NULL) WITHOUT ROWID;"
        ))?;
        // What an older one has stays, and what still stands in the logs is read once more to say the rest.
        let mut more = vec![];
        if db.prepare("SELECT 1 FROM helpers").is_err() {
            // Those of Grok, which say it.
            db.execute_batch(
                "BEGIN; CREATE TABLE helpers (agent TEXT NOT NULL, session TEXT NOT NULL, until INTEGER NOT NULL, PRIMARY KEY (agent, session)) WITHOUT ROWID;
                 DELETE FROM files WHERE path LIKE '%updates.jsonl'; COMMIT;",
            )?;
        }
        if db.prepare("SELECT maybe FROM talks").is_err() {
            // 2: nobody can say how it was begun, until its log says it.
            more.push(("talks", "maybe INTEGER NOT NULL DEFAULT 2"));
        }
        if db.prepare("SELECT cached FROM answers").is_err() {
            more.push(("answers", "cached INTEGER NOT NULL DEFAULT 0"));
            more.push(("files", "changed INTEGER NOT NULL DEFAULT 0"));
        }
        if db.prepare("SELECT wrote FROM answers").is_err() {
            more.extend(KINDS.split(", ").map(|it| ("answers", it)));
            more.push(("files", "memo TEXT NOT NULL DEFAULT ''"));
            Self::renames(&db)?;
        }
        if db.prepare("SELECT untold FROM answers").is_err() {
            more.push(("answers", UNTOLD));
        }
        if !more.is_empty() {
            let more: String = more.iter().map(|(of, it)| format!("ALTER TABLE {of} ADD COLUMN {it};")).collect();
            db.execute_batch(&format!("BEGIN; {more} DELETE FROM files; COMMIT;"))?;
        }
        Ok(Self(db))
    }

    /// Codex gives its answers no name, and the one that they had here was the same for two sessions that took as much. They
    /// have another one now, so those whose log is still there go, and come back with it.
    fn renames(db: &Connection) -> Result<()> {
        db.execute_batch("CREATE TEMP TABLE read (session TEXT PRIMARY KEY) WITHOUT ROWID")?;
        let mut files = db.prepare("SELECT path, session FROM files WHERE path LIKE '%rollout-%'")?;
        for it in files.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (path, session): (String, String) = it?;
            // It may have been compressed since.
            if ["", ".zst"].iter().any(|end| Path::new(&format!("{path}{end}")).exists()) {
                db.prepare_cached("INSERT OR IGNORE INTO read VALUES (?)")?.execute([session])?;
            }
        }
        let talks = "SELECT id FROM talks WHERE (agent = 'codex' OR agent LIKE 'codex@%') AND session IN read";
        Ok(db.execute_batch(&format!("DELETE FROM answers WHERE talk IN ({talks}); DROP TABLE read;"))?)
    }

    /// How far each file was read.
    pub fn places(&self) -> Result<HashMap<String, Place>> {
        let mut all = self.0.prepare_cached("SELECT path, at, changed, session, model, nova, memo FROM files")?;
        let all = all.query_map([], |r| {
            let place = Place {
                at: r.get(1)?,
                changed: r.get(2)?,
                session: r.get(3)?,
                model: r.get(4)?,
                nova: r.get(5)?,
                memo: r.get(6)?,
            };
            Ok((r.get(0)?, place))
        })?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// What was read, and up to where, in one: nothing is counted twice or left out when Nova ends in between.
    pub fn read<'a>(
        &mut self,
        agent: &str,
        path: &str,
        to: &Place,
        all: impl Iterator<Item = Answer<'a>>,
    ) -> Result<()> {
        let mut all = all.filter(|it| it.tokens.fresh() + it.tokens.cached > 0).peekable();
        if let Some(it) = all.peek().filter(|it| it.twice) {
            self.finds_by_talk(agent, it.session)?;
        }
        let db = self.0.transaction()?;
        // Of the last session that may stand somewhere else too, what is known already.
        let mut there: Option<(String, Vec<Known>)> = None;
        for it in all {
            let name = Uuid::new_v5(&Uuid::NAMESPACE_OID, it.name.as_bytes());
            if it.twice {
                if there.as_ref().is_none_or(|there| there.0 != it.session) {
                    there = Some((it.session.into(), Self::there(&db, agent, it.session)?));
                }
                let same = |of: &Known| {
                    of.name != name
                        && of.model == it.model
                        && of.at.abs_diff(it.at) < SAME as u64
                        && of.tokens == [it.tokens.fresh(), it.tokens.cached, it.tokens.wrote]
                };
                if there.iter().flat_map(|it| &it.1).any(same) {
                    continue;
                }
            }
            db.prepare_cached(
                "INSERT INTO talks (agent, session, model, nova, maybe) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO UPDATE SET nova = max(nova, ?4),
                 maybe = CASE WHEN ?5 = 2 THEN maybe WHEN maybe = 2 THEN ?5 ELSE max(maybe, ?5) END",
            )?
            .execute(params![agent, it.session, it.model, it.nova, it.maybe.map_or(2, u8::from)])?;
            if it.maybe != Some(false) && !it.nova {
                db.pragma_update(None, "user_version", LOOKS)?;
            }
            for helper in it.helpers {
                db.prepare_cached(
                    "INSERT INTO helpers VALUES (?, ?, ?) ON CONFLICT DO UPDATE SET until = max(until, excluded.until)",
                )?
                .execute(params![agent, helper, it.at])?;
            }
            // A session that goes on from another one repeats its answers. What Nova had is Nova's in both, and of two that
            // Nova had it is that of the first.
            db.prepare_cached(
                "INSERT INTO answers (name, talk, at, tokens, cached, input, kept, hour, wrote, thought, speed, cost, untold)
                 SELECT ?1, id, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15 FROM talks WHERE agent = ?2 AND session = ?3 AND model = ?4
                 ON CONFLICT DO UPDATE SET tokens = max(tokens, excluded.tokens), cached = max(cached, excluded.cached), at = min(at, excluded.at),
                 input = max(input, excluded.input), kept = max(kept, excluded.kept), hour = max(hour, excluded.hour), wrote = max(wrote, excluded.wrote),
                 thought = max(thought, excluded.thought), speed = max(speed, excluded.speed), cost = max(ifnull(cost, excluded.cost), ifnull(excluded.cost, cost)),
                 untold = ifnull(untold, 15) & excluded.untold,
                 talk = CASE WHEN (SELECT nova FROM talks WHERE id = excluded.talk) AND NOT (SELECT nova FROM talks WHERE id = talk) THEN excluded.talk ELSE talk END",
            )?
            .execute(params![
                name,
                agent,
                it.session,
                it.model,
                it.at,
                it.tokens.fresh(),
                it.tokens.cached,
                it.tokens.input,
                it.tokens.kept,
                it.tokens.hour,
                it.tokens.wrote,
                it.tokens.thought,
                it.speed,
                it.cost,
                it.tokens.untold.bits()
            ])?;
        }
        db.prepare_cached(
            "INSERT OR REPLACE INTO files (path, at, changed, session, model, nova, memo) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )?
        .execute(params![path, to.at, to.changed, to.session, to.model, to.nova, to.memo])?;
        Ok(db.commit()?)
    }

    /// Once a session goes on whose answers may stand somewhere else too, they are found by an index. Nobody else has one: it
    /// makes the file larger by half.
    fn finds_by_talk(&self, agent: &str, session: &str) -> Result<()> {
        if self.0.prepare_cached("SELECT id FROM talks WHERE agent = ? AND session = ?")?.exists([agent, session])? {
            // On a disk without room for it they are found all the same, only not as quickly.
            _ = self.0.execute_batch("CREATE INDEX IF NOT EXISTS answers_by_talk ON answers(talk, at)");
        }
        Ok(())
    }

    fn there(db: &Connection, agent: &str, session: &str) -> Result<Vec<Known>> {
        let mut talks = db.prepare_cached("SELECT id FROM talks WHERE agent = ? AND session = ?")?;
        // Most sessions stand in one file.
        if !talks.exists([agent, session])? {
            return Ok(vec![]);
        }
        let mut all = db.prepare_cached(
            "SELECT name, model, at, tokens, cached, wrote FROM answers JOIN talks ON talks.id = talk WHERE agent = ? AND session = ?",
        )?;
        let all = all.query_map([agent, session], |r| {
            let tokens = [r.get(3)?, r.get(4)?, r.get(5)?];
            Ok(Known { name: r.get(0)?, model: r.get(1)?, at: r.get(2)?, tokens })
        })?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// Nova had all these sessions, each for one of its threads. It stays so when the thread is deleted, and what was used stays
    /// used: from then on only this knows of it.
    pub fn knows(&mut self, finder: &Finder, all: &HashMap<String, Uuid>) -> Result<()> {
        let db = self.0.transaction()?;
        let talks: Vec<(i64, String, Option<Uuid>)> = db
            .prepare_cached("SELECT id, session, thing FROM talks WHERE NOT gone")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, session, was) in talks {
            let Some(thing) = was.or_else(|| all.get(&session).copied()) else { continue };
            let gone = key(&finder.0, thing)?.is_none();
            if was.is_none() || gone {
                let sql = "UPDATE talks SET nova = 1, thing = ?, gone = ? WHERE id = ?";
                db.prepare_cached(sql)?.execute(params![thing, gone, id])?;
            }
        }
        Ok(db.commit()?)
    }

    /// Nova once kept only the last name of a talk. A session from then is Nova's when its answers took, while a turn of that
    /// agent ran, to the token what the turn says it used. One that fits no turn or two threads, or shares its turn with
    /// another, stays unsure. Nothing after `looked`, until more of that time is read.
    pub fn old_names(&self, finder: &Finder, named: Ms) -> Result<Option<HashMap<String, Uuid>>> {
        if self.0.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? == LOOKED {
            return Ok(None);
        }
        // Of each session when it said something, and how much that is with all before it.
        let mut said: BTreeMap<(String, String), Vec<(Ms, u64)>> = BTreeMap::new();
        // The index is for one talk. For all of them it takes longer than to go through the answers.
        let mut all = self.0.prepare_cached(
            "SELECT agent, session, answers.at, tokens FROM answers NOT INDEXED JOIN talks ON talks.id = talk
             WHERE NOT nova AND maybe AND answers.at < ? ORDER BY answers.at",
        )?;
        let mut all = all.query([named])?;
        while let Some(r) = all.next()? {
            let (agent, tokens): (String, u64) = (r.get(0)?, r.get(3)?);
            let its = said.entry((of_account(&agent).0.into(), r.get(1)?)).or_default();
            its.push((r.get(2)?, tokens + its.last().map_or(0, |it| it.1)));
        }
        // Without any there is nothing to read of the turns.
        let mut turns = if said.is_empty() { vec![] } else { finder.turns(Ms::MIN, named)? };
        turns.retain(|it| it.tokens.fresh() > 0);
        turns.sort_by_key(|it| it.at);
        let longest = turns.iter().map(|it| it.at - it.from).max().unwrap_or(0);
        let mut fits: HashMap<usize, Vec<&str>> = HashMap::new();
        for ((agent, session), its) in &said {
            let (first, last) = (its[0].0, its[its.len() - 1].0);
            let from = turns.partition_point(|it| it.at + NEAR < first);
            let near = turns.iter().enumerate().skip(from).take_while(|(_, it)| it.at - longest - NEAR <= last);
            for (i, turn) in near.filter(|(_, it)| of_account(&it.agent).0 == agent) {
                let until = |at: Ms| its.partition_point(|it| it.0 < at).checked_sub(1).map_or(0, |i| its[i].1);
                if until(turn.at + NEAR) - until(turn.from - NEAR) == turn.tokens.fresh() {
                    fits.entry(i).or_default().push(session);
                }
            }
        }
        let mut names: HashMap<&str, Option<Uuid>> = HashMap::new();
        for (i, sessions) in fits {
            let [session] = sessions[..] else { continue };
            let thing = Some(turns[i].thing.0);
            names.entry(session).and_modify(|it| *it = it.filter(|_| *it == thing)).or_insert(thing);
        }
        Ok(Some(names.into_iter().filter_map(|(name, thing)| Some((name.to_owned(), thing?))).collect()))
    }

    /// What `old_names` found is kept, so it need not look again.
    pub fn looked(&self) -> Result<()> {
        Ok(self.0.pragma_update(None, "user_version", LOOKED)?)
    }

    /// All that there is of this one was read now, and its program deletes what is older than `keeps`. If that was done in
    /// time before, nothing is missing in between.
    pub fn whole(&self, agent: &str, now: Ms, keeps: Ms) -> Result<()> {
        let sql = "INSERT INTO whole VALUES (?1, ?2 - ?3, ?2)
                   ON CONFLICT DO UPDATE SET since = CASE WHEN read < ?2 - ?3 THEN ?2 - ?3 ELSE since END, read = ?2";
        self.0.prepare_cached(sql)?.execute(params![agent, now, keeps])?;
        Ok(())
    }

    /// Another program read all of this one from `looked` on and until then, and the first that it has is of `first`.
    pub fn told(&self, agent: &str, looked: Ms, first: Ms, until: Ms) -> Result<()> {
        let sql =
            "INSERT INTO told VALUES (?, ?, ?, ?) ON CONFLICT DO UPDATE SET looked = min(looked, excluded.looked),
                   first = min(first, excluded.first), until = max(until, excluded.until)";
        self.0.prepare_cached(sql)?.execute(params![agent, looked, first, until])?;
        Ok(())
    }

    /// Who began later than `since` to be known, and was at work before that. Of one that was not, nothing is missing.
    pub fn begins(&self, since: Ms) -> Result<Vec<Begins>> {
        // Not as a join: SQLite makes an index of all answers for that, each time anew.
        let mut all = self.0.prepare_cached(
            "SELECT agent, since FROM (SELECT whole.agent, CASE WHEN until >= since THEN min(since, max(looked, first)) ELSE since END AS since
             FROM whole LEFT JOIN told ON told.agent = whole.agent) AS known WHERE since > ? AND EXISTS
             (SELECT 1 FROM answers WHERE at < known.since AND talk IN (SELECT id FROM talks WHERE talks.agent = known.agent))",
        )?;
        let all = all.query_map([since], |r| Ok(Begins { agent: r.get(0)?, at: r.get(1)? }))?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// Nova has kept every name since `named`. `price` says what a model of an agent costs, if anybody knows.
    pub fn used(&self, since: Ms, named: Ms, price: &dyn Fn(&str, &str) -> Option<Price>) -> Result<Used> {
        let mut talks =
            self.0.prepare_cached("SELECT id, agent, model, nova, maybe, gone, session, thing FROM talks")?;
        let mut talks = talks.query([])?;
        let (mut whose, mut all) = (HashMap::new(), HashMap::new());
        while let Some(r) = talks.next()? {
            let (id, agent): (i64, String) = (r.get(0)?, r.get(1)?);
            let name = r.get::<_, Option<Uuid>>(7)?.map_or_else(|| r.get(6), |it| Ok(it.to_string()))?;
            whose.insert(id, (agent.clone(), name));
            let model: String = r.get(2)?;
            all.insert(id, (agent, model, [r.get(3)?, r.get::<_, u8>(4)? == 1, r.get(5)?]));
        }
        let talks: HashMap<i64, (String, String, [bool; 3])> = all;
        // There are thousands of sessions, and a few models.
        let mut known: HashMap<(&str, &str), Option<Rc<Price>>> = HashMap::new();
        // Of each session when it said something last, and what its model costs.
        let mut lasts: HashMap<i64, (Ms, Option<Rc<Price>>)> = HashMap::new();
        for (id, (agent, model, _)) in &talks {
            let its = known.entry((agent, model)).or_insert_with(|| price(agent, model).map(Rc::new));
            lasts.insert(*id, (Ms::MIN, its.clone()));
        }
        // What these took until then is in what the one who sent them took.
        let mut within = self.0.prepare_cached(
            "SELECT talks.id, until FROM helpers JOIN talks ON talks.agent = helpers.agent AND talks.session = helpers.session",
        )?;
        let within = within.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let within: HashMap<i64, Ms> = within.collect::<rusqlite::Result<_>>()?;
        // Hundreds of thousands of answers, so they are gone through once, and added up by numbers.
        let mut sums: HashMap<(i64, Ms, bool), Sum> = HashMap::new();
        let mut answers = self.0.prepare_cached(
            "SELECT talk, at, tokens, cached, input, kept, hour, wrote, thought, speed, cost, untold FROM answers WHERE at >= ?",
        )?;
        let mut answers = answers.query([since])?;
        while let Some(r) = answers.next()? {
            let at: Ms = r.get(1)?;
            let talk: i64 = r.get(0)?;
            if within.get(&talk).is_some_and(|until| at <= *until) {
                continue;
            }
            let Some((latest, price)) = lasts.get_mut(&talk) else { continue };
            *latest = at.max(*latest);
            let its = Tokens {
                cached: r.get(3)?,
                input: r.get(4)?,
                kept: r.get(5)?,
                hour: r.get(6)?,
                wrote: r.get(7)?,
                thought: r.get(8)?,
                untold: Untold::of(r.get::<_, Option<u8>>(11)?.unwrap_or(0)),
            };
            let sum = sums.entry((talk, at - at % QUARTER, at < named)).or_default();
            sum.whole += r.get::<_, u64>(2)?.saturating_sub(its.fresh());
            // What its program says that it cost wins over the list.
            let says: Option<u64> = r.get(10)?;
            let list = || Some(price.as_ref()?.dollars(&its, r.get(9).ok()?));
            match says.map(|it| it as f64 / 1e6).or_else(list) {
                Some(dollars) => {
                    sum.priced.adds(its);
                    sum.dollars += dollars;
                }
                None => sum.unpriced.adds(its),
            }
        }
        let mut all = [(); 3].map(|()| BTreeMap::<(&str, &str, Ms), Sum>::new());
        for ((talk, at, before), its) in sums {
            let Some((agent, model, [nova, maybe, gone])) = talks.get(&talk) else { continue };
            for (all, counts) in all.iter_mut().zip([!nova, *gone, !nova && *maybe && before]) {
                if counts {
                    all.entry((agent, model, at)).or_default().adds(&its);
                }
            }
        }
        let of = |((agent, model, at), its): ((&str, &str, Ms), Sum)| {
            let all = Spending { agent: agent.into(), model: model.into(), at, ..Spending::default() };
            let (mut priced, mut unpriced) = (all.clone(), all.clone());
            priced.puts(its.priced);
            priced.price = Some((its.dollars * 1e6).round() as u64);
            unpriced.puts(its.unpriced);
            let untold = Untold { kept: true, cached: false, thought: true, wrote: true };
            [priced, unpriced, Spending { tokens: its.whole, untold, ..all }]
                .into_iter()
                .filter(|it| it.tokens + it.cached > 0)
        };
        let mut last = HashMap::new();
        for (talk, (at, _)) in lasts.into_iter().filter(|it| it.1.0 > Ms::MIN) {
            let Some(who) = whose.remove(&talk) else { continue };
            let latest = last.entry(who).or_insert(at);
            *latest = at.max(*latest);
        }
        let [elsewhere, gone, unsure] = all.map(|it| it.into_iter().flat_map(of).collect());
        Ok(Used { elsewhere, gone, unsure, last })
    }
}

/// Reads the blobs of these tables out of a database of another program, and writes nothing there. A table that it does not
/// have says nothing. `quiet`: nothing is being written to it. Else the marks that are there are read, and none is made.
pub fn blobs(file: &Path, quiet: bool, tables: &[(&str, &str)], each: &mut dyn FnMut(usize, &[u8])) -> Result<()> {
    let db = theirs(file, quiet)?;
    // All of it as it was at one moment.
    let db = db.unchecked_transaction()?;
    for (n, (table, sql)) in tables.iter().enumerate() {
        if db.prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?")?.exists([table])? {
            let mut all = db.prepare(sql)?;
            let mut all = all.query([])?;
            while let Some(row) = all.next()? {
                if let Ok(blob) = row.get_ref(0)?.as_blob() {
                    each(n, blob);
                }
            }
        }
    }
    Ok(())
}

/// The rows of a table of another program that came after this one, each with its number, its session and its words, until
/// `each` has enough. Says how far that is, and the last one that there is. Where that comes before, the table is another one.
pub fn rows(
    file: &Path,
    quiet: bool,
    [newest, sql]: [&str; 2],
    after: u64,
    each: &mut dyn FnMut(&str, &[u8]) -> bool,
) -> Result<[u64; 2]> {
    let db = theirs(file, quiet)?;
    let db = db.unchecked_transaction()?;
    let last: u64 = db.query_row(newest, [], |r| r.get::<_, Option<u64>>(0))?.unwrap_or(0);
    let mut at = if after > last { 0 } else { after };
    let mut all = db.prepare(sql)?;
    let mut all = all.query([at])?;
    while let Some(row) = all.next()? {
        at = row.get(0)?;
        if let (Ok(session), Ok(words)) = (row.get_ref(1)?.as_str(), row.get_ref(2)?.as_bytes())
            && !each(session, words)
        {
            return Ok([at, last]);
        }
    }
    Ok([last, last])
}

/// A database of another program, only to be read.
fn theirs(file: &Path, quiet: bool) -> Result<Connection> {
    let path = file.to_string_lossy().replace('%', "%25").replace('?', "%3f").replace('#', "%23");
    let path = if cfg!(windows) { format!("/{}", path.replace('\\', "/")) } else { path };
    let how = if quiet { "immutable=1" } else { "mode=ro&readonly_shm=1" };
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(format!("file:{path}?{how}"), flags)?;
    db.busy_timeout(std::time::Duration::from_millis(100))?;
    Ok(db)
}

impl Finder {
    /// What the agents ever called the sessions of Nova's threads, each with its thread, also of those that were deleted.
    pub fn sessions(&self) -> Result<HashMap<String, Uuid>> {
        let mut all = self.0.prepare_cached("SELECT name, thing FROM sessions")?;
        let all = all.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// Whether for anything there is a word of this kind that begins so.
    pub fn has_kept(&self, kind: &str, begins: &str) -> Result<bool> {
        let mut any =
            self.0.prepare_cached("SELECT EXISTS (SELECT 1 FROM kept WHERE kind = ?1 AND instr(json, ?2) = 1)")?;
        Ok(any.query_row([kind, &format!("\"{begins}")], |r| r.get(0))?)
    }

    /// Everything of this kind that is kept.
    pub fn all_kept<T: serde::de::DeserializeOwned>(&self, kind: &str) -> Result<Vec<T>> {
        let mut all = self.0.prepare_cached("SELECT json FROM kept WHERE kind = ?")?;
        let all = all.query_map([kind], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(all.iter().filter_map(|it| serde_json::from_str(it).ok()).collect())
    }

    /// From then on Nova knows every session that it had.
    pub fn named_since(&self) -> Result<Ms> {
        Ok(self.0.query_row("SELECT since FROM named", [], |r| r.get(0))?)
    }
}

/// The list of sessions of T3 Code: of which agent each is, how that calls it, its title and the folder of its project. Its own
/// numbers for them say nothing here. `file` lies in its folder, `second`: written by its second engine.
pub fn t3(file: &Path, second: bool, each: &mut dyn FnMut([String; 4])) -> Result<()> {
    let mut beside = file.as_os_str().to_owned();
    beside.push("-wal");
    let quiet = std::fs::metadata(beside).map_or(0, |it| it.len()) == 0;
    let db = theirs(file, quiet)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    let sql = if second {
        "SELECT r.provider, json_extract(r.payload_json, '$.nativeThreadRef.nativeId'), t.title, p.workspace_root
         FROM orchestration_v2_projection_provider_threads r
         JOIN orchestration_v2_projection_threads t USING (thread_id)
         JOIN projection_projects p USING (project_id) WHERE json_valid(r.payload_json)"
    } else {
        "SELECT r.provider_name, coalesce(json_extract(r.resume_cursor_json, '$.resume'),
             json_extract(r.resume_cursor_json, '$.threadId')), t.title, p.workspace_root
         FROM provider_session_runtime r JOIN projection_threads t USING (thread_id)
         JOIN projection_projects p USING (project_id) WHERE json_valid(r.resume_cursor_json)"
    };
    let mut all = db.prepare(sql)?;
    let mut rows = all.query([])?;
    while let Some(row) = rows.next()? {
        let [agent, session, title, folder] = [0, 1, 2, 3].map(|at| row.get::<_, Option<String>>(at));
        if let (Some(agent), Some(session)) = (agent?, session?) {
            each([agent, session, title?.unwrap_or_default(), folder?.unwrap_or_default()]);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::trace::{TraceEvent, TraceEventCodes};
    use std::sync::{Arc, Mutex};

    const DAY: Ms = 24 * 60 * 60_000;

    fn answer<'a>(name: &'a str, session: &'a str, at: Ms, much: u64) -> Answer<'a> {
        let tokens = Tokens { input: much, ..Tokens::default() };
        Answer { name, session, model: "big", at, tokens, ..Answer::default() }
    }

    /// How SQLite goes about each question that this asks it.
    fn ways(logs: &mut Logs, does: impl FnOnce(&mut Logs)) -> Vec<String> {
        let asked = Arc::new(Mutex::new(vec![]));
        let hears = asked.clone();
        let hears = move |it: TraceEvent<'_>| {
            if let TraceEvent::Stmt(it, _) = it {
                hears.lock().unwrap().push(it.sql().into_owned());
            }
        };
        logs.0.trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(hears)).unwrap();
        does(logs);
        logs.0.trace_v2(TraceEventCodes::empty(), None::<fn(TraceEvent<'_>)>).unwrap();
        let all = std::mem::take(&mut *asked.lock().unwrap());
        let mut ways = vec![];
        for sql in all.iter().filter(|it| it.trim_start().starts_with("SELECT")) {
            let mut way = logs.0.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let mut way = way.raw_query();
            while let Some(row) = way.next().unwrap() {
                ways.push(row.get(3).unwrap());
            }
        }
        assert!(!ways.is_empty(), "something was asked");
        ways
    }

    /// With half a million answers that took a second for each look at what was used, and wrote a file of its own each time.
    #[test]
    fn since_when_an_agent_is_known_is_asked_without_an_index_made_for_it() {
        let folder = tempfile::tempdir().unwrap();
        let mut logs = Logs::open(&folder.path().join("logs.db")).unwrap();
        logs.read("claude", "/a", &Place::default(), [answer("a", "one", 500, 5)].into_iter()).unwrap();
        logs.whole("claude", 1_000, 300).unwrap();
        let ways =
            ways(&mut logs, |it| assert_eq!(it.begins(100).unwrap(), [Begins { agent: "claude".into(), at: 700 }]));
        assert!(!ways.iter().any(|it| it.contains("AUTOMATIC")), "{ways:#?}");
    }

    /// Each turn of Grok went through the answers of all agents, to see whether its other file had said it.
    #[test]
    fn one_more_turn_of_grok_looks_only_at_the_answers_of_its_session() {
        let folder = tempfile::tempdir().unwrap();
        let mut logs = Logs::open(&folder.path().join("logs.db")).unwrap();
        logs.read("claude", "/a", &Place::default(), [answer("a", "one", 500, 5)].into_iter()).unwrap();
        let indexes = "SELECT count(*) FROM sqlite_master WHERE tbl_name = 'answers' AND sql LIKE 'CREATE INDEX%'";
        let indexes = |it: &Logs| it.0.query_row(indexes, [], |r| r.get::<_, i64>(0)).unwrap();
        let turn = |name, at, much| Answer { twice: true, ..answer(name, "g", at, much) };
        logs.read("grok", "/g", &Place::default(), [turn("g 1", 1_000, 7)].into_iter()).unwrap();
        assert_eq!(indexes(&logs), 0, "nobody pays for it who does not need it");
        let ways = ways(&mut logs, |it| {
            let all = [turn("the same in its other file", 1_100, 7), turn("g 2", 1_200, 8)];
            it.read("grok", "/g counts", &Place::default(), all.into_iter()).unwrap();
        });
        assert!(!ways.iter().any(|it| it.starts_with("SCAN answers")), "{ways:#?}");
        let sum = |it: &Logs| it.used(0, 0, &|_, _| None).unwrap().elsewhere.iter().map(|it| it.tokens).sum::<u64>();
        assert_eq!(sum(&logs), 5 + 7 + 8);
    }

    /// The index is for one talk. Through it all answers of the time before came talk by talk, and were put in order after that.
    #[test]
    fn the_names_from_before_are_looked_for_without_the_index_of_a_talk() {
        let folder = tempfile::tempdir().unwrap();
        let store = crate::Store::open(&folder.path().join("nova.db")).unwrap();
        let finder = store.finder().unwrap();
        let mut logs = Logs::open(&folder.path().join("logs.db")).unwrap();
        let one = Answer { maybe: Some(true), ..answer("a", "one", 500, 5) };
        logs.read("claude", "/a", &Place::default(), [one].into_iter()).unwrap();
        logs.finds_by_talk("claude", "one").unwrap();
        let ways = ways(&mut logs, |it| assert!(it.old_names(&finder, 1_000).unwrap().unwrap().is_empty()));
        assert!(!ways.iter().any(|it| it.contains("answers_by_talk")), "{ways:#?}");
    }

    /// As it was asked before, over stores of all kinds: with answers of no talk, talks that become Nova's, equal moments, and
    /// nothing at all.
    #[test]
    fn what_is_asked_in_another_way_says_what_it_said_before() {
        const BEFORE: &str = "SELECT agent, since FROM (SELECT whole.agent, CASE WHEN until >= since THEN min(since, max(looked, first)) ELSE since END AS since
             FROM whole LEFT JOIN told ON told.agent = whole.agent) AS known WHERE since > ? AND EXISTS
             (SELECT 1 FROM answers JOIN talks ON talks.id = talk WHERE talks.agent = known.agent AND at < known.since)";
        const ALL: &str = "SELECT hex(name) FROM answers NOT INDEXED CROSS JOIN talks ON talks.id = talk WHERE agent = ? AND session = ? ORDER BY 1";
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut any = move |most: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % most
        };
        let agents = ["claude", "claude@work", "codex", "grok"];
        let (mut said, mut silent) = (0, 0);
        for round in 0..400 {
            let folder = tempfile::tempdir().unwrap();
            let mut logs = Logs::open(&folder.path().join("logs.db")).unwrap();
            let now = 200 * DAY;
            // Few moments, so that many are the same.
            let at = |any: &mut dyn FnMut(u64) -> u64| {
                now - [0, 30, 59, 60, 61, 90, 120][any(7) as usize] * DAY + any(3) as Ms - 1
            };
            for _ in 0..any(4) {
                let agent = agents[any(4) as usize];
                for _ in 0..any(6) {
                    let (session, name) = (format!("s{}", any(3)), format!("n{}", any(12)));
                    let it = answer(&name, &session, at(&mut any), 1 + any(3));
                    let it = Answer { twice: agent == "grok", nova: any(4) == 0, ..it };
                    logs.read(agent, &format!("/{session}"), &Place::default(), [it].into_iter()).unwrap();
                }
            }
            for agent in agents {
                if any(3) > 0 {
                    logs.whole(agent, at(&mut any), 30 * DAY).unwrap();
                }
                if any(3) == 0 {
                    logs.told(agent, at(&mut any), at(&mut any), at(&mut any)).unwrap();
                }
            }
            if any(3) == 0 {
                let of_no_talk = "UPDATE answers SET talk = 999 WHERE tokens = 1; DELETE FROM talks WHERE id = 2;";
                logs.0.execute_batch(of_no_talk).unwrap();
            }
            if any(3) == 0 {
                logs.0.execute_batch("UPDATE talks SET nova = 1").unwrap();
            }
            let moments = [now - 90 * DAY, now - 60 * DAY - 1, now - 60 * DAY, now - 60 * DAY + 1, 0, at(&mut any)];
            for since in moments {
                let row = |r: &rusqlite::Row<'_>| Ok(Begins { agent: r.get(0)?, at: r.get(1)? });
                let before: Vec<_> =
                    logs.0.prepare(BEFORE).unwrap().query_map([since], row).unwrap().map(|it| it.unwrap()).collect();
                if before.is_empty() {
                    silent += 1
                } else {
                    said += 1
                }
                assert_eq!(logs.begins(since).unwrap(), before, "round {round}, since {since}");
            }
            for session in ["s0", "s1", "s2", "never there"] {
                let all = Logs::there(&logs.0, "grok", session).unwrap();
                let mut all: Vec<_> = all.iter().map(|it| it.name.simple().to_string().to_uppercase()).collect();
                all.sort();
                let is = |r: &rusqlite::Row<'_>| r.get::<_, String>(0);
                let before = logs
                    .0
                    .prepare(ALL)
                    .unwrap()
                    .query_map(["grok", session], is)
                    .unwrap()
                    .map(|it| it.unwrap())
                    .collect::<Vec<_>>();
                assert_eq!(all, before, "round {round}, session {session}");
            }
        }
        assert!(said > 200 && silent > 200, "{said} and {silent}");
    }
}
